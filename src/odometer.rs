//! Distance travelled, in all vehicles together and in each one, shown on the speedometer and kept
//! in `odometer.ini`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::config::{SpeedoUnits, write_file_atomic};
use crate::dial::Odometer;
use crate::dial::drums::{ROLLOVER, STEPS};
use crate::mileage::starting_metres;

const SAVE_EVERY: Duration = Duration::from_secs(5);
/// Below this a parked vehicle's jitter would count (m/s).
const MOVING: f32 = 0.1;

/// One vehicle. Vehicles without a plate share one entry per model.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Vehicle {
    model: u32,
    plate: String,
}

impl Vehicle {
    pub fn new(model: u32, plate: [u8; 8]) -> Self {
        let text: String = plate
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| match c {
                b' ' => ' ',
                c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase() as char,
                _ => '_',
            })
            .collect();
        Self {
            model,
            plate: text.trim().to_owned(),
        }
    }
}

/// Metres on one vehicle: what the player drove, and what it had before that.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trip {
    driven: f64,
    start: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct Book {
    total: f64,
    trips: BTreeMap<Vehicle, Trip>,
    /// The vehicle the player is in, or was in last.
    current: Option<(Vehicle, Trip)>,
}

static BOOK: Mutex<Book> = Mutex::new(Book::new());

fn book() -> MutexGuard<'static, Book> {
    BOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Book {
    const fn new() -> Self {
        Self {
            total: 0.0,
            trips: BTreeMap::new(),
            current: None,
        }
    }

    /// Makes `vehicle` current. `same` means the player has not left the vehicle since the last
    /// call, so a different plate is a new plate on the same vehicle and its distance moves along.
    fn enter(&mut self, vehicle: Vehicle, same: bool) -> Option<Trip> {
        let old = match &self.current {
            Some((v, _)) if *v == vehicle => return None,
            Some((v, trip)) if same && v.model == vehicle.model && !v.plate.is_empty() => {
                Some((v.clone(), *trip))
            }
            _ => None,
        };
        let known = self.trips.get(&vehicle).copied();
        let trip = match (known, old) {
            (Some(trip), _) => trip,
            (None, Some((from, trip))) if !vehicle.plate.is_empty() => {
                if self.trips.remove(&from).is_some() {
                    self.trips.insert(vehicle.clone(), trip);
                }
                trip
            }
            _ => Trip {
                driven: 0.0,
                start: starting_metres(vehicle.model, &vehicle.plate),
            },
        };
        self.current = Some((vehicle, trip));
        Some(trip)
    }

    fn add(&mut self, metres: f64) {
        self.total += metres;
        if let Some((vehicle, trip)) = &mut self.current {
            trip.driven += metres;
            if let Some(saved) = self.trips.get_mut(vehicle) {
                *saved = *trip;
            } else {
                self.trips.insert(vehicle.clone(), *trip);
            }
        }
    }

    fn metres(&self, per_vehicle: bool, realism: bool) -> f64 {
        if !per_vehicle {
            return self.total;
        }
        self.current.as_ref().map_or(0.0, |(_, trip)| {
            trip.driven + if realism { trip.start } else { 0.0 }
        })
    }

    /// Reads a saved file, with the number of vehicle lines that made no sense.
    fn parse(text: &str) -> Option<(Self, usize)> {
        let mut total = None;
        let mut book = Self::new();
        let mut bad = 0;
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            let Some((key, val)) = line.split_once('=') else {
                bad += usize::from(!line.is_empty());
                continue;
            };
            if key.trim() == "total_km" {
                total = total.or_else(|| parse_km(val));
            } else if let Some((vehicle, trip)) = parse_trip(key, val) {
                book.trips.insert(vehicle, trip);
            } else {
                bad += 1;
            }
        }
        book.total = total?;
        Some((book, bad))
    }

    fn file_text(&self) -> String {
        let mut text = format!(
            "# Villain-FPV odometer: distance travelled in all vehicles\n\
             # Saved while you drive, so only edit this with the game closed.\n\
             total_km = {:.3}\n\
             \n\
             # Each vehicle, as model:plate = km you drove, km it started with (realistic mileage)\n",
            self.total / 1000.0
        );
        for (vehicle, trip) in &self.trips {
            let _ = writeln!(
                text,
                "{:08X}:{} = {:.3}, {:.3}",
                vehicle.model,
                vehicle.plate,
                trip.driven / 1000.0,
                trip.start / 1000.0
            );
        }
        text
    }
}

