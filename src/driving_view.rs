//! `first_person_driving_only`: the camera goes to first person when the player gets into a vehicle
//! and back to third person when they get out. In between, View changes it as usual, and that
//! choice stays until the next time in or out.
//!
//! The title (1.0.2.1) updates its view context once a frame in `+0x42240e0`. Near the end, on
//! every path, it calls `+0x20b9780`, which compares the view state (`+0x98`) with the one the
//! update began with (`+0xa0`) and starts the camera of the new state. The hook sits on that call,
//! so a change made here takes the title's own way to the camera, in the same frame. The first
//! person step of View (ours or the launcher's) hooks earlier parts of the update and checks their
//! bytes; this call is in none of them.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use pengvin_mod::{Install, RegsEx};

const SITE: usize = 0x422_449a;
const TARGET: usize = 0x20b_9780;

/// The kind of view the title keeps a camera distance for: 0 on foot, 1 to 4 by vehicle type.
const KIND: usize = 0xd4_7b40;
const KIND_HEAD: [u8; 16] = [
    0x48, 0x83, 0xec, 0x28, // sub rsp, 0x28
    0xe8, 0xb7, 0xd1, 0x15, 0x04, // call +0x4ea4d00
    0x48, 0x8b, 0x90, 0xc8, 0x00, 0x00, 0x00, // mov rdx, [rax+0xc8]
];
/// Sets the view state (context, state).
const SET_STATE: usize = 0x571_1080;
const SET_STATE_BYTES: [u8; 0x19] = [
    0x8b, 0x81, 0x98, 0x00, 0x00, 0x00, // mov eax, [rcx+0x98]
    0x39, 0xd0, // cmp eax, edx
    0x75, 0x01, // jne
    0xc3, // ret
    0x89, 0x81, 0x9c, 0x00, 0x00, 0x00, // mov [rcx+0x9c], eax
    0x89, 0x91, 0x98, 0x00, 0x00, 0x00, // mov [rcx+0x98], edx
    0xeb, 0xf1, // jmp to the ret
];
/// Goes to third person at a saved distance, 1 to 3 (context, saved, 1).
const SET_SAVED: usize = 0x571_0fc0;
const SET_SAVED_HEAD: [u8; 16] = [
    0x56, 0x57, // push rsi, rdi
    0x48, 0x83, 0xec, 0x28, // sub rsp, 0x28
    0x48, 0x89, 0xce, // mov rsi, rcx
    0x83, 0xfa, 0x02, // cmp edx, 2
    0x75, 0x22, // jne
    0x48, 0x89, // mov ..
];
/// The title's question whether first person was toggled. Unhooked, View cannot leave first person.
const TOGGLE_CALL: usize = 0x422_42de;
const TOGGLE_CALL_BYTES: [u8; 5] = [0xe8, 0xbd, 0x86, 0xf2, 0xfb];

const STATE: usize = 0x98;
const SAVED_ON_FOOT: usize = 0xbc;
const FORCED: usize = 0xd0;
/// The phone: asked for, up, in the hand.
const PHONE: [usize; 3] = [0xd6, 0xd7, 0xed];
/// The title refuses first person.
const REFUSALS: [usize; 2] = [0xd3, 0xde];
/// `STATE` was third person at the last change the player asked for.
const WAS_THIRD: usize = 0xd8;
/// Holds the view: `+0xdb` counts only with `+0xdc`.
const HELD: [usize; 2] = [0xe0, 0xe6];
const HELD_PAIR: [usize; 2] = [0xdb, 0xdc];
/// A flag of the title's scripts that also holds the view: behind the second pointer, while the
/// first is set.
const HELD_BEHIND: [usize; 2] = [0x10, 0x18];
/// View was pressed in this update.
const PRESSED: usize = 0xdf;
/// The title keeps a distance per kind of view.
const KEEPS_SAVED: usize = 0xe8;
/// The title takes no view change while set.
const LATCH: usize = 0xe9;

const THIRD: i32 = 0;
const FIRST: i32 = 2;

static ENABLED: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static SWITCH: Mutex<Switch> = Mutex::new(Switch::new());

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Relaxed);
}

