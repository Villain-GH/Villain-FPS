#![allow(dead_code)]
//! First-person driving camera dynamics by Stygia (fp-drivecam v0.6.3,
//! github.com/reqlay/fp-drivecam, MIT, Copyright (c) 2026 reqlay).
// Copyright (c) 2026 reqlay
// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::settings_file::{self, Part, Saved};

use super::game::VehicleClass;

/// Side the head moves out to during a motorbike wheelie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekSide {
    /// Follows the lean at the start of the wheelie, and goes left when the bike is upright.
    Lean,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveCamConfig {
    pub enabled: bool,
    pub drivecam_active: bool,
    pub drift_look_strength: f32,
    pub steer_look_deg_per_rads: f32,
    pub max_yaw_deg: f32,
    pub min_speed_mps: f32,
    pub full_speed_mps: f32,
    pub brake_accel_pitch_deg_per_g: f32,
    pub brake_accel_shift_m_per_g: f32,
    pub brake_stop_rebound: f32,
    pub lateral_roll_deg_per_g: f32,
    pub lateral_shift_m_per_g: f32,
    pub terrain_pitch_scale: f32,
    pub camber_roll_level: f32,
    pub bump_shift_m_per_g: f32,
    pub impact_pitch_deg: f32,
    pub impact_front_shift_m: f32,
    pub impact_rear_shift_m: f32,
    pub impact_side_shift_m: f32,
    pub impact_side_roll_deg: f32,
    pub impact_vertical_shift_m: f32,
    pub impact_rebound: f32,
    pub max_pitch_deg: f32,
    pub max_roll_deg: f32,
    pub max_pos_offset_m: f32,
    pub yaw_attack_secs: f32,
    pub yaw_release_secs: f32,
    pub gforce_smooth_secs: f32,
    pub freelook_fade_start_deg: f32,
    pub freelook_fade_end_deg: f32,
    /// Multiplier on the head's motion while the phone is up.
    pub phone_motion_scale: f32,
    /// Overall strength of the camera motion. Horizon leveling stays full until 0.
    pub motion_scale: f32,
    /// Look along crests, dips and jumps.
    pub vertical_look_enabled: bool,
    pub vertical_look_scale: f32,
    pub bike_wheelie_level: f32,
    pub bike_stoppie_level: f32,
    pub bike_horizon_deadzone_deg: f32,
    pub bike_horizon_max_deg: f32,
    pub bike_roll_level: f32,
    pub bike_roll_max_deg: f32,
    pub bike_lean_shift_m: f32,
    pub bike_lean_drop_m: f32,
    pub bike_wheelie_peek_m: f32,
    pub bike_wheelie_peek_roll_deg: f32,
    pub bike_wheelie_peek_side: PeekSide,
    pub quad_lean_shift_m: f32,
    pub quad_lean_drop_m: f32,
    pub quad_lean_roll_deg: f32,
    pub boat_pitch_level: f32,
    pub boat_roll_level: f32,
    pub boat_lean_shift_m: f32,
    pub boat_bump_scale: f32,
    pub aircraft_enabled: bool,
    pub aircraft_g_sink_m_per_g: f32,
    pub aircraft_look_strength: f32,
    pub aircraft_roll_inertia: f32,
    pub plane_horizon_level: f32,
    pub heli_horizon_level: f32,
    pub speed_fov_enabled: bool,
    pub speed_fov_deg: f32,
    pub speed_fov_start_mps: f32,
    pub speed_fov_full_mps: f32,
    pub speed_fov_smooth_secs: f32,
    pub accel_fov_enabled: bool,
    pub accel_fov_deg_per_g: f32,
    pub accel_fov_max_deg: f32,
    /// Multiplier on the narrowing under braking.
    pub brake_fov_scale: f32,
    pub accel_fov_smooth_secs: f32,
    pub shift_jolt_enabled: bool,
    /// Multiplier on the head's response to the drive cut and return of a gear change.
    pub shift_jolt_scale: f32,
    pub car_eye_up_m: f32,
    pub car_eye_fwd_m: f32,
    pub bike_eye_up_m: f32,
    pub bike_eye_fwd_m: f32,
    pub quad_eye_up_m: f32,
    pub quad_eye_fwd_m: f32,
    pub boat_eye_up_m: f32,
    pub boat_eye_fwd_m: f32,
    pub aircraft_eye_up_m: f32,
    pub aircraft_eye_fwd_m: f32,
    pub debug_log: bool,
    pub trace_csv: bool,
}

impl Default for DriveCamConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            drivecam_active: true,
            drift_look_strength: 0.72,
            steer_look_deg_per_rads: 12.0,
            max_yaw_deg: 28.0,
            min_speed_mps: 3.0,
            full_speed_mps: 11.0,
            brake_accel_pitch_deg_per_g: 1.5,
            brake_accel_shift_m_per_g: 0.018,
            brake_stop_rebound: 0.5,
            lateral_roll_deg_per_g: -0.5,
            lateral_shift_m_per_g: 0.020,
            terrain_pitch_scale: 0.0,
            camber_roll_level: 0.25,
            bump_shift_m_per_g: 0.010,
            impact_pitch_deg: 3.5,
            impact_front_shift_m: 0.060,
            impact_rear_shift_m: 0.030,
            impact_side_shift_m: 0.045,
            impact_side_roll_deg: 4.0,
            impact_vertical_shift_m: 0.055,
            impact_rebound: 0.35,
            max_pitch_deg: 5.5,
            max_roll_deg: 5.5,
            max_pos_offset_m: 0.040,
            yaw_attack_secs: 0.12,
            yaw_release_secs: 0.35,
            gforce_smooth_secs: 0.18,
            freelook_fade_start_deg: 10.0,
            freelook_fade_end_deg: 35.0,
            phone_motion_scale: 0.5,
            motion_scale: 1.0,
            vertical_look_enabled: true,
            vertical_look_scale: 1.0,
            bike_wheelie_level: 0.72,
            bike_stoppie_level: 0.35,
            bike_horizon_deadzone_deg: 6.0,
            bike_horizon_max_deg: 32.0,
            bike_roll_level: 0.55,
            bike_roll_max_deg: 22.0,
            bike_lean_shift_m: 0.055,
            bike_lean_drop_m: 0.020,
            bike_wheelie_peek_m: 0.250,
            bike_wheelie_peek_roll_deg: 6.0,
            bike_wheelie_peek_side: PeekSide::Lean,
            quad_lean_shift_m: 0.065,
            quad_lean_drop_m: 0.020,
            quad_lean_roll_deg: 4.5,
            boat_pitch_level: 0.45,
            boat_roll_level: 0.50,
            boat_lean_shift_m: 0.040,
            boat_bump_scale: 1.6,
            aircraft_enabled: true,
            aircraft_g_sink_m_per_g: 0.015,
            aircraft_look_strength: 0.60,
            aircraft_roll_inertia: 0.60,
            plane_horizon_level: 0.16,
            heli_horizon_level: 0.20,
            speed_fov_enabled: true,
            speed_fov_deg: 6.0,
            speed_fov_start_mps: 15.0,
            speed_fov_full_mps: 70.0,
            speed_fov_smooth_secs: 0.8,
            accel_fov_enabled: true,
            accel_fov_deg_per_g: 3.0,
            accel_fov_max_deg: 3.0,
            brake_fov_scale: 0.8,
            accel_fov_smooth_secs: 0.25,
            shift_jolt_enabled: true,
            shift_jolt_scale: 1.0,
            car_eye_up_m: 0.0,
            car_eye_fwd_m: 0.0,
            bike_eye_up_m: 0.075,
            bike_eye_fwd_m: 0.025,
            quad_eye_up_m: 0.075,
            quad_eye_fwd_m: 0.0,
            boat_eye_up_m: 0.050,
            boat_eye_fwd_m: 0.020,
            aircraft_eye_up_m: 0.0,
            aircraft_eye_fwd_m: 0.0,
            debug_log: false,
            trace_csv: false,
        }
    }
}

