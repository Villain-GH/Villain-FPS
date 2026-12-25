//! Gated manual transmission for GTA VI (build 1.0.2.1), ported from
//! 0xAuro/NativeTransmission (v0.2.1, GPL-3.0-or-later) building on
//! MonolithBI/Eq-Transmission-control and jackonick/Manual-6 (`b81bb19`),
//! adapted to Villain-FPV's cross-platform PengVIn (.so) and Windows (.dll) host.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::{Install, RegsEx};

use crate::config::{Config, InputMode};
use crate::drivecam::veh_controls;

const UPDATE: usize = 0x0519_9c60;
/// `push r15; push r14; push r13; push r12`.
const UPDATE_PROLOGUE: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const SPEED_RVA: usize = 0x9e2_a960;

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

const TAP_MS: u64 = 250;
const TOGETHER_MS: u64 = 150;
const PULSE_MS: u64 = 60;
const VIEW_OPEN_MS: u64 = 300;
const PARK_HOLD_MS: u64 = 1200;
const NEEDED: u32 = 20;
const PLAYER_FRESH_MS: u64 = 300;

const STOPPED_SPEED_MS: f32 = 0.5;
const REVERSE_LIGHT_LT: f32 = 2048.0 / 32767.0;
const REVERSE_LIGHT_BRAKE_LT: f32 = 1024.0 / 32767.0;
const CLUTCH_COAST_RT: f32 = 1500.0 / 32767.0;
const BRAKE_CANCEL_NORM: f32 = 200.0 / 32767.0;

const CREEP_FIRST_MS: f32 = 2.2;
const CREEP_SECOND_MS: f32 = 1.8;
const CREEP_REVERSE_MS: f32 = 1.8;
const CREEP_MAX_TRIGGER: f32 = 5200.0 / 32767.0;
const CREEP_ABS_MAX_TRIGGER: f32 = 8000.0 / 32767.0;
const STALL_HOLD_SEC: f32 = 0.6;

const ENGINE_DAMAGE_FLOOR: f32 = 0.10;
const REDLINE_DAMAGE_SHARE: f32 = 0.94;
const REDLINE_GRACE_SEC: f32 = 2.5;
const REDLINE_BASE_PER_SEC: f32 = 0.004;
const MONEY_SHIFT_BASE: f32 = 0.010;
const REFUSED_SHIFT_DMG: f32 = 0.002;
const REVERSE_SHIFT_DAMAGE_SPEED_MS: f32 = 2.2;
const REVERSE_SLAM_BASE: f32 = 0.006;

/// Driver gear sentinel for Park (`P`).
pub const GEAR_PARK: i8 = -2;
/// Driver gear sentinel for Reverse (`R`).
pub const GEAR_REVERSE: i8 = -1;

