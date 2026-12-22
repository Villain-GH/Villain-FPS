//! XInput IAT hook bridging `XInputGetState` into `manual_gearbox::filter_pad`.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::manual_gearbox::pad;
use crate::win::ffi::{make_rw, restore_protect};
use crate::win::iat::{find_iat_slot, hook_iat};

// Standard Win32 XINPUT_GAMEPAD button bitmasks.
const XI_DPAD_UP: u16 = 0x0001;
const XI_DPAD_DOWN: u16 = 0x0002;
const XI_DPAD_LEFT: u16 = 0x0004;
const XI_DPAD_RIGHT: u16 = 0x0008;
const XI_START: u16 = 0x0010;
const XI_BACK: u16 = 0x0020;
const XI_LS: u16 = 0x0040;
const XI_RS: u16 = 0x0080;
const XI_LB: u16 = 0x0100;
const XI_RB: u16 = 0x0200;
const XI_A: u16 = 0x1000;
const XI_B: u16 = 0x2000;
const XI_X: u16 = 0x4000;
const XI_Y: u16 = 0x8000;

const GI_MENU: u32 = 0x0001;

const MAP: [(u16, u32); 14] = [
    (XI_START, GI_MENU),
    (XI_BACK, pad::VIEW),
    (XI_A, pad::A),
    (XI_B, pad::B),
    (XI_X, pad::X),
    (XI_Y, pad::Y),
    (XI_DPAD_UP, pad::UP),
    (XI_DPAD_DOWN, pad::DOWN),
    (XI_DPAD_LEFT, pad::LEFT),
    (XI_DPAD_RIGHT, pad::RIGHT),
    (XI_LB, pad::LB),
    (XI_RB, pad::RB),
    (XI_LS, pad::LS),
    (XI_RS, pad::RS),
];

const MAPPED_XINPUT_MASK: u16 = XI_DPAD_UP
    | XI_DPAD_DOWN
    | XI_DPAD_LEFT
    | XI_DPAD_RIGHT
    | XI_START
    | XI_BACK
    | XI_LS
    | XI_RS
    | XI_LB
    | XI_RB
    | XI_A
    | XI_B
    | XI_X
    | XI_Y;

#[repr(C)]
#[derive(Clone, Copy)]
struct XInputGamepad {
    w_buttons: u16,
    b_left_trigger: u8,
    b_right_trigger: u8,
    s_thumb_lx: i16,
    s_thumb_ly: i16,
    s_thumb_rx: i16,
    s_thumb_ry: i16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XInputState {
    dw_packet_number: u32,
    gamepad: XInputGamepad,
}

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

const XINPUT_DLLS: [&str; 3] = ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"];
static ORIG: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];

// GameInput (build 1.0.2.1): covers ALL controllers fed into the title (DualSense, DualShock 4,
// Xbox, Switch Pro, DirectInput, HID) by hooking IGameInputReading::GetGamepadState (vtable +0xb0)
// and IGameInputReading::GetMouseState (vtable +0x80) for overlay mouse suppression & scroll wheel.
const GAMEINPUT_SINGLETON_RVA: usize = 0x09ab_15e8;
const GAMEINPUT_KIND_MOUSE: u32 = 0x0000_0020;
const GAMEINPUT_KIND_GAMEPAD: u32 = 0x0004_0000;
const GI_GET_CURRENT_READING_SLOT: usize = 4; // 0x20
const READING_RELEASE_SLOT: usize = 2; // 0x10
const READING_SEQ_SLOT: usize = 4; // 0x20
const READING_GET_MOUSE_STATE_SLOT: usize = 16; // 0x80
const READING_GET_GAMEPAD_STATE_SLOT: usize = 22; // 0xb0
const CACHE_DEDUP_WINDOW: Duration = Duration::from_millis(4);