impl DriveCamConfig {
    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for raw in text.trim_start_matches('\u{feff}').lines() {
            let line = raw.split(['#', ';']).next().unwrap_or("").trim();
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            let parse_bool = || match val.to_ascii_lowercase().as_str() {
                "1" | "true" | "on" | "yes" => Some(true),
                "0" | "false" | "off" | "no" => Some(false),
                _ => None,
            };
            let parse_f32 = |lo: f32, hi: f32| {
                val.parse::<f32>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .map(|n| n.clamp(lo, hi))
            };
            match key {
                "enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.enabled = b;
                    }
                }
                "drivecam_active" => {
                    if let Some(b) = parse_bool() {
                        cfg.drivecam_active = b;
                    }
                }
                "drift_look_strength" => {
                    if let Some(n) = parse_f32(0.0, 1.2) {
                        cfg.drift_look_strength = n;
                    }
                }
                "steer_look_deg_per_rads" => {
                    if let Some(n) = parse_f32(0.0, 40.0) {
                        cfg.steer_look_deg_per_rads = n;
                    }
                }
                "max_yaw_deg" => {
                    if let Some(n) = parse_f32(0.0, 60.0) {
                        cfg.max_yaw_deg = n;
                    }
                }
                "min_speed_mps" => {
                    if let Some(n) = parse_f32(0.5, 20.0) {
                        cfg.min_speed_mps = n;
                    }
                }
                "full_speed_mps" => {
                    if let Some(n) = parse_f32(1.0, 40.0) {
                        cfg.full_speed_mps = n;
                    }
                }
                "brake_accel_pitch_deg_per_g" => {
                    if let Some(n) = parse_f32(0.0, 10.0) {
                        cfg.brake_accel_pitch_deg_per_g = n;
                    }
                }
                "brake_accel_shift_m_per_g" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.brake_accel_shift_m_per_g = n;
                    }
                }
                "brake_stop_rebound" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.brake_stop_rebound = n;
                    }
                }
                "lateral_roll_deg_per_g" => {
                    if let Some(n) = parse_f32(-10.0, 10.0) {
                        cfg.lateral_roll_deg_per_g = n;
                    }
                }
                "lateral_shift_m_per_g" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.lateral_shift_m_per_g = n;
                    }
                }
                "terrain_pitch_scale" => {
                    if let Some(n) = parse_f32(-0.5, 0.5) {
                        cfg.terrain_pitch_scale = n;
                    }
                }
                "camber_roll_level" => {
                    if let Some(n) = parse_f32(0.0, 0.6) {
                        cfg.camber_roll_level = n;
                    }
                }
                "bump_shift_m_per_g" => {
                    if let Some(n) = parse_f32(0.0, 0.05) {
                        cfg.bump_shift_m_per_g = n;
                    }
                }
                "impact_pitch_deg" => {
                    if let Some(n) = parse_f32(0.0, 15.0) {
                        cfg.impact_pitch_deg = n;
                    }
                }
                "impact_front_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.12) {
                        cfg.impact_front_shift_m = n;
                    }
                }
                "impact_rear_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.impact_rear_shift_m = n;
                    }
                }
                "impact_side_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.10) {
                        cfg.impact_side_shift_m = n;
                    }
                }
                "impact_side_roll_deg" => {
                    if let Some(n) = parse_f32(0.0, 15.0) {
                        cfg.impact_side_roll_deg = n;
                    }
                }
                "impact_vertical_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.12) {
                        cfg.impact_vertical_shift_m = n;
                    }
                }
                "impact_rebound" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.impact_rebound = n;
                    }
                }
                "max_pitch_deg" => {
                    if let Some(n) = parse_f32(0.0, 20.0) {
                        cfg.max_pitch_deg = n;
                    }
                }
                "max_roll_deg" => {
                    if let Some(n) = parse_f32(0.0, 20.0) {
                        cfg.max_roll_deg = n;
                    }
                }
                "max_pos_offset_m" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.max_pos_offset_m = n;
                    }
                }
                "yaw_attack_secs" => {
                    if let Some(n) = parse_f32(0.03, 0.6) {
                        cfg.yaw_attack_secs = n;
                    }
                }
                "yaw_release_secs" => {
                    if let Some(n) = parse_f32(0.05, 1.2) {
                        cfg.yaw_release_secs = n;
                    }
                }
                "yaw_smooth_secs" => {
                    if let Some(n) = parse_f32(0.03, 0.6) {
                        cfg.yaw_attack_secs = n;
                    }
                }
                "gforce_smooth_secs" => {
                    if let Some(n) = parse_f32(0.04, 0.6) {
                        cfg.gforce_smooth_secs = n;
                    }
                }
                "freelook_fade_start_deg" => {
                    if let Some(n) = parse_f32(2.0, 60.0) {
                        cfg.freelook_fade_start_deg = n;
                    }
                }
                "freelook_fade_end_deg" => {
                    if let Some(n) = parse_f32(5.0, 90.0) {
                        cfg.freelook_fade_end_deg = n;
                    }
                }
                "motion_scale" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.motion_scale = n;
                    }
                }
                "vertical_look_enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.vertical_look_enabled = b;
                    }
                }
                "vertical_look_scale" => {
                    if let Some(n) = parse_f32(0.0, 3.0) {
                        cfg.vertical_look_scale = n;
                    }
                }
                "phone_motion_scale" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.phone_motion_scale = n;
                    }
                }
                "bike_horizon_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.bike_wheelie_level = n;
                        cfg.bike_stoppie_level = n;
                    }
                }
                "bike_wheelie_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.bike_wheelie_level = n;
                    }
                }
                "bike_stoppie_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.bike_stoppie_level = n;
                    }
                }
                "bike_horizon_deadzone_deg" => {
                    if let Some(n) = parse_f32(0.0, 20.0) {
                        cfg.bike_horizon_deadzone_deg = n;
                    }
                }
                "bike_horizon_max_deg" => {
                    if let Some(n) = parse_f32(0.0, 45.0) {
                        cfg.bike_horizon_max_deg = n;
                    }
                }
                "bike_roll_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.bike_roll_level = n;
                    }
                }
                "bike_roll_max_deg" => {
                    if let Some(n) = parse_f32(0.0, 45.0) {
                        cfg.bike_roll_max_deg = n;
                    }
                }
                "bike_lean_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.15) {
                        cfg.bike_lean_shift_m = n;
                    }
                }
                "bike_lean_drop_m" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.bike_lean_drop_m = n;
                    }
                }
                "bike_wheelie_peek_m" => {
                    if let Some(n) = parse_f32(0.0, 0.45) {
                        cfg.bike_wheelie_peek_m = n;
                    }
                }
                "bike_wheelie_peek_roll_deg" => {
                    if let Some(n) = parse_f32(0.0, 20.0) {
                        cfg.bike_wheelie_peek_roll_deg = n;
                    }
                }
                "bike_wheelie_peek_side" => match val.to_ascii_lowercase().as_str() {
                    "lean" | "auto" => cfg.bike_wheelie_peek_side = PeekSide::Lean,
                    "left" => cfg.bike_wheelie_peek_side = PeekSide::Left,
                    "right" => cfg.bike_wheelie_peek_side = PeekSide::Right,
                    _ => {}
                },
                "quad_lean_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.15) {
                        cfg.quad_lean_shift_m = n;
                    }
                }
                "quad_lean_drop_m" => {
                    if let Some(n) = parse_f32(0.0, 0.08) {
                        cfg.quad_lean_drop_m = n;
                    }
                }
                "quad_lean_roll_deg" => {
                    if let Some(n) = parse_f32(0.0, 15.0) {
                        cfg.quad_lean_roll_deg = n;
                    }
                }
                "boat_pitch_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.boat_pitch_level = n;
                    }
                }
                "boat_roll_level" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.boat_roll_level = n;
                    }
                }
                "boat_lean_shift_m" => {
                    if let Some(n) = parse_f32(0.0, 0.12) {
                        cfg.boat_lean_shift_m = n;
                    }
                }
                "boat_bump_scale" => {
                    if let Some(n) = parse_f32(0.5, 3.0) {
                        cfg.boat_bump_scale = n;
                    }
                }
                "aircraft_enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.aircraft_enabled = b;
                    }
                }
                "aircraft_g_sink_m_per_g" => {
                    if let Some(n) = parse_f32(0.0, 0.05) {
                        cfg.aircraft_g_sink_m_per_g = n;
                    }
                }
                "aircraft_look_strength" => {
                    if let Some(n) = parse_f32(0.0, 1.5) {
                        cfg.aircraft_look_strength = n;
                    }
                }
                "aircraft_roll_inertia" => {
                    if let Some(n) = parse_f32(0.0, 1.0) {
                        cfg.aircraft_roll_inertia = n;
                    }
                }
                "plane_horizon_level" => {
                    if let Some(n) = parse_f32(0.0, 0.5) {
                        cfg.plane_horizon_level = n;
                    }
                }
                "heli_horizon_level" => {
                    if let Some(n) = parse_f32(0.0, 0.6) {
                        cfg.heli_horizon_level = n;
                    }
                }
                "speed_fov_enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.speed_fov_enabled = b;
                    }
                }
                "speed_fov_deg" => {
                    if let Some(n) = parse_f32(0.0, 20.0) {
                        cfg.speed_fov_deg = n;
                    }
                }
                "speed_fov_start_mps" => {
                    if let Some(n) = parse_f32(0.0, 80.0) {
                        cfg.speed_fov_start_mps = n;
                    }
                }
                "speed_fov_full_mps" => {
                    if let Some(n) = parse_f32(1.0, 120.0) {
                        cfg.speed_fov_full_mps = n;
                    }
                }
                "speed_fov_smooth_secs" => {
                    if let Some(n) = parse_f32(0.05, 3.0) {
                        cfg.speed_fov_smooth_secs = n;
                    }
                }
                "accel_fov_enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.accel_fov_enabled = b;
                    }
                }
                "accel_fov_deg_per_g" => {
                    if let Some(n) = parse_f32(0.0, 10.0) {
                        cfg.accel_fov_deg_per_g = n;
                    }
                }
                "accel_fov_max_deg" => {
                    if let Some(n) = parse_f32(0.0, 10.0) {
                        cfg.accel_fov_max_deg = n;
                    }
                }
                "brake_fov_scale" => {
                    if let Some(n) = parse_f32(0.0, 2.0) {
                        cfg.brake_fov_scale = n;
                    }
                }
                "accel_fov_smooth_secs" => {
                    if let Some(n) = parse_f32(0.05, 1.5) {
                        cfg.accel_fov_smooth_secs = n;
                    }
                }
                "shift_jolt_enabled" => {
                    if let Some(b) = parse_bool() {
                        cfg.shift_jolt_enabled = b;
                    }
                }
                "shift_jolt_scale" => {
                    if let Some(n) = parse_f32(0.0, 3.0) {
                        cfg.shift_jolt_scale = n;
                    }
                }
                "car_eye_up_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.car_eye_up_m = n;
                    }
                }
                "car_eye_fwd_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.car_eye_fwd_m = n;
                    }
                }
                "bike_eye_up_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.bike_eye_up_m = n;
                    }
                }
                "bike_eye_fwd_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.bike_eye_fwd_m = n;
                    }
                }
                "quad_eye_up_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.quad_eye_up_m = n;
                    }
                }
                "quad_eye_fwd_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.quad_eye_fwd_m = n;
                    }
                }
                "boat_eye_up_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.boat_eye_up_m = n;
                    }
                }
                "boat_eye_fwd_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.boat_eye_fwd_m = n;
                    }
                }
                "aircraft_eye_up_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.aircraft_eye_up_m = n;
                    }
                }
                "aircraft_eye_fwd_m" => {
                    if let Some(n) = parse_f32(-0.25, 0.25) {
                        cfg.aircraft_eye_fwd_m = n;
                    }
                }
                "debug_log" => {
                    if let Some(b) = parse_bool() {
                        cfg.debug_log = b;
                    }
                }
                "trace_csv" => {
                    if let Some(b) = parse_bool() {
                        cfg.trace_csv = b;
                    }
                }
                _ => {}
            }
        }
        if cfg.full_speed_mps <= cfg.min_speed_mps {
            cfg.full_speed_mps = cfg.min_speed_mps + 1.0;
        }
        if cfg.speed_fov_full_mps <= cfg.speed_fov_start_mps {
            cfg.speed_fov_full_mps = cfg.speed_fov_start_mps + 1.0;
        }
        if cfg.freelook_fade_end_deg <= cfg.freelook_fade_start_deg {
            cfg.freelook_fade_end_deg = cfg.freelook_fade_start_deg + 5.0;
        }
        cfg
    }

    /// Returns the seat eye offset for `class`.
    pub fn eye_offset(&self, class: VehicleClass) -> EyeOffset {
        let (fwd, up) = match class {
            VehicleClass::Car => (self.car_eye_fwd_m, self.car_eye_up_m),
            VehicleClass::Motorbike => (self.bike_eye_fwd_m, self.bike_eye_up_m),
            VehicleClass::Bicycle => (0.0, 0.0),
            VehicleClass::Quad => (self.quad_eye_fwd_m, self.quad_eye_up_m),
            VehicleClass::Watercraft => (self.boat_eye_fwd_m, self.boat_eye_up_m),
            VehicleClass::Plane | VehicleClass::Helicopter => {
                (self.aircraft_eye_fwd_m, self.aircraft_eye_up_m)
            }
        };
        EyeOffset { fwd, up, side: 0.0 }
    }

    pub fn default_ini() -> &'static str {
        concat!(
            "# fp-drivecam configuration (edits reload live in-game within 0.5 s)\n",
            "enabled = true\n",
            "drivecam_active = true\n",
            "motion_scale = 1.0 # overall strength, 0 to 1 (horizon leveling stays full until 0)\n",
            "\n",
            "# Look-ahead and drift tracking\n",
            "drift_look_strength = 0.72\n",
            "steer_look_deg_per_rads = 12.0\n",
            "max_yaw_deg = 28.0\n",
            "min_speed_mps = 3.0\n",
            "full_speed_mps = 11.0\n",
            "vertical_look_enabled = true # crests, dips and jumps (not on boats or aircraft)\n",
            "vertical_look_scale = 1.0\n",
            "\n",
            "# G-force pitch, roll, head shift, terrain, bumps, and impacts\n",
            "brake_accel_pitch_deg_per_g = 1.5\n",
            "brake_accel_shift_m_per_g = 0.018\n",
            "brake_stop_rebound = 0.5\n",
            "lateral_roll_deg_per_g = -0.5\n",
            "lateral_shift_m_per_g = 0.020\n",
            "terrain_pitch_scale = 0.0\n",
            "camber_roll_level = 0.25\n",
            "bump_shift_m_per_g = 0.010\n",
            "impact_pitch_deg = 3.5\n",
            "impact_front_shift_m = 0.060\n",
            "impact_rear_shift_m = 0.030\n",
            "impact_side_shift_m = 0.045\n",
            "impact_side_roll_deg = 4.0\n",
            "impact_vertical_shift_m = 0.055\n",
            "impact_rebound = 0.35\n",
            "\n",
            "# Safety clamps and spring response\n",
            "max_pitch_deg = 5.5\n",
            "max_roll_deg = 5.5\n",
            "max_pos_offset_m = 0.040\n",
            "yaw_attack_secs = 0.12\n",
            "yaw_release_secs = 0.35\n",
            "gforce_smooth_secs = 0.18\n",
            "freelook_fade_start_deg = 10.0\n",
            "freelook_fade_end_deg = 35.0\n",
            "phone_motion_scale = 0.5\n",
            "\n",
            "# Bike and quad horizon leveling, cornering lean, and wheelie peek\n",
            "bike_wheelie_level = 0.72\n",
            "bike_stoppie_level = 0.35\n",
            "bike_horizon_deadzone_deg = 6.0\n",
            "bike_horizon_max_deg = 32.0\n",
            "bike_roll_level = 0.55\n",
            "bike_roll_max_deg = 22.0\n",
            "bike_lean_shift_m = 0.055\n",
            "bike_lean_drop_m = 0.020\n",
            "bike_wheelie_peek_m = 0.250\n",
            "bike_wheelie_peek_roll_deg = 6.0\n",
            "bike_wheelie_peek_side = lean # lean, left or right\n",
            "quad_lean_shift_m = 0.065\n",
            "quad_lean_drop_m = 0.020\n",
            "quad_lean_roll_deg = 4.5\n",
            "\n",
            "# Boats and watercraft\n",
            "boat_pitch_level = 0.45\n",
            "boat_roll_level = 0.50\n",
            "boat_lean_shift_m = 0.040\n",
            "boat_bump_scale = 1.6\n",
            "\n",
            "# Aircraft (planes and helicopters)\n",
            "aircraft_enabled = true\n",
            "aircraft_g_sink_m_per_g = 0.015\n",
            "aircraft_look_strength = 0.60\n",
            "aircraft_roll_inertia = 0.60\n",
            "plane_horizon_level = 0.16\n",
            "heli_horizon_level = 0.20\n",
            "\n",
            "# First-person vehicle field of view (degrees at the title's own 43 deg view; not on aircraft)\n",
            "speed_fov_enabled = true\n",
            "speed_fov_deg = 6.0\n",
            "speed_fov_start_mps = 15.0\n",
            "speed_fov_full_mps = 70.0\n",
            "speed_fov_smooth_secs = 0.8\n",
            "accel_fov_enabled = true\n",
            "accel_fov_deg_per_g = 3.0\n",
            "accel_fov_max_deg = 3.0\n",
            "accel_fov_smooth_secs = 0.25\n",
            "brake_fov_scale = 0.8\n",
            "\n",
            "# Gear-shift head nod and push-back (cars, motorbikes and quads)\n",
            "shift_jolt_enabled = true\n",
            "shift_jolt_scale = 1.0\n",
            "\n",
            "# First-person camera offsets in metres (up/down and forward/back)\n",
            "car_eye_up_m = 0.000\n",
            "car_eye_fwd_m = 0.000\n",
            "bike_eye_up_m = 0.075\n",
            "bike_eye_fwd_m = 0.025\n",
            "quad_eye_up_m = 0.075\n",
            "quad_eye_fwd_m = 0.000\n",
            "boat_eye_up_m = 0.050\n",
            "boat_eye_fwd_m = 0.020\n",
            "aircraft_eye_up_m = 0.000\n",
            "aircraft_eye_fwd_m = 0.000\n",
            "\n",
            "# Diagnostic telemetry in fp-drivecam.log / fp-drivecam-trace.csv\n",
            "debug_log = false\n",
            "trace_csv = false\n",
        )
    }

    pub fn migrate_ini(existing: &str) -> Option<String> {
        Self::migrate_ini_with_template(existing, Self::default_ini())
    }

    fn migrate_ini_with_template(existing: &str, template: &str) -> Option<String> {
        let mut present: HashSet<String> = HashSet::new();
        for key in existing.lines().filter_map(ini_key) {
            present.insert(key.to_string());
            match key {
                "yaw_smooth_secs" => {
                    present.insert("yaw_attack_secs".to_string());
                }
                "bike_horizon_level" => {
                    present.insert("bike_wheelie_level".to_string());
                    present.insert("bike_stoppie_level".to_string());
                }
                _ => {}
            }
        }

        let sections = parse_template_sections(template);
        let eol = if existing.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut lines: Vec<String> = existing.lines().map(String::from).collect();
        let mut changed = false;

        // One-time default update when upgrading a pre-v0.5.0 INI; leaves user-edited values and v0.5.0+ INIs alone
        let upgrading_to_v05 = !present.contains("brake_stop_rebound")
            && sections
                .iter()
                .any(|s| s.entries.iter().any(|(k, _)| *k == "brake_stop_rebound"));
        if upgrading_to_v05 {
            const V05_UPGRADES: [(&str, f32, &str); 2] = [
                (
                    "lateral_roll_deg_per_g",
                    0.8,
                    "lateral_roll_deg_per_g = -0.5",
                ),
                ("terrain_pitch_scale", 0.16, "terrain_pitch_scale = 0.0"),
            ];
            for line in &mut lines {
                if line.contains('#') || line.contains(';') {
                    continue;
                }
                let Some((k, v)) = ini_key_val(line) else {
                    continue;
                };
                let Ok(num) = v.parse::<f32>() else { continue };
                if let Some(&(_, _, replacement)) = V05_UPGRADES
                    .iter()
                    .find(|&&(uk, old, _)| uk == k && (num - old).abs() < 1e-4)
                {
                    *line = replacement.to_string();
                    changed = true;
                }
            }
        }

        for (sec_idx, sec) in sections.iter().enumerate() {
            let missing: Vec<(&str, &str)> = sec
                .entries
                .iter()
                .copied()
                .filter(|(k, _)| !present.contains(*k))
                .collect();
            if missing.is_empty() {
                continue;
            }
            changed = true;

            let sec_keys: HashSet<&str> = sec.entries.iter().map(|(k, _)| *k).collect();
            if let Some(last_idx) = lines
                .iter()
                .rposition(|l| ini_key(l).is_some_and(|k| sec_keys.contains(k)))
            {
                let insert_at = last_idx + 1;
                for (offset, (_, line)) in missing.iter().enumerate() {
                    lines.insert(insert_at + offset, (*line).to_string());
                }
            } else {
                let mut block: Vec<String> = Vec::with_capacity(missing.len() + 1);
                if let Some(hdr) = sec.header {
                    block.push(hdr.to_string());
                }
                block.extend(missing.iter().map(|(_, line)| (*line).to_string()));

                let prev_keys: HashSet<&str> = sections[..sec_idx]
                    .iter()
                    .flat_map(|s| s.entries.iter().map(|(k, _)| *k))
                    .collect();
                if let Some(prev_idx) = lines
                    .iter()
                    .rposition(|l| ini_key(l).is_some_and(|k| prev_keys.contains(k)))
                {
                    let mut insert_at = prev_idx + 1;
                    lines.insert(insert_at, String::new());
                    insert_at += 1;
                    for line in block {
                        lines.insert(insert_at, line);
                        insert_at += 1;
                    }
                    if insert_at < lines.len() && !lines[insert_at].trim().is_empty() {
                        lines.insert(insert_at, String::new());
                    }
                } else {
                    if let Some(last) = lines.last()
                        && !last.trim().is_empty()
                    {
                        lines.push(String::new());
                    }
                    lines.extend(block);
                }
            }

            for (k, _) in missing {
                present.insert(k.to_string());
            }
        }

        if !changed {
            return None;
        }
        let mut out = lines.join(eol);
        out.push_str(eol);
        Some(out)
    }
}

