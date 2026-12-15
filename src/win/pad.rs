//! XInput IAT hook bridging `XInputGetState` into `manual_gearbox::filter_pad`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::manual_gearbox::pad;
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
    if res == 0 && !state.is_null() {
        let gp = unsafe { &mut (*state).gamepad };
        let gi = xinput_to_gi(gp.w_buttons);
        let lt = f32::from(gp.b_left_trigger) / 255.0;
        let rt = f32::from(gp.b_right_trigger) / 255.0;
        let filtered = crate::manual_gearbox::filter_pad(gi, lt, rt, Instant::now());
        gp.w_buttons = gi_to_xinput(filtered, gp.w_buttons);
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
