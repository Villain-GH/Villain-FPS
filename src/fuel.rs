//! The fuel tank or battery of the vehicle the player is in: how full it is, and filling it up.
//!
//! The level comes from the vehicle itself. The dashboard's own copy reads zero while the engine
//! is off, and writing to it would not fill anything.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::drivecam::veh_controls;

/// The dashboard's data for the vehicle it currently shows.
const DASH: usize = 0x74d_fc40;
const DASH_VEHICLE: usize = DASH + 0x08;
/// Set from the `electric` tag on the vehicle's model.
const DASH_ELECTRIC: usize = DASH + 0x67;
const DASH_ACTIVE: usize = DASH + 0x6a;

/// Below this the engine has nothing left to run on.
const EMPTY: f32 = 1e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tank {
    /// `0.0..=1.0`
    pub level: f32,
    pub electric: bool,
}

struct State {
    /// Pointer and handle, `None` on foot.
    vehicle: Option<(u64, u32)>,
    /// `None` when the vehicle has no tank, such as a bicycle.
    level: Option<f32>,
    electric: bool,
    filled: Option<Instant>,
}

impl State {
    const fn new(vehicle: Option<(u64, u32)>) -> Self {
        Self {
            vehicle,
            level: None,
            electric: false,
            filled: None,
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new(None));
static FILL: AtomicBool = AtomicBool::new(false);

/// Fills the current vehicle on the next frame. Does nothing on foot or without a tank.
pub fn request_fill() {
    FILL.store(true, Relaxed);
}

/// The current vehicle's tank, `None` on foot or when it has none.
pub fn current() -> Option<Tank> {
    let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    st.level.map(|level| Tank {
        level,
        electric: st.electric,
    })
}

/// True for 1.5 s after a fill (for UI button feedback).
pub fn filled_recently() -> bool {
    let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    st.filled
        .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
}

/// `None` while the dashboard shows another vehicle or none.
fn dash_electric(base: usize, veh_ptr: u64) -> Option<bool> {
    let ours = crate::read_mem::<u8>(base + DASH_ACTIVE)? == 1
        && crate::read_mem::<u64>(base + DASH_VEHICLE)? & !0xf == veh_ptr;
    ours.then(|| crate::read_mem::<u8>(base + DASH_ELECTRIC))?
        .map(|flag| flag != 0)
}

fn lock_for(veh: Option<(u64, u32)>) -> MutexGuard<'static, State> {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if st.vehicle != veh {
        *st = State::new(veh);
    }
    st
}

/// Runs once per frame on the main game thread.
pub unsafe fn tick(base: usize, veh: Option<(u64, u32)>) {
    let fill = FILL.swap(false, Relaxed);
    let Some((ptr, handle)) = veh else {
        drop(lock_for(None));
        return;
    };
    let electric = dash_electric(base, ptr);
    let was = unsafe { veh_controls::fuel_level(base, handle) };
    let filled = fill && was.is_some() && unsafe { veh_controls::fill_fuel(base, handle) };
    let level = if filled {
        unsafe { veh_controls::fuel_level(base, handle) }
    } else {
        was
    };
    if filled && was.is_some_and(|l| l < EMPTY) {
        // It ran dry and shut off.
        unsafe { veh_controls::set_engine_on(base, ptr, true, true, false) };
    }

    let mut st = lock_for(veh);
    st.level = level;
    st.electric = electric.unwrap_or(st.electric);
    let electric = st.electric;
    if filled {
        st.filled = Some(Instant::now());
    }
    drop(st);
    if filled {
        crate::log(&format!(
            "vehicle: {} from {:.0}% to {:.0}%",
            if electric { "charged" } else { "refuelled" },
            was.unwrap_or(0.0) * 100.0,
            level.unwrap_or(0.0) * 100.0
        ));
    }
}

#[cfg(test)]
pub fn set_for_test(vehicle: Option<(u64, u32)>, tank: Option<Tank>) {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    *st = State::new(vehicle);
    st.level = tank.map(|t| t.level);
    st.electric = tank.is_some_and(|t| t.electric);
}