struct IniSection<'a> {
    header: Option<&'a str>,
    entries: Vec<(&'a str, &'a str)>,
}

fn ini_key_val(raw: &str) -> Option<(&str, &str)> {
    let line = raw
        .trim_start_matches('\u{feff}')
        .split(['#', ';'])
        .next()?
        .trim();
    let (k, v) = line.split_once('=')?;
    let key = k.trim();
    (!key.is_empty()).then_some((key, v.trim()))
}

fn ini_key(raw: &str) -> Option<&str> {
    ini_key_val(raw).map(|(k, _)| k)
}

/// Rewrites the value of the last line setting `key` (the one `parse` honors) and keeps its trailing comment.
fn set_ini_value(text: &str, key: &str, value: &str) -> Option<String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let line = lines.iter_mut().rev().find(|l| ini_key(l) == Some(key))?;
    let comment = line.find(['#', ';']).map(|i| line[i..].to_string());
    *line = match comment {
        Some(c) => format!("{key} = {value} {c}"),
        None => format!("{key} = {value}"),
    };
    let mut out = lines.join(eol);
    if text.ends_with('\n') {
        out.push_str(eol);
    }
    Some(out)
}

fn parse_template_sections(template: &str) -> Vec<IniSection<'_>> {
    let mut sections = Vec::new();
    let mut cur = IniSection {
        header: None,
        entries: Vec::new(),
    };
    for line in template.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if cur.header.is_some() || !cur.entries.is_empty() {
                sections.push(cur);
                cur = IniSection {
                    header: None,
                    entries: Vec::new(),
                };
            }
            continue;
        }
        if let Some(key) = ini_key(line) {
            cur.entries.push((key, line));
        } else if cur.header.is_none() && cur.entries.is_empty() {
            cur.header = Some(line);
        }
    }
    if cur.header.is_some() || !cur.entries.is_empty() {
        sections.push(cur);
    }
    sections
}

