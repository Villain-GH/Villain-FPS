//! First-person driving camera dynamics by Stygia (fp-drivecam v0.6.3,
//! github.com/reqlay/fp-drivecam, MIT, Copyright (c) 2026 reqlay).
// Copyright (c) 2026 reqlay
// SPDX-License-Identifier: MIT

use super::config::{DriveCamConfig, EyeOffset, PeekSide};
use super::game::VehicleClass;

const GRAVITY: f32 = 9.81;
const MIN_DT: f32 = 0.001;
const MAX_DT: f32 = 0.10;
const RESET_GAP_SECS: f32 = 0.35;
const TELEPORT_DIST_M: f64 = 12.0;
const HIST_LEN: usize = 32;
const VEL_WINDOW_SECS: f64 = 0.11;
const ACCEL_WINDOW_SECS: f64 = 0.11;
const IMPACT_OMEGA: f32 = 14.0;
const LANDING_OMEGA: f32 = 20.0;
const STOP_REBOUND_OMEGA: f32 = 6.5;
const IMPACT_G_THRESH: f32 = 2.4;
const IMPACT_DV_THRESH: f32 = 3.0;
const IMPACT_G_SPAN: f32 = 3.0;
const IMPACT_ENV_TAU: f32 = 0.22;
const IMPACT_REAR_PITCH_SCALE: f32 = 0.65;
const LANDING_G_THRESH: f32 = 1.1;
const LANDING_DV_THRESH: f32 = 1.1;
const LANDING_G_SPAN: f32 = 1.8;
const IMPACT_LANDING_PITCH_SCALE: f32 = 0.65;
const QUAD_BODY_SCALE: f32 = 1.6;
// Head-on-neck pitch mode, about 1.9 Hz
const GEAR_OMEGA: f32 = 12.0;
const GEAR_REBOUND: f32 = 0.3;
const GEAR_MIN_DRIVE_G: f32 = 0.05;
const GEAR_MAX_DRIVE_G: f32 = 1.5;
const GEAR_MIN_THROTTLE: f32 = 0.05;
// The measured acceleration has caught up with the new gear by the end of the hold
const GEAR_HOLD_SECS: f32 = 0.25;
const GEAR_FADE_SECS: f32 = 0.3;
const GEAR_SHIFT_MAX_SECS: f32 = 2.0;
const SLOPE_REF_SECS: f32 = 0.5;
const SLOPE_REF_LANDED_SECS: f32 = 0.05;
// Times SLOPE_REF_SECS, this gives about the default steer_look_deg_per_rads
const VERTICAL_LOOK: f32 = 0.42;
const TURN_HOLD_SECS: f32 = 1.0;
const TURN_FADE_START: f32 = 0.15;
const TURN_FADE_FULL: f32 = 0.5;
const FOV_BASE_DEG: f32 = 43.0;
const FOV_GATE_SECS: f32 = 0.25;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }

    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Option<Self> {
        let l = self.len();
        (l.is_finite() && l > 1e-5).then(|| self.scale(1.0 / l))
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub right: Vec3,
    pub fwd: Vec3,
    pub up: Vec3,
    pub pos: [f64; 3],
    pub sector: [i16; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Gearbox {
    pub gear: i32,
    pub next: i32,
    pub first: i32,
    /// The gearbox holds it at 0 during a shift.
    pub throttle: f32,
    /// Engine angular velocity in rad/s.
    pub engine_speed: f32,
}

#[derive(Clone, Copy, Debug)]
struct GearShift {
    expect_g: f32,
    drive_g: f32,
    engine_speed: f32,
    secs: f32,
    engaged_secs: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TraceSample {
    pub dt_ms: f32,
    pub wall_ms: f32,
    pub step_dist: f32,
    pub v_fwd: f32,
    pub v_right: f32,
    pub yaw_rate: f32,
    pub a_fwd_g: f32,
    pub a_right_g: f32,
    pub a_up_g: f32,
    pub bump_g: f32,
    pub impact_kick: f32,
    pub look_deg: f32,
    pub blend: f32,
    pub out_yaw_deg: f32,
    pub out_pitch_deg: f32,
    pub out_roll_deg: f32,
    pub shift_x: f32,
    pub shift_y: f32,
    pub shift_z: f32,
    pub note: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CameraOffset {
    /// Positive right.
    pub yaw_rad: f32,
    /// Positive up.
    pub pitch_rad: f32,
    /// Positive right-ear down.
    pub roll_rad: f32,
    /// Local [right, forward, up] in metres.
    pub shift_local: Vec3,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spring1D {
    val: f32,
    vel: f32,
}

impl Spring1D {
    fn reset(&mut self) {
        self.val = 0.0;
        self.vel = 0.0;
    }

    fn set(&mut self, val: f32) {
        self.val = val;
        self.vel = 0.0;
    }

    fn step(&mut self, target: f32, smooth_time: f32, dt: f32) -> f32 {
        let omega = 2.0 / smooth_time.max(0.02);
        let delta = self.val - target;
        let temp = (self.vel + omega * delta) * dt;
        let decay = (-omega * dt).exp();
        self.vel = (self.vel - omega * temp) * decay;
        self.val = target + (delta + temp) * decay;
        if !self.val.is_finite() {
            self.reset();
        }
        self.val
    }
}

const EYE_SPRING_SECS: f32 = 0.09;
/// The same after getting in, so the view settles into the seat instead of popping there.
const EYE_ENTER_SPRING_SECS: f32 = 0.35;
const EYE_ENTER_SECS: f32 = 1.5;
/// Smoothing and end of the turn to the front after getting in.
const ENTRY_TURN_SPRING_SECS: f32 = 0.3;
const ENTRY_TURN_DONE_RAD: f32 = 0.01;

/// Turns the view to the front of a vehicle the player just got into.
#[derive(Clone, Copy, Debug, Default)]
pub struct EntryTurn {
    yaw: Spring1D,
    pitch: Spring1D,
    active: bool,
}

impl EntryTurn {
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// `yaw` and `pitch` are how far the view is off the front now, in radians. Returns how far
    /// off to put it this frame, or `None` to leave it alone. Only starts when `facing_away`.
    pub fn step(&mut self, yaw: f32, pitch: f32, facing_away: bool, dt: f32) -> Option<(f32, f32)> {
        use std::f32::consts::{PI, TAU};
        if !self.active {
            if !facing_away || !yaw.is_finite() || !pitch.is_finite() {
                return None;
            }
            self.yaw.set((yaw + PI).rem_euclid(TAU) - PI);
            self.pitch.set(pitch);
            self.active = true;
        }
        let dt = dt.clamp(MIN_DT, MAX_DT);
        let left = (
            self.yaw.step(0.0, ENTRY_TURN_SPRING_SECS, dt),
            self.pitch.step(0.0, ENTRY_TURN_SPRING_SECS, dt),
        );
        if left.0.abs().max(left.1.abs()) < ENTRY_TURN_DONE_RAD {
            self.stop();
            return Some((0.0, 0.0));
        }
        Some(left)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EyeOffsetState {
    fwd: Spring1D,
    up: Spring1D,
    side: Spring1D,
    /// Seconds left of the slower move into the seat after getting in.
    entering: f32,
}

impl EyeOffsetState {
    pub fn reset(&mut self) {
        self.fwd.reset();
        self.up.reset();
        self.side.reset();
        self.entering = EYE_ENTER_SECS;
    }

    /// Returns the most recently stepped seat offset.
    pub fn current(&self) -> EyeOffset {
        EyeOffset {
            fwd: self.fwd.val,
            up: self.up.val,
            side: self.side.val,
        }
    }

    /// Advances the seat eye offset for one frame, snapping only after a gap in the camera.
    pub fn step(&mut self, base: EyeOffset, keep: f32, dt_wall: f32) -> EyeOffset {
        if !base.is_finite() || !keep.is_finite() || !dt_wall.is_finite() {
            return self.current();
        }
        let keep = keep.clamp(0.0, 1.0);
        if dt_wall > RESET_GAP_SECS {
            self.fwd.set(base.fwd * keep);
            self.up.set(base.up * keep);
            self.side.set(base.side * keep);
            self.entering = 0.0;
            return self.current();
        }
        let dt_w = dt_wall.clamp(MIN_DT, MAX_DT);
        let secs = if self.entering > 0.0 {
            EYE_ENTER_SPRING_SECS
        } else {
            EYE_SPRING_SECS
        };
        self.entering = (self.entering - dt_w).max(0.0);
        self.fwd.step(base.fwd * keep, secs, dt_w);
        self.up.step(base.up * keep, secs, dt_w);
        self.side.step(base.side * keep, secs, dt_w);
        self.current()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ImpulseSpring1D {
    val: f32,
    vel: f32,
}

impl ImpulseSpring1D {
    fn reset(&mut self) {
        self.val = 0.0;
        self.vel = 0.0;
    }

    fn damping_ratio(rebound: f32) -> f32 {
        (1.0 - 0.65 * rebound.clamp(0.0, 1.0).sqrt()).clamp(0.35, 1.0)
    }

    fn kick(&mut self, peak_delta: f32, rebound: f32) {
        self.kick_omega(peak_delta, rebound, IMPACT_OMEGA);
    }

    fn kick_omega(&mut self, peak_delta: f32, rebound: f32, omega: f32) {
        if !peak_delta.is_finite() || peak_delta.abs() < 1e-6 {
            return;
        }
        let zeta = Self::damping_ratio(rebound);
        let gain = if zeta >= 0.999 {
            std::f32::consts::E
        } else {
            let s = (1.0 - zeta * zeta).sqrt();
            (zeta * zeta.acos() / s).exp()
        };
        self.vel += peak_delta * omega * gain;
    }

    fn step(&mut self, rebound: f32, dt: f32) -> f32 {
        self.step_omega(rebound, IMPACT_OMEGA, dt)
    }

    fn step_omega(&mut self, rebound: f32, omega: f32, dt: f32) -> f32 {
        let zeta = Self::damping_ratio(rebound);
        if zeta >= 0.999 {
            let decay = (-omega * dt).exp();
            let a = self.val;
            let b = self.vel + omega * a;
            self.val = (a + b * dt) * decay;
            self.vel = (self.vel - omega * b * dt) * decay;
        } else {
            let s = (1.0 - zeta * zeta).sqrt();
            let wd = omega * s;
            let decay = (-zeta * omega * dt).exp();
            let (sin_t, cos_t) = (wd * dt).sin_cos();
            let a = self.val;
            let b = (self.vel + zeta * omega * a) / wd;
            self.val = decay * (a * cos_t + b * sin_t);
            self.vel =
                decay * ((b * wd - a * zeta * omega) * cos_t - (a * wd + b * zeta * omega) * sin_t);
        }
        if !self.val.is_finite()
            || !self.vel.is_finite()
            || (self.val.abs() < 1e-5 && self.vel.abs() < 1e-4)
        {
            self.reset();
        }
        self.val
    }
}

fn impact_envelope_delta(env: &mut f32, desired: f32, dt: f32) -> f32 {
    *env *= (-dt / IMPACT_ENV_TAU).exp();
    if env.abs() < 1e-4 {
        *env = 0.0;
    }
    if desired.abs() < 1e-4 {
        return 0.0;
    }
    if desired * *env <= 0.0 {
        *env = desired;
        desired
    } else if desired.abs() > env.abs() {
        let delta = desired - *env;
        *env = desired;
        delta
    } else {
        0.0
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Returns 1 while the look should follow the horizon, easing to 0 between 60 and 70 deg of tilt.
fn horizon_weight(up_z: f32) -> f32 {
    smoothstep(0.342, 0.5, up_z)
}

/// Subtracts expected centripetal acceleration only when it aligns with raw,
/// clamping at zero so opposite-sign yaw or pitch lag does not add phantom acceleration.
fn remove_centripetal(raw: f32, expected: f32) -> f32 {
    if raw * expected <= 0.0 {
        raw
    } else if raw > 0.0 {
        (raw - expected).max(0.0)
    } else {
        (raw - expected).min(0.0)
    }
}

pub fn bike_peek_scale_from_chassis_width(half_w: f32) -> f32 {
    let t = ((half_w - 0.23) / (0.33 - 0.23)).clamp(0.0, 1.0);
    (0.55 + 0.45 * t).clamp(0.55, 1.00)
}

#[derive(Clone, Copy, Debug, Default)]
struct HistSample {
    t: f64,
    pos: [f64; 3],
    vel: Vec3,
}

pub struct DriveCamState {
    veh_ptr: u64,
    sim_time: f64,
    prev_pose: Option<Pose>,
    hist: [HistSample; HIST_LEN],
    hist_head: usize,
    hist_count: usize,
    vel_init: bool,
    vel_filt: Vec3,
    accel_filt: Vec3,
    up_accel_lp: f32,
    yaw_rate_filt: f32,
    pitch_rate_filt: f32,
    roll_rate_filt: f32,
    impact_env_fwd: f32,
    impact_env_lat: f32,
    impact_env_up: f32,
    brake_peak_g: f32,
    stop_rebound: ImpulseSpring1D,
    impact_pitch: ImpulseSpring1D,
    impact_roll: ImpulseSpring1D,
    impact_shift_x: ImpulseSpring1D,
    impact_shift_y: ImpulseSpring1D,
    impact_shift_z: ImpulseSpring1D,
    yaw: Spring1D,
    pitch: Spring1D,
    bike_horizon: Spring1D,
    bike_roll: Spring1D,
    pull_look: Spring1D,
    lean_sx: Spring1D,
    lean_sz: Spring1D,
    bike_peek_sy: Spring1D,
    lean_roll: Spring1D,
    bike_peek_side: f32,
    bike_peek_scale: f32,
    ground_pitch_deg: Option<f32>,
    slope_ref_deg: Option<f32>,
    turn_held: f32,
    roll: Spring1D,
    shift_x: Spring1D,
    shift_y: Spring1D,
    shift_z: Spring1D,
    blend: Spring1D,
    level_blend: Spring1D,
    speed_fov: Spring1D,
    accel_fov: Spring1D,
    fov_gate: Spring1D,
    phone: bool,
    director_weight: f32,
    looked_recently: Option<bool>,
    gearbox: Option<Gearbox>,
    prev_gearbox: Option<Gearbox>,
    gear_shift: Option<GearShift>,
    gear_shown: Spring1D,
    gear_neck: ImpulseSpring1D,
    pub fov_scale: f32,
    pub eye_keep: f32,
    pub last_speed_mps: f32,
    pub last_slip_deg: f32,
    pub last_yaw_deg: f32,
    last_offset: Option<CameraOffset>,
    pub last_trace: TraceSample,
}

impl Default for DriveCamState {
    fn default() -> Self {
        Self {
            veh_ptr: 0,
            sim_time: 0.0,
            prev_pose: None,
            hist: [HistSample::default(); HIST_LEN],
            hist_head: 0,
            hist_count: 0,
            vel_init: false,
            vel_filt: Vec3::default(),
            accel_filt: Vec3::default(),
            up_accel_lp: 0.0,
            yaw_rate_filt: 0.0,
            pitch_rate_filt: 0.0,
            roll_rate_filt: 0.0,
            impact_env_fwd: 0.0,
            impact_env_lat: 0.0,
            impact_env_up: 0.0,
            brake_peak_g: 0.0,
            stop_rebound: ImpulseSpring1D::default(),
            impact_pitch: ImpulseSpring1D::default(),
            impact_roll: ImpulseSpring1D::default(),
            impact_shift_x: ImpulseSpring1D::default(),
            impact_shift_y: ImpulseSpring1D::default(),
            impact_shift_z: ImpulseSpring1D::default(),
            yaw: Spring1D::default(),
            pitch: Spring1D::default(),
            bike_horizon: Spring1D::default(),
            bike_roll: Spring1D::default(),
            pull_look: Spring1D::default(),
            lean_sx: Spring1D::default(),
            lean_sz: Spring1D::default(),
            bike_peek_sy: Spring1D::default(),
            lean_roll: Spring1D::default(),
            bike_peek_side: -1.0,
            bike_peek_scale: 1.0,
            ground_pitch_deg: None,
            slope_ref_deg: None,
            turn_held: 0.0,
            roll: Spring1D::default(),
            shift_x: Spring1D::default(),
            shift_y: Spring1D::default(),
            shift_z: Spring1D::default(),
            blend: Spring1D::default(),
            level_blend: Spring1D::default(),
            speed_fov: Spring1D::default(),
            accel_fov: Spring1D::default(),
            fov_gate: Spring1D::default(),
            phone: false,
            director_weight: 1.0,
            looked_recently: None,
            gearbox: None,
            prev_gearbox: None,
            gear_shift: None,
            gear_shown: Spring1D::default(),
            gear_neck: ImpulseSpring1D::default(),
            fov_scale: 1.0,
            eye_keep: 1.0,
            last_speed_mps: 0.0,
            last_slip_deg: 0.0,
            last_yaw_deg: 0.0,
            last_offset: None,
            last_trace: TraceSample::default(),
        }
    }
}

impl DriveCamState {
    pub fn set_bike_peek_scale(&mut self, scale: f32) {
        self.bike_peek_scale = if scale.is_finite() {
            scale.clamp(0.55, 1.00)
        } else {
            1.0
        };
    }

    pub fn set_gearbox(&mut self, gearbox: Option<Gearbox>) {
        self.gearbox = gearbox;
    }

    pub fn set_phone(&mut self, phone: bool) {
        self.phone = phone;
    }

    pub fn set_director_weight(&mut self, weight: f32) {
        self.director_weight = if weight.is_finite() {
            weight.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }

    pub fn set_looked_recently(&mut self, looked: Option<bool>) {
        self.looked_recently = looked;
    }

    fn gear_lead_g(
        &mut self,
        a_fwd_g: f32,
        drive_g: f32,
        contact: f32,
        dt: f32,
        cfg: &DriveCamConfig,
    ) -> f32 {
        let shown_g = self.gear_shown.step(a_fwd_g, cfg.gforce_smooth_secs, dt);
        let now = self
            .gearbox
            .filter(|_| cfg.shift_jolt_enabled && contact > 0.0);
        let prev = std::mem::replace(&mut self.prev_gearbox, now);

        if let (Some(p), Some(g)) = (prev, now) {
            let was_shifting = p.gear != p.next;
            let shifting = g.gear != g.next;
            if shifting && !was_shifting {
                let forward = g.gear.min(g.next) >= g.first;
                if forward && p.throttle > GEAR_MIN_THROTTLE && drive_g > GEAR_MIN_DRIVE_G {
                    if self.gear_shift.is_none() {
                        self.gear_neck = ImpulseSpring1D {
                            val: shown_g,
                            vel: 0.0,
                        };
                    }
                    self.gear_shift = Some(GearShift {
                        expect_g: a_fwd_g - drive_g,
                        drive_g,
                        engine_speed: p.engine_speed,
                        secs: 0.0,
                        engaged_secs: None,
                    });
                }
            } else if was_shifting
                && !shifting
                && let Some(s) = self.gear_shift.as_mut()
                && s.engaged_secs.is_none()
            {
                s.engaged_secs = Some(0.0);
                if g.throttle > GEAR_MIN_THROTTLE && s.engine_speed > 1.0 {
                    // Engine speed falls by the ratio step as the new gear engages, and wheel torque with it
                    let ratio = (g.engine_speed / s.engine_speed).clamp(0.4, 1.6);
                    s.expect_g += s.drive_g * ratio;
                }
            }
        }

        let Some(s) = self.gear_shift.as_mut() else {
            return 0.0;
        };
        s.secs += dt;
        if now.is_none() || s.secs > GEAR_SHIFT_MAX_SECS {
            // Hands the head back to the measured motion through the fade rather than at once
            s.expect_g = shown_g;
            s.engaged_secs.get_or_insert(GEAR_HOLD_SECS);
        }
        if let Some(e) = s.engaged_secs.as_mut() {
            *e += dt;
        }
        let hold = 1.0
            - s.engaged_secs.map_or(0.0, |e| {
                smoothstep(GEAR_HOLD_SECS, GEAR_HOLD_SECS + GEAR_FADE_SECS, e)
            });
        let target_g = s.expect_g * hold + shown_g * (1.0 - hold);
        let neck = &mut self.gear_neck;
        neck.val -= target_g;
        neck.step_omega(GEAR_REBOUND, GEAR_OMEGA, dt);
        neck.val += target_g;
        let lead_g = neck.val - shown_g;
        let settled = hold <= 0.0 && lead_g.abs() < 0.01;
        if settled || s.secs > 2.0 * GEAR_SHIFT_MAX_SECS {
            self.gear_shift = None;
            return 0.0;
        }
        lead_g
    }

    pub fn reset(&mut self) {
        self.veh_ptr = 0;
        self.sim_time = 0.0;
        self.prev_pose = None;
        self.hist_head = 0;
        self.hist_count = 0;
        self.vel_init = false;
        self.vel_filt = Vec3::default();
        self.accel_filt = Vec3::default();
        self.up_accel_lp = 0.0;
        self.yaw_rate_filt = 0.0;
        self.pitch_rate_filt = 0.0;
        self.roll_rate_filt = 0.0;
        self.impact_env_fwd = 0.0;
        self.impact_env_lat = 0.0;
        self.impact_env_up = 0.0;
        self.brake_peak_g = 0.0;
        self.stop_rebound.reset();
        self.impact_pitch.reset();
        self.impact_roll.reset();
        self.impact_shift_x.reset();
        self.impact_shift_y.reset();
        self.impact_shift_z.reset();
        self.yaw.reset();
        self.pitch.reset();
        self.bike_horizon.reset();
        self.bike_roll.reset();
        self.pull_look.reset();
        self.lean_sx.reset();
        self.lean_sz.reset();
        self.bike_peek_sy.reset();
        self.lean_roll.reset();
        self.bike_peek_side = -1.0;
        self.ground_pitch_deg = None;
        self.slope_ref_deg = None;
        self.turn_held = 0.0;
        self.roll.reset();
        self.shift_x.reset();
        self.shift_y.reset();
        self.shift_z.reset();
        self.blend.reset();
        self.level_blend.reset();
        self.speed_fov.reset();
        self.accel_fov.reset();
        self.fov_gate.reset();
        self.prev_gearbox = None;
        self.gear_shift = None;
        self.gear_shown.reset();
        self.gear_neck.reset();
        self.fov_scale = 1.0;
        self.eye_keep = 1.0;
        self.last_speed_mps = 0.0;
        self.last_slip_deg = 0.0;
        self.last_yaw_deg = 0.0;
        self.last_offset = None;
    }

    /// Resets everything but the widened view, which eases back over the following calls.
    pub fn leave_vehicle(&mut self, gap_secs: Option<f32>) {
        let (speed_fov, accel_fov, mut fov_gate) = (self.speed_fov, self.accel_fov, self.fov_gate);
        self.reset();
        let Some(dt) = gap_secs.filter(|&gap| gap <= RESET_GAP_SECS) else {
            return;
        };
        if fov_gate.step(0.0, FOV_GATE_SECS, dt.clamp(MIN_DT, MAX_DT)) > 1e-3 {
            self.fov_scale = fov_tan_scale((speed_fov.val + accel_fov.val) * fov_gate.val.min(1.0));
            self.speed_fov = speed_fov;
            self.accel_fov = accel_fov;
            self.fov_gate = fov_gate;
        }
    }

    fn push_hist(&mut self, t: f64, pos: [f64; 3], vel: Vec3) {
        self.hist[self.hist_head] = HistSample { t, pos, vel };
        self.hist_head = (self.hist_head + 1) % HIST_LEN;
        if self.hist_count < HIST_LEN {
            self.hist_count += 1;
        }
    }

    fn sample_back(&self, now_t: f64, window_secs: f64) -> Option<HistSample> {
        if self.hist_count == 0 {
            return None;
        }
        let mut best = None;
        for age in 1..=self.hist_count {
            let idx = (self.hist_head + HIST_LEN - age) % HIST_LEN;
            let s = self.hist[idx];
            best = Some(s);
            if now_t - s.t >= window_secs {
                return Some(s);
            }
        }
        best
    }

    fn update_eye_keep(
        &mut self,
        class: VehicleClass,
        veh: Pose,
        cam_fwd: Vec3,
        aiming: bool,
        cfg: &DriveCamConfig,
    ) -> (f32, f32) {
        let horizontal_freelook =
            class.uses_horizontal_freelook() || self.looked_recently == Some(false);
        let look_angle_deg = if horizontal_freelook {
            let ch = (cam_fwd.x * cam_fwd.x + cam_fwd.y * cam_fwd.y).sqrt();
            let vh = (veh.fwd.x * veh.fwd.x + veh.fwd.y * veh.fwd.y).sqrt();
            if ch > 0.15 && vh > 0.15 {
                let dot =
                    ((cam_fwd.x * veh.fwd.x + cam_fwd.y * veh.fwd.y) / (ch * vh)).clamp(-1.0, 1.0);
                dot.acos().to_degrees()
            } else {
                cam_fwd.dot(veh.fwd).clamp(-1.0, 1.0).acos().to_degrees()
            }
        } else {
            cam_fwd.dot(veh.fwd).clamp(-1.0, 1.0).acos().to_degrees()
        };
        let freelook_keep = 1.0
            - smoothstep(
                cfg.freelook_fade_start_deg,
                cfg.freelook_fade_end_deg,
                look_angle_deg,
            );
        self.eye_keep = if aiming {
            0.0
        } else if class == VehicleClass::Motorbike {
            freelook_keep
        } else {
            1.0
        };
        (look_angle_deg, freelook_keep)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        veh_ptr: u64,
        veh: Pose,
        cam_right: Vec3,
        cam_fwd: Vec3,
        class: VehicleClass,
        aiming: bool,
        active: bool,
        dt_game: f32,
        dt_wall: f32,
        cfg: &DriveCamConfig,
    ) -> Option<CameraOffset> {
        if !cfg.enabled || !dt_wall.is_finite() || dt_wall > RESET_GAP_SECS || !dt_game.is_finite()
        {
            self.reset();
            self.last_trace = TraceSample {
                dt_ms: dt_game * 1000.0,
                wall_ms: dt_wall * 1000.0,
                note: "reset_gap",
                ..Default::default()
            };
            return None;
        }
        if dt_game < MIN_DT {
            self.last_trace.dt_ms = dt_game * 1000.0;
            self.last_trace.wall_ms = dt_wall * 1000.0;
            self.last_trace.note = "dup_tick";
            return self.current_offset();
        }
        let dt = dt_game.min(MAX_DT);
        let blend_dt = dt_wall.clamp(MIN_DT, MAX_DT);

        if self.veh_ptr != veh_ptr {
            self.reset();
            self.veh_ptr = veh_ptr;
            self.prev_pose = Some(veh);
            self.push_hist(0.0, veh.pos, Vec3::default());
            self.update_eye_keep(class, veh, cam_fwd, aiming, cfg);
            self.last_trace = TraceSample {
                dt_ms: dt_game * 1000.0,
                wall_ms: dt_wall * 1000.0,
                note: "new_veh",
                ..Default::default()
            };
            return None;
        }
        let Some(prev) = self.prev_pose else {
            self.prev_pose = Some(veh);
            self.push_hist(self.sim_time, veh.pos, Vec3::default());
            self.update_eye_keep(class, veh, cam_fwd, aiming, cfg);
            self.last_trace = TraceSample {
                dt_ms: dt_game * 1000.0,
                wall_ms: dt_wall * 1000.0,
                note: "init",
                ..Default::default()
            };
            return None;
        };

        let dx = veh.pos[0] - prev.pos[0];
        let dy = veh.pos[1] - prev.pos[1];
        let dz = veh.pos[2] - prev.pos[2];
        let step_dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if !step_dist.is_finite() || step_dist > TELEPORT_DIST_M {
            self.reset();
            self.veh_ptr = veh_ptr;
            self.prev_pose = Some(veh);
            self.push_hist(0.0, veh.pos, Vec3::default());
            self.update_eye_keep(class, veh, cam_fwd, aiming, cfg);
            self.last_trace = TraceSample {
                dt_ms: dt_game * 1000.0,
                wall_ms: dt_wall * 1000.0,
                step_dist: step_dist as f32,
                note: "teleport",
                ..Default::default()
            };
            return None;
        }

        self.sim_time += dt as f64;
        let now_t = self.sim_time;

        let vel_world = if let Some(past) = self.sample_back(now_t, VEL_WINDOW_SECS) {
            let span = (now_t - past.t).max(dt as f64);
            Vec3::new(
                ((veh.pos[0] - past.pos[0]) / span) as f32,
                ((veh.pos[1] - past.pos[1]) / span) as f32,
                ((veh.pos[2] - past.pos[2]) / span) as f32,
            )
        } else {
            Vec3::new(
                (dx / dt as f64) as f32,
                (dy / dt as f64) as f32,
                (dz / dt as f64) as f32,
            )
        };
        let vel_alpha = 1.0 - (-dt / 0.045).exp();
        if !self.vel_init {
            self.vel_filt = vel_world;
            self.vel_init = true;
            for age in 1..=self.hist_count {
                let idx = (self.hist_head + HIST_LEN - age) % HIST_LEN;
                self.hist[idx].vel = vel_world;
            }
        } else {
            self.vel_filt = self
                .vel_filt
                .add(vel_world.sub(self.vel_filt).scale(vel_alpha));
        }

        let (win_accel, win_dv_fwd, win_dv_right, win_dv_up, win_span) =
            if let Some(past) = self.sample_back(now_t, ACCEL_WINDOW_SECS) {
                let span = (now_t - past.t) as f32;
                if span >= 0.06 {
                    let dv = self.vel_filt.sub(past.vel);
                    (
                        dv.scale(1.0 / span),
                        dv.dot(veh.fwd),
                        dv.dot(veh.right),
                        dv.dot(veh.up),
                        span,
                    )
                } else {
                    (Vec3::default(), 0.0, 0.0, 0.0, 0.0)
                }
            } else {
                (Vec3::default(), 0.0, 0.0, 0.0, 0.0)
            };
        self.push_hist(now_t, veh.pos, self.vel_filt);

        let acc_alpha = 1.0 - (-dt / 0.065).exp();
        self.accel_filt = self
            .accel_filt
            .add(win_accel.sub(self.accel_filt).scale(acc_alpha));

        let prev_pitch_rate = self.pitch_rate_filt;
        let dfwd = veh.fwd.sub(prev.fwd);
        let dright = veh.right.sub(prev.right);
        let yaw_rate_raw = (dfwd.dot(prev.right) / dt).clamp(-4.0, 4.0);
        let pitch_rate_raw = (dfwd.dot(prev.up) / dt).clamp(-4.0, 4.0);
        let roll_rate_raw = (-dright.dot(prev.up) / dt).clamp(-4.0, 4.0);
        let yr_alpha = 1.0 - (-dt / 0.075).exp();
        self.yaw_rate_filt += (yaw_rate_raw - self.yaw_rate_filt) * yr_alpha;
        self.pitch_rate_filt += (pitch_rate_raw - self.pitch_rate_filt) * yr_alpha;
        self.roll_rate_filt += (roll_rate_raw - self.roll_rate_filt) * yr_alpha;

        self.prev_pose = Some(veh);

        let v_right = self.vel_filt.dot(veh.right);
        let v_fwd = self.vel_filt.dot(veh.fwd);
        let planar_speed = (v_right * v_right + v_fwd * v_fwd).sqrt();

        let a_right_g = (self.accel_filt.dot(veh.right) / GRAVITY).clamp(-2.5, 2.5);
        let a_fwd_g = (self.accel_filt.dot(veh.fwd) / GRAVITY).clamp(-3.0, 2.5);
        let a_up_g = (self.accel_filt.dot(veh.up) / GRAVITY).clamp(-2.5, 2.5);

        let lp_alpha = 1.0 - (-dt / 0.25).exp();
        self.up_accel_lp += (a_up_g - self.up_accel_lp) * lp_alpha;
        let bump_g = a_up_g - self.up_accel_lp;

        let is_two_wheeler = class.is_two_wheeler();
        let is_open_bars = class.is_open_bars();
        let is_watercraft = class.is_watercraft();
        let is_aircraft = class.is_aircraft();

        let centripetal = v_fwd * self.yaw_rate_filt;
        let win_fwd_g = win_accel.dot(veh.fwd) / GRAVITY;
        let win_right_g = remove_centripetal(win_accel.dot(veh.right), centripetal) / GRAVITY;
        let impact_dv_right = remove_centripetal(win_dv_right, centripetal * win_span);
        let (desired_fwd_str, desired_lat_str) = if class == VehicleClass::Plane
            && planar_speed >= 25.0
        {
            // High-speed aerodynamic rolls/turns trip 2D lateral impact gates; planes in flight only take frontal crash kicks
            if win_fwd_g < -IMPACT_G_THRESH && win_dv_fwd < -IMPACT_DV_THRESH {
                let strength = ((-win_fwd_g - IMPACT_G_THRESH) / IMPACT_G_SPAN).clamp(0.0, 1.0);
                (-strength, 0.0)
            } else {
                (0.0, 0.0)
            }
        } else {
            let win_planar_g = win_fwd_g.hypot(win_right_g);
            let win_planar_dv = win_dv_fwd.hypot(impact_dv_right);
            if win_planar_g > IMPACT_G_THRESH && win_planar_dv > IMPACT_DV_THRESH {
                let strength = ((win_planar_g - IMPACT_G_THRESH) / IMPACT_G_SPAN).clamp(0.0, 1.0);
                let fwd_comp = (win_fwd_g / win_planar_g) * strength;
                let lat_comp = (win_right_g / win_planar_g) * strength;
                (fwd_comp, lat_comp)
            } else {
                (0.0, 0.0)
            }
        };
        let d_fwd = impact_envelope_delta(&mut self.impact_env_fwd, desired_fwd_str, dt);
        if d_fwd < 0.0 {
            let mag = -d_fwd;
            self.brake_peak_g = 0.0;
            self.impact_pitch
                .kick(-mag * cfg.impact_pitch_deg, cfg.impact_rebound);
            self.impact_shift_y
                .kick(mag * cfg.impact_front_shift_m, cfg.impact_rebound);
        } else if d_fwd > 0.0 {
            self.impact_pitch.kick(
                d_fwd * cfg.impact_pitch_deg * IMPACT_REAR_PITCH_SCALE,
                cfg.impact_rebound,
            );
            self.impact_shift_y
                .kick(-d_fwd * cfg.impact_rear_shift_m, cfg.impact_rebound);
        }
        let d_lat = impact_envelope_delta(&mut self.impact_env_lat, desired_lat_str, dt);
        if d_lat.abs() > 0.0 {
            self.impact_shift_x
                .kick(-d_lat * cfg.impact_side_shift_m, cfg.impact_rebound);
            self.impact_roll
                .kick(-d_lat * cfg.impact_side_roll_deg, cfg.impact_rebound);
        }
        let upright = smoothstep(0.0, 0.30, veh.up.z);
        let has_stop_rebound = matches!(
            class,
            VehicleClass::Car | VehicleClass::Motorbike | VehicleClass::Quad
        );
        if has_stop_rebound && cfg.brake_stop_rebound > 0.0 && self.impact_env_fwd.abs() < 0.05 {
            if v_fwd < -0.5 {
                self.brake_peak_g = 0.0;
            } else if a_fwd_g > -0.25 {
                self.brake_peak_g *= (-dt / 0.45).exp();
            }
            if v_fwd > 1.2 && a_fwd_g < -0.25 && a_fwd_g > -2.8 {
                self.brake_peak_g = self.brake_peak_g.max(-a_fwd_g);
            } else if (-0.3..0.6).contains(&v_fwd) && win_fwd_g > -0.35 && self.brake_peak_g > 0.45
            {
                let stop_str = ((self.brake_peak_g - 0.45) / 0.65).clamp(0.0, 1.0)
                    * cfg.brake_stop_rebound
                    * upright;
                self.brake_peak_g = 0.0;
                if stop_str > 0.0 {
                    self.stop_rebound
                        .kick_omega(stop_str, 0.20, STOP_REBOUND_OMEGA);
                }
            }
        } else {
            self.brake_peak_g = 0.0;
        }
        let stop_reb = self.stop_rebound.step_omega(0.20, STOP_REBOUND_OMEGA, dt);
        let stop_pitch_deg = stop_reb * 3.4;
        let stop_sy = -stop_reb * cfg.max_pos_offset_m * 0.85;
        let vert_centripetal = v_fwd * prev_pitch_rate;
        let win_up_g = remove_centripetal(win_accel.dot(veh.up), vert_centripetal) / GRAVITY;
        let win_dv_up_c = remove_centripetal(win_dv_up, vert_centripetal * win_span);
        let (land_g_thresh, land_dv_thresh, allow_landing) = match class {
            VehicleClass::Plane => (2.0, 2.0, planar_speed < 55.0 && prev_pitch_rate <= 0.15),
            VehicleClass::Helicopter => (1.8, 1.8, true),
            _ => (LANDING_G_THRESH, LANDING_DV_THRESH, true),
        };
        let desired_up_str = if allow_landing
            && upright > 0.0
            && win_up_g > land_g_thresh
            && win_dv_up_c > land_dv_thresh
        {
            ((win_up_g - land_g_thresh) / LANDING_G_SPAN).clamp(0.0, 1.0) * upright
        } else {
            0.0
        };
        let d_up = impact_envelope_delta(&mut self.impact_env_up, desired_up_str, dt);
        if d_up > 0.0 {
            self.impact_shift_z.kick_omega(
                -d_up * cfg.impact_vertical_shift_m,
                cfg.impact_rebound,
                LANDING_OMEGA,
            );
            self.impact_pitch.kick(
                -d_up * cfg.impact_pitch_deg * IMPACT_LANDING_PITCH_SCALE,
                cfg.impact_rebound,
            );
        }
        let imp_pitch_deg = self.impact_pitch.step(cfg.impact_rebound, dt);
        let imp_roll_deg = self.impact_roll.step(cfg.impact_rebound, dt);
        let imp_sx = self.impact_shift_x.step(cfg.impact_rebound, dt);
        let imp_sy = self.impact_shift_y.step(cfg.impact_rebound, dt);
        let imp_sz = self
            .impact_shift_z
            .step_omega(cfg.impact_rebound, LANDING_OMEGA, dt);

        let speed_weight = smoothstep(cfg.min_speed_mps, cfg.full_speed_mps, v_fwd);
        let slip_rad = if v_fwd > 1.0 {
            v_right.atan2(v_fwd).clamp(-1.05, 1.05)
        } else {
            0.0
        };
        let slip_deg = slip_rad.to_degrees();

        // Yaw rate shrinks when leaning and heading rate grows in a wheelie; the nose's sideways speed does neither
        let nose_rate = (self.yaw_rate_filt * veh.up.z - self.pitch_rate_filt * veh.right.z)
            / (1.0 - veh.fwd.z * veh.fwd.z).max(0.1).sqrt();
        let turn_rate =
            self.yaw_rate_filt + (nose_rate - self.yaw_rate_filt) * horizon_weight(veh.up.z);
        let raw_steer_yaw = turn_rate * cfg.steer_look_deg_per_rads * speed_weight;
        let target_yaw_deg = if is_watercraft {
            // Boats skid stern-out in normal turns; look into the turn rather than back toward stern slip
            raw_steer_yaw.clamp(-cfg.max_yaw_deg, cfg.max_yaw_deg)
        } else if class == VehicleClass::Plane {
            let bank_upright = smoothstep(-0.30, 0.05, veh.up.z);
            let bank_yaw = (-veh.right.z) * 8.0 * bank_upright * speed_weight;
            let rudder_yaw = turn_rate * 10.0 * speed_weight;
            ((bank_yaw + rudder_yaw) * cfg.aircraft_look_strength)
                .clamp(-cfg.max_yaw_deg, cfg.max_yaw_deg)
        } else if class == VehicleClass::Helicopter {
            let heli_speed = smoothstep(2.0, 10.0, planar_speed);
            let heli_bank_speed = smoothstep(4.0, 14.0, planar_speed);
            let turn_yaw = turn_rate * cfg.steer_look_deg_per_rads * heli_speed;
            let bank_yaw = (-veh.right.z) * 5.0 * upright * heli_bank_speed;
            ((turn_yaw + bank_yaw) * cfg.aircraft_look_strength)
                .clamp(-cfg.max_yaw_deg, cfg.max_yaw_deg)
        } else {
            let drift_yaw_deg = slip_deg * cfg.drift_look_strength * speed_weight;
            let drift_override = smoothstep(3.0, 10.0, slip_deg.abs());
            let steer_yaw_deg = if raw_steer_yaw * drift_yaw_deg < 0.0 {
                raw_steer_yaw * (1.0 - drift_override)
            } else {
                raw_steer_yaw * (1.0 - 0.5 * drift_override)
            };
            (drift_yaw_deg + steer_yaw_deg).clamp(-cfg.max_yaw_deg, cfg.max_yaw_deg)
        };

        let body_scale = if class == VehicleClass::Quad {
            QUAD_BODY_SCALE
        } else {
            1.0
        };
        let wheels_loaded = smoothstep(0.25, 0.65, self.accel_filt.z / GRAVITY + 1.0);
        let crashing = self.impact_env_fwd.abs() > 0.05;
        let contact = if crashing || self.impact_env_lat.abs() > 0.05 {
            0.0
        } else {
            wheels_loaded * upright
        };
        // The engine also carries the climb, which measured acceleration leaves out; downhill coasting is the reverse
        // Travel slope rather than body pitch, so a wheelie does not count as a climb
        let speed_3d = self.vel_filt.len();
        let climb = if speed_3d > 0.5 && v_fwd > 0.5 {
            self.vel_filt.z / speed_3d
        } else {
            veh.fwd.z
        };
        let drive_g = (a_fwd_g + climb).clamp(0.0, GEAR_MAX_DRIVE_G) * contact;
        let gear_lead = self.gear_lead_g(a_fwd_g, drive_g, contact, dt, cfg)
            * cfg.shift_jolt_scale
            * body_scale;
        let gear_pitch_deg = gear_lead * cfg.brake_accel_pitch_deg_per_g;
        let gear_sy = -gear_lead * cfg.brake_accel_shift_m_per_g;
        // Held through the moment between two flicks when the turn rate passes zero
        let turn = turn_rate.abs();
        self.turn_held = turn
            .max(self.turn_held + (turn - self.turn_held) * (1.0 - (-dt / TURN_HOLD_SECS).exp()));
        let vertical_look_deg =
            if !cfg.vertical_look_enabled || is_watercraft || is_aircraft || v_fwd <= 1.0 {
                self.slope_ref_deg = None;
                0.0
            } else {
                let slope_deg = climb.clamp(-0.98, 0.98).asin().to_degrees();
                // Touchdown levels the travel slope at once, which would otherwise look like a dip
                let ref_secs = if self.impact_env_up > 0.05 {
                    SLOPE_REF_LANDED_SECS
                } else {
                    SLOPE_REF_SECS
                };
                let slope_ref = self.slope_ref_deg.get_or_insert(slope_deg);
                *slope_ref += (slope_deg - *slope_ref) * (1.0 - (-dt / ref_secs).exp());
                let clear = if crashing || self.impact_env_lat.abs() > 0.05 {
                    0.0
                } else {
                    upright
                };
                let straight = 1.0 - smoothstep(TURN_FADE_START, TURN_FADE_FULL, self.turn_held);
                (slope_deg - *slope_ref)
                    * VERTICAL_LOOK
                    * cfg.vertical_look_scale
                    * speed_weight
                    * clear
                    * straight
            };
        let eff_fwd_g = if is_aircraft {
            (a_fwd_g + veh.fwd.z).clamp(-2.5, 2.5)
        } else {
            a_fwd_g
        };
        let eff_right_g = if is_aircraft {
            (a_right_g + veh.right.z).clamp(-2.0, 2.0)
        } else {
            a_right_g
        };
        let veh_pitch_deg = veh.fwd.z.clamp(-0.98, 0.98).asin().to_degrees();
        let terrain_pitch_deg = if is_two_wheeler || is_watercraft || is_aircraft {
            0.0
        } else {
            veh_pitch_deg * cfg.terrain_pitch_scale
        };
        let g_pitch_deg = eff_fwd_g * cfg.brake_accel_pitch_deg_per_g * body_scale;
        let max_pitch = cfg.max_pitch_deg * body_scale;
        let target_pitch_deg =
            (g_pitch_deg + terrain_pitch_deg + stop_pitch_deg + vertical_look_deg)
                .clamp(-max_pitch, max_pitch);

        let (
            target_bike_horizon,
            target_bike_roll,
            target_lean_roll,
            target_lean_sx,
            target_peek_sy,
            target_lean_sz,
        ) = if is_open_bars {
            if is_two_wheeler {
                let speed_3d = self.vel_filt.len();
                let travel_align = smoothstep(
                    0.3,
                    0.7,
                    v_fwd.abs() / (v_fwd.abs() + v_right.abs()).max(1e-3),
                );
                // Multiply by v_fwd.signum() so rolling backwards down a hill still cancels the slope
                let travel_pitch_deg = if speed_3d > 0.5 && v_fwd.abs() > 0.5 {
                    ((self.vel_filt.z / speed_3d) * v_fwd.signum())
                        .clamp(-0.98, 0.98)
                        .asin()
                        .to_degrees()
                        .clamp(-25.0, 25.0)
                } else {
                    0.0
                };
                // Subtract travel slope while grounded so steady hill climbs do not read as wheelies;
                // world-vertical proper load stays ~1 g even during steep wheelies and drops to ~0 g in jumps
                let grounded = smoothstep(0.25, 0.65, self.accel_filt.z / GRAVITY + 1.0);
                let slope_weight = smoothstep(1.5, 4.0, v_fwd.abs()) * travel_align * grounded;
                // Below riding speed the last known ground slope replaces travel slope, so a bike parked on a hill is not a wheelie
                // The slope follows the bike's own pitch only while it is stopped and steady, which excludes wheelie launches
                let parked = (1.0 - smoothstep(0.3, 1.0, planar_speed))
                    * grounded
                    * (1.0 - smoothstep(0.10, 0.25, self.pitch_rate_filt.abs()));
                let ground_alpha = 1.0 - (-dt / 0.3).exp();
                let mut ground_pitch_deg = self.ground_pitch_deg.unwrap_or(veh_pitch_deg);
                ground_pitch_deg +=
                    (travel_pitch_deg - ground_pitch_deg) * ground_alpha * slope_weight;
                ground_pitch_deg += (veh_pitch_deg - ground_pitch_deg) * ground_alpha * parked;
                self.ground_pitch_deg = Some(ground_pitch_deg);
                let rel_pitch_deg = veh_pitch_deg
                    - travel_pitch_deg * slope_weight
                    - ground_pitch_deg * (grounded - slope_weight);

                let excess = (rel_pitch_deg.abs() - cfg.bike_horizon_deadzone_deg).max(0.0)
                    * rel_pitch_deg.signum();
                let level = if rel_pitch_deg >= 0.0 {
                    cfg.bike_wheelie_level
                } else {
                    cfg.bike_stoppie_level
                };
                let horizon = (-excess * level * upright)
                    .clamp(-cfg.bike_horizon_max_deg, cfg.bike_horizon_max_deg);

                let veh_lean_deg = (-veh.right.z).clamp(-0.98, 0.98).asin().to_degrees();
                let cam_roll_deg = (-cam_right.z).clamp(-0.98, 0.98).asin().to_degrees();
                let bike_roll = (-cam_roll_deg * cfg.bike_roll_level * upright)
                    .clamp(-cfg.bike_roll_max_deg, cfg.bike_roll_max_deg);

                let lean_scale = if class == VehicleClass::Bicycle {
                    0.5
                } else {
                    1.0
                };
                let lean_speed = smoothstep(0.5, 3.0, planar_speed);
                let lean_frac =
                    (veh_lean_deg / 40.0).clamp(-1.0, 1.0) * upright * lean_scale * lean_speed;
                let lean_sx = lean_frac * cfg.bike_lean_shift_m;
                let lean_sz = -lean_frac.abs() * cfg.bike_lean_drop_m;

                let (peek_sx, peek_sy, peek_roll) = if class == VehicleClass::Motorbike {
                    match cfg.bike_wheelie_peek_side {
                        PeekSide::Left => self.bike_peek_side = -1.0,
                        PeekSide::Right => self.bike_peek_side = 1.0,
                        PeekSide::Lean if rel_pitch_deg < 14.0 => {
                            if veh_lean_deg > 8.0 {
                                self.bike_peek_side = 1.0;
                            } else if veh_lean_deg < -8.0
                                || (rel_pitch_deg < 6.0 && veh_lean_deg.abs() < 4.0)
                            {
                                self.bike_peek_side = -1.0;
                            }
                        }
                        PeekSide::Lean => {}
                    }
                    let peek_mag = smoothstep(14.0, 32.0, rel_pitch_deg)
                        * upright
                        * grounded
                        * self.bike_peek_scale;
                    (
                        self.bike_peek_side * peek_mag * cfg.bike_wheelie_peek_m,
                        peek_mag * 0.025,
                        self.bike_peek_side * peek_mag * cfg.bike_wheelie_peek_roll_deg,
                    )
                } else {
                    (0.0, 0.0, 0.0)
                };

                (
                    horizon,
                    bike_roll,
                    peek_roll,
                    lean_sx + peek_sx,
                    peek_sy,
                    lean_sz,
                )
            } else {
                let quad_lat_g =
                    0.65 * (v_fwd.max(0.0) * self.yaw_rate_filt / GRAVITY) + 0.35 * a_right_g;
                let quad_lean = (quad_lat_g / 1.1).clamp(-1.2, 1.2) * upright;
                let quad_roll = quad_lean * cfg.quad_lean_roll_deg;
                let lean_sx = quad_lean * cfg.quad_lean_shift_m;
                let lean_sz = -quad_lean.abs() * cfg.quad_lean_drop_m;
                let veh_roll_deg = (-veh.right.z).clamp(-0.98, 0.98).asin().to_degrees();
                let camber_excess = (veh_roll_deg.abs() - 2.0).max(0.0) * veh_roll_deg.signum();
                let camber_roll =
                    (-camber_excess * cfg.camber_roll_level * 1.4 * upright).clamp(-8.0, 8.0);
                (0.0, camber_roll, quad_roll, lean_sx, 0.0, lean_sz)
            }
        } else if is_watercraft {
            let excess = (veh_pitch_deg.abs() - 2.0).max(0.0) * veh_pitch_deg.signum();
            let horizon = (-excess * cfg.boat_pitch_level * upright).clamp(-14.0, 14.0);

            let veh_lean_deg = (-veh.right.z).clamp(-0.98, 0.98).asin().to_degrees();
            let cam_roll_deg = (-cam_right.z).clamp(-0.98, 0.98).asin().to_degrees();
            let boat_roll = (-cam_roll_deg * cfg.boat_roll_level * upright).clamp(-16.0, 16.0);

            let lean_speed = smoothstep(2.0, 8.0, planar_speed);
            let lean_sx = (veh_lean_deg / 25.0).clamp(-1.0, 1.0)
                * upright
                * lean_speed
                * cfg.boat_lean_shift_m;
            (horizon, boat_roll, 0.0, lean_sx, 0.0, 0.0)
        } else if is_aircraft {
            let roll_inertia =
                (-self.roll_rate_filt.to_degrees() * 0.075 * cfg.aircraft_roll_inertia)
                    .clamp(-5.0, 5.0);
            if class == VehicleClass::Plane {
                let veh_roll_deg = (-veh.right.z).clamp(-0.98, 0.98).asin().to_degrees();
                // Optokinetic cervical reflex in mild/moderate banks; fades out before knife-edge and inverted flight
                let okcr_fade = smoothstep(0.05, 0.50, veh.up.z);
                let plane_okcr =
                    (-veh_roll_deg * cfg.plane_horizon_level * okcr_fade).clamp(-7.0, 7.0);
                let total_roll = (plane_okcr + roll_inertia).clamp(-10.0, 10.0);
                (0.0, plane_okcr, total_roll - plane_okcr, 0.0, 0.0, 0.0)
            } else {
                let heli_pitch =
                    (-veh_pitch_deg * cfg.heli_horizon_level * upright).clamp(-6.0, 6.0);
                let cam_roll_deg = (-cam_right.z).clamp(-0.98, 0.98).asin().to_degrees();
                let heli_roll = (-cam_roll_deg * cfg.heli_horizon_level * upright).clamp(-8.0, 8.0);
                let total_roll = (heli_roll + roll_inertia).clamp(-10.0, 10.0);
                (heli_pitch, heli_roll, total_roll - heli_roll, 0.0, 0.0, 0.0)
            }
        } else {
            let veh_roll_deg = (-veh.right.z).clamp(-0.98, 0.98).asin().to_degrees();
            let camber_excess = (veh_roll_deg.abs() - 2.0).max(0.0) * veh_roll_deg.signum();
            let camber_roll = (-camber_excess * cfg.camber_roll_level * upright).clamp(-8.0, 8.0);
            (0.0, camber_roll, 0.0, 0.0, 0.0, 0.0)
        };

        let target_pull_look = if class == VehicleClass::Plane {
            (self.pitch_rate_filt.to_degrees() * 0.30 * cfg.aircraft_look_strength).clamp(-8.0, 8.0)
        } else {
            0.0
        };

        let custom_lateral = is_open_bars || is_watercraft;
        let target_roll_deg = if custom_lateral || is_aircraft {
            0.0
        } else {
            (-a_right_g * cfg.lateral_roll_deg_per_g).clamp(-cfg.max_roll_deg, cfg.max_roll_deg)
        };

        let clamp_p = cfg.max_pos_offset_m * body_scale;
        let bump_scale = if is_watercraft {
            cfg.boat_bump_scale
        } else {
            body_scale
        };
        let clamp_z = if is_aircraft {
            cfg.max_pos_offset_m * 1.125
        } else {
            cfg.max_pos_offset_m * bump_scale
        };
        let target_sx = if custom_lateral {
            0.0
        } else if is_aircraft {
            let air_lat_clamp = cfg.max_pos_offset_m * 0.75;
            (-eff_right_g * cfg.lateral_shift_m_per_g).clamp(-air_lat_clamp, air_lat_clamp)
        } else {
            (-a_right_g * cfg.lateral_shift_m_per_g).clamp(-clamp_p, clamp_p)
        };
        let target_sy = (-eff_fwd_g * cfg.brake_accel_shift_m_per_g * body_scale + stop_sy)
            .clamp(-clamp_p, clamp_p);
        let target_sz = if is_aircraft {
            let proper_up_delta_g = (a_up_g + veh.up.z - 1.0).clamp(-3.0, 3.0);
            (-proper_up_delta_g * cfg.aircraft_g_sink_m_per_g).clamp(-clamp_z, clamp_z)
        } else {
            (-bump_g * cfg.bump_shift_m_per_g * bump_scale).clamp(-clamp_z, clamp_z)
        };

        let (look_angle_deg, freelook_keep) =
            self.update_eye_keep(class, veh, cam_fwd, aiming, cfg);
        let phone_scale = if self.phone {
            cfg.phone_motion_scale
        } else {
            1.0
        };
        let strength = cfg.motion_scale * phone_scale * self.director_weight;
        let target_blend = if !active || aiming {
            0.0
        } else {
            freelook_keep * strength
        };

        let blend = self
            .blend
            .step(target_blend, 0.09, blend_dt)
            .clamp(0.0, 1.0);
        // Scaling the leveling down would tilt the horizon more, so only a scale of 0 turns it off
        let target_level = if !active || aiming || cfg.motion_scale * phone_scale <= 0.0 {
            0.0
        } else {
            freelook_keep * self.director_weight
        };
        let level_blend = self
            .level_blend
            .step(target_level, 0.09, blend_dt)
            .clamp(0.0, 1.0);
        let fov_allowed = active && !aiming && !is_aircraft;
        let target_fov_gate = f32::from(u8::from(fov_allowed)) * strength;
        let fov_gate = self
            .fov_gate
            .step(target_fov_gate, FOV_GATE_SECS, blend_dt)
            .clamp(0.0, 1.0);
        let target_speed_fov = if cfg.speed_fov_enabled {
            smoothstep(cfg.speed_fov_start_mps, cfg.speed_fov_full_mps, v_fwd) * cfg.speed_fov_deg
        } else {
            0.0
        };
        // Crashes read as huge decelerations, so they would snap the view narrow
        let target_accel_fov = if cfg.accel_fov_enabled && !crashing {
            let kick = (a_fwd_g * cfg.accel_fov_deg_per_g)
                .clamp(-cfg.accel_fov_max_deg, cfg.accel_fov_max_deg);
            if kick < 0.0 {
                kick * cfg.brake_fov_scale
            } else {
                kick
            }
        } else {
            0.0
        };
        let speed_fov_deg = self
            .speed_fov
            .step(target_speed_fov, cfg.speed_fov_smooth_secs, dt);
        let accel_fov_deg = self
            .accel_fov
            .step(target_accel_fov, cfg.accel_fov_smooth_secs, dt);
        self.fov_scale = fov_tan_scale((speed_fov_deg + accel_fov_deg) * fov_gate);
        let attacking_yaw = target_yaw_deg.abs() > self.yaw.val.abs()
            && (target_yaw_deg * self.yaw.val >= 0.0 || self.yaw.val.abs() < 1.0);
        let yaw_smooth = if attacking_yaw {
            cfg.yaw_attack_secs
        } else {
            cfg.yaw_release_secs
        };
        let yaw_deg = self.yaw.step(target_yaw_deg, yaw_smooth, dt);
        let pitch_deg = self
            .pitch
            .step(target_pitch_deg, cfg.gforce_smooth_secs, dt);
        let horizon_smooth = if is_watercraft || is_aircraft {
            0.10
        } else {
            0.06
        };
        let roll_level_smooth =
            if is_watercraft || class == VehicleClass::Car || class == VehicleClass::Quad {
                0.10
            } else if is_aircraft {
                0.08
            } else {
                0.07
            };
        let bike_horizon_deg = self
            .bike_horizon
            .step(target_bike_horizon, horizon_smooth, dt);
        let pull_look_deg = self.pull_look.step(target_pull_look, horizon_smooth, dt);
        let lean_smooth = if class == VehicleClass::Quad {
            0.11
        } else if is_aircraft {
            roll_level_smooth
        } else {
            0.16
        };
        let bike_roll_deg = self.bike_roll.step(target_bike_roll, roll_level_smooth, dt);
        let lean_roll_deg = self.lean_roll.step(target_lean_roll, lean_smooth, dt);
        let lean_sx = self.lean_sx.step(target_lean_sx, lean_smooth, dt);
        let peek_sy = self.bike_peek_sy.step(target_peek_sy, 0.14, dt);
        let lean_sz = self.lean_sz.step(target_lean_sz, lean_smooth, dt);
        let total_pitch_deg = (pitch_deg + imp_pitch_deg + gear_pitch_deg).clamp(
            -(max_pitch + cfg.impact_pitch_deg),
            max_pitch + cfg.impact_pitch_deg,
        ) + pull_look_deg;
        let roll_deg =
            (self.roll.step(target_roll_deg, cfg.gforce_smooth_secs, dt) + imp_roll_deg).clamp(
                -(cfg.max_roll_deg + cfg.impact_side_roll_deg),
                cfg.max_roll_deg + cfg.impact_side_roll_deg,
            ) + lean_roll_deg;
        let sx = (self.shift_x.step(target_sx, cfg.gforce_smooth_secs, dt) + imp_sx).clamp(
            -(clamp_p + cfg.impact_side_shift_m),
            clamp_p + cfg.impact_side_shift_m,
        ) + lean_sx;
        let sy =
            (self.shift_y.step(target_sy, cfg.gforce_smooth_secs, dt) + imp_sy + gear_sy).clamp(
                -(clamp_p + cfg.impact_rear_shift_m),
                clamp_p + cfg.impact_front_shift_m,
            ) + peek_sy;
        let sz = (self.shift_z.step(target_sz, cfg.gforce_smooth_secs, dt) + imp_sz).clamp(
            -(clamp_z + cfg.impact_vertical_shift_m),
            clamp_z + cfg.impact_vertical_shift_m,
        ) + lean_sz;

        let out_pitch_deg = total_pitch_deg * blend + bike_horizon_deg * level_blend;
        let out_roll_deg = roll_deg * blend + bike_roll_deg * level_blend;

        self.last_speed_mps = planar_speed;
        self.last_slip_deg = slip_rad.to_degrees();
        self.last_yaw_deg = yaw_deg * blend;
        let impact_kick_mag = imp_pitch_deg.abs().max(imp_roll_deg.abs());
        self.last_trace = TraceSample {
            dt_ms: dt_game * 1000.0,
            wall_ms: dt_wall * 1000.0,
            step_dist: step_dist as f32,
            v_fwd,
            v_right,
            yaw_rate: self.yaw_rate_filt,
            a_fwd_g,
            a_right_g,
            a_up_g,
            bump_g,
            impact_kick: impact_kick_mag,
            look_deg: look_angle_deg,
            blend,
            out_yaw_deg: yaw_deg * blend,
            out_pitch_deg,
            out_roll_deg,
            shift_x: sx * blend,
            shift_y: sy * blend,
            shift_z: sz * blend,
            note: "ok",
        };

        let out = CameraOffset {
            yaw_rad: (yaw_deg * blend).to_radians(),
            pitch_rad: out_pitch_deg.to_radians(),
            roll_rad: out_roll_deg.to_radians(),
            shift_local: Vec3::new(sx * blend, sy * blend, sz * blend),
        };
        if out.yaw_rad.abs() < 1e-5
            && out.pitch_rad.abs() < 1e-5
            && out.roll_rad.abs() < 1e-5
            && out.shift_local.len() < 1e-5
        {
            self.last_offset = None;
            return None;
        }
        self.last_offset = Some(out);
        Some(out)
    }

    fn current_offset(&self) -> Option<CameraOffset> {
        self.last_offset
    }
}

pub fn fov_tan_scale(extra_deg: f32) -> f32 {
    let half_tan = |deg: f32| (deg.to_radians() / 2.0).tan();
    let scale = half_tan((FOV_BASE_DEG + extra_deg).clamp(10.0, 120.0)) / half_tan(FOV_BASE_DEG);
    if scale.is_finite() { scale } else { 1.0 }
}

pub fn apply_offset(
    right: Vec3,
    fwd: Vec3,
    up: Vec3,
    pos: Vec3,
    off: CameraOffset,
) -> Option<(Vec3, Vec3, Vec3, Vec3)> {
    let (sy, cy) = off.yaw_rad.sin_cos();
    let level = horizon_weight(up.z);
    let axis = up
        .scale(1.0 - level)
        .add(Vec3::new(0.0, 0.0, level))
        .normalized()?;
    let turned = |v: Vec3| {
        v.scale(cy)
            .add(v.cross(axis).scale(sy))
            .add(axis.scale(axis.dot(v) * (1.0 - cy)))
    };
    let (r1, f1, u1) = (turned(right), turned(fwd), turned(up));

    let (sp, cp) = off.pitch_rad.sin_cos();
    let f2 = f1.scale(cp).add(u1.scale(sp));
    let u2 = u1.scale(cp).sub(f1.scale(sp));

    let (sr, cr) = off.roll_rad.sin_cos();
    let u3 = u2.scale(cr).add(r1.scale(sr));

    let f_out = f2.normalized()?;
    let r_out = f_out.cross(u3).normalized()?;
    let u_out = r_out.cross(f_out).normalized()?;

    let p_out = pos
        .add(right.scale(off.shift_local.x))
        .add(fwd.scale(off.shift_local.y))
        .add(up.scale(off.shift_local.z));
    if !p_out.is_finite() {
        return None;
    }
    Some((r_out, f_out, u_out, p_out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity_pose(x: f64, y: f64, z: f64) -> Pose {
        Pose {
            right: Vec3::new(1.0, 0.0, 0.0),
            fwd: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            pos: [x, y, z],
            sector: [0, 0],
        }
    }

    #[test]
    fn drift_slide_yaws_camera_toward_travel_direction_and_stays_clamped() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.025;
        let mut x = 0.0;
        let mut y = 0.0;
        let vx = 10.0;
        let vy = 17.32;
        let mut last = None;
        for _ in 0..40 {
            let p = identity_pose(x, y, 0.0);
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            x += vx * dt as f64;
            y += vy * dt as f64;
        }
        let off = last.expect("non-zero drift offset");
        let yaw_deg = off.yaw_rad.to_degrees();
        assert!(
            yaw_deg > 12.0 && yaw_deg <= cfg.max_yaw_deg + 0.01,
            "yaw_deg={yaw_deg}"
        );
    }

    #[test]
    fn braking_pitches_down_and_shifts_forward() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.025;
        let mut y = 0.0;
        let mut vy = 25.0;
        for _ in 0..20 {
            let p = identity_pose(0.0, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            y += vy * dt as f64;
        }
        let mut last = None;
        for _ in 0..20 {
            vy = (vy - 12.0 * dt as f64).max(5.0);
            y += vy * dt as f64;
            let p = identity_pose(0.0, y, 0.0);
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let off = last.expect("braking offset");
        assert!(
            off.pitch_rad < -0.01,
            "expected nose-down pitch, got {}",
            off.pitch_rad
        );
        assert!(
            off.shift_local.y > 0.005,
            "expected forward head shift, got {}",
            off.shift_local.y
        );
    }

    #[test]
    fn freelook_and_aiming_fade_offsets_to_zero() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.025;
        let mut x = 0.0;
        let mut y = 0.0;
        for _ in 0..30 {
            let p = identity_pose(x, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            x += 8.0 * dt as f64;
            y += 15.0 * dt as f64;
        }
        let mut last = None;
        for _ in 0..30 {
            let p = identity_pose(x, y, 0.0);
            last = st.step(
                veh_id,
                p,
                Vec3::new(0.0, -1.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            x += 8.0 * dt as f64;
            y += 15.0 * dt as f64;
        }
        let yaw_deg = last.map_or(0.0, |o| o.yaw_rad.to_degrees().abs());
        assert!(
            yaw_deg < 0.2,
            "expected freelook fade near zero, got {yaw_deg}"
        );
    }

    #[test]
    fn apply_offset_preserves_right_handed_orthonormal_basis() {
        let r = Vec3::new(1.0, 0.0, 0.0);
        let f = Vec3::new(0.0, 1.0, 0.0);
        let u = Vec3::new(0.0, 0.0, 1.0);
        let p = Vec3::new(10.0, 20.0, 3.0);
        let off = CameraOffset {
            yaw_rad: 20.0_f32.to_radians(),
            pitch_rad: -5.0_f32.to_radians(),
            roll_rad: 4.0_f32.to_radians(),
            shift_local: Vec3::new(-0.02, 0.03, 0.01),
        };
        let (r2, f2, u2, p2) = apply_offset(r, f, u, p, off).unwrap();
        assert!((r2.len() - 1.0).abs() < 1e-5);
        assert!((f2.len() - 1.0).abs() < 1e-5);
        assert!((u2.len() - 1.0).abs() < 1e-5);
        assert!(r2.dot(f2).abs() < 1e-5);
        assert!(f2.dot(u2).abs() < 1e-5);
        assert!(r2.cross(f2).sub(u2).len() < 1e-5);
        assert!(f2.x > 0.3, "positive yaw should turn forward toward +right");
        assert!(f2.z < -0.05, "negative pitch should tilt forward downward");
        assert!((p2.x - 9.98).abs() < 1e-5 && (p2.y - 20.03).abs() < 1e-5);
    }

    #[test]
    fn straight_drive_with_physics_substep_jitter_triggers_no_false_impacts() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.055;
        let mut y = 0.0;
        let mut phys_acc = 0.0f64;
        let speed = 25.0;
        let mut max_pitch_jump = 0.0f32;
        let mut prev_pitch = 0.0f32;
        for i in 0..80 {
            phys_acc += dt as f64;
            let substeps = (phys_acc / (1.0 / 60.0)).floor();
            phys_acc -= substeps * (1.0 / 60.0);
            y += speed * substeps * (1.0 / 60.0);
            let p = identity_pose(0.0, y, 0.0);
            let off = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            let pitch = off.map_or(0.0, |o| o.pitch_rad.to_degrees());
            if i == 15 {
                prev_pitch = pitch;
            } else if i > 15 {
                assert_eq!(st.last_trace.impact_kick, 0.0, "false impact at frame {i}");
                max_pitch_jump = max_pitch_jump.max((pitch - prev_pitch).abs());
                prev_pitch = pitch;
            }
        }
        assert!(
            max_pitch_jump < 0.35,
            "straight-road pitch jump too large: {max_pitch_jump}"
        );
    }

    #[test]
    fn hitch_and_slowmo_with_game_timestep_cause_no_false_pitch_spikes() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let speed = 22.0;
        let mut y = 0.0;
        let mut max_abs_pitch = 0.0f32;
        for i in 0..60 {
            let (dt_game, dt_wall) = if i == 20 {
                (0.0667, 0.140)
            } else if (30..42).contains(&i) {
                (0.0055, 0.055)
            } else {
                (0.055, 0.055)
            };
            y += speed * dt_game as f64;
            let p = identity_pose(0.0, y, 0.0);
            let off = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt_game,
                dt_wall,
                &cfg,
            );
            if i > 10 {
                assert_eq!(st.last_trace.impact_kick, 0.0, "false impact at frame {i}");
                let pitch = off.map_or(0.0, |o| o.pitch_rad.to_degrees().abs());
                max_abs_pitch = max_abs_pitch.max(pitch);
            }
        }
        assert!(
            max_abs_pitch < 0.05,
            "unexpected pitch during hitch/slowmo: {max_abs_pitch}"
        );
    }

    #[test]
    fn drift_release_holds_slower_than_attack() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.05;
        let mut x = 0.0;
        let mut y = 0.0;
        for _ in 0..30 {
            let p = identity_pose(x, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            x += 10.0 * dt as f64;
            y += 17.32 * dt as f64;
        }
        let peak_yaw = st.last_yaw_deg;
        assert!(peak_yaw > 18.0, "peak_yaw={peak_yaw}");
        for _ in 0..6 {
            y += 20.0 * dt as f64;
            let p = identity_pose(x, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        assert!(
            st.last_yaw_deg > peak_yaw * 0.40,
            "drift yaw returned too fast: peak={peak_yaw}, after_300ms={}",
            st.last_yaw_deg
        );
    }

    #[test]
    fn toggle_off_fades_offsets_smoothly_to_zero() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x1234_0000;
        let dt = 0.04;
        let mut x = 0.0;
        let mut y = 0.0;
        for _ in 0..25 {
            let p = identity_pose(x, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            x += 8.0 * dt as f64;
            y += 16.0 * dt as f64;
        }
        assert!(st.last_yaw_deg.abs() > 10.0);
        for _ in 0..25 {
            x += 8.0 * dt as f64;
            y += 16.0 * dt as f64;
            let p = identity_pose(x, y, 0.0);
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                false,
                dt,
                dt,
                &cfg,
            );
        }
        assert!(
            st.last_yaw_deg.abs() < 0.1,
            "expected toggle-off fade near zero, got {}",
            st.last_yaw_deg
        );
    }

    #[test]
    fn bike_wheelie_and_stoppie_counter_pitch_toward_horizon() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x5678_0000;
        let dt = 0.025;
        let pitched_pose = |y: f64, pitch_deg: f32| {
            let (s, c) = pitch_deg.to_radians().sin_cos();
            Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, c, s),
                up: Vec3::new(0.0, -s, c),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            }
        };

        let mut y = 0.0;
        let mut last = None;
        for _ in 0..30 {
            y += 10.0 * dt as f64;
            let p = pitched_pose(y, 5.0);
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let hill_pitch = last.map_or(0.0, |o| o.pitch_rad.to_degrees());
        assert!(
            hill_pitch.abs() < 0.2,
            "expected ~0 pitch on 5 deg hill, got {hill_pitch}"
        );

        for _ in 0..30 {
            y += 10.0 * dt as f64;
            let p = pitched_pose(y, 35.0);
            let cam_fwd = pitched_pose(y, 15.0).fwd;
            last = st.step(
                veh_id,
                p,
                p.right,
                cam_fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let wheelie_pitch = last.expect("wheelie offset").pitch_rad.to_degrees();
        assert!(
            (-23.0..=-18.0).contains(&wheelie_pitch),
            "expected ~-21 deg wheelie counter-pitch, got {wheelie_pitch}"
        );
        assert!(
            st.last_trace.blend > 0.95,
            "manual pitch should not fade bike blend: {}",
            st.last_trace.blend
        );

        for _ in 0..30 {
            y += 10.0 * dt as f64;
            let p = pitched_pose(y, -40.0);
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let stoppie_pitch = last.expect("stoppie offset").pitch_rad.to_degrees();
        assert!(
            (10.0..=14.0).contains(&stoppie_pitch),
            "expected ~+11.9 deg stoppie counter-pitch, got {stoppie_pitch}"
        );

        for _ in 0..30 {
            y += 10.0 * dt as f64;
            let p = pitched_pose(y, 35.0);
            last = st.step(
                veh_id,
                p,
                Vec3::new(0.0, -1.0, 0.0),
                Vec3::new(1.0, 0.0, 0.0),
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let side_pitch = last.map_or(0.0, |o| o.pitch_rad.to_degrees().abs());
        assert!(
            side_pitch < 0.2,
            "expected sideways freelook fade near zero, got {side_pitch}"
        );

        // Steady 15 deg hill climb (velocity parallel to bike fwd): zero false wheelie counter-pitch
        st.reset();
        let (sh, ch) = 15.0f32.to_radians().sin_cos();
        let mut hy = 0.0;
        let mut hz = 0.0;
        for _ in 0..45 {
            hy += 15.0 * ch as f64 * dt as f64;
            hz += 15.0 * sh as f64 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, ch, sh),
                up: Vec3::new(0.0, -sh, ch),
                pos: [0.0, hy, hz],
                sector: [0, 0],
            };
            last = st.step(
                veh_id + 1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let climb_pitch = last.map_or(0.0, |o| o.pitch_rad.to_degrees());
        assert!(
            climb_pitch.abs() < 0.3,
            "steady 15 deg hill climb should not trigger wheelie counter-pitch, got {climb_pitch:.2}"
        );

        // Rolling backwards down the same 15 deg hill (nose still +15 deg up) must not double the pitch into a wheelie
        st.reset();
        let (mut ry, mut rz) = (0.0, 20.0);
        for _ in 0..45 {
            ry -= 5.0 * ch as f64 * dt as f64;
            rz -= 5.0 * sh as f64 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, ch, sh),
                up: Vec3::new(0.0, -sh, ch),
                pos: [0.0, ry, rz],
                sector: [0, 0],
            };
            last = st.step(
                veh_id + 3,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let rev_off = last.unwrap_or_default();
        assert!(
            rev_off.pitch_rad.to_degrees().abs() < 0.3 && rev_off.shift_local.x.abs() < 0.005,
            "rolling backwards down 15 deg hill should not trigger wheelie pitch ({:.2}) or peek ({:.4})",
            rev_off.pitch_rad.to_degrees(),
            rev_off.shift_local.x
        );

        // Airborne nose-up jump (ballistic free fall with +28 deg bike pitch): no wheelie side-peek mid-air
        st.reset();
        let (sj, cj) = 28.0f32.to_radians().sin_cos();
        let mut jy = 0.0f64;
        let mut jz = 0.0f64;
        let mut jvz = 8.0f64;
        let mut jump_last = None;
        for _ in 0..40 {
            jvz -= GRAVITY as f64 * dt as f64;
            jy += 18.0 * dt as f64;
            jz += jvz * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cj, sj),
                up: Vec3::new(0.0, -sj, cj),
                pos: [0.0, jy, jz],
                sector: [0, 0],
            };
            jump_last = st.step(
                veh_id + 2,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let jump_sx = jump_last.map_or(0.0, |o| o.shift_local.x.abs());
        assert!(
            jump_sx < 0.01,
            "airborne nose-up jump must not wheelie side-peek, got {jump_sx:.4}"
        );

        // Chassis-width scaling gives narrow naked/dirtbikes ~55-75% peek and wide faired bikes ~95-100%
        let naked = bike_peek_scale_from_chassis_width(0.23);
        let dirt = bike_peek_scale_from_chassis_width(0.27);
        let sport = bike_peek_scale_from_chassis_width(0.32);
        let wide = bike_peek_scale_from_chassis_width(0.36);
        assert!(
            (0.54..=0.57).contains(&naked),
            "narrow naked bike peek scale should be ~0.55, got {naked:.2}"
        );
        assert!(
            (0.70..=0.76).contains(&dirt),
            "slim dirtbike peek scale should be ~0.73, got {dirt:.2}"
        );
        assert!(
            (0.93..=0.98).contains(&sport),
            "wide faired sportbike peek scale should be ~0.96, got {sport:.2}"
        );
        assert!(
            (0.99..=1.00).contains(&wide),
            "cruiser/wide bike peek scale should be 1.00, got {wide:.2}"
        );
    }

    #[test]
    fn bike_parked_or_stopping_on_slope_does_not_read_as_wheelie() {
        let cfg = DriveCamConfig::default();
        let dt = 0.025;
        let slope_pose = |dist: f64, pitch_deg: f32| {
            let (s, c) = pitch_deg.to_radians().sin_cos();
            Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, c, s),
                up: Vec3::new(0.0, -s, c),
                pos: [0.0, dist * c as f64, dist * s as f64],
                sector: [0, 0],
            }
        };

        // Spawned parked on a 15 deg slope
        let mut st = DriveCamState::default();
        let mut last = None;
        for _ in 0..80 {
            let p = slope_pose(0.0, 15.0);
            last = st.step(
                0x9000_0000,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let parked = last.unwrap_or_default();
        assert!(
            parked.pitch_rad.to_degrees().abs() < 0.3 && parked.shift_local.x.abs() < 0.005,
            "bike parked on 15 deg slope should not counter-pitch ({:.2}) or peek ({:.4})",
            parked.pitch_rad.to_degrees(),
            parked.shift_local.x
        );

        // Climbing the slope, braking to a stop, then standing still (brake pitch off to isolate the horizon term)
        let cfg_no_brake = DriveCamConfig {
            brake_accel_pitch_deg_per_g: 0.0,
            brake_stop_rebound: 0.0,
            ..cfg
        };
        let mut st = DriveCamState::default();
        let (mut dist, mut v) = (0.0f64, 10.0f64);
        let mut max_pitch = 0.0f32;
        let mut max_peek = 0.0f32;
        for i in 0..200 {
            if i >= 40 {
                v = (v - 5.0 * dt as f64).max(0.0);
            }
            dist += v * dt as f64;
            let p = slope_pose(dist, 15.0);
            let off = st.step(
                0x9000_1000,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg_no_brake,
            );
            if i >= 30 {
                let off = off.unwrap_or_default();
                max_pitch = max_pitch.max(off.pitch_rad.to_degrees().abs());
                max_peek = max_peek.max(off.shift_local.x.abs());
            }
        }
        assert!(
            max_pitch < 0.5 && max_peek < 0.005,
            "stopping on 15 deg slope should not counter-pitch ({max_pitch:.2}) or peek ({max_peek:.4})"
        );

        // Wheelie launch from a standstill on flat ground still counter-pitches
        let mut st = DriveCamState::default();
        let (mut dist, mut v) = (0.0f64, 0.0f64);
        let mut last = None;
        for i in 0..80 {
            let pitch = if i < 40 {
                0.0
            } else {
                (35.0 * (i - 40) as f32 / 12.0).min(35.0)
            };
            if i >= 40 {
                v += 4.0 * dt as f64;
            }
            dist += v * dt as f64;
            let p = Pose {
                pos: [0.0, dist, 0.0],
                ..slope_pose(0.0, pitch)
            };
            last = st.step(
                0x9000_2000,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let launch = last.expect("wheelie launch offset").pitch_rad.to_degrees();
        assert!(
            (-23.0..=-18.0).contains(&launch),
            "standing wheelie launch should counter-pitch ~-21 deg, got {launch:.2}"
        );
    }

    #[test]
    fn bike_cornering_counter_rolls_and_hangs_inside_turn() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x5678_1111;
        let dt = 0.025;
        let lean_deg = 32.0f32;
        let (sl, cl) = lean_deg.to_radians().sin_cos();
        let mut y = 0.0;
        let mut last = None;
        for _ in 0..45 {
            y += 18.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(cl, 0.0, -sl),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sl, 0.0, cl),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let off = last.expect("bike lean offset");
        let roll_deg = off.roll_rad.to_degrees();
        assert!(
            roll_deg < -14.0 && roll_deg > -22.0,
            "leaning right should counter-roll CCW toward horizon, got {roll_deg}"
        );
        assert!(
            off.shift_local.x > 0.035,
            "leaning right should shift head inward (+right), got {}",
            off.shift_local.x
        );
        assert!(
            off.shift_local.z < -0.010,
            "leaning right should drop head slightly toward apex, got {}",
            off.shift_local.z
        );

        let mut st_parked = DriveCamState::default();
        let mut parked_last = None;
        let (sp_l, cp_l) = 16.0f32.to_radians().sin_cos();
        for _ in 0..35 {
            let p = Pose {
                right: Vec3::new(cp_l, 0.0, -sp_l),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sp_l, 0.0, cp_l),
                pos: [0.0, 0.0, 0.0],
                sector: [0, 0],
            };
            parked_last = st_parked.step(
                veh_id + 1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Bicycle,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let parked = parked_last.expect("parked tilted bicycle offset");
        assert!(
            parked.roll_rad.to_degrees() < -6.0,
            "parked bike should still level horizon, got {}",
            parked.roll_rad.to_degrees()
        );
        assert!(
            parked.shift_local.x.abs() < 1e-4 && parked.shift_local.z.abs() < 1e-4,
            "parked kickstand tilt should not shift head: {:?}",
            parked.shift_local
        );
    }

    fn drive_straight(
        st: &mut DriveCamState,
        cfg: &DriveCamConfig,
        class: VehicleClass,
        aiming: bool,
        speeds: &[f32],
    ) -> f32 {
        let dt = 0.02;
        let mut y = 0.0;
        for &v in speeds {
            y += f64::from(v * dt);
            let p = identity_pose(0.0, y, 0.0);
            st.step(
                0x5678_9999,
                p,
                p.right,
                p.fwd,
                class,
                aiming,
                true,
                dt,
                dt,
                cfg,
            );
        }
        st.fov_scale
    }

    #[test]
    fn speed_widens_and_braking_narrows_the_first_person_view() {
        let cfg = DriveCamConfig {
            accel_fov_enabled: false,
            ..DriveCamConfig::default()
        };
        let cruise = vec![70.0; 400];
        let wide = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Car,
            false,
            &cruise,
        );
        assert!(
            (wide - fov_tan_scale(cfg.speed_fov_deg)).abs() < 0.01,
            "full speed should widen by speed_fov_deg, got {wide}"
        );
        let slow = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Car,
            false,
            &vec![10.0; 400],
        );
        assert!(
            (slow - 1.0).abs() < 1e-3,
            "below speed_fov_start_mps the view is untouched, got {slow}"
        );
        let aimed = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Car,
            true,
            &cruise,
        );
        assert!(
            (aimed - 1.0).abs() < 1e-3,
            "aiming leaves the view to the title, got {aimed}"
        );
        let flown = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Plane,
            false,
            &cruise,
        );
        assert!(
            (flown - 1.0).abs() < 1e-3,
            "aircraft are left alone, got {flown}"
        );

        let cfg = DriveCamConfig {
            speed_fov_enabled: false,
            ..DriveCamConfig::default()
        };
        let braking: Vec<f32> = (0..60).map(|i| 30.0 - i as f32 * 0.25).collect();
        let narrow = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Car,
            false,
            &[vec![30.0; 100], braking.clone()].concat(),
        );
        assert!(
            narrow < 0.97,
            "hard braking should narrow the view, got {narrow}"
        );
        let full = DriveCamConfig {
            brake_fov_scale: 1.0,
            ..cfg
        };
        let unscaled = drive_straight(
            &mut DriveCamState::default(),
            &full,
            VehicleClass::Car,
            false,
            &[vec![30.0; 100], braking].concat(),
        );
        let ratio = (1.0 - narrow) / (1.0 - unscaled);
        assert!(
            (ratio - cfg.brake_fov_scale).abs() < 0.03,
            "brake_fov_scale should scale the narrowing, got {ratio}"
        );
        let launch: Vec<f32> = (0..60).map(|i| 5.0 + i as f32 * 0.15).collect();
        let pushed = drive_straight(
            &mut DriveCamState::default(),
            &cfg,
            VehicleClass::Car,
            false,
            &[vec![5.0; 100], launch].concat(),
        );
        assert!(
            pushed > 1.02,
            "hard acceleration should widen the view, got {pushed}"
        );
        assert!(
            fov_tan_scale(cfg.accel_fov_max_deg) >= pushed,
            "the kick stays within accel_fov_max_deg"
        );
    }

    #[test]
    fn wheelie_peek_side_can_be_fixed_in_the_config() {
        let cfg = DriveCamConfig {
            bike_wheelie_peek_side: PeekSide::Right,
            ..DriveCamConfig::default()
        };
        let mut st = DriveCamState::default();
        let dt = 0.025;
        let (sp, cp) = 32.0f32.to_radians().sin_cos();
        let mut y = 0.0;
        let mut last = None;
        for _ in 0..45 {
            y += 14.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(0.0, -sp, cp),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last = st.step(
                0x5678_3333,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let off = last.expect("motorbike wheelie peek offset");
        assert!(
            off.shift_local.x > 0.20,
            "an upright wheelie should peek right when fixed right, got {}",
            off.shift_local.x
        );
    }

    #[test]
    fn bike_wheelie_peeks_head_out_to_the_side() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x5678_2222;
        let dt = 0.025;
        let (sp, cp) = 32.0f32.to_radians().sin_cos();
        let mut y = 0.0;
        let mut last = None;
        for _ in 0..45 {
            y += 14.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(0.0, -sp, cp),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let off = last.expect("motorbike wheelie peek offset");
        assert!(
            off.shift_local.x < -0.20,
            "motorbike wheelie should peek left, got {}",
            off.shift_local.x
        );
        assert!(
            off.roll_rad.to_degrees() < -4.0,
            "left wheelie peek should tilt head left, got {}",
            off.roll_rad.to_degrees()
        );
        assert!(
            off.shift_local.y > 0.015,
            "wheelie peek should lean slightly forward, got {}",
            off.shift_local.y
        );

        let mut st_bmx = DriveCamState::default();
        let mut yb = 0.0;
        let mut last_bmx = None;
        for _ in 0..45 {
            yb += 10.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(0.0, -sp, cp),
                pos: [0.0, yb, 0.0],
                sector: [0, 0],
            };
            last_bmx = st_bmx.step(
                veh_id + 1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Bicycle,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let bmx_off = last_bmx.expect("bicycle wheelie offset");
        assert!(
            bmx_off.pitch_rad.to_degrees() < -15.0,
            "bicycle wheelie should still counter-pitch toward horizon, got {}",
            bmx_off.pitch_rad.to_degrees()
        );
        assert!(
            bmx_off.shift_local.x.abs() < 1e-4,
            "bicycle wheelie should not side-peek, got {}",
            bmx_off.shift_local.x
        );
        assert!(
            bmx_off.roll_rad.to_degrees().abs() < 0.1,
            "bicycle wheelie should not tilt head for side-peek, got {}",
            bmx_off.roll_rad.to_degrees()
        );

        let (sl, cl) = 14.0f32.to_radians().sin_cos();
        // Leaning right mid-wheelie keeps the peek side locked instead of swinging across the tank
        for _ in 0..30 {
            y += 14.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(cl, 0.0, -sl),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(sl * cp, -sp, cl * cp),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let locked_off = last.expect("mid-wheelie locked peek offset");
        assert!(
            locked_off.shift_local.x < -0.15,
            "mid-wheelie lean should not flip peek side across the tank, got {}",
            locked_off.shift_local.x
        );

        // Dropping the nose while leaning right selects the right side for the next wheelie
        for _ in 0..10 {
            y += 14.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(cl, 0.0, -sl),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sl, 0.0, cl),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        for _ in 0..50 {
            y += 14.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(cl, 0.0, -sl),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(sl * cp, -sp, cl * cp),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last = st.step(
                veh_id,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let right_off = last.expect("right-leaning wheelie peek offset");
        assert!(
            right_off.shift_local.x > 0.20,
            "pulling up from a right lean should peek to the right, got {}",
            right_off.shift_local.x
        );
    }

    #[test]
    fn quad_leans_inward_in_turns_and_keeps_hill_pitch() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let veh_id = 0x5678_3333;
        let dt = 0.025;
        let radius = 18.0f64;
        let omega = 0.70f64;
        let mut theta = 0.0f64;
        let mut last = None;
        for _ in 0..50 {
            theta += omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            // Clockwise circle in XY (turning right): fwd = (c, -s, 0), right = (-s, -c, 0)
            let p = Pose {
                right: Vec3::new(-s, -c, 0.0),
                fwd: Vec3::new(c, -s, 0.0),
                up: Vec3::new(0.0, 0.0, 1.0),
                pos: [radius * theta.sin(), radius * theta.cos(), 0.0],
                sector: [0, 0],
            };
            // Resting camera pitches ~12 deg down over handlebars; should keep full blend
            let cam_fwd = Vec3::new(p.fwd.x * 0.978, p.fwd.y * 0.978, -0.208)
                .normalized()
                .unwrap();
            last = st.step(
                veh_id,
                p,
                p.right,
                cam_fwd,
                VehicleClass::Quad,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let turn_off = last.expect("quad cornering offset");
        assert!(
            st.last_trace.blend > 0.95,
            "quad downward resting pitch should not fade blend: {}",
            st.last_trace.blend
        );
        assert!(
            turn_off.shift_local.x > 0.04,
            "quad turning right should shift rider inward (+right), got {}",
            turn_off.shift_local.x
        );
        assert!(
            turn_off.roll_rad.to_degrees() > 2.5,
            "quad turning right should tilt head inward (+roll), got {}",
            turn_off.roll_rad.to_degrees()
        );
        assert!(
            turn_off.shift_local.z < -0.01,
            "quad turning right should crouch slightly into turn, got {}",
            turn_off.shift_local.z
        );

        let mut st_hill = DriveCamState::default();
        let (sp, cp) = 25.0f32.to_radians().sin_cos();
        let mut y = 0.0;
        let mut last_hill = None;
        for _ in 0..45 {
            y += 12.0 * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(0.0, -sp, cp),
                pos: [0.0, y, 0.0],
                sector: [0, 0],
            };
            last_hill = st_hill.step(
                veh_id + 1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Quad,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let hill_pitch = last_hill.map_or(0.0, |o| o.pitch_rad.to_degrees());
        let hill_sx = last_hill.map_or(0.0, |o| o.shift_local.x);
        assert!(
            hill_pitch.abs() < 0.2,
            "quad climbing a 25 deg hill should keep its hill pitch rather than bike wheelie leveling, got {hill_pitch}"
        );
        assert!(
            hill_sx.abs() < 1e-4,
            "quad climb should not side-peek, got {hill_sx}"
        );
    }

    #[test]
    fn impulse_spring_hits_calibrated_peak_and_respects_rebound() {
        let mut s_crit = ImpulseSpring1D::default();
        s_crit.kick(0.06, 0.0);
        let mut max_c = 0.0f32;
        let mut min_c = 0.0f32;
        for _ in 0..80 {
            let v = s_crit.step(0.0, 0.01);
            max_c = max_c.max(v);
            min_c = min_c.min(v);
        }
        assert!(
            (max_c - 0.06).abs() < 0.002,
            "critical peak mismatch: {max_c}"
        );
        assert!(
            min_c >= -1e-4,
            "critical damping should not overshoot: {min_c}"
        );

        let mut s_reb = ImpulseSpring1D::default();
        s_reb.kick(0.06, 0.35);
        let mut max_r = 0.0f32;
        let mut min_r = 0.0f32;
        for _ in 0..100 {
            let v = s_reb.step(0.35, 0.01);
            max_r = max_r.max(v);
            min_r = min_r.min(v);
        }
        assert!(
            (max_r - 0.06).abs() < 0.002,
            "rebound peak mismatch: {max_r}"
        );
        assert!(
            min_r < -0.003 && min_r > -0.008,
            "expected gentle ~8% rebound, got {min_r}"
        );
    }

    #[test]
    fn planar_crashes_handle_front_rear_side_and_oblique_angles() {
        let cfg = DriveCamConfig::default();
        let dt = 1.0 / 30.0;
        let pose_at = |x: f64, y: f64| Pose {
            right: Vec3::new(1.0, 0.0, 0.0),
            fwd: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            pos: [x, y, 0.0],
            sector: [0, 0],
        };

        let mut st = DriveCamState::default();
        let mut y = 0.0;
        for _ in 0..15 {
            y += 20.0 * dt as f64;
            let p = pose_at(0.0, y);
            st.step(
                1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let mut max_sy = 0.0f32;
        let mut min_pitch = 0.0f32;
        for _ in 0..15 {
            let p = pose_at(0.0, y);
            if let Some(o) = st.step(
                1,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) {
                max_sy = max_sy.max(o.shift_local.y);
                min_pitch = min_pitch.min(o.pitch_rad.to_degrees());
            }
        }
        assert!(
            max_sy > 0.045,
            "frontal crash should throw head forward past cruising clamp, got {max_sy}"
        );
        assert!(
            min_pitch < -4.0,
            "frontal crash should pitch nose down, got {min_pitch}"
        );

        st.reset();
        let mut y_r = 0.0;
        for _ in 0..15 {
            let p = pose_at(0.0, y_r);
            st.step(
                2,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let mut min_sy = 0.0f32;
        let mut max_pitch = 0.0f32;
        for _ in 0..15 {
            y_r += 15.0 * dt as f64;
            let p = pose_at(0.0, y_r);
            if let Some(o) = st.step(
                2,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) {
                min_sy = min_sy.min(o.shift_local.y);
                max_pitch = max_pitch.max(o.pitch_rad.to_degrees());
            }
        }
        assert!(
            min_sy < -0.02,
            "rear-end hit should push head backward, got {min_sy}"
        );
        assert!(
            min_sy.abs() < max_sy,
            "rear headrest travel should stay smaller than frontal lunge"
        );
        assert!(
            max_pitch > 1.5,
            "rear-end hit should tilt nose up, got {max_pitch}"
        );

        st.reset();
        let mut x_s = 0.0;
        for _ in 0..15 {
            let p = pose_at(x_s, 0.0);
            st.step(
                3,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let mut min_sx = 0.0f32;
        let mut min_roll = 0.0f32;
        for _ in 0..15 {
            x_s += 15.0 * dt as f64;
            let p = pose_at(x_s, 0.0);
            if let Some(o) = st.step(
                3,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) {
                min_sx = min_sx.min(o.shift_local.x);
                min_roll = min_roll.min(o.roll_rad.to_degrees());
            }
        }
        assert!(
            min_sx < -0.03,
            "left T-bone should throw head left, got {min_sx}"
        );
        assert!(
            min_roll < -2.5,
            "left T-bone should roll left toward impact, got {min_roll}"
        );

        st.reset();
        let (mut xo, mut yo) = (0.0, 0.0);
        for _ in 0..15 {
            xo += 10.0 * dt as f64;
            yo += 10.0 * dt as f64;
            let p = pose_at(xo, yo);
            st.step(
                4,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let mut ob_sx = 0.0f32;
        let mut ob_sy = 0.0f32;
        for _ in 0..15 {
            let p = pose_at(xo, yo);
            if let Some(o) = st.step(
                4,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) {
                ob_sx = ob_sx.max(o.shift_local.x);
                ob_sy = ob_sy.max(o.shift_local.y);
            }
        }
        assert!(
            ob_sx > 0.02 && ob_sy > 0.03,
            "45-deg impact should move head diagonally: sx={ob_sx}, sy={ob_sy}"
        );

        st.reset();
        let radius = 30.0f64;
        let omega = 1.0f64;
        let mut theta = 0.0f64;
        for i in 0..45 {
            theta += omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            let p = Pose {
                right: Vec3::new(-c, s, 0.0),
                fwd: Vec3::new(-s, -c, 0.0),
                up: Vec3::new(0.0, 0.0, 1.0),
                pos: [radius * theta.cos(), -radius * theta.sin(), 0.0],
                sector: [0, 0],
            };
            st.step(
                5,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 12 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "false side impact in 3g steady turn at frame {i}"
                );
            }
        }
    }

    #[test]
    fn watercraft_levels_waves_leans_into_carves_and_looks_into_turn() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;

        // Cresting a +20 deg wake with -10 deg nose-down resting camera pitch keeps full blend and counter-pitches down
        let pitch = 20.0f32.to_radians();
        let (sp, cp) = pitch.sin_cos();
        let cam_pitch = 10.0f32.to_radians();
        let (scp, ccp) = cam_pitch.sin_cos();
        let mut out = None;
        for i in 0..50 {
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cp, sp),
                up: Vec3::new(0.0, -sp, cp),
                pos: [0.0, 14.0 * i as f64 * dt as f64, 0.0],
                sector: [0, 0],
            };
            let cam_fwd = Vec3::new(0.0, ccp, scp);
            out = st.step(
                10,
                p,
                p.right,
                cam_fwd,
                VehicleClass::Watercraft,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let o = out.unwrap();
        assert!(
            st.last_trace.blend > 0.99,
            "nose-down resting boat pitch should keep full blend, got {}",
            st.last_trace.blend
        );
        assert!(
            o.pitch_rad.to_degrees() < -6.0,
            "20 deg wake crest should counter-pitch toward horizon, got {:.2}",
            o.pitch_rad.to_degrees()
        );

        // Right carving turn (+yaw_rate, right bank +22 deg, stern-out slip v_right < 0):
        // camera must look right (+yaw), counter-roll left (-roll), and shift head right (+sx)
        st.reset();
        let bank = 22.0f32.to_radians();
        let (sb, cb) = bank.sin_cos();
        let omega = 1.0f64;
        let speed = 15.0f64;
        let mut theta = 0.0f64;
        let mut pos = [0.0f64, 0.0, 0.0];
        let mut carve_out = None;
        for _ in 0..60 {
            theta += omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            let fwd = Vec3::new(s, c, 0.0);
            let flat_right = Vec3::new(c, -s, 0.0);
            // Boat travels forward + stern-out skid (velocity slightly left of bow -> negative v_right)
            let vel = fwd.scale(speed as f32).add(flat_right.scale(-5.0));
            pos[0] += vel.x as f64 * dt as f64;
            pos[1] += vel.y as f64 * dt as f64;
            let right = Vec3::new(flat_right.x * cb, flat_right.y * cb, -sb);
            let up = right.cross(fwd).normalized().unwrap();
            let p = Pose {
                right,
                fwd,
                up,
                pos,
                sector: [0, 0],
            };
            carve_out = st.step(
                11,
                p,
                p.right,
                p.fwd,
                VehicleClass::Watercraft,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let co = carve_out.unwrap();
        assert!(
            co.yaw_rad.to_degrees() > 6.0,
            "boat carving right with stern slip should look right, got {:.2}",
            co.yaw_rad.to_degrees()
        );
        assert!(
            co.roll_rad.to_degrees() < -8.0,
            "22 deg right bank should counter-roll left, got {:.2}",
            co.roll_rad.to_degrees()
        );
        assert!(
            co.shift_local.x > 0.025,
            "22 deg right carve at speed should lean head right, got {:.4}",
            co.shift_local.x
        );

        // Idle kayak bobbing at 20 deg roll should still level roll, without shifting head sideways
        st.reset();
        let mut idle_out = None;
        for _ in 0..40 {
            let p = Pose {
                right: Vec3::new(cb, 0.0, -sb),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sb, 0.0, cb),
                pos: [0.0, 0.0, 0.0],
                sector: [0, 0],
            };
            idle_out = st.step(
                12,
                p,
                p.right,
                p.fwd,
                VehicleClass::Watercraft,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let io = idle_out.unwrap();
        assert!(
            io.roll_rad.to_degrees() < -8.0,
            "idle boat roll should still level toward horizon"
        );
        assert!(
            io.shift_local.x.abs() < 0.002,
            "idle boat should not shift head sideways, got {:.4}",
            io.shift_local.x
        );
    }

    #[test]
    fn vertical_landing_and_wave_slam_compress_head_down_and_nod_pitch() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;
        let pose_at_z = |y: f64, z: f64| Pose {
            right: Vec3::new(1.0, 0.0, 0.0),
            fwd: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            pos: [0.0, y, z],
            sector: [0, 0],
        };

        // Falling off a storm wave (-5 m/s vertical) while moving forward at 15 m/s
        let (mut y, mut z) = (0.0, 4.0);
        for _ in 0..20 {
            y += 15.0 * dt as f64;
            z -= 5.0 * dt as f64;
            let p = pose_at_z(y, z);
            st.step(
                20,
                p,
                p.right,
                p.fwd,
                VehicleClass::Watercraft,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        // Splashdown: vertical velocity abruptly arrested to 0 m/s
        let mut min_sz = 0.0f32;
        let mut min_pitch = 0.0f32;
        for _ in 0..25 {
            y += 15.0 * dt as f64;
            let p = pose_at_z(y, z);
            if let Some(o) = st.step(
                20,
                p,
                p.right,
                p.fwd,
                VehicleClass::Watercraft,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) {
                min_sz = min_sz.min(o.shift_local.z);
                min_pitch = min_pitch.min(o.pitch_rad.to_degrees());
            }
        }
        assert!(
            min_sz < -0.025,
            "wave slam should compress head downward, got {min_sz:.4}"
        );
        assert!(
            min_pitch < -1.0,
            "wave slam should nod pitch forward/down, got {min_pitch:.2}"
        );

        // Normal gentle road/wave heave (< 0.8 g) must not trigger a landing kick
        st.reset();
        let mut t = 0.0f64;
        for i in 0..90 {
            t += dt as f64;
            let z_bob = 0.25 * (t * 2.5).sin();
            let p = pose_at_z(12.0 * t, z_bob);
            st.step(
                21,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 12 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "gentle heave should not trigger landing kick at frame {i}"
                );
            }
        }

        // Smooth valley floor at 35 m/s, pitch_rate = 0.45 rad/s (1.6 g centripetal along up) must not fire
        st.reset();
        let valley_speed = 35.0f64;
        let pitch_rate = 0.45f64;
        let valley_r = valley_speed / pitch_rate;
        let mut ang = -0.35f64;
        for i in 0..60 {
            ang += pitch_rate * dt as f64;
            let (sa, ca) = (ang.sin() as f32, ang.cos() as f32);
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, ca, sa),
                up: Vec3::new(0.0, -sa, ca),
                pos: [0.0, valley_r * ang.sin(), -valley_r * ang.cos()],
                sector: [0, 0],
            };
            st.step(
                22,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 18 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "smooth valley must not fire landing kick at frame {i}"
                );
            }
        }

        // Motorbike leaned 55 deg in a steady 1.53 g corner must not fire vertical landing kicks
        st.reset();
        let lean = 55.0f32.to_radians();
        let (sl, cl) = lean.sin_cos();
        let turn_r = 40.0f64;
        let turn_omega = (1.53 * GRAVITY as f64 / turn_r).sqrt();
        let mut theta = 0.0f64;
        for i in 0..60 {
            theta += turn_omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            let fwd = Vec3::new(-s, c, 0.0);
            let flat_right = Vec3::new(c, s, 0.0);
            let right = Vec3::new(flat_right.x * cl, flat_right.y * cl, sl);
            let up = right.cross(fwd).normalized().unwrap();
            let p = Pose {
                right,
                fwd,
                up,
                pos: [turn_r * theta.cos(), turn_r * theta.sin(), 0.0],
                sector: [0, 0],
            };
            st.step(
                23,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 18 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "banked bike turn must not fire landing kick at frame {i}"
                );
            }
        }

        // Inverted car in free fall (up = -Z, accelerating at -1.2 g world Z) must not fire landing kicks
        st.reset();
        let mut vz = 0.0f64;
        let mut z_inv = 50.0f64;
        for i in 0..40 {
            vz -= 1.2 * GRAVITY as f64 * dt as f64;
            z_inv += vz * dt as f64;
            let p = Pose {
                right: Vec3::new(-1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(0.0, 0.0, -1.0),
                pos: [0.0, 15.0 * i as f64 * dt as f64, z_inv],
                sector: [0, 0],
            };
            st.step(
                24,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 12 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "inverted free fall must not fire landing kick at frame {i}"
                );
            }
        }
    }

    #[test]
    fn plane_pulls_g_sinks_into_seat_rolls_with_inertia_and_floats_inverted() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;

        // Coordinated 60 deg right bank at 50 m/s (2g proper load, +1g delta -> sink into seat, look right & up into pull, zero landing kick)
        let bank = 60.0f32.to_radians();
        let (sb, cb) = bank.sin_cos();
        let speed = 50.0f64;
        let lat_a = GRAVITY as f64 * (bank as f64).tan(); // sqrt(3)*g
        let radius = speed * speed / lat_a;
        let omega = speed / radius;
        let mut theta = 0.0f64;
        let mut bank_out = None;
        for i in 0..80 {
            theta += omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            let fwd = Vec3::new(s, c, 0.0);
            let flat_right = Vec3::new(c, -s, 0.0);
            let right = Vec3::new(flat_right.x * cb, flat_right.y * cb, -sb);
            let up = right.cross(fwd).normalized().unwrap();
            let p = Pose {
                right,
                fwd,
                up,
                pos: [-radius * theta.cos(), radius * theta.sin(), 100.0],
                sector: [0, 0],
            };
            bank_out = st.step(
                30,
                p,
                p.right,
                p.fwd,
                VehicleClass::Plane,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if i >= 20 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "coordinated 2g plane bank must not false-trigger landing at frame {i}"
                );
            }
        }
        let bo = bank_out.unwrap();
        assert!(
            bo.shift_local.z < -0.010,
            "2g bank should sink pilot into seat, got {:.4}",
            bo.shift_local.z
        );
        assert!(
            bo.shift_local.x.abs() < 0.004,
            "coordinated bank should have minimal sideways throw, got {:.4}",
            bo.shift_local.x
        );
        assert!(
            bo.yaw_rad.to_degrees() > 2.5,
            "60 deg right bank should look right into turn, got {:.2}",
            bo.yaw_rad.to_degrees()
        );
        assert!(
            bo.pitch_rad.to_degrees() > 2.0,
            "2g pull into bank should pitch gaze up into turn, got {:.2}",
            bo.pitch_rad.to_degrees()
        );
        assert!(
            (-7.2..=-3.0).contains(&bo.roll_rad.to_degrees()),
            "60 deg right bank should apply mild OKCR counter-roll, got {:.2}",
            bo.roll_rad.to_degrees()
        );

        // Fast right roll (+60 deg/s): head roll lags left (negative roll offset)
        st.reset();
        let roll_rate = 60.0f32.to_radians();
        let mut roll_out = None;
        for i in 0..25 {
            let a = roll_rate * i as f32 * dt;
            let (sa, ca) = a.sin_cos();
            let p = Pose {
                right: Vec3::new(ca, 0.0, -sa),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sa, 0.0, ca),
                pos: [0.0, 50.0 * i as f64 * dt as f64, 100.0],
                sector: [0, 0],
            };
            roll_out = st.step(
                31,
                p,
                p.right,
                p.fwd,
                VehicleClass::Plane,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let ro = roll_out.unwrap();
        assert!(
            ro.roll_rad.to_degrees() < -1.5,
            "fast right roll should lag left, got {:.2}",
            ro.roll_rad.to_degrees()
        );

        // Steady inverted level flight (up = -Z): pilot hangs toward canopy (+sz), yaw stays centered
        st.reset();
        let mut inv_out = None;
        for i in 0..60 {
            let p = Pose {
                right: Vec3::new(-1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(0.0, 0.0, -1.0),
                pos: [0.0, 50.0 * i as f64 * dt as f64, 100.0],
                sector: [0, 0],
            };
            inv_out = st.step(
                32,
                p,
                p.right,
                p.fwd,
                VehicleClass::Plane,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let io = inv_out.unwrap();
        assert!(
            io.shift_local.z > 0.020,
            "inverted cruise should float pilot toward canopy, got {:.4}",
            io.shift_local.z
        );
        assert!(
            io.yaw_rad.to_degrees().abs() < 0.2,
            "inverted cruise should keep yaw centered, got {:.2}",
            io.yaw_rad.to_degrees()
        );

        // High-speed jet snap pull-up + side slip at 120 m/s must not fire mid-air impact kicks
        st.reset();
        let (mut jx, mut jy, mut jz) = (0.0f64, 0.0f64, 300.0f64);
        let (mut jvx, mut jvz) = (0.0f64, 0.0f64);
        for i in 0..45 {
            if (15..25).contains(&i) {
                jvx += 35.0 * dt as f64;
                jvz += 40.0 * dt as f64;
            }
            jx += jvx * dt as f64;
            jy += 120.0 * dt as f64;
            jz += jvz * dt as f64;
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(0.0, 0.0, 1.0),
                pos: [jx, jy, jz],
                sector: [0, 0],
            };
            st.step(
                35,
                p,
                p.right,
                p.fwd,
                VehicleClass::Plane,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            assert_eq!(
                st.last_trace.impact_kick, 0.0,
                "high-speed jet maneuver must not fire impact kick at frame {i}"
            );
        }
    }

    #[test]
    fn helicopter_stabilizes_tilt_looks_into_turns_and_keeps_blend() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;

        // Forward cruise pitched -22 deg nose-down with -9 deg nose-down resting camera offset:
        // must keep full blend and lift gaze gently toward horizon
        let vp = (-22.0f32).to_radians();
        let (svp, cvp) = vp.sin_cos();
        let cp = (-31.0f32).to_radians();
        let (scp, ccp) = cp.sin_cos();
        let mut out = None;
        for i in 0..60 {
            let p = Pose {
                right: Vec3::new(1.0, 0.0, 0.0),
                fwd: Vec3::new(0.0, cvp, svp),
                up: Vec3::new(0.0, -svp, cvp),
                pos: [0.0, 30.0 * i as f64 * dt as f64, 80.0],
                sector: [0, 0],
            };
            let cam_fwd = Vec3::new(0.0, ccp, scp);
            out = st.step(
                33,
                p,
                p.right,
                cam_fwd,
                VehicleClass::Helicopter,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let o = out.unwrap();
        assert!(
            st.last_trace.blend > 0.99,
            "heli -9 deg resting camera pitch should keep full blend, got {}",
            st.last_trace.blend
        );
        assert!(
            o.pitch_rad.to_degrees() > 2.5,
            "heli -22 deg forward cruise should lift gaze toward horizon, got {:.2}",
            o.pitch_rad.to_degrees()
        );

        // Banked right turn (+yaw_rate, +30 deg right bank, lateral skid):
        // must look right (+yaw) and gently counter-roll left (-roll)
        st.reset();
        let bank = 30.0f32.to_radians();
        let (sb, cb) = bank.sin_cos();
        let omega = 0.5f64;
        let mut theta = 0.0f64;
        let mut pos = [0.0f64, 0.0, 80.0];
        let mut turn_out = None;
        for _ in 0..60 {
            theta += omega * dt as f64;
            let (s, c) = (theta.sin() as f32, theta.cos() as f32);
            let fwd = Vec3::new(s, c, 0.0);
            let flat_right = Vec3::new(c, -s, 0.0);
            let vel = fwd.scale(25.0).add(flat_right.scale(-4.0));
            pos[0] += vel.x as f64 * dt as f64;
            pos[1] += vel.y as f64 * dt as f64;
            let right = Vec3::new(flat_right.x * cb, flat_right.y * cb, -sb);
            let up = right.cross(fwd).normalized().unwrap();
            let p = Pose {
                right,
                fwd,
                up,
                pos,
                sector: [0, 0],
            };
            turn_out = st.step(
                34,
                p,
                p.right,
                p.fwd,
                VehicleClass::Helicopter,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let to = turn_out.unwrap();
        assert!(
            to.yaw_rad.to_degrees() > 3.5,
            "heli turning right should look right despite skid, got {:.2}",
            to.yaw_rad.to_degrees()
        );
        assert!(
            to.roll_rad.to_degrees() < -4.0,
            "heli 30 deg right bank should gently counter-roll left, got {:.2}",
            to.roll_rad.to_degrees()
        );
    }

    #[test]
    fn car_and_quad_level_side_slope_camber_with_deadzone_and_upright_guard() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;

        // 1.5 deg road crown sits inside the 2 deg deadzone -> zero camber roll
        let crown = 1.5f32.to_radians();
        let (sc, cc) = crown.sin_cos();
        for i in 0..40 {
            let p = Pose {
                right: Vec3::new(cc, 0.0, -sc),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(sc, 0.0, cc),
                pos: [0.0, 10.0 * i as f64 * dt as f64, 0.0],
                sector: [0, 0],
            };
            let o = st.step(
                40,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if let Some(o) = o {
                assert!(
                    o.roll_rad.to_degrees().abs() < 0.05,
                    "1.5 deg road crown should stay in deadzone, got {:.3}",
                    o.roll_rad.to_degrees()
                );
            }
        }

        // 20 deg right side-slope -> car counter-rolls left ~4.5 deg; quad counter-rolls ~6.3 deg
        let slope = 20.0f32.to_radians();
        let (ss, cs) = slope.sin_cos();
        st.reset();
        let mut car_out = None;
        for i in 0..60 {
            let p = Pose {
                right: Vec3::new(cs, 0.0, -ss),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(ss, 0.0, cs),
                pos: [0.0, 10.0 * i as f64 * dt as f64, 0.0],
                sector: [0, 0],
            };
            car_out = st.step(
                41,
                p,
                p.right,
                p.fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let car_roll = car_out.unwrap().roll_rad.to_degrees();
        assert!(
            car_roll < -3.5 && car_roll > -5.5,
            "20 deg side-slope car roll expected ~-4.5 deg, got {car_roll:.2}"
        );

        st.reset();
        let mut quad_out = None;
        for i in 0..60 {
            let p = Pose {
                right: Vec3::new(cs, 0.0, -ss),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(ss, 0.0, cs),
                pos: [0.0, 10.0 * i as f64 * dt as f64, 0.0],
                sector: [0, 0],
            };
            quad_out = st.step(
                42,
                p,
                p.right,
                p.fwd,
                VehicleClass::Quad,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let quad_roll = quad_out.unwrap().roll_rad.to_degrees();
        assert!(
            quad_roll < car_roll - 1.0,
            "quad camber leveling ({quad_roll:.2}) should exceed car ({car_roll:.2})"
        );

        // Upside-down car must not apply camber leveling
        st.reset();
        for _ in 0..40 {
            let p = Pose {
                right: Vec3::new(-cs, 0.0, -ss),
                fwd: Vec3::new(0.0, 1.0, 0.0),
                up: Vec3::new(-ss, 0.0, -cs),
                pos: [0.0, 0.0, 0.0],
                sector: [0, 0],
            };
            assert!(
                st.step(
                    43,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Car,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg
                )
                .is_none()
            );
        }
    }

    #[test]
    fn hard_brake_to_stop_rebounds_once_without_firing_on_coast_or_wall_crash() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 60.0;
        let pose_at = |y: f64| Pose {
            right: Vec3::new(1.0, 0.0, 0.0),
            fwd: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            pos: [0.0, y, 0.0],
            sector: [0, 0],
        };

        // Cruise at 12 m/s, then brake at -1.0 g all the way to 0 m/s
        let mut y = 0.0f64;
        let mut v = 12.0f64;
        for _ in 0..20 {
            y += v * dt as f64;
            st.step(
                50,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        let mut max_rebound_pitch = 0.0f32;
        let mut min_rebound_sy = 0.0f32;
        for _ in 0..120 {
            v = (v - 1.0 * GRAVITY as f64 * dt as f64).max(0.0);
            y += v * dt as f64;
            if let Some(o) = st.step(
                50,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) && v < 0.8
            {
                max_rebound_pitch = max_rebound_pitch.max(o.pitch_rad.to_degrees());
                min_rebound_sy = min_rebound_sy.min(o.shift_local.y);
            }
        }
        assert!(
            max_rebound_pitch > 0.6,
            "hard brake-to-stop should rebound pitch upward, got {max_rebound_pitch:.2}"
        );
        assert!(
            min_rebound_sy < -0.004,
            "hard brake-to-stop should rock head back, got {min_rebound_sy:.4}"
        );

        // Hard brake from 20 m/s -> 10 m/s, then gentle coast for 3 s to a stop -> no rebound kick at stop
        st.reset();
        y = 0.0;
        v = 20.0;
        for _ in 0..20 {
            y += v * dt as f64;
            st.step(
                51,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        for _ in 0..60 {
            v = (v - 1.0 * GRAVITY as f64 * dt as f64).max(10.0);
            y += v * dt as f64;
            st.step(
                51,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        for _ in 0..220 {
            v = (v - 0.15 * GRAVITY as f64 * dt as f64).max(0.0);
            y += v * dt as f64;
            st.step(
                51,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            if v < 1.0 {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "gentle coast after earlier brake should not fire impact kick"
                );
                assert_eq!(
                    st.stop_rebound.val, 0.0,
                    "gentle coast after earlier brake should not fire stop rebound"
                );
            }
        }

        // Wall crash from 18 m/s -> 0 m/s clears brake_peak_g and does not fire an extra stop rebound
        st.reset();
        y = 0.0;
        for _ in 0..20 {
            y += 18.0 * dt as f64;
            st.step(
                52,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        for _ in 0..30 {
            st.step(
                52,
                pose_at(y),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
        }
        assert_eq!(st.brake_peak_g, 0.0, "wall crash should clear brake_peak_g");
    }

    #[test]
    fn high_speed_swerve_does_not_trigger_side_impact_kick() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let dt = 1.0 / 30.0;
        let speed = 45.0f64;
        let mut x = 0.0f64;
        let mut y = 0.0f64;
        let mut course = 0.0f64;

        // S-swerve at 45 m/s where body heading leads course angle by ~8 deg
        for i in 0..150 {
            let t = i as f64 * dt as f64;
            let omega_course = 0.42 * (t * 4.0).sin(); // ~1.9 g peak lateral accel
            course += omega_course * dt as f64;
            let body_yaw = course + 0.14 * (t * 4.0 + 0.8).sin(); // nose whips ahead of path
            x += speed * course.sin() * dt as f64;
            y += speed * course.cos() * dt as f64;
            let fwd = Vec3::new(body_yaw.sin() as f32, body_yaw.cos() as f32, 0.0);
            let right = Vec3::new(body_yaw.cos() as f32, -body_yaw.sin() as f32, 0.0);
            let pose = Pose {
                right,
                fwd,
                up: Vec3::new(0.0, 0.0, 1.0),
                pos: [x, y, 0.0],
                sector: [0, 0],
            };
            if let Some(o) = st.step(
                60,
                pose,
                right,
                fwd,
                VehicleClass::Car,
                false,
                true,
                dt,
                dt,
                &cfg,
            ) && i > 10
            {
                assert_eq!(
                    st.last_trace.impact_kick, 0.0,
                    "swerve frame {i} should not fire a side-impact kick, got {:.2}",
                    st.last_trace.impact_kick
                );
                assert!(
                    o.shift_local.x.abs() <= cfg.max_pos_offset_m + 1e-4,
                    "swerve frame {i} shift_x {:.4} exceeded max_pos_offset_m",
                    o.shift_local.x
                );
            }
        }
    }

    fn gearbox(gear: i32, next: i32, throttle: f32, engine_speed: f32) -> Gearbox {
        Gearbox {
            gear,
            next,
            first: 1,
            throttle,
            engine_speed,
        }
    }

    /// Drives a car straight from 10 m/s through frames of acceleration and gearbox state.
    /// Returns the pitch in degrees and the forward head shift of each frame.
    fn drive_geared(cfg: &DriveCamConfig, frames: &[(f32, Gearbox)]) -> Vec<(f32, f32)> {
        let mut st = DriveCamState::default();
        let dt = 0.02;
        let (mut y, mut v) = (0.0f64, 10.0f32);
        frames
            .iter()
            .map(|&(accel, gb)| {
                v += accel * dt;
                y += f64::from(v * dt);
                let p = identity_pose(0.0, y, 0.0);
                st.set_gearbox(Some(gb));
                st.step(
                    0x4242_0000,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Car,
                    false,
                    true,
                    dt,
                    dt,
                    cfg,
                )
                .map_or((0.0, 0.0), |o| (o.pitch_rad.to_degrees(), o.shift_local.y))
            })
            .collect()
    }

    /// Returns the per-frame difference the shift jolt makes to pitch and forward shift.
    fn gear_jolt_effect(frames: &[(f32, Gearbox)]) -> Vec<(f32, f32)> {
        let on = DriveCamConfig::default();
        let off = DriveCamConfig {
            shift_jolt_enabled: false,
            ..DriveCamConfig::default()
        };
        drive_geared(&on, frames)
            .into_iter()
            .zip(drive_geared(&off, frames))
            .map(|((p1, s1), (p0, s0))| (p1 - p0, s1 - s0))
            .collect()
    }

    #[test]
    fn upshift_under_power_nods_forward_then_pushes_back() {
        let pull = 6.0;
        let frames = [
            vec![(pull, gearbox(2, 2, 1.0, 600.0)); 100],
            vec![(0.0, gearbox(2, 3, 0.0, 600.0)); 20],
            vec![(pull * 0.75, gearbox(3, 3, 1.0, 450.0)); 100],
        ]
        .concat();
        let on = drive_geared(&DriveCamConfig::default(), &frames);
        let off = drive_geared(
            &DriveCamConfig {
                shift_jolt_enabled: false,
                ..DriveCamConfig::default()
            },
            &frames,
        );
        let pulling = on[99].0;
        let pushed = off[219].0;

        // 0.3 s into the cut the head has reached the unpowered pose, while the measured motion is still on its way
        let (cut_on, cut_off) = (on[115], off[115]);
        assert!(
            cut_on.0 < 0.1 * pulling,
            "the drive cut should nod the head forward, got {} of {pulling}",
            cut_on.0
        );
        assert!(
            cut_off.0 > 0.2 * pulling,
            "without the jolt the head is still lagging, got {}",
            cut_off.0
        );
        assert!(
            cut_on.1 > cut_off.1 + 0.004,
            "the head should move forward with the nod, got {} vs {}",
            cut_on.1,
            cut_off.1
        );

        let back = on[130].0;
        assert!(
            back > 0.8 * pushed && off[130].0 < 0.5 * pushed,
            "the new gear should push the head back at once, got {back}"
        );
        let peak = on[120..].iter().map(|o| o.0).fold(0.0, f32::max);
        assert!(
            peak < pulling,
            "the higher gear pulls less than the lower one, got {peak} over {pulling}"
        );

        let settled = on[200..]
            .iter()
            .zip(&off[200..])
            .map(|(a, b)| (a.0 - b.0).abs())
            .fold(0.0, f32::max);
        assert!(
            settled < 0.02,
            "the head should hand back to the measured motion, got {settled}"
        );
    }

    #[test]
    fn shifts_without_drive_leave_the_head_alone() {
        let coasting = [
            vec![(-0.5, gearbox(2, 2, 0.0, 400.0)); 100],
            vec![(-0.5, gearbox(2, 3, 0.0, 400.0)); 15],
            vec![(-0.5, gearbox(3, 3, 0.0, 300.0)); 50],
        ]
        .concat();
        let hunting: Vec<_> = (0..200)
            .map(|i| {
                (
                    0.0,
                    if (i / 10) % 2 == 0 {
                        gearbox(6, 6, 1.0, 650.0)
                    } else {
                        gearbox(6, 7, 0.0, 650.0)
                    },
                )
            })
            .collect();
        let out_of_reverse = [
            vec![(3.0, gearbox(0, 0, 1.0, 300.0)); 100],
            vec![(3.0, gearbox(0, 1, 0.0, 300.0)); 50],
        ]
        .concat();
        for (name, frames) in [
            ("coasting", coasting),
            ("hunting at top speed", hunting),
            ("reverse to first", out_of_reverse),
        ] {
            let peak = gear_jolt_effect(&frames)
                .iter()
                .map(|e| e.0.abs().max(e.1.abs() * 100.0))
                .fold(0.0, f32::max);
            assert!(peak < 1e-4, "{name} should not jolt, got {peak}");
        }
    }

    #[test]
    fn wheelie_upshift_nods_no_deeper_than_on_flat_ground() {
        let pull = 2.0;
        let frames = [
            vec![(pull, gearbox(2, 2, 1.0, 600.0)); 100],
            vec![(0.0, gearbox(2, 3, 0.0, 600.0)); 20],
            vec![(pull * 0.75, gearbox(3, 3, 1.0, 450.0)); 60],
        ]
        .concat();
        let nod = |pitch_deg: f32, jolt: bool| -> Vec<f32> {
            let cfg = DriveCamConfig {
                shift_jolt_enabled: jolt,
                ..DriveCamConfig::default()
            };
            let (s, c) = pitch_deg.to_radians().sin_cos();
            let mut st = DriveCamState::default();
            let dt = 0.02;
            let (mut y, mut v) = (0.0f64, 10.0f32);
            frames
                .iter()
                .map(|&(accel, gb)| {
                    v += accel * dt;
                    y += f64::from(v * dt);
                    let p = Pose {
                        right: Vec3::new(1.0, 0.0, 0.0),
                        fwd: Vec3::new(0.0, c, s),
                        up: Vec3::new(0.0, -s, c),
                        pos: [0.0, y, 0.0],
                        sector: [0, 0],
                    };
                    st.set_gearbox(Some(gb));
                    st.step(
                        0x4242_1000,
                        p,
                        p.right,
                        p.fwd,
                        VehicleClass::Motorbike,
                        false,
                        true,
                        dt,
                        dt,
                        &cfg,
                    )
                    .map_or(0.0, |o| o.pitch_rad.to_degrees())
                })
                .collect()
        };
        let deepest = |pitch_deg: f32| {
            nod(pitch_deg, true)
                .iter()
                .zip(nod(pitch_deg, false))
                .map(|(a, b)| a - b)
                .fold(0.0, f32::min)
        };
        let (flat, wheelie) = (deepest(0.0), deepest(30.0));
        assert!(flat < -0.05, "a flat upshift should nod, got {flat}");
        assert!(
            wheelie > 1.3 * flat,
            "a wheelie is not a climb, so it should nod like flat ground: {wheelie} vs {flat}"
        );
    }

    #[test]
    fn config_parse_overrides_and_clamps() {
        assert_eq!(
            DriveCamConfig::parse(DriveCamConfig::default_ini()),
            DriveCamConfig::default()
        );

        let cfg = DriveCamConfig::parse(
            "enabled = off\ndrift_look_strength = 9.0\nmax_yaw_deg = 35\nyaw_release_secs = 0.42\nbrake_stop_rebound = 0.75\ncamber_roll_level = 0.35\nbike_wheelie_level = 0.65\nbike_stoppie_level = 0.30\nbike_roll_level = 0.60\nbike_roll_max_deg = 25\nbike_lean_shift_m = 0.07\nbike_lean_drop_m = 0.025\nbike_wheelie_peek_m = 0.28\nbike_wheelie_peek_roll_deg = 7.5\nquad_lean_shift_m = 0.08\nquad_lean_drop_m = 0.03\nquad_lean_roll_deg = 5.5\nboat_pitch_level = 0.55\nboat_roll_level = 0.60\nboat_lean_shift_m = 0.05\nboat_bump_scale = 2.0\naircraft_enabled = off\naircraft_g_sink_m_per_g = 0.02\naircraft_look_strength = 0.8\naircraft_roll_inertia = 0.7\nplane_horizon_level = 0.22\nheli_horizon_level = 0.25\nimpact_front_shift_m = 0.07\nimpact_rear_shift_m = 0.025\nimpact_side_shift_m = 0.05\nimpact_side_roll_deg = 4.5\nimpact_vertical_shift_m = 0.065\nimpact_rebound = 0.5\n",
        );
        assert!(!cfg.enabled);
        assert_eq!(cfg.drift_look_strength, 1.2);
        assert_eq!(cfg.max_yaw_deg, 35.0);
        assert_eq!(cfg.yaw_release_secs, 0.42);
        assert_eq!(cfg.brake_stop_rebound, 0.75);
        assert_eq!(cfg.camber_roll_level, 0.35);
        assert_eq!(cfg.bike_wheelie_level, 0.65);
        assert_eq!(cfg.bike_stoppie_level, 0.30);
        assert_eq!(cfg.bike_roll_level, 0.60);
        assert_eq!(cfg.bike_roll_max_deg, 25.0);
        assert_eq!(cfg.bike_lean_shift_m, 0.07);
        assert_eq!(cfg.bike_lean_drop_m, 0.025);
        assert_eq!(cfg.bike_wheelie_peek_m, 0.28);
        assert_eq!(cfg.bike_wheelie_peek_roll_deg, 7.5);
        assert_eq!(cfg.quad_lean_shift_m, 0.08);
        assert_eq!(cfg.quad_lean_drop_m, 0.03);
        assert_eq!(cfg.quad_lean_roll_deg, 5.5);
        assert_eq!(cfg.boat_pitch_level, 0.55);
        assert_eq!(cfg.boat_roll_level, 0.60);
        assert_eq!(cfg.boat_lean_shift_m, 0.05);
        assert_eq!(cfg.boat_bump_scale, 2.0);
        assert!(!cfg.aircraft_enabled);
        assert_eq!(cfg.aircraft_g_sink_m_per_g, 0.02);
        assert_eq!(cfg.aircraft_look_strength, 0.8);
        assert_eq!(cfg.aircraft_roll_inertia, 0.7);
        assert_eq!(cfg.plane_horizon_level, 0.22);
        assert_eq!(cfg.heli_horizon_level, 0.25);
        assert_eq!(cfg.impact_front_shift_m, 0.07);
        assert_eq!(cfg.impact_rear_shift_m, 0.025);
        assert_eq!(cfg.impact_side_shift_m, 0.05);
        assert_eq!(cfg.impact_side_roll_deg, 4.5);
        assert_eq!(cfg.impact_vertical_shift_m, 0.065);
        assert_eq!(cfg.impact_rebound, 0.5);

        let gears = DriveCamConfig::parse(
            "shift_jolt_enabled = off\nshift_jolt_scale = 0.6\nbrake_fov_scale = 0.5\n",
        );
        assert!(!gears.shift_jolt_enabled);
        assert_eq!(gears.shift_jolt_scale, 0.6);
        assert_eq!(gears.brake_fov_scale, 0.5);

        let clamped = DriveCamConfig::parse(
            "brake_stop_rebound = 9.0\ncamber_roll_level = 9.0\naircraft_g_sink_m_per_g = 9.0\naircraft_look_strength = 9.0\naircraft_roll_inertia = 9.0\nplane_horizon_level = 9.0\nheli_horizon_level = 9.0\nshift_jolt_scale = 9.0\nbrake_fov_scale = 9.0\n",
        );
        assert_eq!(clamped.shift_jolt_scale, 3.0);
        assert_eq!(clamped.brake_fov_scale, 2.0);
        assert_eq!(clamped.brake_stop_rebound, 1.0);
        assert_eq!(clamped.camber_roll_level, 0.6);
        assert_eq!(clamped.aircraft_g_sink_m_per_g, 0.05);
        assert_eq!(clamped.aircraft_look_strength, 1.5);
        assert_eq!(clamped.aircraft_roll_inertia, 1.0);
        assert_eq!(clamped.plane_horizon_level, 0.5);
        assert_eq!(clamped.heli_horizon_level, 0.6);
    }

    #[test]
    fn director_weight_scales_offsets_and_fov() {
        let cfg = DriveCamConfig::default();
        let run = |weight: f32| {
            let mut st = DriveCamState::default();
            st.set_director_weight(weight);
            let veh_id = 0x5555_0000;
            let dt = 0.025;
            let mut x = 0.0;
            let mut y = 0.0;
            let mut last = None;
            for _ in 0..80 {
                let p = identity_pose(x, y, 0.0);
                last = st.step(
                    veh_id,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Car,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
                x += 8.0 * dt as f64;
                y += 22.0 * dt as f64;
            }
            (last.unwrap(), st.fov_scale)
        };
        let (full, full_fov) = run(1.0);
        let (half, half_fov) = run(0.5);
        assert!((half.yaw_rad / full.yaw_rad - 0.5).abs() < 0.05);
        assert!(((half_fov - 1.0) / (full_fov - 1.0) - 0.5).abs() < 0.05);
    }

    #[test]
    fn motion_scale_scales_offsets_and_fov() {
        let run = |motion_scale: f32| {
            let cfg = DriveCamConfig {
                motion_scale,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let dt = 0.025;
            let (mut x, mut y) = (0.0, 0.0);
            let mut last = None;
            for _ in 0..80 {
                let p = identity_pose(x, y, 0.0);
                last = st.step(
                    0x5555_1000,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Car,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
                x += 8.0 * dt as f64;
                y += 22.0 * dt as f64;
            }
            (last.map_or(0.0, |o| o.yaw_rad), st.fov_scale - 1.0)
        };
        let (full_yaw, full_fov) = run(1.0);
        let (half_yaw, half_fov) = run(0.5);
        assert!(
            (half_yaw / full_yaw - 0.5).abs() < 0.05,
            "{half_yaw} of {full_yaw}"
        );
        assert!(
            (half_fov / full_fov - 0.5).abs() < 0.05,
            "{half_fov} of {full_fov}"
        );
        let (no_yaw, no_fov) = run(0.0);
        assert!(
            no_yaw.abs() < 1e-4 && no_fov.abs() < 1e-4,
            "{no_yaw} {no_fov}"
        );
    }

    fn banked_pose(bank_deg: f32, pos: [f64; 3]) -> Pose {
        let (s, c) = bank_deg.to_radians().sin_cos();
        Pose {
            right: Vec3::new(c, 0.0, -s),
            up: Vec3::new(s, 0.0, c),
            pos,
            ..identity_pose(0.0, 0.0, 0.0)
        }
    }

    #[test]
    fn horizon_leveling_keeps_its_strength_when_motion_is_scaled_down() {
        let settle =
            |class: VehicleClass, motion_scale: f32, phone_motion_scale: f32, phone: bool| {
                let cfg = DriveCamConfig {
                    motion_scale,
                    phone_motion_scale,
                    ..DriveCamConfig::default()
                };
                let mut st = DriveCamState::default();
                st.set_phone(phone);
                let dt = 0.02;
                let mut last = None;
                for i in 0..150 {
                    let p = banked_pose(30.0, [0.0, 12.0 * f64::from(i) * f64::from(dt), 0.0]);
                    last = st.step(
                        0x8888_0000,
                        p,
                        p.right,
                        p.fwd,
                        class,
                        false,
                        true,
                        dt,
                        dt,
                        &cfg,
                    );
                }
                last.unwrap_or_default()
            };
        for class in [
            VehicleClass::Car,
            VehicleClass::Motorbike,
            VehicleClass::Bicycle,
            VehicleClass::Quad,
            VehicleClass::Watercraft,
            VehicleClass::Plane,
            VehicleClass::Helicopter,
        ] {
            let full = settle(class, 1.0, 0.5, false).roll_rad.to_degrees();
            assert!(full < -2.0, "{class:?} levels a right bank, got {full}");
            for (scale, phone) in [(0.5, false), (0.1, false), (1.0, true)] {
                let roll = settle(class, scale, 0.5, phone).roll_rad.to_degrees();
                assert!(
                    (roll - full).abs() < 0.05,
                    "{class:?} at {scale}, phone {phone}: {roll} against {full}"
                );
            }
            for (scale, phone_scale) in [(0.0, 0.5), (1.0, 0.0)] {
                let off = settle(class, scale, phone_scale, true)
                    .roll_rad
                    .to_degrees();
                assert!(
                    off.abs() < 0.05,
                    "{class:?} at {scale}, phone {phone_scale} should be the plain view, got {off}"
                );
            }
        }
        let [full, half] =
            [1.0, 0.5].map(|scale| settle(VehicleClass::Motorbike, scale, 0.5, false));
        assert!(
            (half.shift_local.x / full.shift_local.x - 0.5).abs() < 0.05,
            "the lean shift is motion and still scales"
        );
    }

    #[test]
    fn aircraft_roll_inertia_and_pull_up_look_still_scale_with_motion() {
        let run = |class: VehicleClass, motion_scale: f32| {
            let cfg = DriveCamConfig {
                motion_scale,
                plane_horizon_level: 0.0,
                heli_horizon_level: 0.0,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let dt = 0.02;
            let mut last = None;
            for i in 0..60 {
                let p = banked_pose(
                    -30.0 + i as f32,
                    [0.0, 60.0 * f64::from(i) * f64::from(dt), 0.0],
                );
                last = st.step(
                    0x8888_1000,
                    p,
                    p.right,
                    p.fwd,
                    class,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
            }
            last.unwrap_or_default().roll_rad.to_degrees()
        };
        for class in [VehicleClass::Plane, VehicleClass::Helicopter] {
            let (full, half) = (run(class, 1.0), run(class, 0.5));
            assert!(
                full < -1.0,
                "{class:?} rolling right leaves the head behind, got {full}"
            );
            assert!(
                (half / full - 0.5).abs() < 0.03,
                "{class:?}: {half} of {full}"
            );
        }

        let pull = |motion_scale: f32| {
            let cfg = DriveCamConfig {
                motion_scale,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let dt = 0.02;
            let mut last = None;
            for i in 0..60 {
                let (s, c) = (i as f32 * 0.4).to_radians().sin_cos();
                let p = Pose {
                    fwd: Vec3::new(0.0, c, s),
                    up: Vec3::new(0.0, -s, c),
                    ..identity_pose(0.0, 60.0 * f64::from(i) * f64::from(dt), 0.0)
                };
                last = st.step(
                    0x8888_2000,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Plane,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
            }
            last.unwrap_or_default().pitch_rad.to_degrees()
        };
        let (full, half) = (pull(1.0), pull(0.5));
        assert!(
            full > 1.0 && (half / full - 0.5).abs() < 0.03,
            "pull-up look: {half} of {full}"
        );
    }

    #[test]
    fn look_slides_along_the_horizon_on_a_banked_vehicle() {
        let look = CameraOffset {
            yaw_rad: 10.0_f32.to_radians(),
            ..CameraOffset::default()
        };
        for bank_deg in [-40.0, 0.0, 20.0, 40.0, 55.0] {
            let p = banked_pose(bank_deg, [0.0; 3]);
            let (r, f, u, _) = apply_offset(p.right, p.fwd, p.up, Vec3::default(), look).unwrap();
            assert!(
                f.z.abs() < 1e-4,
                "bank {bank_deg}: the look dips by {}",
                f.z.asin().to_degrees()
            );
            assert!(
                (f.x.atan2(f.y).to_degrees() - 10.0).abs() < 0.01,
                "bank {bank_deg}: {f:?}"
            );
            assert!(
                (r.z - p.right.z).abs() < 1e-4,
                "bank {bank_deg}: the horizon tilt changed"
            );
            assert!(r.cross(f).sub(u).len() < 1e-4);
        }

        // Past 70 deg of bank the look turns about the camera's own up axis
        for bank_deg in [75.0, 90.0, 180.0] {
            let p = banked_pose(bank_deg, [0.0; 3]);
            let (_, f, _, _) = apply_offset(p.right, p.fwd, p.up, Vec3::default(), look).unwrap();
            let own_axis = p
                .fwd
                .scale(look.yaw_rad.cos())
                .add(p.right.scale(look.yaw_rad.sin()));
            assert!(
                f.sub(own_axis).len() < 1e-4,
                "bank {bank_deg}: {f:?} against {own_axis:?}"
            );
        }
    }

    #[test]
    fn leaned_bike_looks_into_the_turn_as_far_as_an_upright_one() {
        let look = |lean_deg: f32| {
            let cfg = DriveCamConfig {
                drift_look_strength: 0.0,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let (speed, turn_rate, dt) = (15.0f64, 0.5f32, 0.02f32);
            let (sl, cl) = lean_deg.to_radians().sin_cos();
            let (mut x, mut y) = (0.0f64, 0.0f64);
            for i in 0..100 {
                let (sh, ch) = (turn_rate * i as f32 * dt).sin_cos();
                x += speed * f64::from(sh) * f64::from(dt);
                y += speed * f64::from(ch) * f64::from(dt);
                let p = Pose {
                    right: Vec3::new(ch * cl, -sh * cl, -sl),
                    fwd: Vec3::new(sh, ch, 0.0),
                    up: Vec3::new(ch * sl, -sh * sl, cl),
                    ..identity_pose(x, y, 0.0)
                };
                st.step(
                    0x8888_3000,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Motorbike,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
            }
            st.last_yaw_deg
        };
        let (upright, leaned) = (look(0.0), look(40.0));
        assert!(upright > 3.0, "{upright}");
        assert!(
            (leaned / upright - 1.0).abs() < 0.02,
            "{leaned} leaned against {upright} upright"
        );
    }

    #[test]
    fn rolling_on_a_climb_does_not_swing_the_look() {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let (speed, dt) = (15.0f64, 0.02f32);
        let (sp, cp) = 15.0_f32.to_radians().sin_cos();
        let (level_right, level_up) = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, -sp, cp));
        let mut widest = 0.0f32;
        for i in 0..100 {
            let (sb, cb) = (-30.0 + (1.2 * i as f32 - 60.0).clamp(0.0, 60.0))
                .to_radians()
                .sin_cos();
            let along = speed * f64::from(i) * f64::from(dt);
            let p = Pose {
                right: level_right.scale(cb).sub(level_up.scale(sb)),
                fwd: Vec3::new(0.0, cp, sp),
                up: level_up.scale(cb).add(level_right.scale(sb)),
                ..identity_pose(0.0, along * f64::from(cp), along * f64::from(sp))
            };
            st.step(
                0x8888_4000,
                p,
                p.right,
                p.fwd,
                VehicleClass::Motorbike,
                false,
                true,
                dt,
                dt,
                &cfg,
            );
            widest = widest.max(st.last_yaw_deg.abs());
        }
        assert!(
            widest < 0.05,
            "looked {widest} deg aside on a straight road"
        );
    }

    #[test]
    fn steep_wheelie_does_not_blow_up_a_small_sway() {
        let widest_look = |nose_deg: f32| {
            let cfg = DriveCamConfig {
                drift_look_strength: 0.0,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let (speed, dt) = (25.0f64, 0.02f32);
            let (sn, cn) = nose_deg.to_radians().sin_cos();
            let (mut x, mut y) = (0.0f64, 0.0f64);
            let mut widest = 0.0f32;
            for i in 0..150 {
                let (sh, ch) = (0.1 * (5.0 * i as f32 * dt).sin()).sin_cos();
                x += speed * f64::from(sh) * f64::from(dt);
                y += speed * f64::from(ch) * f64::from(dt);
                let p = Pose {
                    right: Vec3::new(ch, -sh, 0.0),
                    fwd: Vec3::new(sh * cn, ch * cn, sn),
                    up: Vec3::new(-sh * sn, -ch * sn, cn),
                    ..identity_pose(x, y, 0.0)
                };
                st.step(
                    0x8888_5000,
                    p,
                    p.right,
                    p.fwd,
                    VehicleClass::Motorbike,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
                widest = widest.max(st.last_yaw_deg.abs());
            }
            widest
        };
        let (level, wheelie) = (widest_look(0.0), widest_look(55.0));
        assert!(level > 2.0, "{level}");
        assert!(
            (0.45..0.65).contains(&(wheelie / level)),
            "{wheelie} in the wheelie, {level} on level ground"
        );
    }

    const SLOPED_DT: f32 = 0.02;

    /// Returns the pitch in degrees that the vertical look adds to each frame of travel slope and body pitch.
    fn vertical_look_effect(
        class: VehicleClass,
        speed_at: impl Fn(usize) -> f32,
        frames: &[(f32, f32)],
    ) -> Vec<f32> {
        steered_vertical_look(class, speed_at, |_| 0.0, frames)
    }

    fn steered_vertical_look(
        class: VehicleClass,
        speed_at: impl Fn(usize) -> f32,
        heading_at: impl Fn(usize) -> f32,
        frames: &[(f32, f32)],
    ) -> Vec<f32> {
        let run = |vertical_look_enabled: bool| -> Vec<f32> {
            let cfg = DriveCamConfig {
                vertical_look_enabled,
                ..DriveCamConfig::default()
            };
            let mut st = DriveCamState::default();
            let (mut x, mut y, mut z) = (0.0f64, 0.0f64, 0.0f64);
            frames
                .iter()
                .enumerate()
                .map(|(i, &(slope_deg, pitch_deg))| {
                    let speed = speed_at(i);
                    let (sh, ch) = heading_at(i).sin_cos();
                    let (rise, run) = slope_deg.to_radians().sin_cos();
                    x += f64::from(speed * run * sh * SLOPED_DT);
                    y += f64::from(speed * run * ch * SLOPED_DT);
                    z += f64::from(speed * rise * SLOPED_DT);
                    let (s, c) = pitch_deg.to_radians().sin_cos();
                    let p = Pose {
                        right: Vec3::new(ch, -sh, 0.0),
                        fwd: Vec3::new(sh * c, ch * c, s),
                        up: Vec3::new(-sh * s, -ch * s, c),
                        ..identity_pose(x, y, z)
                    };
                    st.step(
                        0x7777_0000,
                        p,
                        p.right,
                        p.fwd,
                        class,
                        false,
                        true,
                        SLOPED_DT,
                        SLOPED_DT,
                        &cfg,
                    )
                    .map_or(0.0, |o| o.pitch_rad.to_degrees())
                })
                .collect()
        };
        run(true)
            .iter()
            .zip(run(false))
            .map(|(on, off)| on - off)
            .collect()
    }

    fn peaks(effect: &[f32]) -> (f32, f32) {
        effect
            .iter()
            .fold((0.0, 0.0), |(lo, hi), &e| (e.min(lo), e.max(hi)))
    }

    /// Builds ground whose slope changes evenly between two angles and stays steady at both ends.
    fn rolling_ground(from_deg: f32, to_deg: f32, turn_frames: usize) -> Vec<(f32, f32)> {
        let turn = (0..turn_frames)
            .map(|i| from_deg + (to_deg - from_deg) * i as f32 / turn_frames as f32);
        std::iter::repeat_n(from_deg, 100)
            .chain(turn)
            .chain(std::iter::repeat_n(to_deg, 150))
            .map(|slope| (slope, slope))
            .collect()
    }

    #[test]
    fn view_looks_down_over_a_crest_and_up_out_of_a_dip() {
        for class in [
            VehicleClass::Car,
            VehicleClass::Motorbike,
            VehicleClass::Bicycle,
            VehicleClass::Quad,
        ] {
            let crest = vertical_look_effect(class, |_| 20.0, &rolling_ground(10.0, -10.0, 50));
            let (down, up) = peaks(&crest);
            assert!(
                (-5.5..-2.0).contains(&down) && up < 0.1,
                "{class:?} crest: {down} to {up}"
            );
            assert!(
                crest[99].abs() < 0.05,
                "{class:?} steady climb: {}",
                crest[99]
            );
            assert!(
                crest[299].abs() < 0.1,
                "{class:?} steady descent: {}",
                crest[299]
            );

            let (down, up) = peaks(&vertical_look_effect(
                class,
                |_| 20.0,
                &rolling_ground(-10.0, 10.0, 50),
            ));
            assert!(
                (2.0..5.5).contains(&up) && down > -0.1,
                "{class:?} dip: {down} to {up}"
            );
        }
    }

    #[test]
    fn vertical_look_stays_out_of_quick_flicks_and_returns_on_the_straight() {
        // One left-right flick per second, peaking at 0.6 rad/s
        let flick = |i: usize| {
            0.6 / std::f32::consts::TAU * (std::f32::consts::TAU * i as f32 * SLOPED_DT).sin()
        };
        let crest = rolling_ground(10.0, -10.0, 50);
        for class in [VehicleClass::Car, VehicleClass::Motorbike] {
            let (straight, _) = peaks(&vertical_look_effect(class, |_| 20.0, &crest));
            let (down, up) = peaks(&steered_vertical_look(class, |_| 20.0, flick, &crest));
            assert!(
                down > 0.15 * straight && up < 0.2,
                "{class:?} flicks: {down} to {up}, straight {straight}"
            );

            let (down, _) = peaks(&steered_vertical_look(
                class,
                |_| 20.0,
                |i| 0.05 * i as f32 * SLOPED_DT,
                &crest,
            ));
            assert!(
                down < 0.95 * straight,
                "{class:?} slight bend: {down}, straight {straight}"
            );

            let later: Vec<_> = std::iter::repeat_n((10.0, 10.0), 150)
                .chain(crest.iter().copied())
                .collect();
            let flick_first = |i: usize| if i < 100 { flick(i) } else { 0.0 };
            let (down, _) = peaks(&steered_vertical_look(class, |_| 20.0, flick_first, &later));
            assert!(
                down < 0.95 * straight,
                "{class:?} straight after flicks: {down}, straight {straight}"
            );
        }
    }

    #[test]
    fn jump_looks_toward_the_landing_without_kicking_up_on_touchdown() {
        let (speed, ramp_deg) = (20.0f32, 25.0f32);
        let (rise, run) = ramp_deg.to_radians().sin_cos();
        let air_frames = (2.0 * speed * rise / GRAVITY / SLOPED_DT) as usize;
        let air = (0..air_frames).map(|i| {
            let climb = speed * rise - GRAVITY * i as f32 * SLOPED_DT;
            (climb.atan2(speed * run).to_degrees(), 10.0)
        });
        let frames: Vec<_> = std::iter::repeat_n((ramp_deg, ramp_deg), 100)
            .chain(air)
            .chain(std::iter::repeat_n((0.0, 0.0), 100))
            .collect();
        let effect = vertical_look_effect(VehicleClass::Car, |_| speed, &frames);
        let landing = 100 + air_frames;
        assert!(
            effect[landing - 1] < -3.0,
            "falling: {}",
            effect[landing - 1]
        );
        let (_, up) = peaks(&effect[landing..]);
        assert!(up < 0.5, "touchdown should not look up, got {up}");
        assert!(
            effect[frames.len() - 1].abs() < 0.05,
            "after landing: {}",
            effect[frames.len() - 1]
        );
    }

    #[test]
    fn crash_that_throws_the_car_up_does_not_look_up() {
        let hit = 100usize;
        let frames: Vec<_> = (0..hit + 20)
            .map(|i| (i.saturating_sub(hit) as f32, 0.0))
            .collect();
        let effect = vertical_look_effect(
            VehicleClass::Car,
            |i| if i < hit { 30.0 } else { 12.0 },
            &frames,
        );
        let (down, up) = peaks(&effect);
        assert!(down > -0.2 && up < 0.2, "crash: {down} to {up}");
    }

    #[test]
    fn vertical_look_ignores_wheelies_rough_ground_boats_and_aircraft() {
        let wheelie: Vec<_> = (0..200)
            .map(|i| (0.0, (i as f32 - 60.0).clamp(0.0, 35.0)))
            .collect();
        let (down, up) = peaks(&vertical_look_effect(
            VehicleClass::Motorbike,
            |_| 15.0,
            &wheelie,
        ));
        assert!(down > -0.05 && up < 0.05, "wheelie: {down} to {up}");

        // 3 m/s² RMS of vertical shake at 2 Hz, the measured level of rough grass and sand
        let speed = 10.0;
        let omega = std::f32::consts::TAU * 2.0;
        let shake_mps = 3.0 * std::f32::consts::SQRT_2 / omega;
        let rough: Vec<_> = (0..300)
            .map(|i| {
                (
                    (shake_mps * (omega * i as f32 * SLOPED_DT).sin() / speed)
                        .asin()
                        .to_degrees(),
                    0.0,
                )
            })
            .collect();
        let (down, up) = peaks(&vertical_look_effect(VehicleClass::Car, |_| speed, &rough));
        assert!(down > -0.75 && up < 0.75, "rough ground: {down} to {up}");

        for class in [
            VehicleClass::Watercraft,
            VehicleClass::Plane,
            VehicleClass::Helicopter,
        ] {
            let (down, up) = peaks(&vertical_look_effect(
                class,
                |_| 20.0,
                &rolling_ground(10.0, -10.0, 50),
            ));
            assert_eq!((down, up), (0.0, 0.0), "{class:?}");
        }
    }

    #[test]
    fn unlooked_vertical_pitch_lag_does_not_fade_car() {
        let cfg = DriveCamConfig::default();
        let run = |looked: Option<bool>, cam_fwd: Vec3| {
            let mut st = DriveCamState::default();
            st.set_looked_recently(looked);
            let veh_id = 0x6666_0000;
            let dt = 0.025;
            let mut x = 0.0;
            let mut y = 0.0;
            for _ in 0..40 {
                let p = identity_pose(x, y, 0.0);
                st.step(
                    veh_id,
                    p,
                    p.right,
                    cam_fwd,
                    VehicleClass::Car,
                    false,
                    true,
                    dt,
                    dt,
                    &cfg,
                );
                x += 8.0 * dt as f64;
                y += 18.0 * dt as f64;
            }
            st.last_trace.blend
        };
        let pitch_30 = Vec3::new(
            0.0,
            30.0_f32.to_radians().cos(),
            30.0_f32.to_radians().sin(),
        );
        let side_60 = Vec3::new(
            60.0_f32.to_radians().sin(),
            60.0_f32.to_radians().cos(),
            0.0,
        );
        assert!(run(Some(false), pitch_30) > 0.95);
        assert!(run(Some(true), pitch_30) < 0.25);
        assert!(run(Some(false), side_60) < 0.05);
    }

    #[test]
    fn eye_offset_snaps_after_a_camera_gap_and_springs_otherwise() {
        let base = EyeOffset {
            fwd: 0.03,
            up: 0.08,
            side: -0.06,
        };
        let close = |a: EyeOffset, b: EyeOffset, eps: f32| {
            (a.fwd - b.fwd).abs() < eps
                && (a.up - b.up).abs() < eps
                && (a.side - b.side).abs() < eps
        };
        let mut eye = EyeOffsetState::default();
        assert!(close(eye.step(base, 1.0, 1.0), base, 1e-6));

        let mut last = eye.step(base, 0.0, 0.016);
        assert!(last.up > 0.01 && last.up < 0.08);
        assert!(last.fwd > 0.0 && last.fwd < 0.03);
        assert!(last.side < 0.0 && last.side > -0.06);
        for _ in 0..60 {
            last = eye.step(base, 0.0, 0.016);
        }
        assert!(close(last, EyeOffset::default(), 1e-3));

        // Non-finite inputs hold current value; gap > RESET_GAP_SECS snaps cleanly
        assert_eq!(eye.step(base, f32::NAN, 0.016), last);
        assert!(close(eye.step(base, 1.0, 2.0), base, 1e-6));
        eye.reset();
        assert_eq!(eye.current(), EyeOffset::default());
    }

    #[test]
    fn getting_in_settles_gently() {
        let seat = EyeOffset {
            up: 0.1,
            ..EyeOffset::default()
        };
        let mut eye = EyeOffsetState::default();
        eye.reset();
        let up: Vec<f32> = (0..90).map(|_| eye.step(seat, 1.0, 0.016).up).collect();
        assert!(up[12] < 0.05, "too quick: {}", up[12]);
        assert!(up.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.004));
        assert!((up[89] - 0.1).abs() < 1e-3);
        // Once seated, adjusting the camera answers quickly again.
        for _ in 0..10 {
            eye.step(seat, 1.0, 0.016);
        }
        for _ in 0..30 {
            eye.step(EyeOffset::default(), 1.0, 0.016);
        }
        assert!(eye.current().up < 1e-3);
    }

    #[test]
    fn the_view_turns_to_the_front_without_a_snap() {
        let mut turn = EntryTurn::default();
        assert_eq!(turn.step(0.3, 0.0, false, 0.016), None);
        // 200 degrees one way is 160 the other.
        let mut prev = -160f32.to_radians();
        let mut frames = 0;
        while let Some((yaw, _)) = turn.step(200f32.to_radians(), 0.1, true, 0.016) {
            assert!(
                yaw >= prev && yaw - prev < 0.12,
                "jumped from {prev} to {yaw}"
            );
            prev = yaw;
            frames += 1;
            if !turn.active() {
                break;
            }
        }
        assert!(prev == 0.0 && (40..90).contains(&frames), "{frames} frames");
    }

    #[test]
    fn getting_on_a_bike_never_jumps_the_eye() {
        let cfg = DriveCamConfig::default();
        let base = cfg.eye_offset(VehicleClass::Motorbike);
        let p = identity_pose(0.0, 0.0, 0.0);
        let sideways = Vec3::new(1.0, 0.0, 0.0);
        for (cam_fwd, settled) in [(sideways, 0.0), (p.fwd, base.up)] {
            let mut st = DriveCamState::default();
            let mut eye = EyeOffsetState::default();
            let mut prev: f32 = 0.0;
            let mut widest: f32 = 0.0;
            for _ in 0..80 {
                let up = eye.step(base, st.eye_keep, 0.016).up;
                st.step(
                    0x1000,
                    p,
                    p.right,
                    cam_fwd,
                    VehicleClass::Motorbike,
                    false,
                    true,
                    0.016,
                    0.016,
                    &cfg,
                );
                assert!((up - prev).abs() < 0.015, "eye jumped from {prev} to {up}");
                prev = up;
                widest = widest.max(up);
            }
            assert!((prev - settled).abs() < 1e-3, "settled at {prev}");
            assert!(widest < settled + 0.015, "rose to {widest}");
        }
    }

    #[test]
    fn leaving_a_vehicle_at_speed_eases_the_view_back() {
        let cfg = DriveCamConfig::default();
        let at_speed = || {
            let mut st = DriveCamState::default();
            let wide = drive_straight(&mut st, &cfg, VehicleClass::Car, false, &[60.0; 200]);
            assert!(wide > 1.05, "{wide}");
            (st, wide)
        };

        let (mut st, wide) = at_speed();
        let mut prev = wide;
        for _ in 0..120 {
            st.leave_vehicle(Some(0.016));
            assert!(
                st.fov_scale <= prev && prev - st.fov_scale < 0.02,
                "{prev} to {}",
                st.fov_scale
            );
            prev = st.fov_scale;
        }
        assert_eq!(st.fov_scale, 1.0);

        for gap in [None, Some(1.0)] {
            let (mut st, _) = at_speed();
            st.leave_vehicle(gap);
            assert_eq!(st.fov_scale, 1.0);
        }
    }

    #[test]
    fn eye_keep_updates_on_first_frame_and_fades_on_bike_freelook_and_aiming() {
        // Seat positions follow the same rules with DriveCam motion on or off.
        for active in [true, false] {
            check_eye_keep(active);
        }
    }

    fn check_eye_keep(active: bool) {
        let cfg = DriveCamConfig::default();
        let mut st = DriveCamState::default();
        let p = identity_pose(0.0, 0.0, 0.0);
        let side_45 = Vec3::new(
            45.0_f32.to_radians().sin(),
            45.0_f32.to_radians().cos(),
            0.0,
        );

        // Entering a vehicle while aiming updates eye_keep immediately on the new_veh frame
        st.step(
            0x6999,
            p,
            p.right,
            p.fwd,
            VehicleClass::Motorbike,
            true,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!(st.eye_keep < 1e-5);

        st.set_phone(true);
        st.step(
            0x7000,
            p,
            p.right,
            p.fwd,
            VehicleClass::Motorbike,
            false,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!((st.eye_keep - 1.0).abs() < 1e-5);

        st.step(
            0x7000,
            p,
            p.right,
            side_45,
            VehicleClass::Motorbike,
            false,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!(st.eye_keep < 1e-5);

        st.step(
            0x7000,
            p,
            p.right,
            p.fwd,
            VehicleClass::Motorbike,
            true,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!(st.eye_keep < 1e-5);

        st.step(
            0x7001,
            p,
            p.right,
            side_45,
            VehicleClass::Car,
            false,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!((st.eye_keep - 1.0).abs() < 1e-5);

        st.step(
            0x7001,
            p,
            p.right,
            p.fwd,
            VehicleClass::Car,
            true,
            active,
            0.016,
            0.016,
            &cfg,
        );
        assert!(st.eye_keep < 1e-5);
    }
}
