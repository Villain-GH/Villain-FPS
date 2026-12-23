//! Tracks when a shop (mod shop, Pay 'n' Spray and the like) has the player, by watching the
//! script natives the shop scripts call: `MISC::_ON_SHOP_MENU_TOGGLED(bool)` and
//! `MISC::_TELEMETRY_SHOP_ENTRY` / `_TELEMETRY_SHOP_EXIT` (handler RVAs for build 1.0.2.1).
//! The speedometer hides while a shop is open.

use std::sync::atomic::{AtomicBool, Ordering};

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

/// True while a shop menu is open or the player is inside a shop.
pub fn open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed) || IN_SHOP.load(Ordering::Relaxed)
}

/// Clears the shop state, for when the player is plainly not in one (on foot), so a missed exit
/// call cannot keep the speedometer hidden.
pub fn clear() {
    if MENU_OPEN.swap(false, Ordering::Relaxed) | IN_SHOP.swap(false, Ordering::Relaxed) {
        crate::log("shop: cleared (player on foot)");
    }
}

/// Clears a stuck `IN_SHOP` / `MENU_OPEN` latch when the player is driving at speed in normal
/// gameplay view (e.g. after leaving a Pay 'n' Spray / mod shop without `_TELEMETRY_SHOP_EXIT`).
pub fn clear_driving() {
    if MENU_OPEN.swap(false, Ordering::Relaxed) | IN_SHOP.swap(false, Ordering::Relaxed) {
        crate::log("shop: cleared (player driving)");
    }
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