/// Seat eye offset in metres along the vehicle's forward, up and right axes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeOffset {
    pub fwd: f32,
    pub up: f32,
    pub side: f32,
}

impl EyeOffset {
    pub fn clamped(self) -> Self {
        let c = |v: f32| v.clamp(-0.25, 0.25);
        Self {
            fwd: c(self.fwd),
            up: c(self.up),
            side: c(self.side),
        }
    }

    pub(super) fn is_finite(self) -> bool {
        self.fwd.is_finite() && self.up.is_finite() && self.side.is_finite()
    }

    /// Value of a `veh_eye_*` key. Side comes last so versions before it still read the entry.
    fn ini_value(self) -> String {
        let o = self.clamped();
        format!("{:.3}, {:.3}, {:.3}", o.up, o.fwd, o.side)
    }
}

/// A vehicle's own camera position. With `on` false it is kept, but the class position is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedEye {
    pub eye: EyeOffset,
    pub on: bool,
}

impl SavedEye {
    fn ini_value(self) -> String {
        let off = if self.on { "" } else { ", off" };
        format!("{}{off}", self.eye.ini_value())
    }
}

/// Parses per-vehicle seat overrides (`veh_eye_<8hex> = <up_m>, <fwd_m>[, <right_m>][, off]`)
/// from `[camera]`. Entries without the third value keep the camera centred.
pub fn parse_vehicle_eye_overrides(text: &str) -> BTreeMap<u32, SavedEye> {
    let mut map = BTreeMap::new();
    for raw in text.lines() {
        let Some((key, val)) = ini_key_val(raw) else {
            continue;
        };
        let lo = key.to_ascii_lowercase();
        let Some(hex) = lo.strip_prefix("veh_eye_") else {
            continue;
        };
        let Ok(hash) = u32::from_str_radix(hex, 16) else {
            continue;
        };
        if hash == 0 {
            continue;
        }
        let mut parts = val.split(',').map(str::trim);
        if let (Some(up_s), Some(fwd_s)) = (parts.next(), parts.next())
            && let (Ok(up), Ok(fwd)) = (up_s.parse::<f32>(), fwd_s.parse::<f32>())
        {
            let side = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let eye = EyeOffset { fwd, up, side };
            let on = !val
                .rsplit(',')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("off"));
            if eye.is_finite() {
                let eye = eye.clamped();
                map.insert(hash, SavedEye { eye, on });
            }
        }
    }
    map
}

