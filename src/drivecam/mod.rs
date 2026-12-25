//! First-person driving camera dynamics by Stygia (fp-drivecam v0.6.3 + per-class eye offsets (553b364),
//! github.com/reqlay/fp-drivecam, MIT, Copyright (c) 2026 reqlay), wired into PengVIn
//! via `Install::call_ex`.

mod config;
pub mod entry_zoom;
mod game;
mod physics;

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::{Install, RegsEx};

use self::config::{ConfigWatcher, persist_batch_to_disk};
use self::physics::{DriveCamState, EntryTurn, EyeOffsetState, Vec3, apply_offset};

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static ENABLED_BY_MOD: AtomicBool = AtomicBool::new(true);
static ENTRY_FORWARD_ENABLED: AtomicBool = AtomicBool::new(true);
static LAST_FOV_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();
/// Last time `camFirstPerson::Finalize` ran, in ms since `CLOCK` started (0 = never).
static LAST_FP_MS: AtomicU64 = AtomicU64::new(0);
static CLOCK: OnceLock<Instant> = OnceLock::new();
/// Set by a long View press, applied (and saved to the ini) on the next camera frame.
static TOGGLE_PENDING: AtomicBool = AtomicBool::new(false);
/// The view just went to first person because the player got into a vehicle.
static ENTRY_PENDING: AtomicBool = AtomicBool::new(false);

/// How long View must be held in first person in a vehicle to switch drivecam on or off.
const VIEW_LONG_PRESS: Duration = Duration::from_millis(500);
/// A short press is replayed to the game as a View tap this long.
const VIEW_TAP: Duration = Duration::from_millis(60);
const FP_RECENT_MS: u64 = 250;

struct Runtime {
    config: ConfigWatcher,
    physics: DriveCamState,
    eye: EyeOffsetState,
    last_eye_frame: Option<Instant>,
    start: Instant,
    last_frame: Option<Instant>,
    last_game_ms: Option<u32>,
    last_entry_veh: u64,
    entry_recenter_until_ms: Option<u32>,
    entry_turn: EntryTurn,
    entry_turn_at: Option<Instant>,
    last_log: Option<Instant>,
    trace_path: PathBuf,
    trace_out: Option<BufWriter<File>>,
    trace_rows: u32,
}

pub fn set_enabled(on: bool) {
    ENABLED_BY_MOD.store(on, Ordering::Release);
    if !on {
        LAST_FOV_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed);
    }
}

pub fn set_entry_forward(on: bool) {
    ENTRY_FORWARD_ENABLED.store(on, Ordering::Release);
}

/// Turns the camera forward again even if it is the same vehicle as last time: on foot in third
/// person this camera does not run, so it cannot see the player get out.
pub fn note_first_person_entry() {
    ENTRY_PENDING.store(true, Ordering::Release);
    entry_zoom::leave_out_flash();
}

pub fn fov_scale_active() -> bool {
    let s = f32::from_bits(LAST_FOV_SCALE.load(Ordering::Relaxed));
    s.is_finite() && (s - 1.0).abs() > 1e-3
}

/// See `game::gameplay_view`; `base` is the mapped title image.
/// Logs each change so a missed or wrong hide shows up in villain_fpv.log.
pub fn gameplay_view(base: usize) -> bool {
    static LAST: AtomicU32 = AtomicU32::new(2);
    if base == 0 {
        return false;
    }
    let (view, play, weight) = unsafe { game::gameplay_view(base) };
    if LAST.swap(u32::from(view), Ordering::Relaxed) != u32::from(view) {
        crate::log(&format!(
            "speedometer: {} (unpaused {play}, gameplay camera weight {weight:.2})",
            if view { "shown" } else { "hidden" }
        ));
    }
    view
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    Up,
    /// Pressed in first person in a vehicle; held back from the game until we know tap or hold.
    Deciding(Instant),
    /// Long press used for the drivecam switch; the game never sees it.
    Used,
    /// Pressed anywhere else; goes straight to the game.
    Passed,
    /// Short press being replayed to the game until this time.
    Tap(Instant),
}