/// Parses km into metres.
fn parse_km(val: &str) -> Option<f64> {
    val.trim()
        .parse::<f64>()
        .ok()
        .filter(|km| km.is_finite() && *km >= 0.0)
        .map(|km| km * 1000.0)
}

fn parse_trip(key: &str, val: &str) -> Option<(Vehicle, Trip)> {
    let (model, plate) = key.split_once(':')?;
    let (driven, start) = val.split_once(',')?;
    Some((
        Vehicle {
            model: u32::from_str_radix(model.trim(), 16).ok()?,
            plate: plate.trim().to_owned(),
        },
        Trip {
            driven: parse_km(driven)?,
            start: parse_km(start)?,
        },
    ))
}

/// Notes the vehicle the player is in. `same` is false on the first frame in a vehicle.
pub fn enter(vehicle: Vehicle, same: bool) {
    let entered = book().enter(vehicle.clone(), same);
    if let Some(trip) = entered {
        crate::log(&format!(
            "odometer: vehicle 0x{:08X} plate \"{}\": {:.1} km driven, realistic start {:.1} km",
            vehicle.model,
            vehicle.plate,
            trip.driven / 1000.0,
            trip.start / 1000.0
        ));
    }
}

/// Counts one frame of travel. Called once per unpaused frame while the player is in a vehicle.
pub fn add(speed_mps: f32, dt_secs: f32) {
    if speed_mps >= MOVING && dt_secs > 0.0 {
        book().add(f64::from(speed_mps) * f64::from(dt_secs));
    }
}

