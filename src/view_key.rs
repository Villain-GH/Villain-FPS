//! Cross-platform keyboard hook via `IGameInputReading::GetKeyState` (vtable +0x78).
//! Runs on both Windows (VODKA/LARP) and Linux (PengVIn) without Win32 polling:
//! - Live settings overlay toggle (`F7`) and navigation keys when open
//! - NativeTransmission keyboard shifting (`[`, `]`, `-`, `=`, `0`)
//! - DriveCam `V` long-press toggle

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

const GAMEINPUT_SINGLETON_RVA: usize = 0x09ab_15e8;
const KIND_KEYBOARD: u32 = 0x10;
const KIND_GAMEPAD: u32 = 0x4_0000;
const GI_GET_CURRENT_READING_SLOT: usize = 4;
const READING_RELEASE_SLOT: usize = 2;
const READING_GET_INPUT_KIND_SLOT: usize = 3;
const READING_GET_KEY_COUNT_SLOT: usize = 14;
const READING_GET_KEY_STATE_SLOT: usize = 15;

const VK_V: u8 = b'V';
const SCAN_V: u32 = 0x2f;
#[cfg(not(unix))]
const VK_CONTROL: u8 = 0x11;
#[cfg(not(unix))]
const VK_MENU: u8 = 0x12;
#[cfg(not(unix))]
const VK_LCONTROL: u8 = 0xA2;
#[cfg(not(unix))]
const VK_RCONTROL: u8 = 0xA3;
#[cfg(not(unix))]
const VK_LMENU: u8 = 0xA4;
#[cfg(not(unix))]
const VK_RMENU: u8 = 0xA5;

/// `GameInputKeyState`.
#[repr(C)]
#[derive(Clone, Copy)]
struct KeyState {
    scan_code: u32,
    code_point: u32,
    virtual_key: u8,
    dead_key: bool,
}

type GetCurrentReadingFn =
    unsafe extern "win64" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
type ReleaseFn = unsafe extern "win64" fn(*mut c_void) -> u32;
type GetInputKindFn = unsafe extern "win64" fn(*mut c_void) -> u32;
type GetKeyCountFn = unsafe extern "win64" fn(*mut c_void) -> u32;
type GetKeyStateFn = unsafe extern "win64" fn(*mut c_void, u32, *mut KeyState) -> u32;

static HOOKED: AtomicBool = AtomicBool::new(false);
static COUNT_HOOKED: AtomicBool = AtomicBool::new(false);
static ORIG: AtomicUsize = AtomicUsize::new(0);
static ORIG_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Runs key-release edge tracking when `IGameInputReading::GetKeyCount` returns `0` on a keyboard
/// reading. Without this, the title skips `GetKeyState` whenever zero keys are held, leaving
/// edge-triggered latches (`kb_toggle_held`, `kb_visor_held`, manual shift keys, and DriveCam `V`
/// tap replay) stuck until some other key is pressed.
fn handle_empty_key_count(now: Instant) -> u32 {
    #[cfg(not(unix))]
    {
        let (overlay_open, _) = crate::overlay_menu::filter_keyboard(&[], false, now);
        if overlay_open {
            if !crate::overlay_menu::is_aiming_mirror() {
                return 0;
            }
        } else {
            let _ = crate::manual_gearbox::filter_keyboard(&[], false, now);
        }
    }
    #[cfg(unix)]
    {
        if crate::overlay_menu::is_open() && !crate::overlay_menu::is_aiming_mirror() {
            return 0;
        }
    }
    u32::from(crate::drivecam::KEY_VIEW.step(false, now))
}

unsafe extern "win64" fn hk_get_key_count(this: *mut c_void) -> u32 {
    let orig: GetKeyCountFn = unsafe { std::mem::transmute(ORIG_COUNT.load(Ordering::Acquire)) };
    let n = unsafe { orig(this) };
    if n != 0 || this.is_null() {
        return n;
    }
    let is_keyboard = crate::read_mem::<usize>(this as usize)
        .filter(|&v| v >= 0x10000)
        .and_then(|vt| {
            crate::read_mem::<usize>(vt + READING_GET_INPUT_KIND_SLOT * size_of::<usize>())
        })
        .filter(|&f| f >= 0x10000)
        .is_some_and(|f| {
            let get_kind: GetInputKindFn = unsafe { std::mem::transmute(f) };
            (unsafe { get_kind(this) } & KIND_KEYBOARD) != 0
        });
    if !is_keyboard {
        return 0;
    }
    handle_empty_key_count(Instant::now())
}

unsafe extern "win64" fn hk_get_key_state(this: *mut c_void, max: u32, out: *mut KeyState) -> u32 {
    let orig: GetKeyStateFn = unsafe { std::mem::transmute(ORIG.load(Ordering::Acquire)) };
    let n = unsafe { orig(this, max, out) };
    if out.is_null() {
        return n;
    }
    // SAFETY: the title passes room for `max` keys and the original filled `n` of them.
    let keys = unsafe { std::slice::from_raw_parts_mut(out, max as usize) };
    let n = (n as usize).min(keys.len());
    filter_keys(keys, n, Instant::now()) as u32
}