/// One controller poll. Returns the next state, whether View reaches the game, and whether to
/// switch drivecam.
fn view_step(hold: Hold, down: bool, fp_vehicle: bool, now: Instant) -> (Hold, bool, bool) {
    match (hold, down) {
        (Hold::Up, true) if fp_vehicle => (Hold::Deciding(now), false, false),
        (Hold::Up, true) | (Hold::Passed, true) => (Hold::Passed, true, false),
        (Hold::Up | Hold::Passed | Hold::Used, false) => (Hold::Up, false, false),
        (Hold::Deciding(t), true) if now.duration_since(t) >= VIEW_LONG_PRESS => {
            (Hold::Used, false, true)
        }
        (Hold::Deciding(_), true) | (Hold::Used, true) => (hold, false, false),
        (Hold::Deciding(_), false) => (Hold::Tap(now + VIEW_TAP), true, false),
        (Hold::Tap(until), _) if now < until => (hold, true, false),
        (Hold::Tap(_), _) => (Hold::Up, false, false),
    }
}

fn clock_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn first_person_in_vehicle() -> bool {
    let last = LAST_FP_MS.load(Ordering::Relaxed);
    ENABLED_BY_MOD.load(Ordering::Acquire)
        && last != 0
        && clock_ms().saturating_sub(last) <= FP_RECENT_MS
        && player_in_vehicle() == Some(true)
}

/// Long press of View in first person in a vehicle switches between the game's own first-person
/// camera and drivecam. A short press still reaches the game, replayed as a tap on release.
pub struct ViewPress(Mutex<Hold>);

impl ViewPress {
    const fn new() -> Self {
        Self(Mutex::new(Hold::Up))
    }

    /// One poll of the button. Returns whether the game should see it down now.
    pub fn step(&self, down: bool, now: Instant) -> bool {
        let mut hold = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let fp_vehicle = matches!(*hold, Hold::Up) && down && first_person_in_vehicle();
        let (next, pass, toggle) = view_step(*hold, down, fp_vehicle, now);
        *hold = next;
        if toggle {
            TOGGLE_PENDING.store(true, Ordering::Release);
        }
        pass
    }
}

/// Controller View button: a bit in the pad buttons.
pub static PAD_VIEW: ViewPress = ViewPress::new();
/// Keyboard View key (`V`).
pub static KEY_VIEW: ViewPress = ViewPress::new();

pub fn filter_view(buttons: u32, view_mask: u32, now: Instant) -> u32 {
    if PAD_VIEW.step(buttons & view_mask != 0, now) {
        buttons | view_mask
    } else {
        buttons & !view_mask
    }
}

/// True while the game is unpaused (no pause menu, map or frontend). Unlike the speedometer's
/// check this ignores which camera director has the view, so a first-person or cinematic vehicle
/// camera still counts as play. Without the drivecam hook there is no way to tell: true.
pub fn unpaused() -> bool {
    let base = TITLE_BASE.load(Ordering::Acquire);
    base == 0 || unsafe { game::gameplay_view(base) }.1
}

use self::config::SavedEye;
pub use self::config::{DriveCamConfig, EyeOffset};
#[cfg(windows)]
pub(crate) use self::game::EXPECTED_SIZE_OF_IMAGE;
pub use self::game::{
    Phase, PlayerVehInfo, VehicleClass, phase_known, veh_controls, vehicle_model_hash,
    vehicle_phase,
};

pub fn config_snapshot() -> DriveCamConfig {
    RUNTIME
        .get()
        .and_then(|r| r.lock().ok().map(|rt| rt.config.current))
        .unwrap_or_default()
}

struct PendingSave {
    path: Option<PathBuf>,
    keys: BTreeMap<String, String>,
    vehicle_eyes: BTreeMap<u32, Option<SavedEye>>,
    last_edit: Option<Instant>,
}

impl PendingSave {
    const fn new() -> Self {
        Self {
            path: None,
            keys: BTreeMap::new(),
            vehicle_eyes: BTreeMap::new(),
            last_edit: None,
        }
    }
}

