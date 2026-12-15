//! First Person 4th View step (View button cycles 0 -> 1 -> 2 -> First Person -> 0).
//!
//! Adapted from `larp-loader`'s `first_person.rs` for build 1.0.2.1 (`UPDATE = +0x42240e0`,
//! toggle-pressed call at `+0x42242de` to `+0x14c9a0`). If `+0x42242de` was already patched
//! (e.g. by `LARP_FIRST_PERSON=1`), logs and returns cleanly without failing.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use crate::win::ffi::{flush_icache, make_rwx, restore_protect};
use crate::win::hook::alloc_near;

const UPDATE: usize = 0x422_40e0;
const UPDATE_LEN: usize = 0x203;
const UPDATE_HASH: u64 = 0xb5b1_3a60_09fe_439d;

const WINDOW: usize = 0x422_42b4;
const CALL: usize = 0x2a;
const WINDOW_BYTES: [u8; 0x2f] = [
    0x48, 0x89, 0xf1, // mov rcx, rsi
    0x48, 0x89, 0xfa, // mov rdx, rdi
    0xe8, 0x81, 0x53, 0xe9, 0xfd, // call +0x20b9640
    0x48, 0x8b, 0x05, 0x52, 0xfb, 0x78, 0x06, // mov rax, [+0xa9b3e18]
    0x41, 0xb8, 0x81, 0xa7, 0x96, 0x55, // mov r8d, 0x5596a781
    0x8b, 0xb8, 0x94, 0x0e, 0x00, 0x00, // mov edi, [rax+0xe94]
    0x48, 0x8b, 0x98, 0x98, 0x0e, 0x00, 0x00, // mov rbx, [rax+0xe98]
    0x89, 0xf9, // mov ecx, edi
    0x48, 0x89, 0xda, // mov rdx, rbx
    0xe8, 0xbd, 0x86, 0xf2, 0xfb, // call +0x14c9a0
];

const PRESSED: usize = 0x14_c9a0;
const PRESSED_HEAD: [u8; 8] = [0x85, 0xc9, 0x74, 0x27, 0x89, 0xc8, 0x45, 0x31];

const NEXT: usize = 0x422_4870;
const NEXT_HEAD: [u8; 8] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83];

const TOGGLE: u32 = 0x5596_a781;
const VIEW: [u32; 2] = [0xbd4a_4d8d, 0xb363_75c2];

const STATE: usize = 0x98;
const DISTANCE: usize = 0xac;
const FOURTH: usize = 0xd9;
const FORCED: usize = 0xd0;
const REQUEST: usize = 0xd6;
const PHONE: [usize; 2] = [0xd7, 0xed];

const NORMAL: i32 = 0;
const FIRST_PERSON: i32 = 2;
const PAST_THREE: i32 = 3;

static ENABLED: AtomicBool = AtomicBool::new(true);
static TITLE_PRESSED: AtomicUsize = AtomicUsize::new(0);
static TITLE_NEXT: AtomicUsize = AtomicUsize::new(0);

type PressedFn = unsafe extern "win64" fn(u32, *const usize, u32) -> u8;
type NextFn = unsafe extern "win64" fn(usize, i32) -> i32;

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Relaxed);
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn build_stub(hook: usize) -> [u8; 15] {
    let mut code = [0u8; 15];
    code[..3].copy_from_slice(&[0x49, 0x89, 0xf1]); // mov r9, rsi
    code[3..5].copy_from_slice(&[0x48, 0xb8]); // mov rax, hook
    code[5..13].copy_from_slice(&(hook as u64).to_le_bytes());
    code[13..].copy_from_slice(&[0xff, 0xe0]); // jmp rax
    code
}

#[derive(Clone, Copy)]
struct Seen {
    state: i32,
    distance: i32,
    fourth: bool,
    forced: bool,
    phone: bool,
}

fn should_toggle(seen: Seen, next: impl FnOnce() -> i32) -> bool {
    if seen.phone {
        return false;
    }
    match seen.state {
        FIRST_PERSON => true,
        NORMAL if seen.forced => true,
        NORMAL if !seen.fourth && (0..PAST_THREE).contains(&seen.distance) && next() >= PAST_THREE => {
            true
        }
        _ => false,
    }
}