/// Applies overlay menu, transmission keyboard bindings, and View long press to one keyboard reading.
#[allow(unused_mut)]
fn filter_keys(keys: &mut [KeyState], mut n: usize, now: Instant) -> usize {
    // On Linux/PengVIn, `listeners.input.keys` + `captures` + `session.focus(true)` already
    // processes overlay & transmission keyboard bindings directly. Here we strip all GameInput
    // keys while the overlay is open (belt-and-suspenders) and keep `V` long-press active.
    #[cfg(unix)]
    {
        if crate::overlay_menu::is_aiming_mirror() {
            n = remove_pred(keys, n, crate::overlay_menu::is_aim_vk);
        } else if crate::overlay_menu::is_open() {
            return 0;
        }
    }

    #[cfg(not(unix))]
    {
        let mut vks = [0u8; 32];
        let vk_count = n.min(vks.len());
        let mut modifier_held = false;
        for i in 0..vk_count {
            let vk = keys[i].virtual_key;
            vks[i] = vk;
            if matches!(
                vk,
                VK_CONTROL | VK_MENU | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU
            ) {
                modifier_held = true;
            }
        }
        let held = &vks[..vk_count];

        let (overlay_open, overlay_strip) =
            crate::overlay_menu::filter_keyboard(held, modifier_held, now);
        if overlay_open {
            if crate::overlay_menu::is_aiming_mirror() {
                n = remove_pred(keys, n, crate::overlay_menu::is_aim_vk);
                n = remove_vks(keys, n, &overlay_strip);
            } else {
                // While overlay menu is open, strip all GameInput keys so WASD/Q/E/arrows never leak.
                return 0;
            }
        } else {
            n = remove_vks(keys, n, &overlay_strip);

            let gb_strip = crate::manual_gearbox::filter_keyboard(held, modifier_held, now);
            n = remove_vks(keys, n, &gb_strip);
        }
    }

    // DriveCam View long press (`V`).
    let down = keys[..n].iter().any(|k| k.virtual_key == VK_V);
    let pass = crate::drivecam::KEY_VIEW.step(down, now);
    if down && !pass {
        return remove_vk(keys, n, VK_V);
    }
    if pass && !down && n < keys.len() {
        keys[n] = KeyState {
            scan_code: SCAN_V,
            code_point: u32::from(b'v'),
            virtual_key: VK_V,
            dead_key: false,
        };
        return n + 1;
    }
    n
}

fn remove_vk(keys: &mut [KeyState], n: usize, vk: u8) -> usize {
    if vk == 0 {
        return n;
    }
    remove_pred(keys, n, |k| k == vk)
}

fn remove_pred(keys: &mut [KeyState], n: usize, pred: impl Fn(u8) -> bool) -> usize {
    let mut kept = 0;
    for i in 0..n {
        let vk = keys[i].virtual_key;
        if vk == 0 || !pred(vk) {
            keys[kept] = keys[i];
            kept += 1;
        }
    }
    kept
}

#[cfg(not(unix))]
fn remove_vks(keys: &mut [KeyState], n: usize, strip: &[u8]) -> usize {
    if !strip.iter().any(|&v| v != 0) {
        return n;
    }
    let mut kept = 0;
    for i in 0..n {
        let vk = keys[i].virtual_key;
        if vk == 0 || !strip.contains(&vk) {
            keys[kept] = keys[i];
            kept += 1;
        }
    }
    kept
}

