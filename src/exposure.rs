//! First-person vehicle exposure compensation (build 1.0.2.1).
//!
//! Hooks the per-frame PostFX exposure/tonemapper parameter copy at `+0x162f0bd`
//! (`call +0x0e82170`) and applies a configurable EV offset to `[rsi+0x188]`
//! (`exposure_compensation_ev`) only while the player is in first-person inside a vehicle.
//!
//! Ramps smoothly with vehicle speed (default `-1.5 EV` at highway speed, `0.0 EV` at rest)
//! to counteract the auto-exposure blow-out caused by dark cabin interiors filling more of the
//! frame as the first-person camera pulls back under speed/acceleration.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use pengvin_mod::{Install, RegsEx};

use crate::config::Config;

const POSTFX_BUILD_SITE: usize = 0x0162_f0bd;
const POSTFX_BUILD_TARGET: usize = 0x00e8_2170;
const EV_COMP_AT: usize = 0x188;

const ABOARD: usize = 0x856_87f7;
const SPEED: usize = 0x9e2_a960;

const FP_ACTIVE_WINDOW_MS: u64 = 150;
const SPEED_START_MPS: f32 = 12.0; // ~27 mph
const SPEED_FULL_MPS: f32 = 50.0; // ~112 mph

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
static BASE_EV_BITS: AtomicU32 = AtomicU32::new(0.0f32.to_bits());
static SPEED_EV_BITS: AtomicU32 = AtomicU32::new((-1.5f32).to_bits());
static START: OnceLock<Instant> = OnceLock::new();
static LAST_FP_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    let start = START.get_or_init(Instant::now);
    start.elapsed().as_millis().min(u64::MAX as u128) as u64 + 1
}

/// Called from `drivecam::before_finalize` (`camFirstPerson::Finalize`) every frame while
/// first-person camera is active, regardless of whether `fp-drivecam` physics are enabled.
pub fn note_first_person() {
    LAST_FP_MS.store(now_ms(), Ordering::Relaxed);
}

fn first_person_active() -> bool {
    let last = LAST_FP_MS.load(Ordering::Relaxed);
    if last == 0 {
        return false;
    }
    now_ms().saturating_sub(last) <= FP_ACTIVE_WINDOW_MS
}

pub fn apply_config(cfg: &Config) {
    BASE_EV_BITS.store(
        cfg.fp_vehicle_exposure_ev.clamp(-4.0, 2.0).to_bits(),
        Ordering::Relaxed,
    );
    SPEED_EV_BITS.store(
        cfg.fp_vehicle_speed_exposure_ev.clamp(-4.0, 2.0).to_bits(),
        Ordering::Relaxed,
    );
}

fn compute_delta_ev(base_ev: f32, speed_ev: f32, speed_mps: f32) -> f32 {
    let speed = if speed_mps.is_finite() && speed_mps > 0.0 {
        speed_mps
    } else {
        0.0
    };
    let t = ((speed - SPEED_START_MPS) / (SPEED_FULL_MPS - SPEED_START_MPS)).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    (base_ev + speed_ev * smooth).clamp(-4.0, 2.0)
}

unsafe extern "win64" fn after_postfx_build(regs: *mut RegsEx) {
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base == 0 || !first_person_active() {
        return;
    }
    let Some(aboard) = crate::read_mem::<u8>(base + ABOARD) else {
        return;
    };
    if aboard == 0 {
        return;
    }
    let base_ev = f32::from_bits(BASE_EV_BITS.load(Ordering::Relaxed));
    let speed_ev = f32::from_bits(SPEED_EV_BITS.load(Ordering::Relaxed));
    if base_ev.abs() < 1e-4 && speed_ev.abs() < 1e-4 {
        return;
    }
    let speed_mps = crate::read_mem::<f32>(base + SPEED).unwrap_or(0.0);
    let delta = compute_delta_ev(base_ev, speed_ev, speed_mps);
    if delta.abs() < 1e-4 {
        return;
    }

    let regs = unsafe { &*regs };
    let pfx = regs.rsi as usize;
    if pfx < 0x10000 {
        return;
    }
    let ev_ptr = (pfx + EV_COMP_AT) as *mut f32;
    let cur = unsafe { ev_ptr.read_unaligned() };
    if cur.is_finite() {
        unsafe { ev_ptr.write_unaligned(cur + delta) };
    }
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let site = base + POSTFX_BUILD_SITE;
    let target = base + POSTFX_BUILD_TARGET;
    let ok = unsafe { inst.call_ex(site, target, None, Some(after_postfx_build), None, false) };
    if ok {
        TITLE_BASE.store(base, Ordering::Release);
        crate::log(&format!(
            "exposure: hooked PostFX exposure setup at {site:#x} (+0x188 EV comp)"
        ));
    } else {
        crate::log(&format!(
            "exposure: call_ex failed at {site:#x} (different build?)"
        ));
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_exposure_ramps_smoothly_from_zero_to_full() {
        assert!((compute_delta_ev(0.0, -1.2, 0.0)).abs() < 1e-6);
        assert!((compute_delta_ev(0.0, -1.2, 12.0)).abs() < 1e-6);
        assert!((compute_delta_ev(0.0, -1.2, 31.0) - (-0.6)).abs() < 1e-4);
        assert!((compute_delta_ev(0.0, -1.2, 50.0) - (-1.2)).abs() < 1e-4);
        assert!((compute_delta_ev(0.0, -1.2, 80.0) - (-1.2)).abs() < 1e-4);
        assert!((compute_delta_ev(-0.5, -1.0, 0.0) - (-0.5)).abs() < 1e-4);
    }
}