/// The title's view context as one update leaves it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    in_vehicle: bool,
    state: i32,
    pressed: bool,
    can_enter: bool,
    can_leave: bool,
}

struct Switch {
    /// Whether the player was in a vehicle at the last update; `None` while the setting is off.
    in_vehicle: Option<bool>,
    /// The change of view for the last time in or out is still to be made.
    due: bool,
}

impl Switch {
    const fn new() -> Self {
        Self {
            in_vehicle: None,
            due: false,
        }
    }

    /// One update of the view: the state to go to, if any. A change the title does not allow yet
    /// (the phone is up, say) waits, unless the player presses View first.
    fn step(&mut self, seen: Seen) -> Option<i32> {
        if self.in_vehicle.replace(seen.in_vehicle) != Some(seen.in_vehicle) {
            self.due = true;
        } else if seen.pressed {
            self.due = false;
        }
        let (want, from, allowed) = if seen.in_vehicle {
            (FIRST, THIRD, seen.can_enter)
        } else {
            (THIRD, FIRST, seen.can_leave)
        };
        if !self.due || (seen.state != want && !(seen.state == from && allowed)) {
            return None;
        }
        self.due = false;
        (seen.state != want).then_some(want)
    }
}

/// # Safety
/// `context` is the title's live view context.
unsafe fn read_seen(base: usize, context: usize) -> Seen {
    let on = |at: usize| unsafe { std::ptr::read((context + at) as *const u8) } != 0;
    let any = |at: &[usize]| at.iter().any(|&a| on(a));
    let kind: unsafe extern "win64" fn() -> u32 = unsafe { std::mem::transmute(base + KIND) };
    let free = !on(LATCH) && !any(&PHONE);
    let [set, behind] =
        HELD_BEHIND.map(|a| unsafe { std::ptr::read_unaligned((context + a) as *const usize) });
    let held = any(&HELD)
        || HELD_PAIR.iter().all(|&a| on(a))
        || (set != 0 && behind != 0 && crate::read_mem::<u8>(behind).is_some_and(|b| b != 0));
    Seen {
        in_vehicle: unsafe { kind() } != 0,
        state: unsafe { std::ptr::read_unaligned((context + STATE) as *const i32) },
        pressed: on(PRESSED),
        can_enter: free && !held && !any(&REFUSALS) && !on(FORCED),
        can_leave: free,
    }
}

/// Whether something (this mod or the launcher) lets View leave first person.
fn view_can_leave(base: usize) -> bool {
    crate::read_mem::<[u8; 5]>(base + TOGGLE_CALL).is_some_and(|b| b != TOGGLE_CALL_BYTES)
}

/// At the title's call, on its thread, with the view context in `rcx`.
unsafe extern "win64" fn before_view_change(regs: *mut RegsEx) {
    let base = BASE.load(Relaxed);
    let context = unsafe { (*regs).rcx } as usize;
    if base == 0 || context == 0 {
        return;
    }
    let mut switch = SWITCH.lock().unwrap_or_else(PoisonError::into_inner);
    if !ENABLED.load(Relaxed) {
        *switch = Switch::new();
        return;
    }
    let Some(state) = switch.step(unsafe { read_seen(base, context) }) else {
        return;
    };
    drop(switch);
    if state == FIRST && !view_can_leave(base) {
        crate::log("driving view: View cannot leave first person here; staying in third person");
        return;
    }
    unsafe { set_view(base, context, state) };
    crate::log(if state == FIRST {
        "driving view: in a vehicle -> first person"
    } else {
        "driving view: on foot -> third person"
    });
}

