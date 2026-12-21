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
type GetKeyStateFn = unsafe extern "win64" fn(*mut c_void, u32, *mut KeyState) -> u32;

static HOOKED: AtomicBool = AtomicBool::new(false);
static ORIG: AtomicUsize = AtomicUsize::new(0);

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
        if crate::overlay_menu::is_open() {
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
            // While overlay is open, strip all GameInput keys so WASD/Q/E/arrows never leak.
            return 0;
        }
        n = remove_vks(keys, n, &overlay_strip);

        let gb_strip = crate::manual_gearbox::filter_keyboard(held, modifier_held, now);
        n = remove_vks(keys, n, &gb_strip);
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
    let mut kept = 0;
    for i in 0..n {
        if keys[i].virtual_key != vk {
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
    if base == 0 || HOOKED.load(Ordering::Acquire) {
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
            let slot = vt + READING_GET_KEY_STATE_SLOT * size_of::<usize>();
            let hook = hk_get_key_state as *const () as usize;
            let ok = crate::read_mem::<usize>(slot) == Some(hook)
                || unsafe {
                    crate::fov::patch_vtable_slot_chain(
                        "view key",
                        vt,
                        READING_GET_KEY_STATE_SLOT,
                        hook,
                        &ORIG,
                    )
                };
            if let Some(release) =
                crate::read_mem::<usize>(vt + READING_RELEASE_SLOT * size_of::<usize>())
                    .filter(|&f| f >= 0x10000)
            {
                let release: ReleaseFn = unsafe { std::mem::transmute(release) };
                unsafe { release(reading) };
            }
            if ok {
                HOOKED.store(true, Ordering::Release);
                crate::log(&format!(
                    "view key: hooked IGameInputReading::GetKeyState at {slot:#x} (kind {kind:#x})"
                ));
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
        let mut keys = [key(b'W'), key(VK_V), key(0)];
        assert_eq!(filter_keys(&mut keys, 2, Instant::now()), 2);
        assert_eq!(keys[1].virtual_key, VK_V);
    }
}