static PENDING_SAVE: Mutex<PendingSave> = Mutex::new(PendingSave::new());
const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

pub fn update_config(mutator: impl FnOnce(&mut DriveCamConfig), persist_pairs: &[(&str, String)]) {
    if let Some(lock) = RUNTIME.get()
        && let Ok(mut rt) = lock.lock()
    {
        mutator(&mut rt.config.current);
    }
    if !persist_pairs.is_empty() {
        let mut pending = PENDING_SAVE.lock().unwrap_or_else(PoisonError::into_inner);
        for (k, v) in persist_pairs {
            pending.keys.insert((*k).to_owned(), v.clone());
        }
        pending.last_edit = Some(Instant::now());
    }
}

pub fn current_vehicle_seat() -> Option<(VehicleClass, u32)> {
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    unsafe { game::player_vehicle_seat_identity(base) }
}

/// The vehicle's own camera position, in use or not.
pub fn saved_vehicle_eye(model_hash: u32) -> Option<SavedEye> {
    if model_hash == 0 {
        return None;
    }
    RUNTIME.get().and_then(|r| {
        r.lock()
            .ok()
            .and_then(|rt| rt.config.vehicle_eyes.get(&model_hash).copied())
    })
}

/// The vehicle's own camera position, if it is in use.
pub fn vehicle_eye_override(model_hash: u32) -> Option<EyeOffset> {
    saved_vehicle_eye(model_hash)
        .filter(|s| s.on)
        .map(|s| s.eye)
}

/// Switches a vehicle between its own camera position and its class one. Its own position is kept
/// while off, and starts out as the class one.
pub fn use_vehicle_eye(class: VehicleClass, model_hash: u32, on: bool) {
    let eye = saved_vehicle_eye(model_hash)
        .map_or_else(|| config_snapshot().eye_offset(class), |s| s.eye);
    set_saved_eye(model_hash, Some(SavedEye { eye, on }));
}

/// Seat eye offset in use for a vehicle: its saved override, or its class default.
pub fn vehicle_eye(class: VehicleClass, model_hash: u32) -> EyeOffset {
    vehicle_eye_override(model_hash).unwrap_or_else(|| config_snapshot().eye_offset(class))
}

/// Moves the current vehicle's saved camera position by `delta`.
pub fn nudge_vehicle_eye(delta: EyeOffset) {
    if let Some((class, hash)) = current_vehicle_seat()
        && hash != 0
    {
        let cur = vehicle_eye(class, hash);
        let next = EyeOffset {
            fwd: cur.fwd + delta.fwd,
            up: cur.up + delta.up,
            side: cur.side + delta.side,
        };
        set_vehicle_eye_override(hash, Some(next.clamped()));
    }
}

pub fn set_vehicle_eye_override(model_hash: u32, offset: Option<EyeOffset>) {
    set_saved_eye(
        model_hash,
        offset.map(|o| SavedEye {
            eye: o.clamped(),
            on: true,
        }),
    );
}

fn set_saved_eye(model_hash: u32, saved: Option<SavedEye>) {
    if model_hash == 0 {
        return;
    }
    if let Some(lock) = RUNTIME.get()
        && let Ok(mut rt) = lock.lock()
    {
        match saved {
            Some(s) => {
                rt.config.vehicle_eyes.insert(model_hash, s);
            }
            None => {
                rt.config.vehicle_eyes.remove(&model_hash);
            }
        }
    }
    let mut pending = PENDING_SAVE.lock().unwrap_or_else(PoisonError::into_inner);
    pending.vehicle_eyes.insert(model_hash, saved);
    pending.last_edit = Some(Instant::now());
}