#[repr(C)]
#[derive(Clone, Copy)]
struct GameInputGamepadState {
    buttons: u32,
    left_trigger: f32,
    right_trigger: f32,
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GameInputMouseState {
    buttons: u32,
    position_x: i64,
    position_y: i64,
    wheel_x: i64,
    wheel_y: i64,
}

type GiGetCurrentReadingFn =
    unsafe extern "system" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> i32;
type ReadingReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;
type ReadingSeqFn = unsafe extern "system" fn(*mut c_void) -> u64;
type ReadingGetGamepadStateFn =
    unsafe extern "system" fn(*mut c_void, *mut GameInputGamepadState) -> bool;
type ReadingGetMouseStateFn =
    unsafe extern "system" fn(*mut c_void, *mut GameInputMouseState) -> bool;

#[derive(Clone, Copy)]
struct LastReading {
    reading: usize,
    seq: u64,
    cached_at: Instant,
    buttons: u32,
    lt: f32,
    rt: f32,
    lx: f32,
    ly: f32,
    rx: f32,
    ry: f32,
}

struct MouseFilterState {
    last_raw: Option<(i64, i64, i64, i64)>,
    off_x: i64,
    off_y: i64,
    off_wx: i64,
    off_wy: i64,
}

impl MouseFilterState {
    const fn new() -> Self {
        Self {
            last_raw: None,
            off_x: 0,
            off_y: 0,
            off_wx: 0,
            off_wy: 0,
        }
    }
}

static GAMEINPUT_HOOKED: AtomicBool = AtomicBool::new(false);
static GAMEINPUT_MOUSE_HOOKED: AtomicBool = AtomicBool::new(false);
static ORIG_GET_GAMEPAD_STATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_GET_MOUSE_STATE: AtomicUsize = AtomicUsize::new(0);
static LAST_READING: Mutex<Option<LastReading>> = Mutex::new(None);
static MOUSE_STATE: Mutex<MouseFilterState> = Mutex::new(MouseFilterState::new());
static WIN_MOUSE_WHEEL: AtomicI32 = AtomicI32::new(0);

pub fn take_mouse_wheel() -> i32 {
    WIN_MOUSE_WHEEL.swap(0, Ordering::AcqRel)
}

pub fn clear_mouse_wheel() {
    WIN_MOUSE_WHEEL.store(0, Ordering::Release);
}

unsafe extern "system" fn hk_get_mouse_state(
    this: *mut c_void,
    out: *mut GameInputMouseState,
) -> bool {
    let orig: ReadingGetMouseStateFn =
        unsafe { std::mem::transmute(ORIG_GET_MOUSE_STATE.load(Ordering::Acquire)) };
    let ok = unsafe { orig(this, out) };
    if !ok || this.is_null() || out.is_null() {
        return ok;
    }
    let st = unsafe { &mut *out };
    let raw = (st.position_x, st.position_y, st.wheel_x, st.wheel_y);
    let open = crate::overlay_menu::is_open();
    let aiming = crate::overlay_menu::is_aiming_mirror();

    if let Ok(mut ms) = MOUSE_STATE.lock() {
        let (dx, dy, dwx, dwy) = match ms.last_raw {
            Some((lx, ly, lwx, lwy)) => (
                raw.0.wrapping_sub(lx),
                raw.1.wrapping_sub(ly),
                raw.2.wrapping_sub(lwx),
                raw.3.wrapping_sub(lwy),
            ),
            None => (0, 0, 0, 0),
        };
        ms.last_raw = Some(raw);

        if open {
            st.buttons = 0;
            ms.off_wx = ms.off_wx.wrapping_add(dwx);
            ms.off_wy = ms.off_wy.wrapping_add(dwy);
            if !aiming {
                ms.off_x = ms.off_x.wrapping_add(dx);
                ms.off_y = ms.off_y.wrapping_add(dy);
                if dwy != 0 {
                    let step = dwy.clamp(-64, 64) as i32;
                    WIN_MOUSE_WHEEL.fetch_add(step, Ordering::AcqRel);
                }
            }
        }
        st.position_x = raw.0.wrapping_sub(ms.off_x);
        st.position_y = raw.1.wrapping_sub(ms.off_y);
        st.wheel_x = raw.2.wrapping_sub(ms.off_wx);
        st.wheel_y = raw.3.wrapping_sub(ms.off_wy);
    }
    true
}

unsafe extern "system" fn hk_get_gamepad_state(
    this: *mut c_void,
    out: *mut GameInputGamepadState,
) -> bool {
    let orig: ReadingGetGamepadStateFn =
        unsafe { std::mem::transmute(ORIG_GET_GAMEPAD_STATE.load(Ordering::Acquire)) };
    let ok = unsafe { orig(this, out) };
    if !ok || this.is_null() || out.is_null() {
        return ok;
    }
    let st = unsafe { &mut *out };
    let vtable = unsafe { *(this as *const *const usize) };
    let seq = if !vtable.is_null() {
        let get_seq: ReadingSeqFn = unsafe { std::mem::transmute(*vtable.add(READING_SEQ_SLOT)) };
        unsafe { get_seq(this) }
    } else {
        0
    };
    let key = (this as usize, seq);
    let now = Instant::now();
    if let Ok(mut guard) = LAST_READING.lock() {
        if let Some(cache) = *guard
            && key.1 != 0
            && cache.reading == key.0
            && cache.seq == key.1
            && now.saturating_duration_since(cache.cached_at) < CACHE_DEDUP_WINDOW
        {
            st.buttons = cache.buttons;
            st.left_trigger = cache.lt;
            st.right_trigger = cache.rt;
            st.left_x = cache.lx;
            st.left_y = cache.ly;
            st.right_x = cache.rx;
            st.right_y = cache.ry;
            return true;
        }
        let filtered = crate::manual_gearbox::filter_pad(
            st.buttons,
            st.left_trigger,
            st.right_trigger,
            st.left_x,
            st.left_y,
            st.right_x,
            st.right_y,
            now,
        );
        st.buttons = filtered.buttons;
        st.left_trigger = filtered.left_trigger;
        st.right_trigger = filtered.right_trigger;
        st.left_x = filtered.left_x;
        st.left_y = filtered.left_y;
        st.right_x = filtered.right_x;
        st.right_y = filtered.right_y;
        *guard = Some(LastReading {
            reading: key.0,
            seq: key.1,
            cached_at: now,
            buttons: filtered.buttons,
            lt: filtered.left_trigger,
            rt: filtered.right_trigger,
            lx: filtered.left_x,
            ly: filtered.left_y,
            rx: filtered.right_x,
            ry: filtered.right_y,
        });
    }
    true
}

unsafe fn patch_reading_vtable_slot(
    r_vtable: usize,
    slot: usize,
    hook_addr: usize,
    orig_store: &AtomicUsize,
    flag: &AtomicBool,
    label: &str,
) -> bool {
    if flag.load(Ordering::Acquire) {
        return true;
    }
    let slot_addr = r_vtable + slot * size_of::<usize>();
    let Some(cur) = crate::read_mem::<usize>(slot_addr) else {
        return false;
    };
    if cur < 0x10000 {
        return false;
    }
    if cur == hook_addr {
        flag.store(true, Ordering::Release);
        return true;
    }
    orig_store.store(cur, Ordering::SeqCst);
    if let Some(old_prot) = unsafe { make_rw(slot_addr, size_of::<usize>()) } {
        unsafe {
            std::ptr::write_volatile(slot_addr as *mut usize, hook_addr);
            restore_protect(slot_addr, size_of::<usize>(), old_prot);
        }
        flag.store(true, Ordering::Release);
        crate::log(&format!("pad: hooked {label} at {slot_addr:#x}"));
        true
    } else {
        orig_store.store(0, Ordering::Release);
        false
    }
}

/// Attempts to hook `IGameInputReading::GetGamepadState` and `GetMouseState` via the title's
/// `IGameInput*` singleton. Safe to poll periodically until a reading exists.
pub unsafe fn try_hook_gameinput(game_base: usize) -> bool {
    if GAMEINPUT_HOOKED.load(Ordering::Acquire) && GAMEINPUT_MOUSE_HOOKED.load(Ordering::Acquire) {
        return true;
    }
    let Some(gi_ptr) = crate::read_mem::<usize>(game_base + GAMEINPUT_SINGLETON_RVA) else {
        return false;
    };
    if gi_ptr < 0x10000 {
        return false;
    }
    let Some(gi_vtable) = crate::read_mem::<usize>(gi_ptr) else {
        return false;
    };
    if gi_vtable < 0x10000 {
        return false;
    }
    let Some(get_current_addr) =
        crate::read_mem::<usize>(gi_vtable + GI_GET_CURRENT_READING_SLOT * size_of::<usize>())
    else {
        return false;
    };
    if get_current_addr < 0x10000 {
        return false;
    }
    let get_current: GiGetCurrentReadingFn = unsafe { std::mem::transmute(get_current_addr) };

    if !GAMEINPUT_HOOKED.load(Ordering::Acquire) {
        let mut reading: *mut c_void = null_mut();
        let hr = unsafe {
            get_current(
                gi_ptr as *mut c_void,
                GAMEINPUT_KIND_GAMEPAD,
                null_mut(),
                &mut reading,
            )
        };
        if hr >= 0
            && !reading.is_null()
            && let Some(r_vtable) = crate::read_mem::<usize>(reading as usize)
            && r_vtable >= 0x10000
        {
            unsafe {
                patch_reading_vtable_slot(
                    r_vtable,
                    READING_GET_GAMEPAD_STATE_SLOT,
                    hk_get_gamepad_state as *const () as usize,
                    &ORIG_GET_GAMEPAD_STATE,
                    &GAMEINPUT_HOOKED,
                    "IGameInputReading::GetGamepadState (DualSense/Xbox/all pads)",
                );
            }
            if let Some(release_addr) =
                crate::read_mem::<usize>(r_vtable + READING_RELEASE_SLOT * size_of::<usize>())
                && release_addr >= 0x10000
            {
                let release: ReadingReleaseFn = unsafe { std::mem::transmute(release_addr) };
                unsafe { release(reading) };
            }
        }
    }

    if !GAMEINPUT_MOUSE_HOOKED.load(Ordering::Acquire) {
        let mut reading: *mut c_void = null_mut();
        let hr = unsafe {
            get_current(
                gi_ptr as *mut c_void,
                GAMEINPUT_KIND_MOUSE,
                null_mut(),
                &mut reading,
            )
        };
        if hr >= 0
            && !reading.is_null()
            && let Some(r_vtable) = crate::read_mem::<usize>(reading as usize)
            && r_vtable >= 0x10000
        {
            unsafe {
                patch_reading_vtable_slot(
                    r_vtable,
                    READING_GET_MOUSE_STATE_SLOT,
                    hk_get_mouse_state as *const () as usize,
                    &ORIG_GET_MOUSE_STATE,
                    &GAMEINPUT_MOUSE_HOOKED,
                    "IGameInputReading::GetMouseState",
                );
            }
            if let Some(release_addr) =
                crate::read_mem::<usize>(r_vtable + READING_RELEASE_SLOT * size_of::<usize>())
                && release_addr >= 0x10000
            {
                let release: ReadingReleaseFn = unsafe { std::mem::transmute(release_addr) };
                unsafe { release(reading) };
            }
        }
    }

    GAMEINPUT_HOOKED.load(Ordering::Acquire) && GAMEINPUT_MOUSE_HOOKED.load(Ordering::Acquire)
}

fn xinput_to_gi(w: u16) -> u32 {
    let mut gi = 0u32;
    for &(xi_bit, gi_bit) in &MAP {
        if w & xi_bit != 0 {
            gi |= gi_bit;
        }
    }
    gi
}

fn gi_to_xinput(gi: u32, orig_w: u16) -> u16 {
    let mut w = orig_w & !MAPPED_XINPUT_MASK;
    for &(xi_bit, gi_bit) in &MAP {
        if gi & gi_bit != 0 {
            w |= xi_bit;
        }
    }
    w
}

unsafe fn handle_get_state(slot: usize, user_index: u32, state: *mut XInputState) -> u32 {
    let orig: XInputGetStateFn = unsafe { std::mem::transmute(ORIG[slot].load(Ordering::Acquire)) };
    let res = unsafe { orig(user_index, state) };
    if GAMEINPUT_HOOKED.load(Ordering::Acquire) {
        return res;
    }
    if res == 0 && !state.is_null() {
        let gp = unsafe { &mut (*state).gamepad };
        let gi = xinput_to_gi(gp.w_buttons);
        let lt = f32::from(gp.b_left_trigger) / 255.0;
        let rt = f32::from(gp.b_right_trigger) / 255.0;
        let lx = (f32::from(gp.s_thumb_lx) / 32767.0).clamp(-1.0, 1.0);
        let ly = (f32::from(gp.s_thumb_ly) / 32767.0).clamp(-1.0, 1.0);
        let rx = (f32::from(gp.s_thumb_rx) / 32767.0).clamp(-1.0, 1.0);
        let ry = (f32::from(gp.s_thumb_ry) / 32767.0).clamp(-1.0, 1.0);
        let filtered =
            crate::manual_gearbox::filter_pad(gi, lt, rt, lx, ly, rx, ry, Instant::now());
        gp.w_buttons = gi_to_xinput(filtered.buttons, gp.w_buttons);
        gp.b_left_trigger = (filtered.left_trigger.clamp(0.0, 1.0) * 255.0).round() as u8;
        gp.b_right_trigger = (filtered.right_trigger.clamp(0.0, 1.0) * 255.0).round() as u8;
        gp.s_thumb_lx = (filtered.left_x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        gp.s_thumb_ly = (filtered.left_y.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        gp.s_thumb_rx = (filtered.right_x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        gp.s_thumb_ry = (filtered.right_y.clamp(-1.0, 1.0) * 32767.0).round() as i16;
    }
    res
}

macro_rules! xinput_hook {
    ($name:ident, $slot:expr) => {
        unsafe extern "system" fn $name(user_index: u32, state: *mut XInputState) -> u32 {
            unsafe { handle_get_state($slot, user_index, state) }
        }
    };
}

xinput_hook!(hk_xinput_0, 0);
xinput_hook!(hk_xinput_1, 1);
xinput_hook!(hk_xinput_2, 2);

/// Hooks `XInputGetState` across XInput DLL imports in the host executable's IAT.
/// Returns the number of IAT slots hooked.
pub unsafe fn install(host_base: usize) -> usize {
    let hooks: [usize; 3] = [
        hk_xinput_0 as *const () as usize,
        hk_xinput_1 as *const () as usize,
        hk_xinput_2 as *const () as usize,
    ];
    let mut hooked = 0usize;
    for (i, dll) in XINPUT_DLLS.iter().enumerate() {
        let Some(slot) = (unsafe { find_iat_slot(host_base, dll, "XInputGetState") }) else {
            continue;
        };
        let cur = unsafe { std::ptr::read_volatile(slot as *const usize) };
        if cur == 0 || cur == hooks[i] {
            continue;
        }
        // Store original pointer before patching IAT so concurrent callers never observe 0.
        ORIG[i].store(cur, Ordering::SeqCst);
        if let Some(orig) = unsafe { hook_iat(host_base, dll, "XInputGetState", hooks[i]) } {
            ORIG[i].store(orig, Ordering::Release);
            crate::log(&format!("pad: hooked {dll}!XInputGetState"));
            hooked += 1;
        } else {
            ORIG[i].store(0, Ordering::Release);
        }
    }
    hooked
}