/// Changes the view as the title does when its own first person toggle is pressed.
///
/// # Safety
/// `context` is the title's live view context, on the title's thread.
unsafe fn set_view(base: usize, context: usize, state: i32) {
    type SetState = unsafe extern "win64" fn(usize, i32);
    type SetSaved = unsafe extern "win64" fn(usize, u32, u32);
    unsafe {
        let saved = std::ptr::read_unaligned((context + SAVED_ON_FOOT) as *const u32);
        let keeps = std::ptr::read((context + KEEPS_SAVED) as *const u8) != 0;
        if state == THIRD && keeps && (1..=3).contains(&saved) {
            // Without this the on-foot camera would keep the vehicle's distance.
            std::mem::transmute::<usize, SetSaved>(base + SET_SAVED)(context, saved, 1);
        } else {
            std::mem::transmute::<usize, SetState>(base + SET_STATE)(context, state);
        }
        std::ptr::write((context + WAS_THIRD) as *mut u8, u8::from(state == THIRD));
    }
    if state == FIRST {
        crate::drivecam::note_first_person_entry();
    }
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let known = crate::read_mem(base + KIND) == Some(KIND_HEAD)
        && crate::read_mem(base + SET_STATE) == Some(SET_STATE_BYTES)
        && crate::read_mem(base + SET_SAVED) == Some(SET_SAVED_HEAD);
    if !known {
        crate::log("driving view: the game's view code differs (different build?); skipped");
        return false;
    }
    BASE.store(base, Relaxed);
    let ok = unsafe {
        inst.call_ex(
            base + SITE,
            base + TARGET,
            Some(before_view_change),
            None,
            None,
            false,
        )
    };
    if !ok {
        crate::log(&format!("driving view: hook failed at {:#x}", base + SITE));
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(in_vehicle: bool, state: i32) -> Seen {
        Seen {
            in_vehicle,
            state,
            pressed: false,
            can_enter: true,
            can_leave: true,
        }
    }

    #[test]
    fn first_person_in_a_vehicle_and_third_on_foot() {
        let mut s = Switch::new();
        assert_eq!(s.step(seen(false, THIRD)), None);
        assert_eq!(s.step(seen(true, THIRD)), Some(FIRST));
        assert_eq!(s.step(seen(true, FIRST)), None);
        assert_eq!(s.step(seen(false, FIRST)), Some(THIRD));
        assert_eq!(s.step(seen(false, THIRD)), None);
    }

    #[test]
    fn the_players_view_press_lasts_until_the_next_time_in_or_out() {
        let mut s = Switch::new();
        assert_eq!(s.step(seen(true, THIRD)), Some(FIRST));
        // View leaves first person in the vehicle; it stays third person.
        let pressed = Seen {
            pressed: true,
            ..seen(true, THIRD)
        };
        assert_eq!(s.step(pressed), None);
        assert_eq!(s.step(seen(true, THIRD)), None);
        // Out and in again: first person again.
        assert_eq!(s.step(seen(false, THIRD)), None);
        assert_eq!(s.step(seen(true, THIRD)), Some(FIRST));
        // First person picked with View on foot stays too.
        assert_eq!(s.step(seen(false, FIRST)), Some(THIRD));
        assert_eq!(s.step(seen(false, FIRST)), None);
    }

    #[test]
    fn a_change_the_title_refuses_waits_unless_view_is_pressed() {
        let phone = |in_vehicle, state| Seen {
            can_enter: false,
            can_leave: false,
            ..seen(in_vehicle, state)
        };
        let mut s = Switch::new();
        assert_eq!(s.step(phone(true, THIRD)), None);
        assert_eq!(s.step(phone(true, THIRD)), None);
        assert_eq!(s.step(seen(true, THIRD)), Some(FIRST));
        assert_eq!(s.step(phone(false, FIRST)), None);
        assert_eq!(s.step(seen(false, FIRST)), Some(THIRD));

        assert_eq!(s.step(phone(true, THIRD)), None);
        let pressed = Seen {
            pressed: true,
            ..phone(true, THIRD)
        };
        assert_eq!(s.step(pressed), None);
        assert_eq!(s.step(seen(true, THIRD)), None);

        // Some other view of the title's (state 1) is left alone, then the change is made.
        let mut s = Switch::new();
        assert_eq!(s.step(seen(true, 1)), None);
        assert_eq!(s.step(seen(true, THIRD)), Some(FIRST));
    }

    #[test]
    fn already_in_the_wanted_view_nothing_is_left_to_do() {
        let mut s = Switch::new();
        assert_eq!(s.step(seen(true, FIRST)), None);
        assert_eq!(s.step(seen(true, THIRD)), None);
    }
}