/// GameInput pad button bitmask (shared by PengVIn and LARP/VODKA).
pub mod pad {
    #[allow(dead_code)]
    pub const MENU: u32 = 0x1;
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

/// Output of `filter_pad` (buttons + potentially routed triggers and sticks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadOut {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// Snapshot published to the speedometer overlay.
#[derive(Clone, Copy, Debug)]
pub struct GearboxShown {
    /// `-2` = Park (`P`), `-1` = Reverse (`R`), `0` = Neutral (`N`), `1..` = forward gear.
    pub gear: i8,
    pub manual: bool,
    pub rpm: u32,
    pub redline_rpm: u32,
    pub refused: bool,
    pub stalled: bool,
}

// Live configuration atomics
static ENABLED: AtomicBool = AtomicBool::new(true);
static MANUAL: AtomicBool = AtomicBool::new(false);
static INPUT_MODE: AtomicI8 = AtomicI8::new(0); // 0=Auto, 1=Gamepad, 2=Keyboard
static KEY_UP: AtomicU32 = AtomicU32::new(pad::B);
static KEY_DOWN: AtomicU32 = AtomicU32::new(pad::X);
static KEY_CLUTCH: AtomicU32 = AtomicU32::new(pad::LB);
static KEY_HANDS_OFF: AtomicU32 = AtomicU32::new(pad::DOWN);
static KEY_HUD_CYCLE: AtomicU32 = AtomicU32::new(pad::B);
static KEY_MENU_BTN: AtomicU32 = AtomicU32::new(pad::RB);
static KEY_REPAIR_BTN: AtomicU32 = AtomicU32::new(0);
static KEY_VISOR_BTN: AtomicU32 = AtomicU32::new(0);
static KEY_HAZARDS_BTN: AtomicU32 = AtomicU32::new(0);
static KEY_WINDOWS_BTN: AtomicU32 = AtomicU32::new(0);
static KEY_FUEL_BTN: AtomicU32 = AtomicU32::new(0);

static KB_UP: AtomicU32 = AtomicU32::new(crate::config::key::LBRACKET as u32);
static KB_DOWN: AtomicU32 = AtomicU32::new(crate::config::key::RBRACKET as u32);
static KB_CLUTCH: AtomicU32 = AtomicU32::new(crate::config::key::MINUS as u32);
static KB_TOGGLE: AtomicU32 = AtomicU32::new(crate::config::key::EQUALS as u32);
static KB_HUD_CYCLE: AtomicU32 = AtomicU32::new(b'0' as u32);
static KB_REPAIR: AtomicU32 = AtomicU32::new(0);

static OVER_REV_BITS: AtomicU32 = AtomicU32::new(1.15f32.to_bits());
static IDLE_CREEP: AtomicBool = AtomicBool::new(true);
static CREEP_STRENGTH_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static SHIFT_THROTTLE_CUT: AtomicBool = AtomicBool::new(true);
static SHIFT_THROTTLE_CUT_MS: AtomicU32 = AtomicU32::new(120);
static AUTO_CLUTCH_WHEN_ARMED: AtomicBool = AtomicBool::new(true);
static ENGINE_DAMAGE: AtomicBool = AtomicBool::new(true);
static ENGINE_DAMAGE_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static STALL_ENGINE: AtomicBool = AtomicBool::new(false);
static BRAKE_REVERSES: AtomicBool = AtomicBool::new(false);

// Cross-thread runtime state
static PENDING: AtomicI32 = AtomicI32::new(0);
static PARK_REQ: AtomicBool = AtomicBool::new(false);
static PARKED: AtomicBool = AtomicBool::new(false);
static IN_REVERSE: AtomicBool = AtomicBool::new(false);
/// The game selected reverse by itself under a held brake while our gear is a forward one. The
/// brake then stays a brake at any speed until it is released.
static FALSE_REVERSE: AtomicBool = AtomicBool::new(false);
static STALLED: AtomicBool = AtomicBool::new(false);
static TRIGGERS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ROAD_SPEED_BITS: AtomicU32 = AtomicU32::new(0);
static CREEP_TARGET_BITS: AtomicU32 = AtomicU32::new(0);
static CREEP_TORQUE_BITS: AtomicU32 = AtomicU32::new(0);
static THROTTLE_CUT_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

static PLAYER: AtomicU64 = AtomicU64::new(0);
static PLAYER_SEEN: AtomicU64 = AtomicU64::new(0);
/// Gearbox of the player's vehicle as read from its transmission component (`0` = none).
static ECS_GEARBOX: AtomicU64 = AtomicU64::new(0);
/// Last `ECS_GEARBOX` the gearbox update was really called with. Only then is it trusted.
static ECS_GEARBOX_SEEN: AtomicU64 = AtomicU64::new(0);
static PLAYER_CONFIRMED: AtomicBool = AtomicBool::new(false);
static CONFIRM_HITS: AtomicU32 = AtomicU32::new(0);
static PLAYER_RESET_SEQ: AtomicU32 = AtomicU32::new(0);
static SEEN_RESET_SEQ: AtomicU32 = AtomicU32::new(0);
static PROBE_SEEN_MS: AtomicU64 = AtomicU64::new(0);
static WAS_PAUSED: AtomicBool = AtomicBool::new(false);

static HELD: AtomicI32 = AtomicI32::new(-1);
static LAST_ENGAGED: AtomicI32 = AtomicI32::new(-1);
static NOTED: AtomicU64 = AtomicU64::new(0);
static REFUSED_AT: AtomicU64 = AtomicU64::new(0);
static CLUTCH: AtomicBool = AtomicBool::new(false);
static CLUTCH_HELD: AtomicBool = AtomicBool::new(false);
static KB_CLUTCH_HELD: AtomicBool = AtomicBool::new(false);
/// The in-game phone is out, so shift and clutch buttons belong to it.
static PHONE_OPEN: AtomicBool = AtomicBool::new(false);

pub fn phone_open() -> bool {
    PHONE_OPEN.load(Relaxed)
}

// Vehicle probe state written by main_thread_tick
/// `-1` = Unknown, `0` = No (on foot), `1` = Yes (any vehicle: car, bike, boat, heli, plane).
static IN_ANY_VEH: AtomicI8 = AtomicI8::new(-1);
/// `-1` = Unknown, `0` = No (on foot or non-land vehicle), `1` = Yes (land geared vehicle).
static IN_LAND_VEH: AtomicI8 = AtomicI8::new(-1);
static PED_ARMED: AtomicBool = AtomicBool::new(false);
static ENGINE_RUNNING: AtomicBool = AtomicBool::new(true);
static VEH_ENGINE_WAS_ON: AtomicBool = AtomicBool::new(false);
static CURRENT_GEAR: AtomicI32 = AtomicI32::new(0);
static CURRENT_RPM_BITS: AtomicU32 = AtomicU32::new(0);
static CURRENT_TOP_RPM_BITS: AtomicU32 = AtomicU32::new(0);
static PENDING_SHIFT_DAMAGE_MHP: AtomicU32 = AtomicU32::new(0);

static SHOWN: Mutex<Option<(GearboxShown, u64)>> = Mutex::new(None);
/// Per-gearbox saved original `DRIVE_STATE` values (before writing `DRIVE_NONE`).
/// Bounded so multiple vehicles (e.g. provisional Park or Finder switches) never clobber
/// each other's original drivetrain state and leave a vehicle stuck in neutral (`DRIVE_NONE`).
const MAX_DRIVE_SAVED: usize = 64;
static DRIVE_SAVED: Mutex<Vec<(u64, i32)>> = Mutex::new(Vec::new());

fn take_saved_drive_state(gb: u64) -> Option<i32> {
    let mut list = DRIVE_SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    let pos = list.iter().position(|&(saved_gb, _)| saved_gb == gb)?;
    Some(list.swap_remove(pos).1)
}

fn save_drive_state(gb: u64, own: i32) -> bool {
    if !(0..=4).contains(&own) || own == DRIVE_NONE {
        return false;
    }
    let mut list = DRIVE_SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    if list.iter().any(|&(saved_gb, _)| saved_gb == gb) {
        return true;
    }
    if list.len() >= MAX_DRIVE_SAVED {
        return false;
    }
    list.push((gb, own));
    true
}
static FINDER: Mutex<Finder> = Mutex::new(Finder {
    candidates: Vec::new(),
    player: 0,
});
static PAD: Mutex<PadSide> = Mutex::new(PadSide::new());
static KB_SIDE: Mutex<KeyboardSide> = Mutex::new(KeyboardSide::new());
static PROBE: Mutex<ProbeState> = Mutex::new(ProbeState::new());
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// What `before_update` changed on a gearbox, undone by `after_update`.
#[derive(Clone, Copy)]
struct Pinned {
    gb: u64,
    highest: i32,
    lowest: i32,
    pin: (i32, i32),
    engaged: i32,
    wanted: i32,
    in_rev: bool,
    is_parked: bool,
    stopped_brake_decouple: bool,
}

thread_local! {
    static UNDER_WAY: RefCell<Vec<Option<Pinned>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn ms() -> u64 {
    START.elapsed().as_millis() as u64
}

fn f32_load(a: &AtomicU32) -> f32 {
    f32::from_bits(a.load(Relaxed))
}

fn f32_store(a: &AtomicU32, v: f32) {
    a.store(v.to_bits(), Relaxed);
}

pub fn apply_config(cfg: &Config, initial: bool) {
    ENABLED.store(cfg.manual_enabled, Relaxed);
    INPUT_MODE.store(
        match cfg.manual_input {
            InputMode::Auto => 0,
            InputMode::Gamepad => 1,
            InputMode::Keyboard => 2,
        },
        Relaxed,
    );
    KEY_UP.store(cfg.manual_up, Relaxed);
    KEY_DOWN.store(cfg.manual_down, Relaxed);
    KEY_CLUTCH.store(cfg.manual_clutch, Relaxed);
    KEY_HANDS_OFF.store(cfg.manual_hands_off, Relaxed);
    KEY_HUD_CYCLE.store(cfg.manual_hud_cycle, Relaxed);
    KEY_MENU_BTN.store(cfg.menu_button, Relaxed);
    KEY_REPAIR_BTN.store(cfg.repair_button, Relaxed);
    KEY_VISOR_BTN.store(cfg.visor_button, Relaxed);
    KEY_HAZARDS_BTN.store(cfg.hazards_button, Relaxed);
    KEY_WINDOWS_BTN.store(cfg.windows_button, Relaxed);
    KEY_FUEL_BTN.store(cfg.fuel_button, Relaxed);

    KB_UP.store(u32::from(cfg.manual_key_up), Relaxed);
    KB_DOWN.store(u32::from(cfg.manual_key_down), Relaxed);
    KB_CLUTCH.store(u32::from(cfg.manual_key_clutch), Relaxed);
    KB_TOGGLE.store(u32::from(cfg.manual_key_toggle), Relaxed);
    KB_HUD_CYCLE.store(u32::from(cfg.manual_key_hud_cycle), Relaxed);
    KB_REPAIR.store(u32::from(cfg.repair_key), Relaxed);

    f32_store(&OVER_REV_BITS, cfg.manual_over_rev_limit);
    IDLE_CREEP.store(cfg.manual_idle_creep, Relaxed);
    f32_store(&CREEP_STRENGTH_BITS, cfg.manual_creep_strength);
    SHIFT_THROTTLE_CUT.store(cfg.manual_shift_throttle_cut, Relaxed);
    SHIFT_THROTTLE_CUT_MS.store(cfg.manual_shift_throttle_cut_ms, Relaxed);
    AUTO_CLUTCH_WHEN_ARMED.store(cfg.manual_auto_clutch_when_armed, Relaxed);
    ENGINE_DAMAGE.store(cfg.manual_engine_damage, Relaxed);
    f32_store(&ENGINE_DAMAGE_SCALE_BITS, cfg.manual_engine_damage_scale);
    STALL_ENGINE.store(cfg.manual_stall_engine, Relaxed);
    BRAKE_REVERSES.store(cfg.manual_brake_reverses, Relaxed);

    if initial {
        MANUAL.store(cfg.manual_enabled && cfg.manual_start_on, Relaxed);
    } else if !cfg.manual_enabled {
        MANUAL.store(false, Relaxed);
        HELD.store(-1, Relaxed);
        LAST_ENGAGED.store(-1, Relaxed);
        PENDING.store(0, Relaxed);
        PARKED.store(false, Relaxed);
        PARK_REQ.store(false, Relaxed);
        IN_REVERSE.store(false, Relaxed);
        FALSE_REVERSE.store(false, Relaxed);
        STALLED.store(false, Relaxed);
        CLUTCH.store(false, Relaxed);
        CLUTCH_HELD.store(false, Relaxed);
        KB_CLUTCH_HELD.store(false, Relaxed);
    }
}

pub fn is_manual() -> bool {
    MANUAL.load(Relaxed)
}

pub fn set_manual(on: bool) {
    if !ENABLED.load(Relaxed) {
        return;
    }
    if MANUAL.load(Relaxed) != on {
        toggle_manual_mode();
    }
}

fn toggle_manual_mode() {
    let next = !MANUAL.load(Relaxed);
    let in_veh = IN_LAND_VEH.load(Relaxed) == 1;
    let park_off_engine = next
        && in_veh
        && !ENGINE_RUNNING.load(Relaxed)
        && !VEH_ENGINE_WAS_ON.load(Relaxed)
        && !STALLED.load(Relaxed);
    MANUAL.store(next, Relaxed);
    HELD.store(-1, Relaxed);
    LAST_ENGAGED.store(-1, Relaxed);
    CLUTCH.store(false, Relaxed);
    IN_REVERSE.store(false, Relaxed);
    FALSE_REVERSE.store(false, Relaxed);
    PARKED.store(park_off_engine, Relaxed);
    if park_off_engine {
        CURRENT_GEAR.store(i32::from(GEAR_PARK), Relaxed);
    }
    PARK_REQ.store(false, Relaxed);
    STALLED.store(false, Relaxed);
    PENDING_SHIFT_DAMAGE_MHP.store(0, Relaxed);
    PENDING.store(0, Relaxed);
    crate::log(&format!(
        "transmission: switched {}",
        if next { "MANUAL" } else { "AUTO" }
    ));
}

fn on_exit_vehicle() {
    let is_manual = MANUAL.load(Relaxed);
    PLAYER.store(0, Relaxed);
    PLAYER_SEEN.store(0, Relaxed);
    PLAYER_CONFIRMED.store(false, Relaxed);
    CONFIRM_HITS.store(0, Relaxed);
    PLAYER_RESET_SEQ.fetch_add(1, Relaxed);
    HELD.store(-1, Relaxed);
    LAST_ENGAGED.store(-1, Relaxed);
    IN_REVERSE.store(false, Relaxed);
    FALSE_REVERSE.store(false, Relaxed);
    PARKED.store(is_manual, Relaxed);
    CURRENT_GEAR.store(if is_manual { i32::from(GEAR_PARK) } else { 0 }, Relaxed);
    f32_store(&CURRENT_RPM_BITS, 0.0);
    PARK_REQ.store(false, Relaxed);
    CLUTCH.store(false, Relaxed);
    CLUTCH_HELD.store(false, Relaxed);
    KB_CLUTCH_HELD.store(false, Relaxed);
    VEH_ENGINE_WAS_ON.store(false, Relaxed);
    STALLED.store(false, Relaxed);
    PENDING.store(0, Relaxed);
    PENDING_SHIFT_DAMAGE_MHP.store(0, Relaxed);
    if let Ok(mut slot) = SHOWN.lock() {
        *slot = None;
    }
}

pub fn brake_held() -> bool {
    f32_load(&TRIGGERS[0]) > 0.1
}

/// True when the latest vehicle probe confirmed the player is NOT in a land geared vehicle
/// (e.g. on foot, boat, helicopter, or plane).
pub fn non_land_vehicle() -> bool {
    IN_LAND_VEH.load(Relaxed) == 0
}

pub fn gearbox_shown() -> Option<GearboxShown> {
    let now = ms();
    if IN_LAND_VEH.load(Relaxed) == 0 {
        return None;
    }
    let guard = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((shown, at)) = *guard
        && now.saturating_sub(at) <= 500
    {
        return Some(GearboxShown {
            refused: refused_lately(),
            stalled: STALLED.load(Relaxed),
            ..shown
        });
    }
    drop(guard);
    // Seated in a turned-off / auto-parked land vehicle in manual mode: still display P.
    if IN_LAND_VEH.load(Relaxed) == 1 && MANUAL.load(Relaxed) && PARKED.load(Relaxed) {
        return Some(GearboxShown {
            gear: GEAR_PARK,
            manual: true,
            rpm: 0,
            redline_rpm: f32_load(&CURRENT_TOP_RPM_BITS).max(0.0) as u32,
            refused: false,
            stalled: STALLED.load(Relaxed),
        });
    }
    None
}

fn refused_lately() -> bool {
    let at = REFUSED_AT.load(Relaxed);
    at != 0 && ms().saturating_sub(at) < 600
}

fn in_vehicle() -> Option<bool> {
    match IN_LAND_VEH.load(Relaxed) {
        1 => Some(true),
        0 => Some(false),
        _ => crate::drivecam::player_in_vehicle(),
    }
}

fn in_any_vehicle() -> bool {
    match IN_ANY_VEH.load(Relaxed) {
        1 => true,
        0 => false,
        _ => crate::drivecam::player_in_vehicle().unwrap_or_else(driving),
    }
}

fn probe_fresh(now: u64) -> bool {
    let seen = PROBE_SEEN_MS.load(Relaxed);
    seen != 0 && now.saturating_sub(seen) < 250
}

fn driving() -> bool {
    in_vehicle() != Some(false)
        && PLAYER.load(Relaxed) != 0
        && ms().saturating_sub(PLAYER_SEEN.load(Relaxed)) < PLAYER_FRESH_MS
}

fn pad_shifts_enabled() -> bool {
    ENABLED.load(Relaxed) && INPUT_MODE.load(Relaxed) != 2
}

fn kb_shifts_enabled() -> bool {
    ENABLED.load(Relaxed) && INPUT_MODE.load(Relaxed) != 1
}

// ---- Pure driving feel & trigger routing math (unit-tested) ------------------

#[allow(clippy::too_many_arguments)]
pub fn compute_creep_trigger(
    enabled: bool,
    clutch: bool,
    raw_lt: f32,
    road_speed_ms: f32,
    target_ms: f32,
    torque_scale: f32,
    parked: bool,
    strength: f32,
) -> f32 {
    if !enabled
        || parked
        || clutch
        || raw_lt > BRAKE_CANCEL_NORM
        || !target_ms.is_finite()
        || target_ms <= 0.0
        || road_speed_ms >= target_ms
    {
        return 0.0;
    }
    let deficit = (target_ms - road_speed_ms.max(0.0)) / target_ms;
    let scale = torque_scale.clamp(0.0, 1.0);
    let mult = strength.clamp(0.2, 2.0);
    (CREEP_MAX_TRIGGER * deficit * scale * mult).clamp(0.0, CREEP_ABS_MAX_TRIGGER)
}

/// `(brake, gas)` for the driver's current gear. LT brakes and RT is the gas, except in reverse
/// with `manual_brake_reverses`, where they swap.
fn pedals(lt: f32, rt: f32, in_reverse: bool, brake_reverses: bool) -> (f32, f32) {
    if in_reverse && brake_reverses {
        (rt, lt)
    } else {
        (lt, rt)
    }
}

/// `manual_brake_reverses`: whether the held brake asks to change direction at a standstill.
fn brake_changes_direction(brake: f32, gas: f32, road_speed_ms: f32, clutch: bool) -> bool {
    !clutch && road_speed_ms <= STOPPED_SPEED_MS && brake > 0.1 && gas < 0.05
}

#[allow(clippy::too_many_arguments)]
pub fn route_manual_triggers(
    raw_lt: f32,
    raw_rt: f32,
    in_reverse: bool,
    road_speed_ms: f32,
    creep_trigger: f32,
    parked: bool,
    clutch: bool,
    false_reverse: bool,
) -> (f32, f32) {
    let raw_lt = raw_lt.clamp(0.0, 1.0);
    let raw_rt = raw_rt.clamp(0.0, 1.0);
    let stopped = road_speed_ms <= STOPPED_SPEED_MS;
    let braking = raw_lt > BRAKE_CANCEL_NORM;
    if parked {
        // Suppress LT so the game never reverses; pass RT so engine revs freely.
        return (0.0, raw_rt);
    }
    if in_reverse {
        let light_floor = if braking {
            REVERSE_LIGHT_BRAKE_LT
        } else {
            REVERSE_LIGHT_LT
        };
        let idle_floor = if !braking && creep_trigger > light_floor {
            creep_trigger
        } else {
            light_floor
        };
        let rev_lt = raw_rt.max(idle_floor);
        if stopped {
            return (rev_lt, 0.0);
        }
        return (if raw_lt > 0.0 { 0.0 } else { rev_lt }, raw_lt);
    }
    let coast_floor = if clutch && !braking {
        CLUTCH_COAST_RT
    } else {
        0.0
    };
    let floor_rt = creep_trigger.max(coast_floor);
    let fwd_rt = if braking {
        raw_rt
    } else {
        raw_rt.max(floor_rt)
    };
    // The game treats LT as reverse gas once it has selected reverse, so keep it away then too.
    let game_lt = if stopped || (false_reverse && braking) {
        0.0
    } else {
        raw_lt
    };
    (game_lt, fwd_rt)
}

pub fn compute_redline_damage_hp(
    enabled: bool,
    scale: f32,
    rpm: f32,
    top_rpm: f32,
    dt_sec: f32,
    redline_timer_sec: &mut f32,
) -> f32 {
    if !enabled
        || !scale.is_finite()
        || scale <= 0.0
        || !top_rpm.is_finite()
        || top_rpm <= 0.0
        || !dt_sec.is_finite()
        || dt_sec <= 0.0
    {
        *redline_timer_sec = 0.0;
        return 0.0;
    }
    let share = rpm / top_rpm;
    if share < REDLINE_DAMAGE_SHARE {
        *redline_timer_sec = (*redline_timer_sec - dt_sec * 2.0).max(0.0);
        return 0.0;
    }
    *redline_timer_sec += dt_sec;
    if *redline_timer_sec <= REDLINE_GRACE_SEC {
        return 0.0;
    }
    let over_intensity = if share > 1.0 { 1.5 } else { 1.0 };
    REDLINE_BASE_PER_SEC * scale * over_intensity * dt_sec
}

pub fn compute_reverse_slam_damage_hp(enabled: bool, scale: f32, road_speed_ms: f32) -> f32 {
    if !enabled
        || !scale.is_finite()
        || scale <= 0.0
        || road_speed_ms <= REVERSE_SHIFT_DAMAGE_SPEED_MS
    {
        return 0.0;
    }
    let mult = ((road_speed_ms - REVERSE_SHIFT_DAMAGE_SPEED_MS) / 8.0 + 0.5).clamp(0.5, 3.0);
    REVERSE_SLAM_BASE * mult * scale
}

pub fn apply_engine_damage_floor(current_hp: f32, damage_hp: f32) -> f32 {
    if !damage_hp.is_finite() || damage_hp <= 0.0 || current_hp <= ENGINE_DAMAGE_FLOOR {
        return current_hp;
    }
    (current_hp - damage_hp).max(ENGINE_DAMAGE_FLOOR)
}

// ---- Pad input state machine -------------------------------------------------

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
    down_hold_since: Option<Instant>,
    down_park_fired: bool,
    hands_off_since: Option<Instant>,
    hud_was_down: bool,
    hud_ours: bool,
    menu_was_down: bool,
    menu_ours: bool,
    repair_was_down: bool,
    repair_ours: bool,
    visor_was_down: bool,
    visor_ours: bool,
    /// Hazards, windows, fuel.
    extra_was_down: [bool; 3],
    extra_ours: [bool; 3],
}

impl PadSide {
    const fn new() -> Self {
        Self {
            keys: [Key::Up, Key::Up],
            pulse: [None, None],
            down_hold_since: None,
            down_park_fired: false,
            hands_off_since: None,
            hud_was_down: false,
            hud_ours: false,
            menu_was_down: false,
            menu_ours: false,
            repair_was_down: false,
            repair_ours: false,
            visor_was_down: false,
            visor_ours: false,
            extra_was_down: [false; 3],
            extra_ours: [false; 3],
        }
    }
}

struct StepOut {
    buttons: u32,
    shift: i32,
    park: bool,
    toggled: bool,
    hud_cycled: bool,
    menu_toggled: bool,
    repair_triggered: bool,
    visor_toggled: bool,
    /// Hazards, windows, fuel.
    extra: [bool; 3],
}

#[allow(clippy::too_many_arguments)]
fn step(
    side: &mut PadSide,
    buttons: u32,
    now: Instant,
    active: bool,
    in_car: bool,
    manual: bool,
    shift_enabled: bool,
    clutch_bypass: bool,
    keys: (u32, u32),
    hands_off_mask: u32,
    hud_cycle_mask: u32,
    menu_btn_mask: u32,
    repair_btn_mask: u32,
    visor_btn_mask: u32,
    extra_masks: [u32; 3],
    can_open_menu: bool,
) -> StepOut {
    let masks = [keys.0, keys.1];
    let mut out = buttons;
    let mut shift = 0;
    let mut park = false;
    let mut toggled = false;
    let mut hud_cycled = false;
    let mut menu_toggled = false;
    let mut repair_triggered = false;
    let mut visor_toggled = false;
    let mut extra = [false; 3];

    let hands_off = hands_off_mask != 0 && (buttons & hands_off_mask != 0);
    if hands_off {
        side.hands_off_since.get_or_insert(now);
    } else {
        side.hands_off_since = None;
    }

    let tap = Duration::from_millis(TAP_MS);
    let together = Duration::from_millis(TOGETHER_MS);
    let pulse = Duration::from_millis(PULSE_MS);
    let park_hold = Duration::from_millis(PARK_HOLD_MS);
    let view_open = side
        .hands_off_since
        .is_some_and(|t| now.duration_since(t) >= Duration::from_millis(VIEW_OPEN_MS));

    // Hold hands_off (DOWN) + press menu_btn (RB) toggles live settings overlay anywhere in play.
    let menu_down = menu_btn_mask != 0 && (buttons & menu_btn_mask != 0);
    if side.menu_ours {
        side.menu_ours = menu_down;
    } else if menu_down && !side.menu_was_down && hands_off && can_open_menu {
        side.menu_ours = true;
        menu_toggled = true;
    }
    side.menu_was_down = menu_down;
    if side.menu_ours {
        out &= !menu_btn_mask;
    }

    // Hold hands_off (DOWN) >= 300ms in a vehicle + press hud_cycle (B) cycles speedometer layout.
    let hud_down = hud_cycle_mask != 0 && (buttons & hud_cycle_mask != 0);
    if side.hud_ours {
        side.hud_ours = hud_down;
    } else if hud_down && !side.hud_was_down && view_open && in_car && can_open_menu {
        side.hud_ours = true;
        hud_cycled = true;
    }
    side.hud_was_down = hud_down;
    if side.hud_ours {
        out &= !hud_cycle_mask;
    }

    // Hold hands_off (DOWN) in a vehicle + press repair_btn triggers vehicle repair (latched).
    let repair_down = repair_btn_mask != 0 && (buttons & repair_btn_mask != 0);
    if side.repair_ours {
        side.repair_ours = repair_down;
    } else if repair_down && !side.repair_was_down && hands_off && in_car && can_open_menu {
        side.repair_ours = true;
        repair_triggered = true;
    }
    side.repair_was_down = repair_down;
    if side.repair_ours {
        out &= !repair_btn_mask;
    }

    // Hold hands_off (DOWN) in a vehicle + press visor_btn flips the seat sunvisor (latched).
    let visor_down = visor_btn_mask != 0 && (buttons & visor_btn_mask != 0);
    if side.visor_ours {
        side.visor_ours = visor_down;
    } else if visor_down && !side.visor_was_down && hands_off && in_car && can_open_menu {
        side.visor_ours = true;
        visor_toggled = true;
    }
    side.visor_was_down = visor_down;
    if side.visor_ours {
        out &= !visor_btn_mask;
    }

    // Hold hands_off (DOWN) in a vehicle + press the hazards / windows button (latched).
    for (i, mask) in extra_masks.into_iter().enumerate() {
        let down = buttons & mask != 0;
        if side.extra_ours[i] {
            side.extra_ours[i] = down;
        } else if down && !side.extra_was_down[i] && hands_off && in_car && can_open_menu {
            side.extra_ours[i] = true;
            extra[i] = true;
        }
        side.extra_was_down[i] = down;
        if side.extra_ours[i] {
            out &= !mask;
        }
    }

    if !shift_enabled || !active || hands_off {
        for i in 0..2 {
            side.keys[i] = if masks[i] != 0 && buttons & masks[i] != 0 {
                Key::Passed
            } else {
                Key::Up
            };
            side.pulse[i] = None;
        }
        side.down_hold_since = None;
        side.down_park_fired = false;
        return StepOut {
            buttons: out,
            shift: 0,
            park: false,
            toggled: false,
            hud_cycled,
            menu_toggled,
            repair_triggered,
            visor_toggled,
            extra,
        };
    }

    for i in 0..2 {
        if masks[i] != 0 && buttons & masks[i] != 0 && side.keys[i] == Key::Up {
            side.keys[i] = Key::Deciding(now);
        }
    }
    if let (Key::Deciding(a), Key::Deciding(b)) = (side.keys[0], side.keys[1])
        && (a.max(b) - a.min(b)) <= together
    {
        side.keys = [Key::Switch, Key::Switch];
        toggled = true;
    }

    // In manual mode (unless bypassed while armed), shift buttons belong exclusively to the
    // gearbox so holds never leak to the game (door hit, headlight toggles, etc.).
    let suppress_shift = manual && !clutch_bypass;
    for (i, dir) in [(0, 1), (1, -1)] {
        let down = masks[i] != 0 && buttons & masks[i] != 0;
        side.keys[i] = match (down, side.keys[i]) {
            (true, Key::Deciding(t)) if now.duration_since(t) >= together => {
                if suppress_shift {
                    Key::Shift(t)
                } else {
                    Key::Passed
                }
            }
            (true, Key::Shift(_)) if !suppress_shift => Key::Passed,
            (true, k) => k,
            (false, Key::Deciding(_)) => {
                if suppress_shift {
                    shift += dir;
                } else {
                    side.pulse[i] = Some(now + pulse);
                }
                Key::Up
            }
            (false, Key::Shift(t)) => {
                if suppress_shift && now.duration_since(t) < tap {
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

    // Holding shift-down alone in manual mode for 1.2s engages Park (P).
    let down_only = masks[1] != 0
        && (buttons & masks[1] != 0)
        && (masks[0] == 0 || (buttons & masks[0] == 0))
        && !matches!(side.keys[1], Key::Switch | Key::Passed)
        && suppress_shift
        && !toggled;
    if down_only {
        let since = *side.down_hold_since.get_or_insert(now);
        if !side.down_park_fired && now.duration_since(since) >= park_hold {
            side.down_park_fired = true;
            park = true;
        }
    } else {
        side.down_hold_since = None;
        side.down_park_fired = false;
    }

    StepOut {
        buttons: out,
        shift,
        park,
        toggled,
        hud_cycled,
        menu_toggled,
        repair_triggered,
        visor_toggled,
        extra,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn filter_pad(
    buttons: u32,
    left_trigger: f32,
    right_trigger: f32,
    left_x: f32,
    left_y: f32,
    right_x: f32,
    right_y: f32,
    now: Instant,
) -> PadOut {
    let menu = crate::shop::open() || !crate::drivecam::unpaused();
    if menu {
        crate::overlay_menu::close_if_open();
    }

    // If our settings overlay is open, let it handle navigation buttons / mirror aim without
    // leaking triggers or sticks to the game (Right Stick stays free only in Mirror Aim Mode).
    if crate::overlay_menu::is_open() {
        f32_store(&TRIGGERS[0], 0.0);
        f32_store(&TRIGGERS[1], 0.0);
        let (filtered_buttons, out_lx, out_ly) = crate::overlay_menu::filter_pad(
            buttons,
            left_x,
            left_y,
            (left_trigger, right_trigger),
            now,
        );
        let (out_rx, out_ry) = if crate::overlay_menu::is_aiming() {
            (right_x, right_y)
        } else {
            (0.0, 0.0)
        };
        return PadOut {
            buttons: filtered_buttons,
            left_trigger: 0.0,
            right_trigger: 0.0,
            left_x: out_lx,
            left_y: out_ly,
            right_x: out_rx,
            right_y: out_ry,
        };
    }

    // Drivecam View long press still runs on every pad path.
    let buttons = crate::drivecam::filter_view(buttons, pad::VIEW, now);
    f32_store(&TRIGGERS[0], left_trigger.clamp(0.0, 1.0));
    f32_store(&TRIGGERS[1], right_trigger.clamp(0.0, 1.0));

    let in_car_opt = in_vehicle();
    let is_driving = driving();
    let now_u64 = ms();
    let live_in_car = in_car_opt == Some(true) && !menu && (probe_fresh(now_u64) || is_driving);
    let in_car = in_car_opt.unwrap_or(is_driving);
    let in_any_veh = in_any_vehicle();
    let clutch_bypass = AUTO_CLUTCH_WHEN_ARMED.load(Relaxed) && PED_ARMED.load(Relaxed);
    let phone = PHONE_OPEN.load(Relaxed);

    let keys = (KEY_UP.load(Relaxed), KEY_DOWN.load(Relaxed));
    let hands_off_mask = KEY_HANDS_OFF.load(Relaxed);
    let hud_cycle_mask = KEY_HUD_CYCLE.load(Relaxed);
    let menu_btn_mask = KEY_MENU_BTN.load(Relaxed);
    let repair_btn_mask = KEY_REPAIR_BTN.load(Relaxed);
    let visor_btn_mask = KEY_VISOR_BTN.load(Relaxed);
    let shift_enabled = pad_shifts_enabled();

    let mut side = PAD.lock().unwrap_or_else(PoisonError::into_inner);
    let so = step(
        &mut side,
        buttons,
        now,
        (is_driving || live_in_car) && !menu && !phone,
        in_any_veh,
        MANUAL.load(Relaxed),
        shift_enabled,
        clutch_bypass,
        keys,
        hands_off_mask,
        hud_cycle_mask,
        menu_btn_mask,
        repair_btn_mask,
        visor_btn_mask,
        [&KEY_HAZARDS_BTN, &KEY_WINDOWS_BTN, &KEY_FUEL_BTN].map(|b| b.load(Relaxed)),
        !menu,
    );
    drop(side);

    if so.menu_toggled {
        crate::overlay_menu::toggle();
    }
    if so.hud_cycled {
        crate::speedometer::cycle_layout();
    }
    if so.repair_triggered {
        crate::fov::queue_repair_vehicle();
    }
    if so.visor_toggled {
        crate::mirrors::toggle_seat_visor();
    }
    if so.extra[0] {
        crate::mirrors::request_hazards();
    }
    if so.extra[1] {
        crate::mirrors::request_windows();
    }
    if so.extra[2] {
        crate::fuel::request_fill();
    }

    let mut out_buttons = so.buttons;
    let hands_off = hands_off_mask != 0 && (buttons & hands_off_mask != 0);

    if shift_enabled {
        let clutch_key = KEY_CLUTCH.load(Relaxed);
        let down = clutch_key != 0 && (buttons & clutch_key != 0);
        let ours = clutch_key != 0
            && MANUAL.load(Relaxed)
            && in_car
            && !hands_off
            && !clutch_bypass
            && !phone
            && (!menu || (down && CLUTCH_HELD.load(Relaxed)));
        let pad_clutch = ours && down;
        CLUTCH_HELD.store(pad_clutch, Relaxed);
        CLUTCH.store(pad_clutch || KB_CLUTCH_HELD.load(Relaxed), Relaxed);
        if ours {
            out_buttons &= !clutch_key;
        }
    } else {
        CLUTCH_HELD.store(false, Relaxed);
        CLUTCH.store(KB_CLUTCH_HELD.load(Relaxed), Relaxed);
    }

    if so.toggled {
        toggle_manual_mode();
    }
    if so.park {
        PARK_REQ.store(true, Relaxed);
    }
    if so.shift != 0 {
        PENDING.fetch_add(so.shift, Relaxed);
    }

    // While parked in manual mode (unpaused, seated, hands-off not held), also hold the game's
    // native handbrake button (A / Cross) so revving never creeps forward.
    if ENABLED.load(Relaxed)
        && MANUAL.load(Relaxed)
        && PARKED.load(Relaxed)
        && in_car
        && !menu
        && !phone
        && !hands_off
    {
        out_buttons |= pad::A;
    }

    // Route triggers in manual mode: dedicated RT gas (fwd + rev), LT brake (all gears),
    // ratio idle creep, clutch coast nudge, and Park revving.
    let mut out_lt = left_trigger;
    let mut out_rt = right_trigger;
    if ENABLED.load(Relaxed)
        && MANUAL.load(Relaxed)
        && (is_driving || live_in_car)
        && in_car_opt != Some(false)
        && !menu
    {
        let in_rev = IN_REVERSE.load(Relaxed);
        let parked = PARKED.load(Relaxed);
        let stalled = STALLED.load(Relaxed);
        let clutch_held = CLUTCH.load(Relaxed);
        let speed = f32_load(&ROAD_SPEED_BITS);
        let (brake, gas) = pedals(
            left_trigger,
            right_trigger,
            in_rev,
            BRAKE_REVERSES.load(Relaxed),
        );
        let creep = compute_creep_trigger(
            IDLE_CREEP.load(Relaxed) && !stalled,
            clutch_held,
            brake,
            speed,
            f32_load(&CREEP_TARGET_BITS),
            f32_load(&CREEP_TORQUE_BITS),
            parked,
            f32_load(&CREEP_STRENGTH_BITS),
        );
        let (lt, rt) = route_manual_triggers(
            brake,
            gas,
            in_rev,
            speed,
            creep,
            parked,
            clutch_held,
            FALSE_REVERSE.load(Relaxed),
        );
        out_lt = lt;
        out_rt = rt;
    }

    PadOut {
        buttons: out_buttons,
        left_trigger: out_lt,
        right_trigger: out_rt,
        left_x,
        left_y,
        right_x,
        right_y,
    }
}

// ---- Keyboard shifting state machine (GameInput, cross-platform) -------------

struct KeyboardSide {
    last_up: bool,
    last_down: bool,
    last_toggle: bool,
    last_hud: bool,
    last_repair: bool,
    down_hold_since: Option<Instant>,
    down_park_fired: bool,
}

impl KeyboardSide {
    const fn new() -> Self {
        Self {
            last_up: false,
            last_down: false,
            last_toggle: false,
            last_hud: false,
            last_repair: false,
            down_hold_since: None,
            down_park_fired: false,
        }
    }
}

/// True when PengVIn's `on_captures` should consume `vk` for transmission or vehicle hotkeys.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn captures_key(vk: u8) -> bool {
    if vk == 0 {
        return false;
    }
    let menu = crate::shop::open() || !crate::drivecam::unpaused();
    if menu {
        return false;
    }
    let in_any_veh = in_any_vehicle();
    if in_any_veh && (vk == KB_HUD_CYCLE.load(Relaxed) as u8 || vk == KB_REPAIR.load(Relaxed) as u8)
    {
        return true;
    }
    let in_car = in_vehicle().unwrap_or_else(driving);
    if !in_car || !kb_shifts_enabled() {
        return false;
    }
    if vk == KB_TOGGLE.load(Relaxed) as u8 {
        return true;
    }
    MANUAL.load(Relaxed)
        && (vk == KB_UP.load(Relaxed) as u8
            || vk == KB_DOWN.load(Relaxed) as u8
            || vk == KB_CLUTCH.load(Relaxed) as u8)
}

/// Processes transmission & quick-repair keyboard bindings (`[`, `]`, `-`, `=`, `0`, `repair_key`).
/// Returns the set of virtual keys to strip from the game on this reading.
pub fn filter_keyboard(held_vks: &[u8], modifier_held: bool, now: Instant) -> [u8; 6] {
    let mut strip = [0u8; 6];
    let mut strip_n = 0usize;
    let mut push_strip = |vk: u8| {
        if vk != 0 && strip_n < strip.len() {
            strip[strip_n] = vk;
            strip_n += 1;
        }
    };

    let menu = crate::shop::open() || !crate::drivecam::unpaused();
    let has = |vk: u8| !modifier_held && vk != 0 && held_vks.contains(&vk);

    let vk_up = KB_UP.load(Relaxed) as u8;
    let vk_down = KB_DOWN.load(Relaxed) as u8;
    let vk_clutch = KB_CLUTCH.load(Relaxed) as u8;
    let vk_toggle = KB_TOGGLE.load(Relaxed) as u8;
    let vk_hud = KB_HUD_CYCLE.load(Relaxed) as u8;
    let vk_repair = KB_REPAIR.load(Relaxed) as u8;

    let up_now = has(vk_up);
    let down_now = has(vk_down);
    let clutch_now = has(vk_clutch);
    let toggle_now = has(vk_toggle);
    let hud_now = has(vk_hud);
    let repair_now = has(vk_repair);

    let in_car_opt = in_vehicle();
    let is_driving = driving();
    let now_u64 = ms();
    let live_in_car = in_car_opt == Some(true) && !menu && (probe_fresh(now_u64) || is_driving);
    let in_car = in_car_opt.unwrap_or(is_driving) && !menu;
    let in_any_veh = in_any_vehicle() && !menu;
    let phone = PHONE_OPEN.load(Relaxed);
    let active = (is_driving || live_in_car) && !menu && !phone;
    let manual = MANUAL.load(Relaxed);

    let mut kb = KB_SIDE.lock().unwrap_or_else(PoisonError::into_inner);
    let up_edge = up_now && !kb.last_up;
    let down_edge = down_now && !kb.last_down;
    let toggle_edge = toggle_now && !kb.last_toggle;
    let hud_edge = hud_now && !kb.last_hud;
    let repair_edge = repair_now && !kb.last_repair;
    kb.last_up = up_now;
    kb.last_down = down_now;
    kb.last_toggle = toggle_now;
    kb.last_hud = hud_now;
    kb.last_repair = repair_now;

    if repair_edge && in_any_veh {
        crate::fov::queue_repair_vehicle();
    }
    if repair_now && in_any_veh {
        push_strip(vk_repair);
    }

    if hud_edge && in_any_veh {
        crate::speedometer::cycle_layout();
    }
    if hud_now && in_any_veh {
        push_strip(vk_hud);
    }

    if !kb_shifts_enabled() {
        kb.down_hold_since = None;
        kb.down_park_fired = false;
        KB_CLUTCH_HELD.store(false, Relaxed);
        return strip;
    }

    if active && toggle_edge {
        toggle_manual_mode();
    }
    if active && toggle_now {
        push_strip(vk_toggle);
    }

    if active && manual {
        if up_edge {
            PENDING.fetch_add(1, Relaxed);
        }
        if down_edge {
            PENDING.fetch_sub(1, Relaxed);
        }
        if up_now {
            push_strip(vk_up);
        }
        if down_now {
            push_strip(vk_down);
        }
        if down_now && !up_now {
            let since = *kb.down_hold_since.get_or_insert(now);
            if !kb.down_park_fired
                && now.duration_since(since) >= Duration::from_millis(PARK_HOLD_MS)
            {
                kb.down_park_fired = true;
                PARK_REQ.store(true, Relaxed);
            }
        } else {
            kb.down_hold_since = None;
            kb.down_park_fired = false;
        }
    } else {
        kb.down_hold_since = None;
        kb.down_park_fired = false;
    }

    let kb_clutch = clutch_now && manual && in_car && !phone;
    KB_CLUTCH_HELD.store(kb_clutch, Relaxed);
    CLUTCH.store(CLUTCH_HELD.load(Relaxed) || kb_clutch, Relaxed);
    if kb_clutch {
        push_strip(vk_clutch);
    }

    strip
}

// ---- Player vehicle gearbox finder -------------------------------------------

/// Whether `gb` is the player's gearbox according to the vehicle's transmission component, or
/// `None` while the component address has not been seen in the gearbox update. `Finder` compares
/// throttles with the pad trigger, which stays at zero on keyboard and then matches idle NPC cars.
fn ecs_player(gb: u64, ecs: u64, seen: u64) -> Option<bool> {
    if ecs == 0 {
        None
    } else if gb == ecs {
        Some(true)
    } else {
        (seen == ecs).then_some(false)
    }
}

/// No gas from pad or keyboard. The pad trigger alone reads zero on keyboard, so the game's own
/// throttle must be low too (the reverse-light and clutch-coast trigger floors stay below 0.15).
fn off_gas(rt: f32, throttle: f32) -> bool {
    rt < 0.05 && throttle < 0.15
}

struct Finder {
    candidates: Vec<(u64, u32, u64)>,
    player: u64,
}

impl Finder {
    fn reset(&mut self) {
        self.candidates.clear();
        self.player = 0;
    }

    fn refresh_all(&mut self, now: u64) {
        for c in &mut self.candidates {
            c.2 = now;
        }
    }

    fn keep_alive(&mut self, gearbox: u64, now: u64) {
        if gearbox == 0 || self.player != gearbox {
            return;
        }
        if let Some(c) = self.candidates.iter_mut().find(|c| c.0 == gearbox) {
            c.2 = now;
            c.1 = c.1.max(NEEDED * 2);
        }
    }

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
                    "transmission: locked onto player vehicle gearbox ({gearbox:#x})"
                ));
            }
        }
        self.player == gearbox
    }
}

// ---- Gearbox logic -----------------------------------------------------------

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
    fn driver_gear(&self) -> i8 {
        if self.reverse >= 0 && self.engaged == self.reverse {
            GEAR_REVERSE
        } else if self.engaged < self.first {
            0
        } else {
            (self.engaged - self.first + 1).clamp(1, i32::from(i8::MAX)) as i8
        }
    }
}