/// Flushes debounced `[camera]` edits to disk outside `RUNTIME.lock()` so dragging seat
/// sliders never blocks `after_fp_anchor_update` or flickers eye offsets.
pub fn flush_pending_save(force: bool) {
    let batch = {
        let mut pending = PENDING_SAVE.lock().unwrap_or_else(PoisonError::into_inner);
        let has_work = !pending.keys.is_empty() || !pending.vehicle_eyes.is_empty();
        let due = force
            || pending
                .last_edit
                .is_some_and(|t| t.elapsed() >= SAVE_DEBOUNCE);
        if has_work && due {
            let path = pending.path.clone();
            let keys = std::mem::take(&mut pending.keys);
            let eyes = std::mem::take(&mut pending.vehicle_eyes);
            pending.last_edit = None;
            path.map(|p| (p, keys, eyes))
        } else {
            None
        }
    };
    if let Some((path, keys, eyes)) = batch
        && let Some(saved) = persist_batch_to_disk(&path, &keys, &eyes)
        && let Some(lock) = RUNTIME.get()
        && let Ok(mut rt) = lock.lock()
    {
        rt.config.set_saved(saved);
    }
}

pub fn player_in_vehicle() -> Option<bool> {
    let base = TITLE_BASE.load(Ordering::Acquire);
    (base != 0).then(|| unsafe { game::active_vehicle(base, false) }.is_some())
}

pub fn player_veh_info(base: usize) -> Option<PlayerVehInfo> {
    if base == 0 {
        return None;
    }
    unsafe { game::player_veh_info(base) }
}

/// True while the in-game phone is out.
pub fn phone_open(base: usize) -> bool {
    base != 0 && unsafe { game::phone_active(base) }
}

pub fn game_time(base: usize) -> (u32, f32) {
    if base == 0 {
        return (0, 0.0);
    }
    unsafe { game::game_time(base) }
}

fn step_game_dt(last_ms: &mut Option<u32>, game_ms: u32, time_step: f32) -> f32 {
    match *last_ms {
        None => {
            *last_ms = Some(game_ms);
            if time_step.is_finite() && (0.0005..=0.25).contains(&time_step) {
                time_step
            } else {
                0.016
            }
        }
        Some(prev_ms) if game_ms == prev_ms => 0.0,
        Some(prev_ms) => {
            *last_ms = Some(game_ms);
            let delta_ms = game_ms.wrapping_sub(prev_ms);
            if delta_ms > 350 {
                1.0
            } else if time_step.is_finite() && (0.0005..=0.25).contains(&time_step) {
                time_step
            } else {
                delta_ms as f32 * 0.001
            }
        }
    }
}

/// `push r14; push rsi; push rdi; push rbx; sub rsp, 0x88` at the first-person anchor update.
const FP_ANCHOR_UPDATE_PROLOGUE: [u8; 12] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00,
];

thread_local! {
    static ANCHOR_COMP: Cell<u64> = const { Cell::new(0) };
}

unsafe extern "win64" fn before_fp_anchor_update(regs: *mut RegsEx) {
    let comp = unsafe { (*regs).rcx };
    ANCHOR_COMP.with(|c| c.set(comp));
}

