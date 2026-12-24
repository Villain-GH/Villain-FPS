//! Total distance travelled in every vehicle, shown on the speedometer and kept in `odometer.ini`.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use crate::config::{SpeedoUnits, write_file_atomic};
use crate::dial::Odometer;
use crate::dial::drums::{ROLLOVER, STEPS};

const SAVE_EVERY: Duration = Duration::from_secs(5);
/// Below this a parked vehicle's jitter would count (m/s).
const MOVING: f32 = 0.1;

/// Metres travelled, as `f64` bits. Only the main game thread adds to it.
static TOTAL: AtomicU64 = AtomicU64::new(0);

fn metres() -> f64 {
    f64::from_bits(TOTAL.load(Relaxed))
}

/// Counts one frame of travel. Called once per unpaused frame while the player is in a vehicle.
pub fn add(speed_mps: f32, dt_secs: f32) {
    if speed_mps >= MOVING && dt_secs > 0.0 {
        let total = metres() + f64::from(speed_mps) * f64::from(dt_secs);
        TOTAL.store(total.to_bits(), Relaxed);
    }
}

/// The total for the speedometer's odometer.
pub fn reading(units: SpeedoUnits) -> Odometer {
    at(metres(), units)
}

fn at(metres: f64, units: SpeedoUnits) -> Odometer {
    let (per_metre, unit) = match units {
        SpeedoUnits::Kmh => (0.001, "KM"),
        SpeedoUnits::Mph | SpeedoUnits::Off => (1.0 / 1609.344, "MI"),
    };
    let steps = metres * per_metre * 10.0 * f64::from(STEPS);
    Odometer {
        steps: steps as u64 % ROLLOVER,
        unit,
    }
}

fn parse(text: &str) -> Option<f64> {
    text.lines()
        .filter_map(|line| line.split('#').next()?.split_once('='))
        .find(|(key, _)| key.trim() == "total_km")
        .and_then(|(_, val)| val.trim().parse::<f64>().ok())
        .filter(|km| km.is_finite() && *km >= 0.0)
        .map(|km| km * 1000.0)
}

fn file_text(metres: f64) -> String {
    format!(
        "# Villain-FPV odometer: distance travelled in all vehicles\n\
         # Saved while you drive, so only edit this with the game closed.\n\
         total_km = {:.3}\n",
        metres / 1000.0
    )
}

/// Loads the saved total and starts the thread that keeps `odometer.ini` up to date.
pub fn start(mod_dir: &std::path::Path) {
    let path = mod_dir.join("odometer.ini");
    match std::fs::read_to_string(&path) {
        Ok(saved) => match parse(&saved) {
            Some(total) => TOTAL.store(total.to_bits(), Relaxed),
            None => {
                let bad = path.with_extension("ini.bad");
                let kept = std::fs::rename(&path, &bad).is_ok();
                crate::log(&format!(
                    "odometer: no valid total in odometer.ini, starting from 0 (old file kept as odometer.ini.bad: {kept})"
                ));
            }
        },
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            // Saving now could replace a good total with a new one.
            crate::log(&format!(
                "odometer: cannot read odometer.ini ({e}); distance will not be saved this session"
            ));
            return;
        }
    }
    crate::log(&format!("odometer: total {:.1} km", metres() / 1000.0));
    let spawned = std::thread::Builder::new()
        .name("villain-fpv-odometer".into())
        .spawn(move || save_loop(path));
    if let Err(e) = spawned {
        crate::log(&format!("odometer: cannot start the save thread: {e}"));
    }
}

fn save_loop(path: PathBuf) {
    let mut saved = TOTAL.load(Relaxed);
    let mut warned = false;
    loop {
        std::thread::sleep(SAVE_EVERY);
        let total = TOTAL.load(Relaxed);
        if total == saved {
            continue;
        }
        match write_file_atomic(&path, &file_text(f64::from_bits(total))) {
            Ok(()) => saved = total,
            Err(e) if !warned => {
                warned = true;
                crate::log(&format!("odometer: cannot save odometer.ini: {e}"));
            }
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tenths_in_the_chosen_units_and_rolls_over() {
        let tenths = |metres, units| {
            let odo = at(metres, units);
            (odo.steps / u64::from(STEPS), odo.unit)
        };
        assert_eq!(tenths(0.0, SpeedoUnits::Mph), (0, "MI"));
        assert_eq!(tenths(1_609.4, SpeedoUnits::Mph), (10, "MI"));
        assert_eq!(tenths(12_345_678.0, SpeedoUnits::Kmh), (123_456, "KM"));
        assert_eq!(tenths(1_000_000_150.0, SpeedoUnits::Kmh), (1, "KM"));
    }

    #[test]
    fn saved_total_round_trips_and_bad_files_are_refused() {
        let total = parse(&file_text(12_345_678.9)).unwrap();
        assert!((total - 12_345_678.9).abs() < 1.0);
        for bad in [
            "",
            "total_km = ",
            "total_km = -4",
            "total_km = NaN",
            "km = 3",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn counts_distance_only_while_moving() {
        for _ in 0..600 {
            add(30.0, 1.0 / 60.0);
        }
        add(0.05, 10.0);
        add(30.0, 0.0);
        assert!((metres() - 300.0).abs() < 0.01, "{}", metres());
    }
}