/// What the speedometer's odometer shows.
pub fn reading(units: SpeedoUnits, per_vehicle: bool, realism: bool) -> Odometer {
    at(book().metres(per_vehicle, realism), units)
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

/// Picks where `odometer.ini` lives. `data_dir` survives updates that replace the mod folder, so a
/// file still in `mod_dir` moves there once. If that fails, the old file stays in use.
fn file_path(mod_dir: &Path, data_dir: Option<&Path>) -> PathBuf {
    let old = mod_dir.join("odometer.ini");
    let Some(new) = data_dir.map(|dir| dir.join("odometer.ini")) else {
        return old;
    };
    if new.exists() || !old.exists() {
        return new;
    }
    match std::fs::rename(&old, &new) {
        Ok(()) => {
            crate::log(&format!(
                "odometer: moved odometer.ini to {}",
                new.display()
            ));
            new
        }
        Err(e) => {
            crate::log(&format!(
                "odometer: cannot move odometer.ini ({e}), using the old one"
            ));
            old
        }
    }
}

/// Loads the saved distances and starts the thread that keeps `odometer.ini` up to date.
pub fn start(mod_dir: &Path, data_dir: Option<&Path>) {
    let path = file_path(mod_dir, data_dir);
    match std::fs::read_to_string(&path) {
        Ok(saved) => match Book::parse(&saved) {
            Some((loaded, bad)) => {
                if bad > 0 {
                    let kept = std::fs::copy(&path, path.with_extension("ini.bad")).is_ok();
                    crate::log(&format!(
                        "odometer: skipped {bad} bad lines in odometer.ini (old file kept as odometer.ini.bad: {kept})"
                    ));
                }
                *book() = loaded;
            }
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
    let (total, vehicles) = {
        let book = book();
        (book.total, book.trips.len())
    };
    crate::log(&format!(
        "odometer: total {:.1} km, {vehicles} vehicles",
        total / 1000.0
    ));
    let spawned = std::thread::Builder::new()
        .name("villain-fpv-odometer".into())
        .spawn(move || save_loop(path, total));
    if let Err(e) = spawned {
        crate::log(&format!("odometer: cannot start the save thread: {e}"));
    }
}

fn save_loop(path: PathBuf, mut saved: f64) {
    let mut warned = false;
    loop {
        std::thread::sleep(SAVE_EVERY);
        // Every change to a vehicle's distance also changes the total.
        let copy = {
            let book = book();
            if book.total == saved {
                continue;
            }
            book.clone()
        };
        match write_file_atomic(&path, &copy.file_text()) {
            Ok(()) => saved = copy.total,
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

    fn car(plate: &[u8; 8]) -> Vehicle {
        Vehicle::new(0xB238_0F78, *plate)
    }

    #[test]
    fn reads_tenths_in_the_chosen_units_and_rolls_over() {
        let tenths = |metres, units| {
            let odo = at(metres, units);
            (odo.steps / u64::from(STEPS), odo.unit)
        };
        assert_eq!(tenths(0.0, SpeedoUnits::Mph), (0, "MI"));
        assert_eq!(tenths(1_609.4, SpeedoUnits::Mph), (10, "MI"));
        assert_eq!(tenths(12_345_678.0, SpeedoUnits::Kmh), (123_456, "KM"));
        assert_eq!(
            tenths(1_000_000_150.0, SpeedoUnits::Kmh),
            (10_000_001, "KM")
        );
        assert_eq!(tenths(10_000_000_150.0, SpeedoUnits::Kmh), (1, "KM"));
    }

    #[test]
    fn mileage_moves_to_the_data_folder_once() {
        let root = std::env::temp_dir().join(format!("villain_fpv_odo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (mods, data) = (root.join("mod"), root.join("data"));
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let (old, new) = (mods.join("odometer.ini"), data.join("odometer.ini"));

        assert_eq!(file_path(&mods, None), old);
        assert_eq!(file_path(&mods, Some(&data)), new);

        std::fs::write(&old, "driven").unwrap();
        assert_eq!(file_path(&mods, Some(&root.join("missing"))), old);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "driven");

        assert_eq!(file_path(&mods, Some(&data)), new);
        assert!(!old.exists());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "driven");

        // A file that shows up in the mod folder later never replaces the saved mileage.
        std::fs::write(&old, "stale").unwrap();
        assert_eq!(file_path(&mods, Some(&data)), new);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "driven");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_distances_round_trip() {
        let mut book = Book::new();
        book.enter(car(b"AB 12\0\0\0"), false);
        book.add(12_345_678.9);
        book.enter(car(&[0; 8]), false);
        book.add(500.0);
        let (read, bad) = Book::parse(&book.file_text()).unwrap();
        assert_eq!(bad, 0);
        assert!((read.total - book.total).abs() < 1.0);
        assert_eq!(read.trips.len(), 2);
        for (vehicle, trip) in &book.trips {
            let r = read.trips[vehicle];
            assert!((r.driven - trip.driven).abs() < 1.0 && (r.start - trip.start).abs() < 1.0);
        }
    }

    #[test]
    fn v1_4_5_files_load_and_bad_files_are_refused() {
        let (old, bad) = Book::parse("# note\ntotal_km = 12.5\n").unwrap();
        assert_eq!((old.total, old.trips.len(), bad), (12_500.0, 0, 0));
        let (_, bad) = Book::parse("total_km = 1\nB2380F78:X = 4\nzz:X = 1, 2\n").unwrap();
        assert_eq!(bad, 2);
        for text in [
            "",
            "total_km = ",
            "total_km = -4",
            "total_km = NaN",
            "km = 3",
        ] {
            assert_eq!(Book::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn each_vehicle_keeps_its_own_distance() {
        let mut book = Book::new();
        book.enter(car(b"AAA 111\0"), false);
        book.add(100.0);
        book.enter(car(b"BBB 222\0"), false);
        book.add(50.0);
        assert_eq!(
            (book.metres(false, true), book.metres(true, false)),
            (150.0, 50.0)
        );
        book.enter(car(b"AAA 111\0"), false);
        assert_eq!(book.metres(true, false), 100.0);
        let start = starting_metres(0xB238_0F78, "AAA 111");
        assert_eq!(book.metres(true, true), 100.0 + start);
    }

    #[test]
    fn a_new_plate_on_the_same_vehicle_keeps_its_distance() {
        let mut book = Book::new();
        book.enter(car(b"AAA 111\0"), false);
        book.add(100.0);
        let before = book.metres(true, true);
        book.enter(car(b"VILLAIN\0"), true);
        assert_eq!(book.metres(true, true), before);
        assert_eq!(book.trips.len(), 1);
    }

    #[test]
    fn counts_distance_only_while_moving() {
        for _ in 0..600 {
            add(30.0, 1.0 / 60.0);
        }
        add(0.05, 10.0);
        add(30.0, 0.0);
        let total = book().total;
        assert!((total - 300.0).abs() < 0.01, "{total}");
    }
}