/// After the game updates the first-person anchor, shift it by the per-class seat eye offset.
unsafe extern "win64" fn after_fp_anchor_update(_regs: *mut RegsEx) {
    let comp = ANCHOR_COMP.with(|c| c.replace(0)) as *mut u8;
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base == 0 || comp.is_null() || !unsafe { game::is_fp_anchor_component(base, comp) } {
        return;
    }
    let Some(rt_lock) = RUNTIME.get() else {
        return;
    };
    let Ok(mut rt) = rt_lock.try_lock() else {
        return;
    };
    let cfg = rt.config.current;
    if !ENABLED_BY_MOD.load(Ordering::Acquire) || !cfg.enabled {
        rt.eye.reset();
        rt.last_eye_frame = None;
        return;
    }
    let now = Instant::now();
    let Some(seat) = (unsafe { game::active_vehicle_seat(base, cfg.aircraft_enabled) }) else {
        rt.eye.reset();
        rt.last_eye_frame = Some(now);
        return;
    };
    let eye = if seat.paused {
        rt.last_eye_frame = Some(now);
        rt.eye.current()
    } else {
        // Only a camera that was away snaps to the seat. Getting in from first person eases.
        let dt_wall = rt.last_eye_frame.map_or(1.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        if rt.last_eye_frame.is_none() || dt_wall >= 0.001 {
            rt.last_eye_frame = Some(now);
        }
        // The seat position is the player's own setting, so it stays with DriveCam motion off.
        let keep = rt.physics.eye_keep;
        let base_eye = rt
            .config
            .vehicle_eyes
            .get(&seat.model_hash)
            .filter(|s| s.on)
            .map(|s| s.eye)
            .unwrap_or_else(|| cfg.eye_offset(seat.class));
        rt.eye.step(base_eye, keep, dt_wall)
    };
    if eye.fwd.abs() > 1e-5 || eye.up.abs() > 1e-5 || eye.side.abs() > 1e-5 {
        let delta = seat
            .pose
            .fwd
            .scale(eye.fwd)
            .add(seat.pose.up.scale(eye.up))
            .add(seat.pose.right.scale(eye.side));
        unsafe {
            game::shift_packed_pos(comp.add(game::CAM_FP_ANCHOR_CUR_POS_OFF), delta);
            game::shift_packed_pos(comp.add(game::CAM_FP_ANCHOR_TGT_POS_OFF), delta);
        }
    }
}

unsafe fn scale_view(focal: *mut f32, scale: f32) {
    unsafe {
        let lens = focal.read_unaligned();
        if scale != 1.0 && lens.is_finite() && lens.abs() > 1e-3 {
            focal.write_unaligned(lens / scale);
        }
    }
}

unsafe extern "win64" fn before_finalize(regs: *mut RegsEx) {
    let regs = unsafe { &mut *regs };
    let base = TITLE_BASE.load(Ordering::Acquire);
    let cam = regs.rsi as *mut u8;
    if base == 0 || !game::ptr_ok(cam as u64) {
        return;
    }
    let entering = ENTRY_PENDING.swap(false, Ordering::AcqRel);
    unsafe {
        drive_camera(regs, base, cam, entering);
        entry_zoom::first_person(cam, entering);
    }
}

/// Turns the view forward after getting in and adds drivecam's motion to the camera.
///
/// # Safety
/// `cam` is the title's live first-person camera, `regs` those of its Finalize call.
unsafe fn drive_camera(regs: &mut RegsEx, base: usize, cam: *mut u8, entering: bool) {
    crate::exposure::note_first_person();
    LAST_FP_MS.store(clock_ms(), Ordering::Relaxed);
    let Some(rt_lock) = RUNTIME.get() else {
        return;
    };
    let Ok(mut rt) = rt_lock.try_lock() else {
        return;
    };

    let now = Instant::now();
    if rt.config.reload_if_changed(now, false) {
        crate::log(&format!(
            "fp-drivecam: reloaded {}",
            rt.config.path().display()
        ));
    }
    if TOGGLE_PENDING.swap(false, Ordering::AcqRel) {
        let active = !rt.config.current.drivecam_active;
        let saved = rt.config.persist_drivecam_active(active);
        crate::log(&format!(
            "fp-drivecam: View long press -> {} (saved to ini: {saved})",
            if active {
                "drivecam (2/2)"
            } else {
                "game first person (1/2)"
            }
        ));
    }
    let cfg = rt.config.current;
    let entry_fix = ENTRY_FORWARD_ENABLED.load(Ordering::Acquire);
    let veh_opt = unsafe { game::active_vehicle(base, cfg.aircraft_enabled) };
    let (game_ms, time_step) = unsafe { game::game_time(base) };

    // Fix 1P camera facing sideways/behind when entering a vehicle (works even if drivecam is off).
    if entering {
        rt.last_entry_veh = 0;
    }
    if let Some(ref veh) = veh_opt {
        if rt.last_entry_veh != veh.ptr {
            rt.last_entry_veh = veh.ptr;
            rt.entry_recenter_until_ms = entry_fix.then_some(game_ms.wrapping_add(1400));
            rt.entry_turn.stop();
            rt.entry_turn_at = None;
        }
        if entry_fix && let Some(until_ms) = rt.entry_recenter_until_ms {
            let look_active = unsafe { game::look_input(base, cam) }.is_some_and(|l| l.active);
            let expired = game_ms.wrapping_sub(until_ms) < 0x8000_0000;
            if look_active || (expired && !rt.entry_turn.active()) {
                rt.entry_recenter_until_ms = None;
                rt.entry_turn.stop();
            } else {
                let fwd = unsafe {
                    let f = cam.add(game::CAM_FWD_AT).cast::<f32>();
                    Vec3::new(
                        f.read_unaligned(),
                        f.add(1).read_unaligned(),
                        f.add(2).read_unaligned(),
                    )
                };
                let dt = rt.entry_turn_at.replace(now).map_or(0.016, |prev| {
                    now.saturating_duration_since(prev).as_secs_f32()
                });
                if fwd.is_finite() && veh.pose.fwd.is_finite() {
                    let heading_pitch =
                        |v: Vec3| ((-v.x).atan2(v.y), v.z.clamp(-0.99, 0.99).asin());
                    let (heading, pitch) = heading_pitch(veh.pose.fwd);
                    let (view_heading, view_pitch) = heading_pitch(fwd);
                    let facing_away = fwd.dot(veh.pose.fwd) < 0.85;
                    if let Some((yaw_left, pitch_left)) = rt.entry_turn.step(
                        view_heading - heading,
                        view_pitch - pitch,
                        facing_away,
                        dt,
                    ) {
                        let _ = unsafe {
                            game::veh_controls::set_fp_look_heading_pitch(
                                base,
                                cam,
                                heading + yaw_left,
                                pitch + pitch_left,
                            )
                        };
                    }
                }
            }
        }
    } else {
        rt.last_entry_veh = 0;
        rt.entry_recenter_until_ms = None;
    }

    if !ENABLED_BY_MOD.load(Ordering::Acquire) || !cfg.enabled {
        rt.physics.reset();
        rt.last_frame = None;
        rt.last_game_ms = None;
        LAST_FOV_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed);
        return;
    }

    let focal = regs.xmm[0].as_mut_ptr().cast::<f32>();
    let Some(veh) = veh_opt else {
        // Getting out: the speed FOV eases back instead of snapping.
        let gap = rt
            .last_frame
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32());
        rt.physics.leave_vehicle(gap);
        let scale = rt.physics.fov_scale;
        LAST_FOV_SCALE.store(scale.to_bits(), Ordering::Relaxed);
        unsafe { scale_view(focal, scale) };
        rt.last_frame = (scale != 1.0).then_some(now);
        rt.last_game_ms = None;
        return;
    };
    let veh_ptr = veh.ptr;
    let veh_pose = veh.pose;

    let dt_wall = rt.last_frame.map_or(0.016, |prev| {
        now.saturating_duration_since(prev).as_secs_f32()
    });
    if rt.last_frame.is_none() || dt_wall >= 0.001 {
        rt.last_frame = Some(now);
    }

    let dt_game = step_game_dt(&mut rt.last_game_ms, game_ms, time_step);
    let effective_wall = if dt_game > 0.35 { 1.0 } else { dt_wall };
    let active = cfg.drivecam_active;

    unsafe {
        let read_v3 = |off: usize| -> Vec3 {
            let f = cam.add(off).cast::<f32>();
            Vec3::new(
                f.read_unaligned(),
                f.add(1).read_unaligned(),
                f.add(2).read_unaligned(),
            )
        };
        let right = read_v3(game::CAM_RIGHT_AT);
        let fwd = read_v3(game::CAM_FWD_AT);
        let up = read_v3(game::CAM_UP_AT);
        let pos = read_v3(game::CAM_POS_AT);
        if !right.is_finite() || !fwd.is_finite() || !up.is_finite() || !pos.is_finite() {
            return;
        }

        let zoom_x = cam.add(game::CAM_ZOOM_X_AT).cast::<f32>().read_unaligned();
        let aiming = veh.armed || (0.05..0.95).contains(&zoom_x);

        const LOOK_RECENT_MS: u32 = 2500;
        let looked_recently = game::look_input(base, cam).map(|l| {
            l.active || (l.last_ms != 0 && game_ms.wrapping_sub(l.last_ms) < LOOK_RECENT_MS)
        });

        rt.physics.set_bike_peek_scale(veh.bike_peek_scale);
        rt.physics.set_gearbox(veh.gearbox);
        rt.physics.set_phone(game::phone_active(base));
        rt.physics.set_director_weight(veh.director_weight);
        rt.physics.set_looked_recently(looked_recently);
        let off = rt.physics.step(
            veh_ptr,
            veh_pose,
            right,
            fwd,
            veh.class,
            aiming,
            active,
            dt_game,
            effective_wall,
            &cfg,
        );

        let scale = rt.physics.fov_scale;
        LAST_FOV_SCALE.store(scale.to_bits(), Ordering::Relaxed);
        scale_view(focal, scale);

        if cfg.trace_csv {
            if rt.trace_out.is_none()
                && let Ok(f) = File::create(&rt.trace_path)
            {
                let mut w = BufWriter::new(f);
                let _ = writeln!(
                    w,
                    "t_ms,dt_ms,wall_ms,active,veh_type,cam_ptr,sec_x,sec_y,step_dist,v_fwd,v_right,yaw_rate,a_fwd_g,a_right_g,a_up_g,bump_g,impact_kick,look_deg,blend,out_yaw,out_pitch,out_roll,sx,sy,sz,cam_fx,cam_fy,cam_fz,veh_fx,veh_fy,veh_fz,cam_rz,veh_rz,note"
                );
                rt.trace_out = Some(w);
                rt.trace_rows = 0;
            }
            let t = rt.physics.last_trace;
            let t_ms = now.saturating_duration_since(rt.start).as_secs_f64() * 1000.0;
            let rows = rt.trace_rows.wrapping_add(1);
            rt.trace_rows = rows;
            if let Some(w) = rt.trace_out.as_mut() {
                let _ = writeln!(
                    w,
                    "{t_ms:.1},{:.2},{:.2},{},{},{:#x},{},{},{:.4},{:.2},{:.2},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.2},{:.3},{:.3},{:.3},{:.3},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{}",
                    t.dt_ms,
                    t.wall_ms,
                    u8::from(active),
                    veh.veh_type,
                    cam as usize,
                    veh_pose.sector[0],
                    veh_pose.sector[1],
                    t.step_dist,
                    t.v_fwd,
                    t.v_right,
                    t.yaw_rate,
                    t.a_fwd_g,
                    t.a_right_g,
                    t.a_up_g,
                    t.bump_g,
                    t.impact_kick,
                    t.look_deg,
                    t.blend,
                    t.out_yaw_deg,
                    t.out_pitch_deg,
                    t.out_roll_deg,
                    t.shift_x,
                    t.shift_y,
                    t.shift_z,
                    fwd.x,
                    fwd.y,
                    fwd.z,
                    veh_pose.fwd.x,
                    veh_pose.fwd.y,
                    veh_pose.fwd.z,
                    right.z,
                    veh_pose.right.z,
                    t.note,
                );
                if rows.is_multiple_of(30) {
                    let _ = w.flush();
                }
            }
        } else if let Some(mut w) = rt.trace_out.take() {
            let _ = w.flush();
        }

        if cfg.debug_log
            && rt
                .last_log
                .is_none_or(|prev| now.saturating_duration_since(prev).as_secs_f32() >= 1.0)
        {
            rt.last_log = Some(now);
            let (pitch_deg, roll_deg) = off.map_or((0.0, 0.0), |o| {
                (o.pitch_rad.to_degrees(), o.roll_rad.to_degrees())
            });
            crate::log(&format!(
                "fp-drivecam: speed={:.1}m/s yaw={:+.1} pitch={:+.1} roll={:+.1} fov_scale={:.3}",
                rt.physics.last_speed_mps,
                rt.physics.last_yaw_deg,
                pitch_deg,
                roll_deg,
                rt.physics.fov_scale,
            ));
        }

        let Some(off) = off else {
            return;
        };

        if let Some((r2, f2, u2, p2)) = apply_offset(right, fwd, up, pos, off) {
            let write_v3 = |off: usize, v: Vec3| {
                let f = cam.add(off).cast::<f32>();
                f.write_unaligned(v.x);
                f.add(1).write_unaligned(v.y);
                f.add(2).write_unaligned(v.z);
            };
            write_v3(game::CAM_RIGHT_AT, r2);
            write_v3(game::CAM_FWD_AT, f2);
            write_v3(game::CAM_UP_AT, u2);
            write_v3(game::CAM_POS_AT, p2);
        }
    }
}

