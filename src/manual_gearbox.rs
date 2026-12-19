//! Manual 6 gearbox for GTA VI (build 1.0.2.1), ported from jackonick/Manual-6
//! (`b81bb19`, GPL-3.0-or-later) to PengVIn's `pengvin_mod_v2` `Install::entry_ex` ABI.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::{Install, RegsEx};

use crate::config::Config;

const UPDATE: usize = 0x0519_9c60;
/// `push r15; push r14; push r13; push r12`.
const UPDATE_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];

const RATIOS: u64 = 0x28;
const DRIVE_STATE: u64 = 0x50;
const ENGAGED: u64 = 0xc4;
const WANTED: u64 = 0xcc;
const GEARS: u64 = 0xd4;
const HIGHEST: u64 = 0xd8;
const LOWEST: u64 = 0xdc;
const REVERSE: u64 = 0xe4;
const FIRST: u64 = 0xe8;
/// Shift timer the game clears when it sets `ENGAGED`/`WANTED` itself (+0x519b3d6).
const SHIFT_TIMER: u64 = 0xec;
const DRIVE_NONE: i32 = 3;

const TAP: Duration = Duration::from_millis(300);
const TOGETHER: Duration = Duration::from_millis(250);
const PULSE: Duration = Duration::from_millis(60);
const OVER_REV: f32 = 1.15;
const NEEDED: u32 = 20;

/// GameInput pad button bitmask (shared by PengVIn and LARP).
pub mod pad {
    pub const VIEW: u32 = 0x2;
    pub const A: u32 = 0x4;
    pub const B: u32 = 0x8;
    pub const X: u32 = 0x10;
    pub const Y: u32 = 0x20;
    pub const UP: u32 = 0x40;
    pub const DOWN: u32 = 0x80;
    pub const LEFT: u32 = 0x100;
    pub const RIGHT: u32 = 0x200;
    pub const LB: u32 = 0x400;
    pub const RB: u32 = 0x800;
    pub const LS: u32 = 0x1000;
    pub const RS: u32 = 0x2000;

    pub fn named(name: &str) -> Option<u32> {
        Some(match name.trim().to_ascii_uppercase().as_str() {
            "A" | "CROSS" => A,
            "B" | "CIRCLE" => B,
            "X" | "SQUARE" => X,
            "Y" | "TRIANGLE" => Y,
            "UP" => UP,
            "DOWN" => DOWN,
            "LEFT" => LEFT,
            "RIGHT" => RIGHT,
            "LB" | "L1" => LB,
            "RB" | "R1" => RB,
            "LS" | "L3" => LS,
            "RS" | "R3" => RS,
            "VIEW" | "CREATE" | "SHARE" | "TOUCHPAD" => VIEW,
            _ => return None,
        })
    }
}