unsafe extern "win64" fn toggle_pressed(
    count: u32,
    events: *const usize,
    action: u32,
    context: usize,
) -> u8 {
    let title: PressedFn = unsafe { std::mem::transmute(TITLE_PRESSED.load(Relaxed)) };
    let pressed = |a: u32| unsafe { title(count, events, a) } != 0;
    if pressed(action) {
        return 1;
    }
    if !ENABLED.load(Relaxed) || action != TOGGLE || !VIEW.iter().any(|&v| pressed(v)) {
        return 0;
    }
    let read_i32 = |at: usize| unsafe { std::ptr::read_unaligned((context + at) as *const i32) };
    let read_u8 = |at: usize| unsafe { std::ptr::read((context + at) as *const u8) } != 0;
    let seen = Seen {
        state: read_i32(STATE),
        distance: read_i32(DISTANCE),
        fourth: read_u8(FOURTH),
        forced: read_u8(FORCED),
        phone: read_u8(REQUEST) || PHONE.iter().any(|&at| read_u8(at)),
    };
    let next_fn: NextFn = unsafe { std::mem::transmute(TITLE_NEXT.load(Relaxed)) };
    u8::from(should_toggle(seen, || unsafe {
        next_fn(context, seen.distance)
    }))
}

/// Installs the First Person 4th View step hook at `base + 0x42242de`.
/// Returns `true` if patched, `false` if skipped (already patched or bytes differ).
pub fn install(base: usize) -> bool {
    let Some(update_bytes) = crate::read_mem::<[u8; UPDATE_LEN]>(base + UPDATE) else {
        crate::log("first-person: unreadable view update; skipped");
        return false;
    };
    let Some(window_bytes) = crate::read_mem::<[u8; WINDOW_BYTES.len()]>(base + WINDOW) else {
        crate::log("first-person: unreadable call window; skipped");
        return false;
    };

    if window_bytes[..CALL] == WINDOW_BYTES[..CALL]
        && window_bytes[CALL] == 0xE8
        && window_bytes[CALL..] != WINDOW_BYTES[CALL..]
    {
        crate::log(
            "first-person: +0x42242de already patched (LARP_FIRST_PERSON active?); skipping cleanly",
        );
        return false;
    }

    if fnv1a(&update_bytes) != UPDATE_HASH || window_bytes != WINDOW_BYTES {
        crate::log("first-person: bytes at +0x42242de differ (different build?); skipped");
        return false;
    }

    let Some(pressed_head) = crate::read_mem::<[u8; 8]>(base + PRESSED) else {
        crate::log("first-person: unreadable +0x14c9a0; skipped");
        return false;
    };
    let Some(next_head) = crate::read_mem::<[u8; 8]>(base + NEXT) else {
        crate::log("first-person: unreadable +0x4224870; skipped");
        return false;
    };
    if pressed_head != PRESSED_HEAD || next_head != NEXT_HEAD {
        crate::log("first-person: helper prologues differ; skipped");
        return false;
    }

    TITLE_PRESSED.store(base + PRESSED, Relaxed);
    TITLE_NEXT.store(base + NEXT, Relaxed);

    let site = base + WINDOW + CALL;
    let stub = build_stub(toggle_pressed as *const () as usize);
    let Some(stub_ptr) = (unsafe { alloc_near(site, stub.len()) }) else {
        crate::log("first-person: failed to allocate near stub; skipped");
        return false;
    };
    let stub_addr = stub_ptr as usize;
    let Ok(rel32) = i32::try_from(stub_addr as i64 - (site + 5) as i64) else {
        crate::log("first-person: stub out of rel32 range; skipped");
        return false;
    };

    unsafe {
        std::ptr::copy_nonoverlapping(stub.as_ptr(), stub_ptr, stub.len());
        flush_icache(stub_addr, stub.len());

        let Some(old_prot) = make_rwx(site, 5) else {
            crate::log("first-person: VirtualProtect RWX failed at +0x42242de");
            return false;
        };
        let dst = std::slice::from_raw_parts_mut(site as *mut u8, 5);
        dst[0] = 0xE8;
        dst[1..5].copy_from_slice(&rel32.to_le_bytes());
        restore_protect(site, 5, old_prot);
        flush_icache(site, 5);
    }

    crate::log("first-person: hooked View 4th step at +0x42242de");
    true
}