/// Hooks the keyboard reading's `GetKeyState` once the title's GameInput has a reading.
/// Safe to call repeatedly (once a second) until it returns true.
pub unsafe fn try_hook(base: usize) -> bool {
    if base == 0 || (HOOKED.load(Ordering::Acquire) && COUNT_HOOKED.load(Ordering::Acquire)) {
        return true;
    }
    let Some(gi) =
        crate::read_mem::<usize>(base + GAMEINPUT_SINGLETON_RVA).filter(|&p| p >= 0x10000)
    else {
        return false;
    };
    let Some(get_current) = crate::read_mem::<usize>(gi)
        .filter(|&v| v >= 0x10000)
        .and_then(|vt| {
            crate::read_mem::<usize>(vt + GI_GET_CURRENT_READING_SLOT * size_of::<usize>())
        })
        .filter(|&f| f >= 0x10000)
    else {
        return false;
    };
    let get_current: GetCurrentReadingFn = unsafe { std::mem::transmute(get_current) };
    // Keyboard and gamepad readings share one vtable in PengVIn; prefer the keyboard's own.
    for kind in [KIND_KEYBOARD, KIND_GAMEPAD] {
        let mut reading: *mut c_void = null_mut();
        let hr = unsafe { get_current(gi as *mut c_void, kind, null_mut(), &mut reading) };
        if hr < 0 || reading.is_null() {
            continue;
        }
        let vt = crate::read_mem::<usize>(reading as usize).filter(|&v| v >= 0x10000);
        if let Some(vt) = vt {
            let slot_state = vt + READING_GET_KEY_STATE_SLOT * size_of::<usize>();
            let hook_state = hk_get_key_state as *const () as usize;
            let state_ok = HOOKED.load(Ordering::Acquire)
                || crate::read_mem::<usize>(slot_state) == Some(hook_state)
                || unsafe {
                    crate::fov::patch_vtable_slot_chain(
                        "view key",
                        vt,
                        READING_GET_KEY_STATE_SLOT,
                        hook_state,
                        &ORIG,
                    )
                };
            if state_ok && !HOOKED.swap(true, Ordering::Release) {
                crate::log(&format!(
                    "view key: hooked IGameInputReading::GetKeyState at {slot_state:#x} (kind {kind:#x})"
                ));
            }

            let slot_count = vt + READING_GET_KEY_COUNT_SLOT * size_of::<usize>();
            let hook_count = hk_get_key_count as *const () as usize;
            let count_ok = COUNT_HOOKED.load(Ordering::Acquire)
                || crate::read_mem::<usize>(slot_count) == Some(hook_count)
                || unsafe {
                    crate::fov::patch_vtable_slot_chain(
                        "view key count",
                        vt,
                        READING_GET_KEY_COUNT_SLOT,
                        hook_count,
                        &ORIG_COUNT,
                    )
                };
            if count_ok && !COUNT_HOOKED.swap(true, Ordering::Release) {
                crate::log(&format!(
                    "view key: hooked IGameInputReading::GetKeyCount at {slot_count:#x} (kind {kind:#x})"
                ));
            }

            if let Some(release) =
                crate::read_mem::<usize>(vt + READING_RELEASE_SLOT * size_of::<usize>())
                    .filter(|&f| f >= 0x10000)
            {
                let release: ReleaseFn = unsafe { std::mem::transmute(release) };
                unsafe { release(reading) };
            }
            if state_ok && count_ok {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(vk: u8) -> KeyState {
        KeyState {
            scan_code: 0,
            code_point: 0,
            virtual_key: vk,
            dead_key: false,
        }
    }

    #[test]
    fn removing_v_keeps_the_other_keys_in_order() {
        let mut keys = [key(b'W'), key(VK_V), key(b'A'), key(0)];
        assert_eq!(remove_vk(&mut keys, 3, VK_V), 2);
        assert_eq!((keys[0].virtual_key, keys[1].virtual_key), (b'W', b'A'));
    }

    #[test]
    fn outside_first_person_v_reaches_the_game() {
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut keys = [key(b'W'), key(VK_V), key(0)];
        assert_eq!(filter_keys(&mut keys, 2, Instant::now()), 2);
        assert_eq!(keys[1].virtual_key, VK_V);
    }

    #[test]
    fn aim_mode_strips_only_aim_keys_and_passes_others() {
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut keys = [key(b'W'), key(b'H'), key(b'D'), key(b'C')];
        let kept = remove_pred(&mut keys, 4, crate::overlay_menu::is_aim_vk);
        assert_eq!(kept, 2);
        assert_eq!((keys[0].virtual_key, keys[1].virtual_key), (b'H', b'C'));
    }

    #[test]
    fn empty_key_count_clears_hotkey_latch_for_consecutive_toggles() {
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::overlay_menu::close_if_open();
        let now = Instant::now();
        let menu_vk = crate::config::Config::default().menu_key;

        // Clear any prior latch.
        let _ = crate::overlay_menu::filter_keyboard(&[], false, now);
        assert!(!crate::overlay_menu::is_open());

        // Press menu hotkey -> opens menu and latches `kb_toggle_held`.
        let (open1, _) = crate::overlay_menu::filter_keyboard(&[menu_vk], false, now);
        assert!(open1);
        assert!(crate::overlay_menu::is_open());

        // Release hotkey (GetKeyCount == 0; GetKeyState is not called by the title).
        // Simulate the GetKeyCount==0 empty poll that clears the latch.
        #[cfg(not(unix))]
        assert_eq!(handle_empty_key_count(now), 0);
        #[cfg(unix)]
        {
            let _ = handle_empty_key_count(now);
            let _ = crate::overlay_menu::filter_keyboard(&[], false, now);
        }

        // Pressing the SAME hotkey again immediately closes the menu without another key in between.
        let (open2, _) = crate::overlay_menu::filter_keyboard(&[menu_vk], false, now);
        assert!(!open2);
        assert!(!crate::overlay_menu::is_open());

        // Release again, then reopen with the same hotkey.
        #[cfg(not(unix))]
        assert_eq!(handle_empty_key_count(now), 0);
        #[cfg(unix)]
        {
            let _ = crate::overlay_menu::filter_keyboard(&[], false, now);
        }
        let (open3, _) = crate::overlay_menu::filter_keyboard(&[menu_vk], false, now);
        assert!(open3);
        assert!(crate::overlay_menu::is_open());
        crate::overlay_menu::close_if_open();
    }
}