fn upsert_or_remove_ini_key(text: &str, key: &str, value: Option<&str>) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let existing = lines
        .iter()
        .rposition(|l| ini_key(l).is_some_and(|k| k.eq_ignore_ascii_case(key)));
    match (existing, value) {
        (Some(idx), Some(val)) => {
            lines[idx] = format!("{key} = {val}");
        }
        (Some(idx), None) => {
            lines.remove(idx);
        }
        (None, Some(val)) => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("{key} = {val}"));
        }
        (None, None) => return text.to_owned(),
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    out
}

/// Applies a coalesced batch of key and `veh_eye_*` edits to the `[camera]` section without
/// holding the drivecam `RUNTIME` lock.
pub fn persist_batch_to_disk(
    path: &Path,
    keys: &BTreeMap<String, String>,
    vehicle_eyes: &BTreeMap<u32, Option<SavedEye>>,
) -> Option<Saved> {
    if keys.is_empty() && vehicle_eyes.is_empty() {
        return None;
    }
    settings_file::update(path, Part::Camera, |old| {
        let mut text = old.to_owned();
        for (k, v) in keys {
            text = set_or_add_ini_value(&text, k, v);
        }
        for (&model_hash, &offset) in vehicle_eyes {
            if model_hash != 0 {
                let key = format!("veh_eye_{model_hash:08x}");
                let val = offset.map(SavedEye::ini_value);
                text = upsert_or_remove_ini_key(&text, &key, val.as_deref());
            }
        }
        text
    })
}

fn set_or_add_ini_value(text: &str, key: &str, value: &str) -> String {
    set_ini_value(text, key, value)
        .unwrap_or_else(|| upsert_or_remove_ini_key(text, key, Some(value)))
}

const POLL_TIME: Duration = Duration::from_millis(500);
/// How long a changed file must stay the same before it is applied.
const SETTLE_TIME: Duration = Duration::from_millis(50);

pub struct ConfigWatcher {
    path: PathBuf,
    mtime: Option<SystemTime>,
    last_poll: Option<Instant>,
    /// Changed text seen once, applied when the next read still matches it.
    unsettled: Option<String>,
    /// The `[camera]` section as last loaded or saved. Other parts share the file.
    seen: String,
    pub current: DriveCamConfig,
    /// Per-vehicle model hash overrides: `model_hash -> EyeOffset`.
    pub vehicle_eyes: BTreeMap<u32, SavedEye>,
}