fn decide(
    b: &Box_,
    held: i32,
    mut pending: i32,
    over_rev_limit: f32,
    revs: impl Fn(i32) -> Option<f32>,
) -> (i32, i32) {
    let has_rev = b.reverse >= 0 && b.reverse < b.first;
    let valid_gear = |g: i32| (has_rev && g == b.reverse) || (g >= b.first && g <= b.top());
    let mut gear = if valid_gear(held) {
        held
    } else if valid_gear(b.engaged) {
        b.engaged
    } else {
        b.first
    };
    let mut refused = 0;
    while pending > 0 {
        if has_rev && gear == b.reverse {
            gear = b.first;
        } else if gear < b.top() {
            gear += 1;
        }
        pending -= 1;
    }
    while pending < 0 {
        if has_rev && gear == b.reverse {
            pending += 1;
            continue;
        }
        if gear <= b.first {
            if has_rev {
                gear = b.reverse;
            }
            pending += 1;
            continue;
        }
        if over_rev_limit > 0.0 && revs(gear - 1).is_some_and(|r| r > over_rev_limit) {
            refused += 1;
        } else {
            gear -= 1;
        }
        pending += 1;
    }
    (gear, refused)
}

/// True when the engaged gear moved somewhere our held gear cannot explain (e.g. trainer repair).
fn outside_change(b: &Box_, last: i32, held: i32) -> bool {
    if last < b.first || held < b.first || b.engaged < b.first || b.engaged == last {
        return false;
    }
    let (lo, hi) = (last.min(held), last.max(held));
    !(lo..=hi).contains(&b.engaged)
}