pub fn install(base: usize, inst: &mut Install, ini_path: PathBuf) -> bool {
    let trace_path = ini_path.with_file_name("fp-drivecam-trace.csv");
    {
        let mut pending = PENDING_SAVE.lock().unwrap_or_else(PoisonError::into_inner);
        pending.path = Some(ini_path.clone());
    }
    let watcher = ConfigWatcher::new(ini_path);
    let _ = RUNTIME.set(Mutex::new(Runtime {
        config: watcher,
        physics: DriveCamState::default(),
        eye: EyeOffsetState::default(),
        last_eye_frame: None,
        start: Instant::now(),
        last_frame: None,
        last_game_ms: None,
        last_entry_veh: 0,
        entry_recenter_until_ms: None,
        entry_turn: EntryTurn::default(),
        entry_turn_at: None,
        last_log: None,
        trace_path,
        trace_out: None,
        trace_rows: 0,
    }));
    entry_zoom::install(base, inst);
    let site = base + game::CAM_FINALIZE_CALL_SITE;
    let target = base + game::CAM_FINALIZE_CALL_TARGET;
    let ok = unsafe { inst.call_ex(site, target, Some(before_finalize), None, None, false) };
    if ok {
        TITLE_BASE.store(base, Ordering::Release);
        crate::log(&format!(
            "fp-drivecam: hooked camFirstPerson::Finalize at {site:#x} (v0.6.3)"
        ));
        let anchor = base + game::CAM_FP_ANCHOR_UPDATE_ORIG;
        let eye = unsafe {
            inst.entry_ex(
                anchor,
                &FP_ANCHOR_UPDATE_PROLOGUE,
                Some(before_fp_anchor_update),
                Some(after_fp_anchor_update),
                None,
            )
        };
        crate::log(&if eye {
            format!("fp-drivecam: 1P seat eye offset hook at {anchor:#x}")
        } else {
            format!("fp-drivecam: 1P seat eye offset hook failed at {anchor:#x}")
        });
    } else {
        crate::log(&format!(
            "fp-drivecam: call_ex failed at {site:#x} (different build?)"
        ));
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_press_replays_a_tap() {
        let t = Instant::now();
        let (h, pass, toggle) = view_step(Hold::Up, true, true, t);
        assert!(!pass && !toggle);
        let (h, pass, _) = view_step(h, false, false, t + Duration::from_millis(100));
        assert!(pass);
        let (h, pass, _) = view_step(h, false, false, t + Duration::from_millis(130));
        assert!(pass);
        let (h, pass, _) = view_step(h, false, false, t + Duration::from_millis(200));
        assert!(!pass);
        assert_eq!(h, Hold::Up);
    }

    #[test]
    fn long_press_toggles_once_and_never_reaches_the_game() {
        let t = Instant::now();
        let (mut h, _, _) = view_step(Hold::Up, true, true, t);
        let mut toggles = 0;
        for ms in (50..1500).step_by(50) {
            let (n, pass, toggle) = view_step(h, true, false, t + Duration::from_millis(ms));
            assert!(!pass);
            toggles += u32::from(toggle);
            h = n;
        }
        let (h, pass, _) = view_step(h, false, false, t + Duration::from_millis(1600));
        assert!(!pass && toggles == 1 && h == Hold::Up);
    }

    #[test]
    fn outside_a_vehicle_view_passes_straight_through() {
        let t = Instant::now();
        let (h, pass, _) = view_step(Hold::Up, true, false, t);
        assert!(pass);
        let (_, pass, toggle) = view_step(h, true, false, t + Duration::from_secs(2));
        assert!(pass && !toggle);
    }
}