impl ConfigWatcher {
    pub fn new(ini_path: PathBuf) -> Self {
        settings_file::update(&ini_path, Part::Camera, |old| {
            if old.trim().is_empty() {
                DriveCamConfig::default_ini().to_owned()
            } else {
                DriveCamConfig::migrate_ini(old).unwrap_or_else(|| old.to_owned())
            }
        });
        let mut w = Self {
            path: ini_path,
            mtime: None,
            last_poll: None,
            unsettled: None,
            seen: String::new(),
            current: DriveCamConfig::default(),
            vehicle_eyes: BTreeMap::new(),
        };
        w.reload_if_changed(Instant::now(), true);
        w
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Records our own save, so it is not taken for an outside edit.
    pub fn set_saved(&mut self, saved: Saved) {
        self.mtime = Some(saved.stamp.0);
        self.seen = saved.text;
    }

    /// Records the in-game camera-cycle choice in the INI so it survives a restart.
    pub fn persist_drivecam_active(&mut self, active: bool) -> bool {
        self.current.drivecam_active = active;
        let saved = settings_file::update(&self.path, Part::Camera, |old| {
            set_or_add_ini_value(old, "drivecam_active", &active.to_string())
        });
        let ok = saved.is_some();
        if let Some(saved) = saved {
            self.set_saved(saved);
        }
        ok
    }

    pub fn reload_if_changed(&mut self, now: Instant, force: bool) -> bool {
        let every = if self.unsettled.is_some() {
            SETTLE_TIME
        } else {
            POLL_TIME
        };
        if !force
            && self
                .last_poll
                .is_some_and(|prev| now.saturating_duration_since(prev) < every)
        {
            return false;
        }
        self.last_poll = Some(now);
        let Some((mtime, _)) = settings_file::stamp(&self.path) else {
            return false;
        };
        if !force && self.mtime == Some(mtime) {
            self.unsettled = None;
            return false;
        }
        let Ok(text) = settings_file::read_part(&self.path, Part::Camera) else {
            return false;
        };
        if !force {
            let same = settings_file::same_text(&text, &self.seen);
            // An editor may still be writing the file, so wait until two reads in a row match.
            if !same && self.unsettled.as_ref() != Some(&text) {
                self.unsettled = Some(text);
                return false;
            }
            // Without a [camera] section the current settings stay.
            if same || text.trim().is_empty() {
                self.unsettled = None;
                self.mtime = Some(mtime);
                return false;
            }
        }
        self.unsettled = None;
        self.current = DriveCamConfig::parse(&text);
        self.vehicle_eyes = parse_vehicle_eye_overrides(&text);
        self.mtime = Some(mtime);
        self.seen = text;
        true
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn vehicle_eye_overrides_roundtrip_and_survive_migrate() {
        let base = DriveCamConfig::default_ini();
        let with_car = upsert_or_remove_ini_key(base, "veh_eye_1a2b3c4d", Some("0.045, -0.020"));
        assert!(DriveCamConfig::migrate_ini(&with_car).is_none());
        let parsed = parse_vehicle_eye_overrides(&with_car);
        // Entry written before the sideways value existed: camera stays centred.
        let old = EyeOffset {
            fwd: -0.020,
            up: 0.045,
            side: 0.0,
        };
        assert_eq!(
            parsed.get(&0x1a2b_3c4d),
            Some(&SavedEye { eye: old, on: true })
        );
        let new = EyeOffset {
            side: -0.110,
            ..old
        };
        // Switching to the class position and back keeps the vehicle's own one.
        for on in [true, false] {
            let saved = SavedEye { eye: new, on };
            let text = upsert_or_remove_ini_key(base, "veh_eye_1a2b3c4d", Some(&saved.ini_value()));
            assert_eq!(
                parse_vehicle_eye_overrides(&text).get(&0x1a2b_3c4d),
                Some(&saved)
            );
        }
        let cleared = upsert_or_remove_ini_key(&with_car, "veh_eye_1a2b3c4d", None);
        assert!(parse_vehicle_eye_overrides(&cleared).is_empty());
    }

    #[test]
    fn migrate_returns_none_when_all_keys_present() {
        assert_eq!(
            DriveCamConfig::migrate_ini(DriveCamConfig::default_ini()),
            None
        );
    }

    #[test]
    fn migrate_inserts_missing_keys_into_matching_section_and_preserves_values() {
        let v01 = concat!(
            "# fp-drivecam configuration\r\n",
            "enabled = true\r\n",
            "\r\n",
            "# Look-ahead and drift tracking\r\n",
            "drift_look_strength = 0.50\r\n",
            "steer_look_deg_per_rads = 12.0\r\n",
            "max_yaw_deg = 22.0 # personal preference\r\n",
            "min_speed_mps = 3.0\r\n",
            "full_speed_mps = 11.0\r\n",
            "\r\n",
            "# G-force pitch, roll, head shift, terrain, bumps, and impacts\r\n",
            "brake_accel_pitch_deg_per_g = 1.5\r\n",
            "brake_accel_shift_m_per_g = 0.018\r\n",
            "lateral_roll_deg_per_g = 0.8\r\n",
            "lateral_shift_m_per_g = 0.020\r\n",
            "terrain_pitch_scale = 0.16\r\n",
            "bump_shift_m_per_g = 0.010\r\n",
            "impact_pitch_deg = 3.5\r\n",
            "impact_front_shift_m = 0.060\r\n",
            "impact_rear_shift_m = 0.030\r\n",
            "impact_side_shift_m = 0.045\r\n",
            "impact_side_roll_deg = 4.0\r\n",
            "impact_rebound = 0.35\r\n",
            "\r\n",
            "# Safety clamps and spring response\r\n",
            "max_pitch_deg = 5.5\r\n",
            "max_roll_deg = 5.5\r\n",
            "max_pos_offset_m = 0.040\r\n",
            "yaw_attack_secs = 0.12\r\n",
            "yaw_release_secs = 0.35\r\n",
            "gforce_smooth_secs = 0.18\r\n",
            "freelook_fade_start_deg = 10.0\r\n",
            "freelook_fade_end_deg = 35.0\r\n",
            "\r\n",
            "# Bike horizon leveling\r\n",
            "bike_wheelie_level = 0.80\r\n",
            "bike_stoppie_level = 0.35\r\n",
            "bike_horizon_deadzone_deg = 6.0\r\n",
            "bike_horizon_max_deg = 32.0\r\n",
            "\r\n",
            "# Diagnostic telemetry in fp-drivecam.log / fp-drivecam-trace.csv\r\n",
            "debug_log = false\r\n",
            "trace_csv = false\r\n",
        );

        let migrated = DriveCamConfig::migrate_ini(v01).expect("expected migration");
        assert!(migrated.contains("\r\n"), "should preserve CRLF");
        assert!(migrated.contains("max_yaw_deg = 22.0 # personal preference"));
        assert!(migrated.contains("# Bike horizon leveling\r\n"));

        let horizon_pos = migrated.find("bike_horizon_max_deg = 32.0").unwrap();
        let peek_pos = migrated.find("bike_wheelie_peek_m = 0.250").unwrap();
        let quad_pos = migrated.find("quad_lean_roll_deg = 4.5").unwrap();
        let diag_pos = migrated.find("# Diagnostic telemetry").unwrap();
        assert!(horizon_pos < peek_pos && peek_pos < quad_pos && quad_pos < diag_pos);

        let parsed = DriveCamConfig::parse(&migrated);
        assert!((parsed.drift_look_strength - 0.50).abs() < 1e-4);
        assert!((parsed.max_yaw_deg - 22.0).abs() < 1e-4);
        assert!((parsed.bike_wheelie_level - 0.80).abs() < 1e-4);
        assert!((parsed.quad_lean_shift_m - 0.065).abs() < 1e-4);

        assert_eq!(DriveCamConfig::migrate_ini(&migrated), None);
    }

    #[test]
    fn migrate_inserts_new_section_before_following_section() {
        let template = concat!(
            "# Core\n",
            "enabled = true\n",
            "\n",
            "# Boats\n",
            "boat_wave_level = 0.5\n",
            "\n",
            "# Diagnostics\n",
            "debug_log = false\n",
        );
        let existing = concat!(
            "# Core\n",
            "enabled = true\n",
            "\n",
            "# Diagnostics\n",
            "debug_log = true\n",
        );
        let migrated = DriveCamConfig::migrate_ini_with_template(existing, template)
            .expect("expected migration");
        let expected = concat!(
            "# Core\n",
            "enabled = true\n",
            "\n",
            "# Boats\n",
            "boat_wave_level = 0.5\n",
            "\n",
            "# Diagnostics\n",
            "debug_log = true\n",
        );
        assert_eq!(migrated, expected);
        assert_eq!(
            DriveCamConfig::migrate_ini_with_template(&migrated, template),
            None
        );
    }

    #[test]
    fn migrate_adds_the_brake_fov_and_gear_shift_keys_to_a_v0_5_1_ini() {
        let section = concat!(
            "# Gear-shift head nod and push-back (cars, motorbikes and quads)\n",
            "shift_jolt_enabled = true\n",
            "shift_jolt_scale = 1.0\n",
            "\n",
        );
        let v051 = DriveCamConfig::default_ini()
            .replace(section, "")
            .replace("brake_fov_scale = 0.8\n", "");
        let migrated = DriveCamConfig::migrate_ini(&v051).expect("expected migration");
        assert_eq!(migrated, DriveCamConfig::default_ini());
    }

    #[test]
    fn phone_motion_scale_parses_overrides_and_clamps() {
        assert_eq!(DriveCamConfig::default().phone_motion_scale, 0.5);
        assert_eq!(
            DriveCamConfig::parse("phone_motion_scale = 0.25\n").phone_motion_scale,
            0.25
        );
        assert_eq!(
            DriveCamConfig::parse("phone_motion_scale = -1\n").phone_motion_scale,
            0.0
        );
        assert_eq!(
            DriveCamConfig::parse("phone_motion_scale = 9\n").phone_motion_scale,
            1.0
        );
    }

    #[test]
    fn motion_scale_and_vertical_look_parse_and_clamp() {
        let read = |text: &str| {
            let c = DriveCamConfig::parse(text);
            (
                c.motion_scale,
                c.vertical_look_enabled,
                c.vertical_look_scale,
            )
        };
        let all = |motion: &str, on: &str, look: &str| {
            read(&format!(
                "motion_scale = {motion}\nvertical_look_enabled = {on}\nvertical_look_scale = {look}\n"
            ))
        };
        assert_eq!(all("0.4", "off", "1.5"), (0.4, false, 1.5));
        assert_eq!(all("9", "on", "9"), (1.0, true, 3.0));
        assert_eq!(all("-1", "on", "-1"), (0.0, true, 0.0));
        assert_eq!(read(DriveCamConfig::default_ini()), (1.0, true, 1.0));
    }

    #[test]
    fn migrate_adds_the_motion_scale_and_vertical_look_keys() {
        let full = DriveCamConfig::default_ini();
        let old: String = full
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("motion_scale") && !l.starts_with("vertical_look_"))
            .collect();
        assert_ne!(old, full);
        assert_eq!(DriveCamConfig::migrate_ini(&old).as_deref(), Some(full));
    }

    #[test]
    fn a_half_saved_ini_keeps_the_current_settings() {
        let dir =
            std::env::temp_dir().join(format!("villain_fpv_half_saved_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("villain_fpv.ini");
        let with = |deg: &str| {
            DriveCamConfig::default_ini()
                .lines()
                .map(|l| {
                    if l.starts_with("steer_look_deg_per_rads") {
                        format!("steer_look_deg_per_rads = {deg}\n")
                    } else {
                        format!("{l}\n")
                    }
                })
                .collect::<String>()
        };
        fs::write(
            &path,
            format!("menu_key = F7\n\n[camera]\n{}", with("20.0")),
        )
        .unwrap();
        let mut w = ConfigWatcher::new(path.clone());
        assert_eq!(w.current.steer_look_deg_per_rads, 20.0);

        let mut now = Instant::now();
        let mut poll = |w: &mut ConfigWatcher, text: &str| {
            fs::write(&path, format!("[camera]\n{text}")).unwrap();
            w.mtime = Some(SystemTime::UNIX_EPOCH);
            now += Duration::from_secs(1);
            w.reload_if_changed(now, false)
        };
        for half in ["", "steer_", ""] {
            assert!(!poll(&mut w, half));
            assert_eq!(w.current.steer_look_deg_per_rads, 20.0);
        }
        let done = with("15.0");
        assert!(!poll(&mut w, &done));
        assert_eq!(w.current.steer_look_deg_per_rads, 20.0);
        assert!(poll(&mut w, &done));
        assert_eq!(w.current.steer_look_deg_per_rads, 15.0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_adds_the_phone_motion_scale_key_to_a_v0_5_2_ini() {
        let v052 = DriveCamConfig::default_ini().replace("phone_motion_scale = 0.5\n", "");
        let migrated = DriveCamConfig::migrate_ini(&v052).expect("expected migration");
        assert_eq!(migrated, DriveCamConfig::default_ini());
    }

    #[test]
    fn migrate_respects_legacy_aliases() {
        let existing = concat!("yaw_smooth_secs = 0.25\n", "bike_horizon_level = 0.50\n",);
        let migrated = DriveCamConfig::migrate_ini(existing).expect("expected migration");
        assert!(!migrated.contains("yaw_attack_secs ="));
        assert!(!migrated.contains("bike_wheelie_level ="));
        assert!(!migrated.contains("bike_stoppie_level ="));
        let parsed = DriveCamConfig::parse(&migrated);
        assert!((parsed.yaw_attack_secs - 0.25).abs() < 1e-4);
        assert!((parsed.bike_wheelie_level - 0.50).abs() < 1e-4);
        assert!((parsed.bike_stoppie_level - 0.50).abs() < 1e-4);
        assert_eq!(DriveCamConfig::migrate_ini(&migrated), None);
    }

    #[test]
    fn drivecam_active_parses_overrides_and_ignores_invalid_values() {
        assert!(DriveCamConfig::default().drivecam_active);
        assert!(!DriveCamConfig::parse("drivecam_active = no\n").drivecam_active);
        assert!(DriveCamConfig::parse("drivecam_active = 2\n").drivecam_active);
    }

    #[test]
    fn migrate_v0_5_0_ini_adds_drivecam_active_after_enabled() {
        let v05 = DriveCamConfig::default_ini()
            .replace("drivecam_active = true\n", "")
            .replace("motion_scale = 1.0 # overall strength, 0 to 1 (horizon leveling stays full until 0)\n", "");
        let migrated = DriveCamConfig::migrate_ini(&v05).expect("expected v0.5.0 migration");
        assert!(migrated.starts_with(concat!(
            "# fp-drivecam configuration (edits reload live in-game within 0.5 s)\n",
            "enabled = true\n",
            "drivecam_active = true\n",
            "motion_scale = 1.0 # overall strength, 0 to 1 (horizon leveling stays full until 0)\n",
            "\n",
        )));
        assert_eq!(migrated, DriveCamConfig::default_ini());
    }

    #[test]
    fn set_ini_value_rewrites_last_matching_line_and_keeps_comment_and_eol() {
        let text = "enabled = true\r\ndrivecam_active = true\r\nmax_yaw_deg = 28.0\r\ndrivecam_active = on ; mine\r\n";
        let updated = set_ini_value(text, "drivecam_active", "false").expect("key present");
        assert_eq!(
            updated,
            "enabled = true\r\ndrivecam_active = true\r\nmax_yaw_deg = 28.0\r\ndrivecam_active = false ; mine\r\n"
        );
        assert!(!DriveCamConfig::parse(&updated).drivecam_active);
        assert_eq!(
            set_ini_value("enabled = true\n", "drivecam_active", "false"),
            None
        );
    }

    #[test]
    fn migrate_v0_4_0_ini_adds_new_keys_and_updates_unchanged_defaults() {
        let v04 = concat!(
            "# fp-drivecam configuration (edits reload live in-game within 0.5 s)\n",
            "enabled = true\n",
            "\n",
            "# Look-ahead and drift tracking\n",
            "drift_look_strength = 0.72\n",
            "steer_look_deg_per_rads = 12.0\n",
            "max_yaw_deg = 28.0\n",
            "min_speed_mps = 3.0\n",
            "full_speed_mps = 11.0\n",
            "\n",
            "# G-force pitch, roll, head shift, terrain, bumps, and impacts\n",
            "brake_accel_pitch_deg_per_g = 1.5\n",
            "brake_accel_shift_m_per_g = 0.018\n",
            "lateral_roll_deg_per_g = 0.8\n",
            "lateral_shift_m_per_g = 0.020\n",
            "terrain_pitch_scale = 0.16\n",
            "bump_shift_m_per_g = 0.010\n",
            "impact_pitch_deg = 3.5\n",
            "impact_front_shift_m = 0.060\n",
            "impact_rear_shift_m = 0.030\n",
            "impact_side_shift_m = 0.045\n",
            "impact_side_roll_deg = 4.0\n",
            "impact_vertical_shift_m = 0.055\n",
            "impact_rebound = 0.35\n",
            "\n",
            "# Safety clamps and spring response\n",
            "max_pitch_deg = 5.5\n",
            "max_roll_deg = 5.5\n",
            "max_pos_offset_m = 0.040\n",
            "yaw_attack_secs = 0.12\n",
            "yaw_release_secs = 0.35\n",
            "gforce_smooth_secs = 0.18\n",
            "freelook_fade_start_deg = 10.0\n",
            "freelook_fade_end_deg = 35.0\n",
            "\n",
            "# Bike and quad horizon leveling, cornering lean, and wheelie peek\n",
            "bike_wheelie_level = 0.72\n",
            "bike_stoppie_level = 0.35\n",
            "bike_horizon_deadzone_deg = 6.0\n",
            "bike_horizon_max_deg = 32.0\n",
            "bike_roll_level = 0.55\n",
            "bike_roll_max_deg = 22.0\n",
            "bike_lean_shift_m = 0.055\n",
            "bike_lean_drop_m = 0.020\n",
            "bike_wheelie_peek_m = 0.250\n",
            "bike_wheelie_peek_roll_deg = 6.0\n",
            "quad_lean_shift_m = 0.065\n",
            "quad_lean_drop_m = 0.020\n",
            "quad_lean_roll_deg = 4.5\n",
            "\n",
            "# Boats and watercraft\n",
            "boat_pitch_level = 0.45\n",
            "boat_roll_level = 0.50\n",
            "boat_lean_shift_m = 0.040\n",
            "boat_bump_scale = 1.6\n",
            "\n",
            "# Aircraft (planes and helicopters)\n",
            "aircraft_enabled = true\n",
            "aircraft_g_sink_m_per_g = 0.015\n",
            "aircraft_look_strength = 0.60\n",
            "aircraft_roll_inertia = 0.60\n",
            "heli_horizon_level = 0.20\n",
            "\n",
            "# Diagnostic telemetry in fp-drivecam.log / fp-drivecam-trace.csv\n",
            "debug_log = false\n",
            "trace_csv = false\n",
        );
        let migrated = DriveCamConfig::migrate_ini(v04).expect("expected v0.4.0 migration");
        assert_eq!(DriveCamConfig::parse(&migrated), DriveCamConfig::default());
        assert_eq!(DriveCamConfig::migrate_ini(&migrated), None);

        // User-customized values in v0.4.0 stay untouched
        let v04_custom = v04.replace(
            "lateral_roll_deg_per_g = 0.8",
            "lateral_roll_deg_per_g = 0.4",
        );
        let migrated_custom = DriveCamConfig::migrate_ini(&v04_custom).expect("expected migration");
        let parsed_custom = DriveCamConfig::parse(&migrated_custom);
        assert!((parsed_custom.lateral_roll_deg_per_g - 0.4).abs() < 1e-4);
        assert!((parsed_custom.terrain_pitch_scale - 0.0).abs() < 1e-4);

        // Intentionally setting 0.8 on an already-migrated v0.5.0 INI is never overwritten
        let v05_manual_08 = migrated.replace(
            "lateral_roll_deg_per_g = -0.5",
            "lateral_roll_deg_per_g = 0.8",
        );
        assert_eq!(DriveCamConfig::migrate_ini(&v05_manual_08), None);
    }

    #[test]
    fn the_old_separate_file_moves_in_with_every_value() {
        let dir = std::env::temp_dir().join(format!("villain_fpv_moved_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("villain_fpv.ini");
        let main = crate::config::Config::default_ini();
        for eol in ["\n", "\r\n"] {
            let old = DriveCamConfig::default_ini()
                .replace("car_eye_up_m = 0.000", "car_eye_up_m = 0.070 # taller")
                .replace("enabled = true", "enabled = false")
                + "veh_eye_0000abcd = 0.100, -0.050, 0.020\n\nveh_eye_12345678 = 0.010, 0.020\n";
            let old = old.replace('\n', eol);
            fs::write(&ini, main.replace('\n', eol)).unwrap();
            fs::write(dir.join("fp-drivecam.ini"), format!("\u{feff}{old}")).unwrap();
            settings_file::import_old(&ini);

            let moved = ConfigWatcher::new(ini.clone());
            assert_ne!(moved.current, DriveCamConfig::default());
            assert_eq!(moved.current, DriveCamConfig::parse(&old));
            assert_eq!(moved.vehicle_eyes.len(), 2);
            assert_eq!(moved.vehicle_eyes, parse_vehicle_eye_overrides(&old));
            let text = settings_file::read_part(&ini, Part::Main).unwrap();
            let same = crate::config::Config::parse(&text) == crate::config::Config::parse(main);
            assert!(same);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_drivecam_active_updates_mtime_and_avoids_self_reload() {
        let dir = std::env::temp_dir().join(format!("fp-drivecam-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let ini_path = dir.join("villain_fpv.ini");
        fs::write(&ini_path, "menu_key = F7\n").unwrap();

        let mut watcher = ConfigWatcher::new(ini_path.clone());
        assert!(watcher.current.drivecam_active);
        watcher.mtime = Some(SystemTime::UNIX_EPOCH);
        assert!(watcher.persist_drivecam_active(false));
        assert!(!watcher.current.drivecam_active);

        let after_poll = Instant::now() + std::time::Duration::from_secs(2);
        assert!(!watcher.reload_if_changed(after_poll, false));

        let text = fs::read_to_string(&ini_path).expect("ini should exist");
        assert!(!DriveCamConfig::parse(&text).drivecam_active);
        assert!(text.starts_with("menu_key = F7\n\n[camera]\n"));

        // Another part saving to the same file keeps live seat edits that are not saved yet.
        let edited = EyeOffset {
            fwd: 0.1,
            up: 0.0,
            side: 0.0,
        };
        watcher.vehicle_eyes.insert(
            7,
            SavedEye {
                eye: edited,
                on: true,
            },
        );
        settings_file::update(&ini_path, Part::Main, |_| "menu_key = F8\n".into()).unwrap();
        watcher.mtime = Some(SystemTime::UNIX_EPOCH);
        assert!(!watcher.reload_if_changed(after_poll + POLL_TIME, false));
        assert_eq!(
            watcher.vehicle_eyes.get(&7),
            Some(&SavedEye {
                eye: edited,
                on: true
            })
        );
        let eyes = BTreeMap::from([(
            7,
            Some(SavedEye {
                eye: edited,
                on: true,
            }),
        )]);
        let saved = persist_batch_to_disk(&ini_path, &BTreeMap::new(), &eyes).unwrap();
        watcher.set_saved(saved);
        let text = fs::read_to_string(&ini_path).unwrap();
        assert!(text.starts_with("menu_key = F8\n") && text.contains("veh_eye_00000007 = "));

        // So does adding a section after ours.
        watcher.vehicle_eyes.insert(
            8,
            SavedEye {
                eye: edited,
                on: true,
            },
        );
        settings_file::update(&ini_path, Part::Mirrors, |_| "0x1 = 2\n".into()).unwrap();
        watcher.mtime = Some(SystemTime::UNIX_EPOCH);
        assert!(!watcher.reload_if_changed(after_poll + POLL_TIME * 2, false));
        assert_eq!(
            watcher.vehicle_eyes.get(&8),
            Some(&SavedEye {
                eye: edited,
                on: true
            })
        );

        let _ = fs::remove_file(&ini_path);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn eye_offsets_parse_clamp_map_by_class_and_migrate() {
        let def = DriveCamConfig::default();
        assert!((def.bike_eye_up_m - 0.075).abs() < 1e-6);
        assert_eq!(
            def.eye_offset(VehicleClass::Motorbike),
            EyeOffset {
                fwd: 0.025,
                up: 0.075,
                side: 0.0
            }
        );
        assert_eq!(
            def.eye_offset(VehicleClass::Bicycle),
            EyeOffset {
                fwd: 0.0,
                up: 0.0,
                side: 0.0
            }
        );
        assert_eq!(
            def.eye_offset(VehicleClass::Quad),
            EyeOffset {
                fwd: 0.0,
                up: 0.075,
                side: 0.0
            }
        );
        assert_eq!(
            def.eye_offset(VehicleClass::Car),
            EyeOffset {
                fwd: 0.0,
                up: 0.0,
                side: 0.0
            }
        );

        let parsed = DriveCamConfig::parse(concat!(
            "bike_eye_up_m = 0.12\n",
            "bike_eye_fwd_m = -0.04\n",
            "car_eye_up_m = 9.0\n",
            "quad_eye_fwd_m = -9.0\n",
            "boat_eye_up_m = 9.0\n",
            "aircraft_eye_fwd_m = -9.0\n",
        ));
        assert!((parsed.bike_eye_up_m - 0.12).abs() < 1e-6);
        assert!((parsed.bike_eye_fwd_m + 0.04).abs() < 1e-6);
        assert!((parsed.car_eye_up_m - 0.25).abs() < 1e-6);
        assert!((parsed.quad_eye_fwd_m + 0.25).abs() < 1e-6);
        assert!((parsed.boat_eye_up_m - 0.25).abs() < 1e-6);
        assert!((parsed.aircraft_eye_fwd_m + 0.25).abs() < 1e-6);

        let eye_section = concat!(
            "# First-person camera offsets in metres (up/down and forward/back)\n",
            "car_eye_up_m = 0.000\n",
            "car_eye_fwd_m = 0.000\n",
            "bike_eye_up_m = 0.075\n",
            "bike_eye_fwd_m = 0.025\n",
            "quad_eye_up_m = 0.075\n",
            "quad_eye_fwd_m = 0.000\n",
            "boat_eye_up_m = 0.050\n",
            "boat_eye_fwd_m = 0.020\n",
            "aircraft_eye_up_m = 0.000\n",
            "aircraft_eye_fwd_m = 0.000\n",
            "\n",
        );
        let v053 = DriveCamConfig::default_ini().replace(eye_section, "");
        let migrated = DriveCamConfig::migrate_ini(&v053).expect("expected eye offset migration");
        assert_eq!(migrated, DriveCamConfig::default_ini());
    }
}
