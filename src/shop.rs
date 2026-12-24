//! Tracks when a shop (mod shop, Pay 'n' Spray and the like) has the player, by watching the
//! script natives the shop scripts call: `MISC::_ON_SHOP_MENU_TOGGLED(bool)` and
//! `MISC::_TELEMETRY_SHOP_ENTRY` / `_TELEMETRY_SHOP_EXIT` (handler RVAs for build 1.0.2.1).
//! The speedometer hides while a shop is open.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use pengvin_mod::{Install, RegsEx};

// Each handler makes one call to the function that does the work. The hooks sit on those calls, not
// on the handler entries, because other mods (Universal Vehicle Overhaul) hook the entries and
// refuse to load when the entry bytes have changed.
/// `call` in `_ON_SHOP_MENU_TOGGLED`, with the bool argument already in `cl`.
const MENU_TOGGLED_SITE: usize = 0x03e8_e7b7;
const MENU_TOGGLED_TARGET: usize = 0x03e9_a4c0;
/// `call` in `_TELEMETRY_SHOP_ENTRY`.
const SHOP_ENTRY_SITE: usize = 0x044c_aff1;
const SHOP_ENTRY_TARGET: usize = 0x044d_4710;
/// `call` in `_TELEMETRY_SHOP_EXIT`.
const SHOP_EXIT_SITE: usize = 0x044c_b03a;
const SHOP_EXIT_TARGET: usize = 0x044d_4700;

static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static IN_SHOP: AtomicBool = AtomicBool::new(false);
/// When the shop state was last cleared because the player was driving (0 = not since the last shop).
static CLEARED_DRIVING_MS: AtomicU64 = AtomicU64::new(0);
/// How long after that the shop's own camera still means the player was driving in, not away.
const DRIVE_IN_MS: u64 = 30_000;

/// True while a shop menu is open or the player is inside a shop.
pub fn open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed) || IN_SHOP.load(Ordering::Relaxed)
}

/// Clears the shop state, for when the player is plainly not in one (on foot), so a missed exit
/// call cannot keep the speedometer hidden.
pub fn clear() {
    CLEARED_DRIVING_MS.store(0, Ordering::Relaxed);
    if MENU_OPEN.swap(false, Ordering::Relaxed) | IN_SHOP.swap(false, Ordering::Relaxed) {
        crate::log("shop: cleared (player on foot)");
    }
}

/// Clears a stuck `IN_SHOP` / `MENU_OPEN` latch when the player is driving at speed in normal
/// gameplay view (e.g. after leaving a Pay 'n' Spray / mod shop without `_TELEMETRY_SHOP_EXIT`).
pub fn clear_driving() {
    if MENU_OPEN.swap(false, Ordering::Relaxed) | IN_SHOP.swap(false, Ordering::Relaxed) {
        CLEARED_DRIVING_MS.store(crate::manual_gearbox::ms().max(1), Ordering::Relaxed);
        crate::log("shop: cleared (player driving)");
    }
}

/// Shops announce the player while the car is still rolling in, which `clear_driving` takes for
/// driving away. Call when the car has stopped and a scripted camera has taken over: if that was
/// just now, the player is in the shop after all and its menu needs the buttons back.
pub fn resume_after_drive_in() -> bool {
    let cleared = CLEARED_DRIVING_MS.load(Ordering::Relaxed);
    if !drove_in(cleared, crate::manual_gearbox::ms()) {
        return false;
    }
    CLEARED_DRIVING_MS.store(0, Ordering::Relaxed);
    set(&IN_SHOP, true, "entered (drove in)");
    true
}

fn drove_in(cleared_ms: u64, now_ms: u64) -> bool {
    cleared_ms != 0 && now_ms.saturating_sub(cleared_ms) <= DRIVE_IN_MS
}

fn set(flag: &AtomicBool, on: bool, what: &str) {
    if flag.swap(on, Ordering::Relaxed) != on {
        crate::log(&format!("shop: {what} {}", if on { "on" } else { "off" }));
    }
}

/// Only `cl` is set for the call; the rest of `rcx` is left over from earlier code.
unsafe extern "win64" fn on_menu_toggled(regs: *mut RegsEx) {
    let open = unsafe { (*regs).rcx } as u8;
    set(&MENU_OPEN, open != 0, "menu");
}

unsafe extern "win64" fn on_shop_entry(_regs: *mut RegsEx) {
    set(&IN_SHOP, true, "entered");
}

unsafe extern "win64" fn on_shop_exit(_regs: *mut RegsEx) {
    CLEARED_DRIVING_MS.store(0, Ordering::Relaxed);
    set(&IN_SHOP, false, "entered");
    set(&MENU_OPEN, false, "menu");
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let hooks: [(usize, usize, pengvin_mod::CallbackEx, &str); 3] = [
        (
            MENU_TOGGLED_SITE,
            MENU_TOGGLED_TARGET,
            on_menu_toggled,
            "_ON_SHOP_MENU_TOGGLED",
        ),
        (
            SHOP_ENTRY_SITE,
            SHOP_ENTRY_TARGET,
            on_shop_entry,
            "_TELEMETRY_SHOP_ENTRY",
        ),
        (
            SHOP_EXIT_SITE,
            SHOP_EXIT_TARGET,
            on_shop_exit,
            "_TELEMETRY_SHOP_EXIT",
        ),
    ];
    let mut all = true;
    for (site, target, before, name) in hooks {
        let ok =
            unsafe { inst.call_ex(base + site, base + target, Some(before), None, None, false) };
        if !ok {
            crate::log(&format!("shop: hook {name} failed at {:#x}", base + site));
        }
        all &= ok;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_recent_drive_in_brings_the_shop_back() {
        assert!(!drove_in(0, 5_000), "no shop was cleared");
        assert!(drove_in(1_000, 1_000 + DRIVE_IN_MS));
        assert!(!drove_in(1_000, 1_001 + DRIVE_IN_MS), "drove away long ago");
    }
}
