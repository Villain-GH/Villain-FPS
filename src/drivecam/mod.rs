//! First-person driving camera dynamics by Stygia (fp-drivecam v0.5.3 + per-class eye offsets (07d6ad1),
//! github.com/reqlay/fp-drivecam, MIT, Copyright (c) 2026 reqlay), wired into PengVIn
//! via `Install::call_ex`.

mod config;
mod game;
mod physics;

use std::cell::Cell;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use pengvin_mod::{Install, RegsEx};

use self::config::ConfigWatcher;
use self::physics::{DriveCamState, EyeOffsetState, Vec3, apply_offset};

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static ENABLED_BY_MOD: AtomicBool = AtomicBool::new(true);
static LAST_FOV_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static RUNTIME: OnceLock<Mutex<Runtime>> = OnceLock::new();

struct Runtime {
    config: ConfigWatcher,
    physics: DriveCamState,
    eye: EyeOffsetState,
    last_eye_frame: Option<Instant>,
    start: Instant,
    last_frame: Option<Instant>,
    last_game_ms: Option<u32>,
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

pub fn fov_scale_active() -> bool {
    let s = f32::from_bits(LAST_FOV_SCALE.load(Ordering::Relaxed));
    s.is_finite() && (s - 1.0).abs() > 1e-3
}

/// See `game::gameplay_view`; `base` is the mapped title image.
/// Logs each change so a missed or wrong hide shows up in villain-fps.log.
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

pub fn player_in_vehicle() -> Option<bool> {
    let base = TITLE_BASE.load(Ordering::Acquire);
    (base != 0).then(|| unsafe { game::active_vehicle(base, false) }.is_some())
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
    let Some(seat) = (unsafe { game::active_vehicle_seat(base, cfg.aircraft_enabled) }) else {
        rt.eye.reset();
        rt.last_eye_frame = None;
        return;
    };
    let (fwd_m, up_m) = if seat.paused {
        rt.last_eye_frame = None;
        rt.eye.current()
    } else {
        let now = Instant::now();
        let dt_wall = rt.last_eye_frame.map_or(0.016, |prev| {
            now.saturating_duration_since(prev).as_secs_f32()
        });
        if rt.last_eye_frame.is_none() || dt_wall >= 0.001 {
            rt.last_eye_frame = Some(now);
        }
        let keep = if cfg.drivecam_active {
            rt.physics.eye_keep
        } else {
            0.0
        };
        let (base_fwd, base_up) = cfg.eye_offset(seat.class);
        rt.eye.step(seat.ptr, base_fwd, base_up, keep, dt_wall)
    };
    if fwd_m.abs() > 1e-5 || up_m.abs() > 1e-5 {
        let delta = seat.pose.fwd.scale(fwd_m).add(seat.pose.up.scale(up_m));
        unsafe {
            game::shift_packed_pos(comp.add(game::CAM_FP_ANCHOR_CUR_POS_OFF), delta);
            game::shift_packed_pos(comp.add(game::CAM_FP_ANCHOR_TGT_POS_OFF), delta);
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
    crate::exposure::note_first_person();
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
    let cfg = rt.config.current;
    if !ENABLED_BY_MOD.load(Ordering::Acquire) || !cfg.enabled {
        rt.physics.reset();
        rt.last_frame = None;
        rt.last_game_ms = None;
        LAST_FOV_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed);
        return;
    }

    let Some(veh) = (unsafe { game::active_vehicle(base, cfg.aircraft_enabled) }) else {
        rt.physics.reset();
        rt.last_frame = None;
        rt.last_game_ms = None;
        LAST_FOV_SCALE.store(1.0f32.to_bits(), Ordering::Relaxed);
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

    let (game_ms, time_step) = unsafe { game::game_time(base) };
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
        let focal_ptr = regs.xmm[0].as_mut_ptr().cast::<f32>();
        let lens = focal_ptr.read_unaligned();
        if scale != 1.0 && lens.is_finite() && lens.abs() > 1e-3 {
            focal_ptr.write_unaligned(lens / scale);
        }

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

pub fn install(base: usize, inst: &mut Install, dir: PathBuf) -> bool {
    let watcher = ConfigWatcher::new(dir.join("fp-drivecam.ini"));
    let _ = RUNTIME.set(Mutex::new(Runtime {
        config: watcher,
        physics: DriveCamState::default(),
        eye: EyeOffsetState::default(),
        last_eye_frame: None,
        start: Instant::now(),
        last_frame: None,
        last_game_ms: None,
        last_log: None,
        trace_path: dir.join("fp-drivecam-trace.csv"),
        trace_out: None,
        trace_rows: 0,
    }));
    let site = base + game::CAM_FINALIZE_CALL_SITE;
    let target = base + game::CAM_FINALIZE_CALL_TARGET;
    let ok = unsafe { inst.call_ex(site, target, Some(before_finalize), None, None, false) };
    if ok {
        TITLE_BASE.store(base, Ordering::Release);
        crate::log(&format!(
            "fp-drivecam: hooked camFirstPerson::Finalize at {site:#x} (v0.5.3)"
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
