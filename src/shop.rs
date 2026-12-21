//! Tracks when a shop (mod shop, Pay 'n' Spray and the like) has the player, by watching the
//! script natives the shop scripts call: `MISC::_ON_SHOP_MENU_TOGGLED(bool)` and
//! `MISC::_TELEMETRY_SHOP_ENTRY` / `_TELEMETRY_SHOP_EXIT` (handler RVAs for build 1.0.2.1).
//! The speedometer hides while a shop is open.

use std::sync::atomic::{AtomicBool, Ordering};

use pengvin_mod::{Install, RegsEx};

const MENU_TOGGLED: usize = 0x03e8_e790;
const SHOP_ENTRY: usize = 0x044c_afc0;
const SHOP_EXIT: usize = 0x044c_b020;

/// `push rsi; push rdi; sub rsp, 0x28`
const MENU_TOGGLED_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28];
/// `push rsi; push rdi; sub rsp, 0x38`
const SHOP_ENTRY_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x38];
/// `push rsi; sub rsp, 0x20`
const SHOP_EXIT_PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x20];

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

/// Native handlers take the script call context in `rcx`; its first field points at the args.
unsafe extern "win64" fn on_menu_toggled(regs: *mut RegsEx) {
    let args = crate::read_mem::<usize>(unsafe { (*regs).rcx } as usize);
    if let Some(open) = args
        .filter(|&a| a >= 0x10000)
        .and_then(crate::read_mem::<u32>)
    {
        set(&MENU_OPEN, open != 0, "menu");
    }
}

unsafe extern "win64" fn on_shop_entry(_regs: *mut RegsEx) {
    set(&IN_SHOP, true, "entered");
}

unsafe extern "win64" fn on_shop_exit(_regs: *mut RegsEx) {
    set(&IN_SHOP, false, "entered");
    set(&MENU_OPEN, false, "menu");
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let hooks: [(usize, &[u8], pengvin_mod::CallbackEx, &str); 3] = [
        (
            MENU_TOGGLED,
            &MENU_TOGGLED_PROLOGUE,
            on_menu_toggled,
            "_ON_SHOP_MENU_TOGGLED",
        ),
        (
            SHOP_ENTRY,
            &SHOP_ENTRY_PROLOGUE,
            on_shop_entry,
            "_TELEMETRY_SHOP_ENTRY",
        ),
        (
            SHOP_EXIT,
            &SHOP_EXIT_PROLOGUE,
            on_shop_exit,
            "_TELEMETRY_SHOP_EXIT",
        ),
    ];
    let mut all = true;
    for (rva, prologue, before, name) in hooks {
        let ok = unsafe { inst.entry_ex(base + rva, prologue, Some(before), None, None) };
        if !ok {
            crate::log(&format!("shop: hook {name} failed at {:#x}", base + rva));
        }
        all &= ok;
    }
    all
}