/// True when the update moved the box from `before` to `after` away from or past the pinned range.
fn escaped_pin(pin: (i32, i32), before: i32, after: i32) -> bool {
    after != before && !(before.min(pin.0)..=before.max(pin.1)).contains(&after)
}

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

/// Pins forward gears to `{gear, gear}` (locking out reverse so braking never reverses),
/// and pins reverse to `{b.reverse, min(b.lowest, b.reverse)}`.
fn limits(b: &Box_, gear: i32) -> (i32, i32) {
    if b.reverse >= 0 && b.reverse < b.first && gear == b.reverse {
        return (b.reverse, b.lowest.min(b.reverse));
    }
    let lo = b.lowest.max(b.first);
    let hi = b.highest.max(b.first);
    let clamped = gear.clamp(lo, lo.max(hi));
    (clamped, clamped)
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

fn set_xmm_f32(regs: &mut RegsEx, idx: usize, v: f32) {
    let b = v.to_le_bytes();
    regs.xmm[idx][0..4].copy_from_slice(&b);
}

/// `(brake, gas)` the driver is holding on the pad, before any routing.
fn driver_pedals() -> (f32, f32) {
    pedals(
        f32_load(&TRIGGERS[0]),
        f32_load(&TRIGGERS[1]),
        MANUAL.load(Relaxed) && IN_REVERSE.load(Relaxed),
        BRAKE_REVERSES.load(Relaxed),
    )
}

unsafe extern "win64" fn before_update(regs_ptr: *mut RegsEx) {
    let regs = unsafe { &mut *regs_ptr };
    let gb = regs.rcx;
    let mut saved: Option<Pinned> = None;

    if pointer_ok(gb) {
        if let Some(state) = take_saved_drive_state(gb) {
            unsafe { wr(gb, DRIVE_STATE, state) };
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

        // Reset Finder on vehicle exit/switch.
        let reset_seq = PLAYER_RESET_SEQ.load(Relaxed);
        if reset_seq != SEEN_RESET_SEQ.load(Relaxed) {
            if let Ok(mut f) = FINDER.try_lock() {
                f.reset();
                PLAYER_CONFIRMED.store(false, Relaxed);
                CONFIRM_HITS.store(0, Relaxed);
                SEEN_RESET_SEQ.store(reset_seq, Relaxed);
            }
            PLAYER.store(0, Relaxed);
            PLAYER_SEEN.store(0, Relaxed);
        }

        // Pause guard: don't expire PlayerDetect while paused; refresh timestamps on resume.
        let probe_seen = PROBE_SEEN_MS.load(Relaxed);
        if probe_seen != 0 && !probe_fresh(now) {
            WAS_PAUSED.store(true, Relaxed);
            UNDER_WAY.with(|u| u.borrow_mut().push(None));
            return;
        }
        if WAS_PAUSED.load(Relaxed) {
            if let Ok(mut f) = FINDER.try_lock() {
                f.refresh_all(now);
                WAS_PAUSED.store(false, Relaxed);
            }
            if PLAYER.load(Relaxed) != 0 {
                PLAYER_SEEN.store(now, Relaxed);
            }
        }

        let in_veh = IN_LAND_VEH.load(Relaxed);
        if in_veh == 0 {
            if PLAYER.load(Relaxed) != 0 {
                if let Ok(mut f) = FINDER.try_lock() {
                    f.reset();
                }
                PLAYER_CONFIRMED.store(false, Relaxed);
                CONFIRM_HITS.store(0, Relaxed);
                PLAYER.store(0, Relaxed);
                PLAYER_SEEN.store(0, Relaxed);
            }
            UNDER_WAY.with(|u| u.borrow_mut().push(None));
            return;
        }

        let is_current_player = PLAYER.load(Relaxed) == gb;
        let confirmed = in_veh == 1 && PLAYER_CONFIRMED.load(Relaxed);
        // Never match an idle NPC car while sitting in a turned-off unconfirmed car.
        if in_veh == 1 && !ENGINE_RUNNING.load(Relaxed) && !(is_current_player && confirmed) {
            UNDER_WAY.with(|u| u.borrow_mut().push(None));
            return;
        }

        let (lt, rt) = driver_pedals();
        let speed = f32_load(&ROAD_SPEED_BITS);
        let manual_active = ENABLED.load(Relaxed) && MANUAL.load(Relaxed) && in_veh != 0;
        let raw_brake_only = lt > BRAKE_CANCEL_NORM && rt < 0.05;
        let creep_active = manual_active
            && IDLE_CREEP.load(Relaxed)
            && !CLUTCH.load(Relaxed)
            && !PARKED.load(Relaxed)
            && lt <= BRAKE_CANCEL_NORM
            && rt < 0.05
            && f32_load(&CREEP_TARGET_BITS) > 0.0
            && speed < f32_load(&CREEP_TARGET_BITS);

        let overlay_open = crate::overlay_menu::is_open();
        let hold_player = is_current_player
            && in_veh != 0
            && (confirmed
                || overlay_open
                || (ENGINE_RUNNING.load(Relaxed)
                    && (raw_brake_only
                        || creep_active
                        || (manual_active && IN_REVERSE.load(Relaxed)))));

        let cut = b.engaged != b.wanted || (redline > 0.0 && revs_now >= 0.95 * redline);
        let ecs = ECS_GEARBOX.load(Relaxed);
        let by_ecs = ecs_player(gb, ecs, ECS_GEARBOX_SEEN.load(Relaxed));
        if by_ecs == Some(true) && ECS_GEARBOX_SEEN.swap(gb, Relaxed) != gb {
            crate::log(&format!(
                "transmission: player gearbox from vehicle component ({gb:#x})"
            ));
        }
        let player = if let Some(mine) = by_ecs {
            mine
        } else if hold_player {
            if let Ok(mut f) = FINDER.try_lock() {
                f.keep_alive(gb, now);
            }
            true
        } else if overlay_open {
            // Triggers are zeroed while our overlay is open; do not let idle NPC cars
            // accumulate Finder score or steal the player gearbox lock.
            false
        } else {
            FINDER
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .see(gb, throttle, rt, cut, now)
        };

        if player {
            if PLAYER.swap(gb, Relaxed) != gb {
                HELD.store(-1, Relaxed);
                PENDING.store(0, Relaxed);
                LAST_ENGAGED.store(-1, Relaxed);
                IN_REVERSE.store(false, Relaxed);
                FALSE_REVERSE.store(false, Relaxed);
                if !MANUAL.load(Relaxed) {
                    PARKED.store(false, Relaxed);
                }
                PARK_REQ.store(false, Relaxed);
                STALLED.store(false, Relaxed);
                PLAYER_CONFIRMED.store(false, Relaxed);
                CONFIRM_HITS.store(0, Relaxed);
            }
            if by_ecs == Some(true) {
                PLAYER_CONFIRMED.store(true, Relaxed);
            } else if in_veh == 1 && !PLAYER_CONFIRMED.load(Relaxed) && rt > 0.1 {
                if throttle > 0.1 && (throttle - rt).abs() < 0.15 {
                    let add = if rt < 0.95 { 3 } else { 1 };
                    if CONFIRM_HITS.fetch_add(add, Relaxed) + add >= 6 {
                        PLAYER_CONFIRMED.store(true, Relaxed);
                    }
                } else if (throttle - rt).abs() >= 0.25 {
                    CONFIRM_HITS.store(0, Relaxed);
                }
            }
            PLAYER_SEEN.store(now, Relaxed);
        }

        let rpm_f = (revs_now * 9.549_297).max(0.0);
        let top_rpm_f = (redline * 9.549_297).max(0.0);
        if player && b.sane() {
            let dg = if MANUAL.load(Relaxed) && PARKED.load(Relaxed) {
                GEAR_PARK
            } else {
                b.driver_gear()
            };
            CURRENT_GEAR.store(i32::from(dg), Relaxed);
            f32_store(&CURRENT_RPM_BITS, rpm_f);
            f32_store(&CURRENT_TOP_RPM_BITS, top_rpm_f);
            let shown = GearboxShown {
                gear: dg,
                manual: MANUAL.load(Relaxed),
                rpm: rpm_f as u32,
                redline_rpm: top_rpm_f as u32,
                refused: refused_lately(),
                stalled: STALLED.load(Relaxed),
            };
            if let Ok(mut slot) = SHOWN.lock() {
                *slot = Some((shown, now));
            }
        }

        let shop = crate::shop::open();
        if shop && player && HELD.swap(-1, Relaxed) != -1 {
            LAST_ENGAGED.store(-1, Relaxed);
            PENDING.store(0, Relaxed);
        }

        let act = ENABLED.load(Relaxed)
            && player
            && PLAYER.load(Relaxed) == gb
            && MANUAL.load(Relaxed)
            && b.sane()
            && !shop
            && in_vehicle() != Some(false);

        if !act {
            if player && !MANUAL.load(Relaxed) {
                IN_REVERSE.store(false, Relaxed);
                FALSE_REVERSE.store(false, Relaxed);
                PARKED.store(false, Relaxed);
                PARK_REQ.store(false, Relaxed);
            }
            // Provisional Park decouple before player gearbox is confirmed (so revving in P
            // right after entering a turned-off car never lunges forward).
            if ENABLED.load(Relaxed)
                && MANUAL.load(Relaxed)
                && !player
                && !PLAYER_CONFIRMED.load(Relaxed)
                && in_veh == 1
                && PARKED.load(Relaxed)
                && rt > 0.05
                && throttle > 0.05
                && (throttle - rt).abs() < 0.2
            {
                saved = Some(Pinned {
                    gb,
                    highest: b.highest,
                    lowest: b.lowest,
                    pin: (b.lowest, b.highest),
                    engaged: b.engaged,
                    wanted: b.wanted,
                    in_rev: false,
                    is_parked: true,
                    stopped_brake_decouple: false,
                });
            }
            UNDER_WAY.with(|u| u.borrow_mut().push(saved));
            return;
        }

        let table: u64 = unsafe { rd(gb, RATIOS) };
        if pointer_ok(table & !7) {
            let ratios: Vec<f32> = (0..b.gears as u64)
                .map(|g| unsafe { ((table + 4 * g) as *const f32).read_unaligned() })
                .collect();
            let now_ratio = ratios.get(b.engaged as usize).copied().unwrap_or(0.0);
            let trusted = now_ratio > 0.0
                && redline > idle
                && idle > 0.0
                && revs_now >= 0.0
                && revs_now <= 1.5 * redline;
            let revs = |g: i32| {
                if !trusted {
                    return None;
                }
                let r = ratios.get(g as usize).copied()?;
                let share = revs_now * r / now_ratio / redline;
                (share.is_finite() && r > 0.0).then_some(share)
            };

            let req_park = PARK_REQ.swap(false, Relaxed);
            let mut pending = PENDING.swap(0, Relaxed);
            let mut is_parked = PARKED.load(Relaxed);
            let mut held = HELD.load(Relaxed);
            let last = LAST_ENGAGED.swap(b.engaged, Relaxed);

            if !is_parked && !IN_REVERSE.load(Relaxed) && outside_change(&b, last, held) {
                held = b.engaged;
                note(&format!(
                    "transmission: gear changed outside gearbox ({last} -> {}), keeping it",
                    b.engaged
                ));
            }

            if req_park && speed <= STOPPED_SPEED_MS {
                is_parked = true;
                pending = 0;
            } else if is_parked && pending != 0 {
                is_parked = false;
                held = if pending > 0 {
                    b.first
                } else if b.reverse >= 0 && b.reverse < b.first {
                    b.reverse
                } else {
                    b.first
                };
                pending = 0;
            }
            PARKED.store(is_parked, Relaxed);

            if BRAKE_REVERSES.load(Relaxed)
                && !is_parked
                && pending == 0
                && b.reverse >= 0
                && b.reverse < b.first
                && !STALLED.load(Relaxed)
                && brake_changes_direction(lt, rt, speed, CLUTCH.load(Relaxed))
            {
                held = if IN_REVERSE.load(Relaxed) {
                    b.first
                } else {
                    b.reverse
                };
            }

            let over_rev = f32_load(&OVER_REV_BITS);
            let (gear, refused) = if is_parked {
                (b.first, 0)
            } else {
                decide(&b, held, pending, over_rev, revs)
            };

            if !is_parked && pending > 0 && gear > b.engaged && SHIFT_THROTTLE_CUT.load(Relaxed) {
                let cut_ms = u64::from(SHIFT_THROTTLE_CUT_MS.load(Relaxed));
                THROTTLE_CUT_UNTIL_MS.store(now + cut_ms, Relaxed);
            }
            if refused > 0 {
                REFUSED_AT.store(now.max(1), Relaxed);
            }

            // Accumulate bad-downshift / refused-shift / moving forward->reverse slam wear.
            let dmg_on = ENGINE_DAMAGE.load(Relaxed);
            let dmg_scale = f32_load(&ENGINE_DAMAGE_SCALE_BITS);
            if !is_parked && dmg_on && dmg_scale > 0.0 && pending < 0 {
                let moving_rev_slam = gear != b.engaged
                    && b.reverse >= 0
                    && b.engaged >= b.first
                    && gear == b.reverse
                    && speed > REVERSE_SHIFT_DAMAGE_SPEED_MS;
                let mut dmg_norm = 0.0f32;
                if refused > 0 {
                    dmg_norm += REFUSED_SHIFT_DMG * dmg_scale * refused as f32;
                }
                if gear != b.engaged {
                    if moving_rev_slam {
                        dmg_norm += compute_reverse_slam_damage_hp(true, dmg_scale, speed);
                    } else if let Some(proj) = revs(gear)
                        && proj > 1.0
                    {
                        let sev = ((proj - 1.0) / 0.15).clamp(0.25, 1.5);
                        dmg_norm += MONEY_SHIFT_BASE * sev * dmg_scale;
                    }
                }
                if dmg_norm > 0.0 {
                    let u = (dmg_norm * 1_000_000.0 + 0.5) as u32;
                    PENDING_SHIFT_DAMAGE_MHP.fetch_add(u, Relaxed);
                }
            }

            HELD.store(gear, Relaxed);
            let in_rev = !is_parked && b.reverse >= 0 && b.reverse < b.first && gear == b.reverse;
            IN_REVERSE.store(in_rev, Relaxed);
            // The gear may just have changed, and with it which trigger is the brake.
            let (lt, rt) = driver_pedals();
            let raw_brake_only = lt > BRAKE_CANCEL_NORM && rt < 0.05;

            // The game selects reverse by itself when LT is still held as the car stops. Put our
            // gear back; left alone it revs in a declutched reverse the driver never chose.
            let game_reversed = !in_rev
                && !is_parked
                && b.reverse >= 0
                && b.reverse < b.first
                && b.engaged == b.reverse;
            let undo_reverse = game_reversed && raw_brake_only;
            if undo_reverse && !FALSE_REVERSE.load(Relaxed) {
                note(&format!(
                    "transmission: game selected reverse under braking at {speed:.2} m/s, keeping gear {}",
                    gear - b.first + 1
                ));
            }
            let false_reverse = raw_brake_only
                && !in_rev
                && !is_parked
                && (undo_reverse || FALSE_REVERSE.load(Relaxed));
            FALSE_REVERSE.store(false_reverse, Relaxed);
            let (engaged, wanted) = if undo_reverse {
                (gear, gear)
            } else {
                (b.engaged, b.wanted)
            };
            if undo_reverse {
                let shown = (gear - b.first + 1).clamp(1, i32::from(i8::MAX));
                CURRENT_GEAR.store(shown, Relaxed);
                if let Ok(mut slot) = SHOWN.lock()
                    && let Some((s, _)) = slot.as_mut()
                {
                    s.gear = shown as i8;
                }
            }

            // Ratio-based idle creep targets.
            let (mut target_ms, mut torque_scale) = if is_parked {
                (0.0, 0.0)
            } else if in_rev {
                (CREEP_REVERSE_MS, 0.75)
            } else if gear == b.first {
                (CREEP_FIRST_MS, 1.0)
            } else if gear == b.first + 1 && gear < b.gears {
                (CREEP_SECOND_MS, 0.72)
            } else {
                (0.0, 0.0)
            };
            if is_parked || STALLED.load(Relaxed) || lt > BRAKE_CANCEL_NORM || CLUTCH.load(Relaxed)
            {
                target_ms = 0.0;
                torque_scale = 0.0;
            }
            f32_store(&CREEP_TARGET_BITS, target_ms);
            f32_store(&CREEP_TORQUE_BITS, torque_scale);

            // Zero engine throttle during brake-only, upshift throttle cut, clutch-coast nudge,
            // or idle in reverse when not creeping.
            let shift_cut = now < THROTTLE_CUT_UNTIL_MS.load(Relaxed);
            let clutch_coast_nudge = CLUTCH.load(Relaxed) && off_gas(rt, throttle);
            let rev_creep_now = in_rev
                && IDLE_CREEP.load(Relaxed)
                && !STALLED.load(Relaxed)
                && !CLUTCH.load(Relaxed)
                && lt <= BRAKE_CANCEL_NORM
                && speed < CREEP_REVERSE_MS;
            if raw_brake_only
                || shift_cut
                || clutch_coast_nudge
                || (in_rev && off_gas(rt, throttle) && !rev_creep_now)
            {
                set_xmm_f32(regs, 1, 0.0);
            }

            let (highest, lowest) = limits(&b, gear);
            let stopped_brake_decouple =
                raw_brake_only && (speed <= STOPPED_SPEED_MS || false_reverse);
            saved = Some(Pinned {
                gb,
                highest: b.highest,
                lowest: b.lowest,
                pin: (lowest, highest),
                engaged,
                wanted,
                in_rev,
                is_parked,
                stopped_brake_decouple,
            });
            unsafe {
                wr(gb, HIGHEST, highest);
                wr(gb, LOWEST, lowest);
                if in_rev {
                    wr(gb, ENGAGED, b.reverse);
                    wr(gb, WANTED, b.reverse);
                } else if undo_reverse {
                    wr(gb, ENGAGED, gear);
                    wr(gb, WANTED, gear);
                    wr(gb, SHIFT_TIMER, 0i32);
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
        in_rev,
        is_parked,
        stopped_brake_decouple,
    }) = saved
    {
        unsafe {
            if in_rev {
                wr(gb, ENGAGED, pin.0);
                wr(gb, WANTED, pin.0);
                CURRENT_GEAR.store(i32::from(GEAR_REVERSE), Relaxed);
                if let Ok(mut slot) = SHOWN.lock()
                    && let Some((s, _)) = slot.as_mut()
                {
                    s.gear = GEAR_REVERSE;
                }
            } else if is_parked {
                CURRENT_GEAR.store(i32::from(GEAR_PARK), Relaxed);
                if let Ok(mut slot) = SHOWN.lock()
                    && let Some((s, _)) = slot.as_mut()
                {
                    s.gear = GEAR_PARK;
                }
            } else {
                // Undo the game's quick upshift (+0x519b080) if it escaped the pinned range.
                let now: i32 = rd(gb, ENGAGED);
                if escaped_pin(pin, engaged, now) {
                    wr(gb, ENGAGED, engaged);
                    wr(gb, WANTED, wanted);
                    wr(gb, SHIFT_TIMER, 0i32);
                    note(&format!(
                        "transmission: game shifted {engaged} -> {now} past manual gear, put back"
                    ));
                }
            }
            wr(gb, HIGHEST, highest);
            wr(gb, LOWEST, lowest);

            let disengage = CLUTCH.load(Relaxed) || is_parked || stopped_brake_decouple;
            let owner_ok =
                PLAYER.load(Relaxed) == gb || (is_parked && !PLAYER_CONFIRMED.load(Relaxed));
            if disengage && owner_ok {
                let own: i32 = rd(gb, DRIVE_STATE);
                if save_drive_state(gb, own) {
                    wr(gb, DRIVE_STATE, DRIVE_NONE);
                }
            }
        }
    }
}

// ---- Main-thread per-frame vehicle probe & ECS controls ----------------------

struct ProbeState {
    last_game_ms: Option<u32>,
    last_veh_ptr: u64,
    last_in_land: bool,
    brake_hold_active: bool,
    handbrake_active: bool,
    brake_veh_ptr: u64,
    brake_veh_handle: u32,
    /// Vehicle (`ptr`, `handle`) this mod locked to its highest detail level.
    detail_veh: Option<(u64, u32)>,
    odometer_veh: Option<((u64, u32), u32, [u8; 8])>,
    redline_sec: f32,
    accum_damage_hp: f32,
    stall_sec: f32,
}

impl ProbeState {
    const fn new() -> Self {
        Self {
            last_game_ms: None,
            last_veh_ptr: 0,
            last_in_land: false,
            brake_hold_active: false,
            handbrake_active: false,
            brake_veh_ptr: 0,
            brake_veh_handle: 0,
            detail_veh: None,
            odometer_veh: None,
            redline_sec: 0.0,
            accum_damage_hp: 0.0,
            stall_sec: 0.0,
        }
    }

    /// Keeps the vehicle the player is in at its highest detail level and releases the last one.
    fn hold_detail(&mut self, base: usize, veh: Option<(u64, u32)>) {
        if self.detail_veh != veh
            && let Some((ptr, handle)) = self.detail_veh.take()
        {
            unsafe { veh_controls::release_detail(base, ptr, handle) };
        }
        let Some((ptr, handle)) = veh else {
            return;
        };
        if let Some(was) = unsafe { veh_controls::lock_highest_detail(base, ptr, handle) } {
            if self.detail_veh.is_none() {
                crate::log(&format!(
                    "detail: vehicle {ptr:#x} locked to the highest level (was {was})"
                ));
            }
            self.detail_veh = veh;
        }
    }

    /// Tells the odometer which vehicle the player is in, when that or its plate changes.
    fn track_odometer(&mut self, base: usize, veh: Option<(u64, u32)>) {
        let seen = veh.map(|(ptr, handle)| {
            let model = unsafe { crate::drivecam::vehicle_model_hash(ptr) }.unwrap_or(0);
            let plate = unsafe { veh_controls::plate_text(base, ptr, handle) }.unwrap_or_default();
            ((ptr, handle), model, plate)
        });
        if let Some((id, model, plate)) = seen
            && self.odometer_veh != seen
        {
            let same = self.odometer_veh.is_some_and(|(old, ..)| old == id);
            crate::odometer::enter(crate::odometer::Vehicle::new(model, plate), same);
        }
        self.odometer_veh = seen;
    }

    fn release_brake_hold(&mut self, base: usize) {
        if !self.brake_hold_active && !self.handbrake_active {
            return;
        }
        if self.brake_veh_ptr != 0 {
            unsafe {
                if self.brake_hold_active {
                    veh_controls::set_brake(base, self.brake_veh_handle, 0.0);
                }
                if veh_controls::is_live_vehicle(base, self.brake_veh_ptr, self.brake_veh_handle) {
                    veh_controls::set_brake_lights(base, self.brake_veh_ptr, false);
                }
                if self.handbrake_active {
                    veh_controls::set_handbrake(base, self.brake_veh_handle, false);
                }
            }
        }
        self.brake_hold_active = false;
        self.handbrake_active = false;
        self.brake_veh_ptr = 0;
        self.brake_veh_handle = 0;
    }
}

/// Clears stall and pending engine wear after a manual vehicle repair.
pub fn clear_stall_after_repair() {
    STALLED.store(false, Relaxed);
    PENDING_SHIFT_DAMAGE_MHP.store(0, Relaxed);
    if let Ok(mut st) = PROBE.try_lock() {
        st.redline_sec = 0.0;
        st.accum_damage_hp = 0.0;
        st.stall_sec = 0.0;
    }
}

/// Called once per frame on the main game thread (from `fov.rs` camera finalize) in both
/// 1st and 3rd person. Reads ECS vehicle info and applies native brake hold, Park handbrake,
/// engine wear, and opt-in engine stalling.
pub fn main_thread_tick(base: usize) {
    if base == 0 {
        return;
    }
    let Ok(mut st) = PROBE.try_lock() else {
        return;
    };

    let speed = crate::read_mem::<f32>(base + SPEED_RVA)
        .map(f32::abs)
        .filter(|v| v.is_finite() && *v < 1000.0)
        .unwrap_or(0.0);
    f32_store(&ROAD_SPEED_BITS, speed);

    let unpaused = crate::drivecam::unpaused();
    let mut shop = crate::shop::open();
    if unpaused {
        let gameplay = crate::drivecam::gameplay_view(base);
        if shop && speed > 2.5 && gameplay {
            crate::shop::clear_driving();
            shop = false;
        } else if !shop && speed <= 2.5 && !gameplay {
            shop = crate::shop::resume_after_drive_in();
        }
    }
    if !unpaused || shop {
        crate::overlay_menu::close_if_open();
        st.release_brake_hold(base);
        return;
    }

    PHONE_OPEN.store(crate::drivecam::phone_open(base), Relaxed);
    let (game_ms, time_step) = crate::drivecam::game_time(base);
    let dt = match st.last_game_ms {
        Some(prev) if prev == game_ms => return, // already ran on this frame
        Some(prev) => {
            st.last_game_ms = Some(game_ms);
            let dms = game_ms.wrapping_sub(prev);
            if dms > 500 {
                0.0
            } else if time_step.is_finite() && (0.0005..=0.25).contains(&time_step) {
                time_step
            } else {
                dms as f32 * 0.001
            }
        }
        None => {
            st.last_game_ms = Some(game_ms);
            0.0
        }
    };

    let now = ms();
    PROBE_SEEN_MS.store(now, Relaxed);

    let veh_opt = crate::drivecam::player_veh_info(base);
    IN_ANY_VEH.store(i8::from(veh_opt.is_some()), Relaxed);
    st.hold_detail(base, veh_opt.as_ref().map(|v| (v.ptr, v.handle)));
    st.track_odometer(base, veh_opt.as_ref().map(|v| (v.ptr, v.handle)));
    if veh_opt.is_some() {
        crate::odometer::add(speed, dt);
    }
    if let Some(ref any_veh) = veh_opt {
        if let Some(mh) = unsafe { crate::drivecam::vehicle_model_hash(any_veh.ptr) } {
            unsafe { crate::mirrors::tick_vehicle(base, any_veh.ptr, mh, any_veh.engine_running) };
        }
    } else {
        crate::mirrors::clear_vehicle();
    }
    unsafe {
        crate::mirrors::tick_controls(base, veh_opt.as_ref().map(|v| (v.ptr, v.handle)));
        crate::fuel::tick(base, veh_opt.as_ref().map(|v| (v.ptr, v.handle)));
    }
    let land_veh = veh_opt.filter(|v| v.is_land_geared);
    let in_land = land_veh.is_some();
    ECS_GEARBOX.store(land_veh.map_or(0, |v| v.gearbox), Relaxed);
    IN_LAND_VEH.store(i8::from(in_land), Relaxed);

    if st.last_in_land && !in_land {
        st.release_brake_hold(base);
        on_exit_vehicle();
        st.last_veh_ptr = 0;
        st.redline_sec = 0.0;
        st.accum_damage_hp = 0.0;
        st.stall_sec = 0.0;
    }
    st.last_in_land = in_land;

    let Some(veh) = land_veh else {
        PED_ARMED.store(false, Relaxed);
        ENGINE_RUNNING.store(false, Relaxed);
        VEH_ENGINE_WAS_ON.store(false, Relaxed);
        st.release_brake_hold(base);
        return;
    };

    // Detect vehicle switch without going on foot.
    if st.last_veh_ptr != 0 && st.last_veh_ptr != veh.ptr {
        st.release_brake_hold(base);
        PLAYER.store(0, Relaxed);
        PLAYER_SEEN.store(0, Relaxed);
        PLAYER_CONFIRMED.store(false, Relaxed);
        CONFIRM_HITS.store(0, Relaxed);
        VEH_ENGINE_WAS_ON.store(false, Relaxed);
        PLAYER_RESET_SEQ.fetch_add(1, Relaxed);
        st.redline_sec = 0.0;
        st.accum_damage_hp = 0.0;
        st.stall_sec = 0.0;
    }
    st.last_veh_ptr = veh.ptr;

    PED_ARMED.store(veh.armed, Relaxed);
    ENGINE_RUNNING.store(veh.engine_running, Relaxed);
    if veh.engine_running {
        VEH_ENGINE_WAS_ON.store(true, Relaxed);
    } else if !VEH_ENGINE_WAS_ON.load(Relaxed)
        && ENABLED.load(Relaxed)
        && MANUAL.load(Relaxed)
        && !STALLED.load(Relaxed)
    {
        // Auto-park when entering a turned-off car before the engine has run.
        PARKED.store(true, Relaxed);
        CURRENT_GEAR.store(i32::from(GEAR_PARK), Relaxed);
        f32_store(&CURRENT_RPM_BITS, 0.0);
    }

    let manual_in_car = ENABLED.load(Relaxed) && MANUAL.load(Relaxed);
    let manual_driving = manual_in_car && driving();
    let parked = manual_in_car && PARKED.load(Relaxed);
    let (lt, rt) = driver_pedals();
    let lt_held = lt > BRAKE_CANCEL_NORM;
    let brake_only = lt_held && rt < 0.05;
    let stop_thresh = if st.brake_hold_active {
        1.5
    } else {
        STOPPED_SPEED_MS + 0.1
    };
    let want_stopped_brake =
        manual_driving && brake_only && (speed <= stop_thresh || FALSE_REVERSE.load(Relaxed));

    // Native stopped brake hold + brake lights + Park handbrake.
    if parked || want_stopped_brake {
        if (st.brake_hold_active || st.handbrake_active) && st.brake_veh_ptr != veh.ptr {
            st.release_brake_hold(base);
        }
        st.brake_veh_ptr = veh.ptr;
        st.brake_veh_handle = veh.handle;
        unsafe {
            if want_stopped_brake && !parked {
                st.brake_hold_active = true;
                veh_controls::set_brake(base, veh.handle, 1.0);
            } else if st.brake_hold_active {
                st.brake_hold_active = false;
                veh_controls::set_brake(base, veh.handle, 0.0);
            }
            veh_controls::set_brake_lights(base, veh.ptr, lt_held);
            if parked {
                st.handbrake_active = true;
                veh_controls::set_handbrake(base, veh.handle, true);
            } else if st.handbrake_active {
                st.handbrake_active = false;
                veh_controls::set_handbrake(base, veh.handle, false);
            }
        }
    } else {
        st.release_brake_hold(base);
    }

    // Engine wear (manual mode only, floored at 10% engine health so car smokes without exploding).
    let shift_u = PENDING_SHIFT_DAMAGE_MHP.swap(0, Relaxed);
    if manual_driving && ENGINE_DAMAGE.load(Relaxed) {
        st.accum_damage_hp += compute_redline_damage_hp(
            true,
            f32_load(&ENGINE_DAMAGE_SCALE_BITS),
            f32_load(&CURRENT_RPM_BITS),
            f32_load(&CURRENT_TOP_RPM_BITS),
            dt,
            &mut st.redline_sec,
        );
        st.accum_damage_hp += shift_u as f32 * 1e-6;
        if st.accum_damage_hp >= 0.001 {
            if let Some(hp) = unsafe { veh_controls::get_engine_health(base, veh.ptr, veh.handle) }
            {
                let next_hp = apply_engine_damage_floor(hp, st.accum_damage_hp);
                if next_hp < hp {
                    unsafe {
                        veh_controls::set_engine_health(base, veh.ptr, veh.handle, next_hp);
                    }
                }
            }
            st.accum_damage_hp = 0.0;
        }
    } else {
        st.redline_sec = 0.0;
        st.accum_damage_hp = 0.0;
    }

    // Opt-in engine stall & restart in manual mode.
    let stall_active =
        manual_in_car && STALL_ENGINE.load(Relaxed) && (manual_driving || STALLED.load(Relaxed));
    if stall_active {
        let clutch = CLUTCH.load(Relaxed);
        let gear = CURRENT_GEAR.load(Relaxed);
        if STALLED.load(Relaxed) {
            let want_restart = rt > 0.15 && (clutch || parked || gear <= 1);
            if want_restart {
                STALLED.store(false, Relaxed);
                st.stall_sec = 0.0;
                unsafe { veh_controls::set_engine_on(base, veh.ptr, true, false, false) };
                crate::log("transmission: engine restarted after stall");
            } else {
                unsafe { veh_controls::set_engine_on(base, veh.ptr, false, true, true) };
            }
        } else if veh.engine_running && manual_driving {
            let lugging = !parked
                && !clutch
                && speed <= STOPPED_SPEED_MS
                && ((gear >= 2 && rt < 0.15) || (gear >= 3 && rt > 0.25));
            if lugging {
                st.stall_sec += dt;
                if st.stall_sec >= STALL_HOLD_SEC {
                    STALLED.store(true, Relaxed);
                    st.stall_sec = 0.0;
                    unsafe { veh_controls::set_engine_on(base, veh.ptr, false, true, true) };
                    crate::log(&format!("transmission: engine stalled in gear {gear}"));
                }
            } else {
                st.stall_sec = 0.0;
            }
        } else {
            st.stall_sec = 0.0;
        }
    } else {
        st.stall_sec = 0.0;
        if STALLED.swap(false, Relaxed) {
            unsafe { veh_controls::set_engine_on(base, veh.ptr, true, false, false) };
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
        crate::log(
            "transmission: hooked gearbox update +0x5199c60 (NativeTransmission v0.2.1 core)",
        );
    } else {
        crate::log("transmission: prologue mismatch or stage_ex unavailable at +0x5199c60");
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

    #[test]
    fn decide_shifts_between_first_and_reverse_and_respects_over_rev() {
        let b = gb(1);
        assert_eq!(decide(&b, 1, -1, 1.15, |_| None), (0, 0)); // 1st -> R
        assert_eq!(decide(&b, 0, 1, 1.15, |_| None), (1, 0)); // R -> 1st
        assert_eq!(decide(&b, 3, -1, 1.15, |_| Some(1.25)), (3, 1)); // refused
        assert_eq!(decide(&b, 3, -1, 0.0, |_| Some(1.40)), (2, 0)); // guard off
    }

    #[test]
    fn limits_locks_out_reverse_in_forward_gears() {
        let b = gb(1);
        assert_eq!(limits(&b, 1), (1, 1));
        assert_eq!(limits(&b, 3), (3, 3));
        assert_eq!(limits(&b, 0), (0, 0));
    }

    #[test]
    fn trigger_routing_handles_forward_reverse_park_and_creep() {
        // Forward stopped + brake suppresses LT so game doesn't reverse.
        assert_eq!(
            route_manual_triggers(0.8, 0.0, false, 0.0, 0.0, false, false, false),
            (0.0, 0.0)
        );
        // Forward moving + brake passes LT through.
        assert_eq!(
            route_manual_triggers(0.8, 0.0, false, 10.0, 0.0, false, false, false),
            (0.8, 0.0)
        );
        // Forward off brakes with creep applies creep to RT.
        let (lt, rt) = route_manual_triggers(0.0, 0.0, false, 0.0, 0.12, false, false, false);
        assert_eq!(lt, 0.0);
        assert!((rt - 0.12).abs() < 1e-5);
        // Reverse: RT accelerates (routed to LT), LT brakes while moving (routed to RT).
        let (lt, rt) = route_manual_triggers(0.0, 0.7, true, 2.0, 0.0, false, false, false);
        assert!((lt - 0.7).abs() < 1e-5);
        assert_eq!(rt, 0.0);
        let (lt, rt) = route_manual_triggers(0.6, 0.0, true, 2.0, 0.0, false, false, false);
        assert_eq!(lt, 0.0);
        assert!((rt - 0.6).abs() < 1e-5);
        // Park: LT suppressed, RT passes freely.
        assert_eq!(
            route_manual_triggers(0.9, 0.5, false, 0.0, 0.1, true, false, false),
            (0.0, 0.5)
        );
    }

    #[test]
    fn brake_stays_a_brake_after_the_game_selects_reverse() {
        assert_eq!(
            route_manual_triggers(0.8, 0.0, false, 1.2, 0.0, false, false, true),
            (0.0, 0.0)
        );
        // Gas is never held back by it.
        assert_eq!(
            route_manual_triggers(0.0, 0.7, false, 1.2, 0.0, false, false, true),
            (0.0, 0.7)
        );
    }

    #[test]
    fn brake_reverses_swaps_pedals_only_in_reverse() {
        assert_eq!(pedals(0.8, 0.1, false, true), (0.8, 0.1));
        assert_eq!(pedals(0.8, 0.1, true, false), (0.8, 0.1));
        assert_eq!(pedals(0.8, 0.1, true, true), (0.1, 0.8));
        // LT drives backwards and RT brakes, using the triggers the game expects in reverse.
        let (brake, gas) = pedals(0.8, 0.0, true, true);
        assert_eq!(
            route_manual_triggers(brake, gas, true, 2.0, 0.0, false, false, false),
            (0.8, 0.0)
        );
        let (brake, gas) = pedals(0.0, 0.6, true, true);
        assert_eq!(
            route_manual_triggers(brake, gas, true, 2.0, 0.0, false, false, false),
            (0.0, 0.6)
        );
    }

    #[test]
    fn brake_changes_direction_only_at_a_standstill() {
        assert!(brake_changes_direction(0.8, 0.0, 0.2, false));
        assert!(!brake_changes_direction(0.8, 0.0, 3.0, false));
        assert!(!brake_changes_direction(0.8, 0.0, 0.2, true));
        assert!(!brake_changes_direction(0.8, 0.4, 0.2, false));
        assert!(!brake_changes_direction(0.0, 0.0, 0.0, false));
    }

    #[test]
    fn engine_wear_respects_grace_and_floor() {
        let mut t = 0.0;
        assert_eq!(
            compute_redline_damage_hp(true, 1.0, 6800.0, 7000.0, 2.0, &mut t),
            0.0
        );
        let dmg = compute_redline_damage_hp(true, 1.0, 6800.0, 7000.0, 1.0, &mut t);
        assert!(dmg > 0.0);
        assert_eq!(apply_engine_damage_floor(0.11, 0.05), ENGINE_DAMAGE_FLOOR);
        assert_eq!(apply_engine_damage_floor(0.08, 0.05), 0.08);
        assert!(compute_reverse_slam_damage_hp(true, 1.0, 10.0) > 0.0);
        assert_eq!(compute_reverse_slam_damage_hp(true, 1.0, 1.0), 0.0);
    }

    #[test]
    fn repair_and_visor_pad_combos_latch_and_ignore_reverse_order() {
        let mut side = PadSide::new();
        let t = Instant::now();
        let call = |side: &mut PadSide, btns: u32, dt_ms: u64| {
            step(
                side,
                btns,
                t + Duration::from_millis(dt_ms),
                true,
                true,
                true,
                true,
                false,
                (pad::B, pad::X),
                pad::DOWN,
                pad::B,
                pad::RB,
                pad::Y,
                pad::LB,
                [pad::RS, pad::LS, pad::UP],
                true,
            )
        };

        // Reverse press order: hold Y first, then DOWN -> must NOT fire repair.
        let r1 = call(&mut side, pad::Y, 0);
        assert!(!r1.repair_triggered);
        assert_ne!(r1.buttons & pad::Y, 0);
        let r2 = call(&mut side, pad::Y | pad::DOWN, 20);
        assert!(!r2.repair_triggered);
        let _ = call(&mut side, 0, 40);

        // Normal press order: hold DOWN, then press Y -> fires once and strips Y.
        let _ = call(&mut side, pad::DOWN, 60);
        let r3 = call(&mut side, pad::DOWN | pad::Y, 80);
        assert!(r3.repair_triggered);
        assert_eq!(r3.buttons & pad::Y, 0);

        // Early release of DOWN while Y is still held -> Y stays swallowed (never leaks).
        let r4 = call(&mut side, pad::Y, 100);
        assert!(!r4.repair_triggered);
        assert_eq!(r4.buttons & pad::Y, 0);

        // Release Y -> latch clears.
        let _ = call(&mut side, 0, 120);

        // Same latch for visor combo (DOWN + LB).
        let _ = call(&mut side, pad::DOWN, 140);
        let v1 = call(&mut side, pad::DOWN | pad::LB, 160);
        assert!(v1.visor_toggled);
        assert_eq!(v1.buttons & pad::LB, 0);
        let v2 = call(&mut side, pad::LB, 180);
        assert!(!v2.visor_toggled);
        assert_eq!(v2.buttons & pad::LB, 0);
        let _ = call(&mut side, 0, 200);

        // Same latch for hazards (DOWN + RS), windows (DOWN + LS) and fuel (DOWN + UP).
        for (i, btn) in [pad::RS, pad::LS, pad::UP].into_iter().enumerate() {
            let at = 220 + 100 * i as u64;
            let _ = call(&mut side, pad::DOWN, at);
            let e1 = call(&mut side, pad::DOWN | btn, at + 20);
            assert_eq!(e1.extra, [i == 0, i == 1, i == 2]);
            assert_eq!(e1.buttons & btn, 0);
            let e2 = call(&mut side, pad::DOWN | btn, at + 40);
            assert_eq!(e2.extra, [false; 3]);
            let e3 = call(&mut side, btn, at + 60);
            assert_eq!((e3.extra, e3.buttons & btn), ([false; 3], 0));
            let _ = call(&mut side, 0, at + 80);
        }
    }

    #[test]
    fn filter_pad_zeros_triggers_and_sticks_while_overlay_open() {
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        // Prime TRIGGERS[0] as if braking before opening menu.
        f32_store(&TRIGGERS[0], 0.9);
        f32_store(&TRIGGERS[1], 0.5);

        crate::overlay_menu::toggle();
        assert!(crate::overlay_menu::is_open());

        let out = filter_pad(pad::A | pad::MENU, 0.8, 0.7, 0.6, -0.5, 0.4, -0.3, now);
        assert_eq!(out.buttons, pad::MENU);
        assert_eq!(out.left_trigger, 0.0);
        assert_eq!(out.right_trigger, 0.0);
        assert_eq!(out.left_x, 0.0);
        assert_eq!(out.left_y, 0.0);
        assert_eq!(out.right_x, 0.0);
        assert_eq!(out.right_y, 0.0);
        assert!(
            !brake_held(),
            "TRIGGERS[0] must be cleared while overlay open"
        );

        crate::overlay_menu::close_if_open();
    }

    #[test]
    fn keyboard_driver_keeps_own_gearbox_among_idle_npcs() {
        const MINE: u64 = 0x1000;
        const NPC: u64 = 0x2000;
        // Pad trigger at zero while the player floors it on keyboard: matching picks the NPC.
        let mut finder = Finder {
            candidates: Vec::new(),
            player: 0,
        };
        for now in 0..100 {
            finder.see(MINE, 1.0, 0.0, false, now);
            finder.see(NPC, 0.0, 0.0, false, now);
        }
        assert_eq!(finder.player, NPC);
        // The transmission component decides once the update has been seen with its address.
        assert_eq!(ecs_player(NPC, MINE, 0), None);
        assert_eq!(ecs_player(MINE, MINE, 0), Some(true));
        assert_eq!(ecs_player(NPC, MINE, MINE), Some(false));
        assert_eq!(ecs_player(MINE, 0, MINE), None);
    }

    #[test]
    fn keyboard_gas_is_not_treated_as_off_gas() {
        assert!(!off_gas(0.0, 1.0));
        assert!(!off_gas(1.0, 0.0));
        assert!(off_gas(0.0, REVERSE_LIGHT_LT));
        assert!(off_gas(0.0, CLUTCH_COAST_RT));
    }

    #[test]
    fn drive_saved_tracks_multiple_gearboxes_and_never_saves_drive_none() {
        {
            let mut list = DRIVE_SAVED.lock().unwrap_or_else(PoisonError::into_inner);
            list.clear();
        }
        // Two different gearboxes decoupled in the same frame (e.g. provisional Park + NPC).
        assert!(save_drive_state(0x1000, 1));
        assert!(save_drive_state(0x2000, 2));
        // Re-saving DRIVE_NONE (3) must be rejected and must not clobber existing state.
        assert!(!save_drive_state(0x1000, DRIVE_NONE));
        assert!(!save_drive_state(0x3000, DRIVE_NONE));
        // Re-saving another valid state for an already-saved gearbox keeps original state.
        assert!(save_drive_state(0x1000, 4));

        assert_eq!(take_saved_drive_state(0x1000), Some(1));
        assert_eq!(take_saved_drive_state(0x1000), None);
        assert_eq!(take_saved_drive_state(0x2000), Some(2));
        assert_eq!(take_saved_drive_state(0x2000), None);
    }

    #[test]
    fn boat_and_aircraft_allow_repair_and_hud_cycle_hotkeys() {
        // Cycling the layout saves, so this must not run alongside the ini watcher test.
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let prev_any = IN_ANY_VEH.swap(1, Relaxed);
        let prev_land = IN_LAND_VEH.swap(0, Relaxed);
        let prev_rep = KB_REPAIR.swap(b'R' as u32, Relaxed);
        let prev_hud = KB_HUD_CYCLE.swap(b'0' as u32, Relaxed);

        let now = Instant::now();
        let stripped = filter_keyboard(b"R", false, now);
        assert!(stripped.contains(&b'R'));
        let stripped_hud = filter_keyboard(b"0", false, now + Duration::from_millis(20));
        assert!(stripped_hud.contains(&b'0'));
        // Reset keyboard edge latches.
        let _ = filter_keyboard(&[], false, now + Duration::from_millis(40));

        IN_ANY_VEH.store(prev_any, Relaxed);
        IN_LAND_VEH.store(prev_land, Relaxed);
        KB_REPAIR.store(prev_rep, Relaxed);
        KB_HUD_CYCLE.store(prev_hud, Relaxed);
    }
}