/// Snapshot published to the speedometer overlay.
#[derive(Clone, Copy, Debug)]
pub struct GearboxShown {
    pub gear: u8,
    pub manual: bool,
    pub rpm: u32,
    pub redline_rpm: u32,
    pub refused: bool,
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static MANUAL: AtomicBool = AtomicBool::new(false);
static KEY_UP: AtomicU32 = AtomicU32::new(pad::B);
static KEY_DOWN: AtomicU32 = AtomicU32::new(pad::X);
static KEY_CLUTCH: AtomicU32 = AtomicU32::new(pad::LB);

static PENDING: AtomicI32 = AtomicI32::new(0);
static TRIGGERS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static PLAYER: AtomicU64 = AtomicU64::new(0);
static PLAYER_SEEN: AtomicU64 = AtomicU64::new(0);
static HELD: AtomicI32 = AtomicI32::new(-1);
/// Player gearbox's engaged gear at the previous update, -1 when unknown.
static LAST_ENGAGED: AtomicI32 = AtomicI32::new(-1);
static NOTED: AtomicU64 = AtomicU64::new(0);
static REFUSED_AT: AtomicU64 = AtomicU64::new(0);
static CLUTCH: AtomicBool = AtomicBool::new(false);
/// Set while a clutch press that began in play is still held: it stays ours until released, so a
/// menu or wheel opening mid-press cannot hand the rest of the press to the game.
static CLUTCH_HELD: AtomicBool = AtomicBool::new(false);

static SHOWN: Mutex<Option<(GearboxShown, u64)>> = Mutex::new(None);
static DRIVE_SAVED: Mutex<Option<(u64, i32)>> = Mutex::new(None);
static FINDER: Mutex<Finder> = Mutex::new(Finder {
    candidates: Vec::new(),
    player: 0,
});
static PAD: Mutex<PadSide> = Mutex::new(PadSide {
    keys: [Key::Up, Key::Up],
    pulse: [None, None],
});
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// What `before_update` changed on a gearbox, undone by `after_update`.
#[derive(Clone, Copy)]
struct Pinned {
    gb: u64,
    /// The box's own `HIGHEST`/`LOWEST`, put back after the update.
    highest: i32,
    lowest: i32,
    /// The range we pinned the box to for this update.
    pin: (i32, i32),
    /// `ENGAGED`/`WANTED` going into the update.
    engaged: i32,
    wanted: i32,
}

thread_local! {
    static UNDER_WAY: RefCell<Vec<Option<Pinned>>> = const { RefCell::new(Vec::new()) };
}

fn ms() -> u64 {
    START.elapsed().as_millis() as u64
}

pub fn apply_config(cfg: &Config, initial: bool) {
    ENABLED.store(cfg.manual_enabled, Relaxed);
    KEY_UP.store(cfg.manual_up, Relaxed);
    KEY_DOWN.store(cfg.manual_down, Relaxed);
    KEY_CLUTCH.store(cfg.manual_clutch, Relaxed);
    if initial {
        MANUAL.store(cfg.manual_enabled && cfg.manual_start_on, Relaxed);
    } else if !cfg.manual_enabled {
        MANUAL.store(false, Relaxed);
        HELD.store(-1, Relaxed);
        LAST_ENGAGED.store(-1, Relaxed);
        PENDING.store(0, Relaxed);
        CLUTCH.store(false, Relaxed);
        CLUTCH_HELD.store(false, Relaxed);
    }
}

pub fn brake_held() -> bool {
    f32::from_bits(TRIGGERS[0].load(Relaxed)) > 0.1
}

pub fn gearbox_shown() -> Option<GearboxShown> {
    let guard = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let (shown, at) = (*guard)?;
    if ms().saturating_sub(at) > 500 {
        return None;
    }
    Some(GearboxShown {
        refused: refused_lately(),
        ..shown
    })
}

fn refused_lately() -> bool {
    let at = REFUSED_AT.load(Relaxed);
    at != 0 && ms().saturating_sub(at) < 600
}

fn in_vehicle() -> Option<bool> {
    crate::drivecam::player_in_vehicle()
}

fn driving() -> bool {
    in_vehicle() != Some(false)
        && PLAYER.load(Relaxed) != 0
        && ms().saturating_sub(PLAYER_SEEN.load(Relaxed)) < 300
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Up,
    Deciding(Instant),
    Shift(Instant),
    Passed,
    Switch,
}

struct PadSide {
    keys: [Key; 2],
    pulse: [Option<Instant>; 2],
}

pub fn filter_pad(buttons: u32, left_trigger: f32, right_trigger: f32, now: Instant) -> u32 {
    // Every pad path (PengVIn, XInput, GameInput) comes through here, so the drivecam View
    // long press is handled here too.
    let buttons = crate::drivecam::filter_view(buttons, pad::VIEW, now);
    TRIGGERS[0].store(left_trigger.to_bits(), Relaxed);
    TRIGGERS[1].store(right_trigger.to_bits(), Relaxed);
    if !ENABLED.load(Relaxed) {
        CLUTCH.store(false, Relaxed);
        CLUTCH_HELD.store(false, Relaxed);
        return buttons;
    }
    let keys = (KEY_UP.load(Relaxed), KEY_DOWN.load(Relaxed));
    let mut side = PAD.lock().unwrap_or_else(PoisonError::into_inner);
    // Menus (mod shop, Pay 'n' Spray, pause) use B and X themselves: holding them back there
    // turns a held B into a late fresh press, which starts the shop's hold-to-exit.
    let menu = crate::shop::open() || !crate::drivecam::unpaused();
    let (mut out, shift, toggled) = step(
        &mut side,
        buttons,
        now,
        driving() && !menu,
        MANUAL.load(Relaxed),
        keys,
    );
    drop(side);

    let in_car = in_vehicle().unwrap_or_else(driving);
    let clutch_key = KEY_CLUTCH.load(Relaxed);
    let down = buttons & clutch_key != 0;
    let ours = clutch_key != 0
        && MANUAL.load(Relaxed)
        && in_car
        && (!menu || (down && CLUTCH_HELD.load(Relaxed)));
    let clutch = ours && down;
    CLUTCH_HELD.store(clutch, Relaxed);
    CLUTCH.store(clutch, Relaxed);
    if ours {
        out &= !clutch_key;
    }
    if toggled {
        let on = !MANUAL.load(Relaxed);
        MANUAL.store(on, Relaxed);
        HELD.store(-1, Relaxed);
        LAST_ENGAGED.store(-1, Relaxed);
        PENDING.store(0, Relaxed);
        crate::log(&format!(
            "manual6: switched {}",
            if on { "MANUAL" } else { "AUTO" }
        ));
    }
    if shift != 0 {
        PENDING.fetch_add(shift, Relaxed);
    }
    out
}

fn step(
    side: &mut PadSide,
    buttons: u32,
    now: Instant,
    driving: bool,
    manual: bool,
    keys: (u32, u32),
) -> (u32, i32, bool) {
    let masks = [keys.0, keys.1];
    let mut out = buttons;
    let mut shift = 0;
    let mut toggled = false;
    let hud_menu = (buttons & pad::DOWN != 0) && keys.0 != pad::DOWN && keys.1 != pad::DOWN;
    if !driving || hud_menu {
        for i in 0..2 {
            side.keys[i] = if buttons & masks[i] != 0 {
                Key::Passed
            } else {
                Key::Up
            };
            side.pulse[i] = None;
        }
        return (out, 0, false);
    }
    for i in 0..2 {
        if buttons & masks[i] != 0 && side.keys[i] == Key::Up {
            side.keys[i] = Key::Deciding(now);
        }
    }
    if let (Key::Deciding(a), Key::Deciding(b)) = (side.keys[0], side.keys[1])
        && (a.max(b) - a.min(b)) <= TOGETHER
    {
        side.keys = [Key::Switch, Key::Switch];
        toggled = true;
    }
    for (i, dir) in [(0, 1), (1, -1)] {
        let down = buttons & masks[i] != 0;
        side.keys[i] = match (down, side.keys[i]) {
            (true, Key::Deciding(t)) if now.duration_since(t) >= TOGETHER => {
                if manual {
                    Key::Shift(t)
                } else {
                    Key::Passed
                }
            }
            (true, Key::Shift(t)) if now.duration_since(t) >= TAP => Key::Passed,
            (true, k) => k,
            (false, Key::Deciding(_)) => {
                if manual {
                    shift += dir;
                } else {
                    side.pulse[i] = Some(now + PULSE);
                }
                Key::Up
            }
            (false, Key::Shift(t)) => {
                if now.duration_since(t) < TAP {
                    shift += dir;
                }
                Key::Up
            }
            (false, _) => Key::Up,
        };
        if down && side.keys[i] != Key::Passed {
            out &= !masks[i];
        }
        match side.pulse[i] {
            Some(until) if now < until => out |= masks[i],
            Some(_) => side.pulse[i] = None,
            None => {}
        }
    }
    (out, shift, toggled)
}

struct Finder {
    candidates: Vec<(u64, u32, u64)>,
    player: u64,
}

impl Finder {
    fn see(&mut self, gearbox: u64, throttle: f32, rt: f32, cut: bool, now: u64) -> bool {
        self.candidates.retain(|c| now.saturating_sub(c.2) < 2000);
        if !self.candidates.iter().any(|c| c.0 == self.player) {
            self.player = 0;
        }
        let gain = if rt > 0.05 && rt < 0.95 {
            if (throttle - rt).abs() < 0.1 { 3 } else { -1 }
        } else if rt <= 0.05 {
            if throttle < 0.05 {
                1
            } else if throttle > 0.3 {
                -1
            } else {
                0
            }
        } else if throttle > 0.9 {
            1
        } else {
            -1
        };
        let at = match self.candidates.iter().position(|c| c.0 == gearbox) {
            Some(at) => at,
            None => {
                self.candidates.push((gearbox, 0, now));
                self.candidates.len() - 1
            }
        };
        let gain = if gain < 0 && cut && throttle < 0.05 {
            0
        } else {
            gain
        };
        let cost = if self.player == gearbox { 4 } else { NEEDED };
        let c = &mut self.candidates[at];
        c.2 = now;
        c.1 = match gain {
            g if g > 0 => (c.1 + g as u32).min(NEEDED * 4),
            g if g < 0 => c.1.saturating_sub(cost),
            _ => c.1,
        };
        let score = c.1;
        if self.player == gearbox && score < NEEDED / 2 {
            self.player = 0;
        }
        if self.player == 0 && score >= NEEDED {
            let best = self.candidates.iter().map(|c| c.1).max().unwrap_or(0);
            if score >= best {
                self.player = gearbox;
                crate::log(&format!(
                    "manual6: locked onto player vehicle gearbox ({gearbox:#x})"
                ));
            }
        }
        self.player == gearbox
    }
}

#[derive(Clone, Copy, Debug)]
struct Box_ {
    engaged: i32,
    wanted: i32,
    gears: i32,
    highest: i32,
    lowest: i32,
    reverse: i32,
    first: i32,
}

impl Box_ {
    fn sane(&self) -> bool {
        self.gears >= 2
            && self.gears <= 16
            && self.first >= 0
            && self.first < self.gears
            && self.engaged >= 0
            && self.engaged < self.gears
            && self.highest < self.gears
            && self.lowest >= 0
            && self.lowest <= self.highest
    }
    fn top(&self) -> i32 {
        self.gears - 1
    }
}

fn decide(b: &Box_, held: i32, mut pending: i32, revs: impl Fn(i32) -> Option<f32>) -> (i32, i32) {
    let mut gear = if held >= b.first && held <= b.top() {
        held
    } else {
        b.engaged.max(b.first)
    };
    let mut refused = 0;
    while pending > 0 {
        if gear < b.top() {
            gear += 1;
        }
        pending -= 1;
    }
    while pending < 0 {
        if gear > b.first {
            if revs(gear - 1).is_some_and(|r| r > OVER_REV) {
                refused += 1;
            } else {
                gear -= 1;
            }
        }
        pending += 1;
    }
    (gear, refused)
}

/// True when the engaged gear moved somewhere our held gear cannot explain: the box
/// only ever steps from `last` towards `held`, so any other move came from outside.
fn outside_change(b: &Box_, last: i32, held: i32) -> bool {
    if last < b.first || held < b.first || b.engaged < b.first || b.engaged == last {
        return false;
    }
    let (lo, hi) = (last.min(held), last.max(held));
    !(lo..=hi).contains(&b.engaged)
}

/// True when the update moved the box from `before` to `after` away from or past the
/// pinned range. Steps from `before` towards the range are the box obeying the pin.
fn escaped_pin(pin: (i32, i32), before: i32, after: i32) -> bool {
    after != before && !(before.min(pin.0)..=before.max(pin.1)).contains(&after)
}

/// Logs at most one gear-fight line every 5 s.
fn note(msg: &str) {
    let now = ms();
    let last = NOTED.load(Relaxed);
    if (last == 0 || now.saturating_sub(last) > 5000)
        && NOTED
            .compare_exchange(last, now.max(1), Relaxed, Relaxed)
            .is_ok()
    {
        crate::log(msg);
    }
}

fn limits(b: &Box_, gear: i32) -> (i32, i32) {
    let gear = gear.clamp(b.lowest.max(b.first), b.highest.max(b.first));
    let lowest = if gear == b.first && b.reverse >= 0 && b.reverse < b.first {
        b.lowest.min(b.reverse)
    } else {
        gear
    };
    (gear, lowest)
}

fn pointer_ok(at: u64) -> bool {
    at >= 0x1_0000 && at >> 47 == 0 && at & 7 == 0
}

unsafe fn rd<T: Copy>(at: u64, off: u64) -> T {
    unsafe { ((at + off) as *const T).read_unaligned() }
}

unsafe fn wr<T: Copy>(at: u64, off: u64, v: T) {
    unsafe { ((at + off) as *mut T).write_unaligned(v) }
}

fn xmm_f32(regs: &RegsEx, idx: usize) -> f32 {
    f32::from_le_bytes([
        regs.xmm[idx][0],
        regs.xmm[idx][1],
        regs.xmm[idx][2],
        regs.xmm[idx][3],
    ])
}

unsafe extern "win64" fn before_update(regs: *mut RegsEx) {
    let regs = unsafe { &*regs };
    let gb = regs.rcx;
    let mut saved: Option<Pinned> = None;

    if pointer_ok(gb) {
        if let Some((saved_gb, state)) = DRIVE_SAVED
            .lock()
            .ok()
            .and_then(|mut s| s.take_if(|s| s.0 == gb))
        {
            unsafe { wr(saved_gb, DRIVE_STATE, state) };
        }
        let throttle = xmm_f32(regs, 1);
        let idle = xmm_f32(regs, 2);
        let redline = xmm_f32(regs, 3);
        let revs_now = crate::read_mem::<f32>((regs.rsp + 0x28) as usize).unwrap_or(0.0);

        let b = unsafe {
            Box_ {
                engaged: rd(gb, ENGAGED),
                wanted: rd(gb, WANTED),
                gears: rd(gb, GEARS),
                highest: rd(gb, HIGHEST),
                lowest: rd(gb, LOWEST),
                reverse: rd(gb, REVERSE),
                first: rd(gb, FIRST),
            }
        };
        let now = ms();
        let rt = f32::from_bits(TRIGGERS[1].load(Relaxed));
        let cut = b.engaged != b.wanted || (redline > 0.0 && revs_now >= 0.95 * redline);
        let player = FINDER
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .see(gb, throttle, rt, cut, now);
        if player {
            if PLAYER.swap(gb, Relaxed) != gb {
                HELD.store(-1, Relaxed);
                PENDING.store(0, Relaxed);
                LAST_ENGAGED.store(-1, Relaxed);
            }
            PLAYER_SEEN.store(now, Relaxed);
        }
        if player && b.sane() {
            let gear = if b.engaged < b.first {
                0
            } else {
                b.engaged - b.first + 1
            };
            let shown = GearboxShown {
                gear: gear.clamp(0, i32::from(u8::MAX)) as u8,
                manual: MANUAL.load(Relaxed),
                rpm: (revs_now * 9.549_297).max(0.0) as u32,
                redline_rpm: (redline * 9.549_297).max(0.0) as u32,
                refused: refused_lately(),
            };
            if let Ok(mut slot) = SHOWN.lock() {
                *slot = Some((shown, now));
            }
        }
        // Manual 6 is off while a shop menu is open: the game's own gearbox runs, and the held
        // gear is picked up again from the current one afterwards.
        let shop = crate::shop::open();
        if shop && player && HELD.swap(-1, Relaxed) != -1 {
            LAST_ENGAGED.store(-1, Relaxed);
            PENDING.store(0, Relaxed);
        }
        if ENABLED.load(Relaxed)
            && player
            && PLAYER.load(Relaxed) == gb
            && MANUAL.load(Relaxed)
            && b.sane()
            && !shop
            && in_vehicle() != Some(false)
        {
            let table: u64 = unsafe { rd(gb, RATIOS) };
            if pointer_ok(table & !7) {
                let ratios: Vec<f32> = (0..b.gears as u64)
                    .map(|g| unsafe { ((table + 4 * g) as *const f32).read_unaligned() })
                    .collect();
                let now_ratio = ratios.get(b.engaged as usize).copied().unwrap_or(0.0);
                let revs = |g: i32| {
                    let r = ratios.get(g as usize).copied()?;
                    let share = revs_now * r / now_ratio / redline;
                    (share.is_finite() && r > 0.0).then_some(share)
                };
                let trusted = now_ratio > 0.0
                    && redline > idle
                    && idle > 0.0
                    && revs_now >= 0.0
                    && revs_now <= 1.5 * redline;
                let mut held = HELD.load(Relaxed);
                let last = LAST_ENGAGED.swap(b.engaged, Relaxed);
                if outside_change(&b, last, held) {
                    // Another mod (e.g. a trainer's auto-repair) reset the gear. Keep the
                    // gear it set instead of forcing the box back to ours every update.
                    held = b.engaged;
                    note(&format!(
                        "manual6: gear changed outside the gearbox ({last} -> {}), keeping it",
                        b.engaged
                    ));
                }
                let pending = PENDING.swap(0, Relaxed);
                let (gear, refused) =
                    decide(&b, held, pending, |g| if trusted { revs(g) } else { None });
                if refused > 0 {
                    REFUSED_AT.store(now.max(1), Relaxed);
                }
                HELD.store(gear, Relaxed);
                let (highest, lowest) = limits(&b, gear);
                saved = Some(Pinned {
                    gb,
                    highest: b.highest,
                    lowest: b.lowest,
                    pin: (lowest, highest),
                    engaged: b.engaged,
                    wanted: b.wanted,
                });
                unsafe {
                    wr(gb, HIGHEST, highest);
                    wr(gb, LOWEST, lowest);
                }
            }
        }
    }

    UNDER_WAY.with(|u| u.borrow_mut().push(saved));
}

unsafe extern "win64" fn after_update(_regs: *mut RegsEx) {
    let saved = UNDER_WAY.with(|u| u.borrow_mut().pop()).flatten();
    if let Some(Pinned {
        gb,
        highest,
        lowest,
        pin,
        engaged,
        wanted,
    }) = saved
    {
        unsafe {
            // The game's quick upshift (+0x519b080) sets ENGAGED/WANTED itself, capped
            // only by the gear count, so it ignores the pinned range. Undo it.
            let now: i32 = rd(gb, ENGAGED);
            if escaped_pin(pin, engaged, now) {
                wr(gb, ENGAGED, engaged);
                wr(gb, WANTED, wanted);
                wr(gb, SHIFT_TIMER, 0i32);
                note(&format!(
                    "manual6: game shifted {engaged} -> {now} past the manual gear, put back"
                ));
            }
            wr(gb, HIGHEST, highest);
            wr(gb, LOWEST, lowest);
            if CLUTCH.load(Relaxed) && PLAYER.load(Relaxed) == gb {
                let own: i32 = rd(gb, DRIVE_STATE);
                if (0..=4).contains(&own) {
                    if let Ok(mut slot) = DRIVE_SAVED.lock() {
                        *slot = Some((gb, own));
                    }
                    wr(gb, DRIVE_STATE, DRIVE_NONE);
                }
            }
        }
    }
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let ok = unsafe {
        inst.entry_ex(
            base + UPDATE,
            &UPDATE_PROLOGUE,
            Some(before_update),
            Some(after_update),
            None,
        )
    };
    if ok {
        crate::log("manual6: hooked gearbox update +0x5199c60");
    } else {
        crate::log("manual6: prologue mismatch or stage_ex unavailable at +0x5199c60");
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gb(engaged: i32) -> Box_ {
        Box_ {
            engaged,
            wanted: engaged,
            gears: 7,
            highest: 6,
            lowest: 0,
            reverse: 0,
            first: 1,
        }
    }

    #[test]
    fn own_shifts_are_not_outside_changes() {
        assert!(!outside_change(&gb(3), 2, 4));
        assert!(!outside_change(&gb(4), 3, 4));
        assert!(!outside_change(&gb(2), 3, 1));
        assert!(!outside_change(&gb(4), 4, 4));
        assert!(!outside_change(&gb(0), 1, 1));
        assert!(!outside_change(&gb(1), -1, 4));
    }

    #[test]
    fn quick_upshift_past_the_pin_is_caught() {
        assert!(escaped_pin((3, 3), 3, 4));
        assert!(escaped_pin((1, 1), 1, 2));
        assert!(!escaped_pin((0, 1), 1, 0));
        assert!(!escaped_pin((2, 4), 3, 4));
        assert!(!escaped_pin((3, 3), 5, 5));
        assert!(!escaped_pin((4, 4), 2, 3));
        assert!(!escaped_pin((1, 1), 3, 2));
        assert!(escaped_pin((4, 4), 2, 1));
        assert!(escaped_pin((2, 2), 4, 5));
    }

    #[test]
    fn repair_reset_is_an_outside_change() {
        assert!(outside_change(&gb(1), 4, 4));
        assert!(outside_change(&gb(5), 3, 3));
        assert!(outside_change(&gb(1), 3, 5));
    }
}
