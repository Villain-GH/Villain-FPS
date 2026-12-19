//! Villain-FPS: Drop-in PengVIn native mod (`villain_fps.so`).
//!
//! Combines:
//! - Speedometer (round dial with RPM/speed scale, gear, MAN/AUTO, curved NOS & Fuel/Charge bars,
//!   or compact `man6` box layout)
//! - Manual 6 gearbox with clutch (jackonick/Manual-6, `b81bb19`)
//! - First-person driving camera dynamics (Stygia/fp-drivecam v0.5.3 + eye offsets, `07d6ad1`)
//! - 4-camera Gameplay FOV override (`villain_fps.ini`, live-reloaded every second)
//!
//! Drop `villain_fps.so` into PengVIn's `mods/` folder. `villain_fps.ini` and `fp-drivecam.ini`
//! are created automatically beside it on first launch.

mod config;
mod dial;
mod drivecam;
mod exposure;
mod fov;
mod manual_gearbox;
mod phone_focus;
mod shop;
mod speedometer;
mod view_key;
#[cfg(any(windows, test))]
mod win;

#[cfg(unix)]
use std::ffi::{CStr, c_char};
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::Mutex;
use std::sync::OnceLock;
#[cfg(unix)]
use std::time::Instant;

use pengvin_mod::Host;
#[cfg(unix)]
use pengvin_mod::Install;
#[cfg(unix)]
use pengvin_mod::hud::Overlay;
#[cfg(unix)]
use pengvin_mod::session::{Listeners, Pad, Session};

#[cfg(unix)]
use crate::config::IniWatcher;

pub(crate) static HOST: OnceLock<Host> = OnceLock::new();
#[cfg(unix)]
static INI: OnceLock<Mutex<IniWatcher>> = OnceLock::new();

pub(crate) fn log(msg: &str) {
    if let Some(host) = HOST.get() {
        host.log(msg);
    }
}

pub(crate) fn read_mem<T: Copy>(addr: usize) -> Option<T> {
    let host = HOST.get()?;
    let mut out = std::mem::MaybeUninit::<T>::uninit();
    let slice =
        unsafe { std::slice::from_raw_parts_mut(out.as_mut_ptr().cast::<u8>(), size_of::<T>()) };
    host.read(addr, slice).then(|| unsafe { out.assume_init() })
}

pub(crate) fn apply_all(cfg: &config::Config, initial: bool) {
    speedometer::apply_config(cfg);
    manual_gearbox::apply_config(cfg, initial);
    drivecam::set_enabled(cfg.drivecam_enabled);
    exposure::apply_config(cfg);
    phone_focus::set_enabled(cfg.phone_focus);
    fov::apply_config(cfg);
}

/// Title image base, for work done in the once-a-second reload callback.
#[cfg(unix)]
static TITLE_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(unix)]
extern "C" fn on_reload() {
    // The title's GameInput keyboard reading exists only after it starts polling input.
    unsafe { view_key::try_hook(TITLE_BASE.load(std::sync::atomic::Ordering::Relaxed)) };
    let Some(lock) = INI.get() else { return };
    if let Ok(mut watcher) = lock.try_lock()
        && watcher.reload(false)
    {
        apply_all(&watcher.current, false);
        log(&format!(
            "villain-fps: reloaded {}",
            watcher.path().display()
        ));
    }
}

#[cfg(unix)]
extern "C" fn on_gamepad_mut(_slot: u32, connected: bool, pad: &mut Pad) -> u32 {
    if !connected {
        return 0;
    }
    pad.buttons = manual_gearbox::filter_pad(
        pad.buttons,
        pad.left_trigger,
        pad.right_trigger,
        Instant::now(),
    );
    0
}

#[cfg(unix)]
extern "C" fn on_overlay(ov: &Overlay) {
    let Some(host) = HOST.get() else { return };
    speedometer::draw(ov, host.base);
}

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(unix)]
#[used]
#[unsafe(link_section = ".pengvin.mod")]
static PENGVIN_MOD_META: [u8; MOD_META.len()] = bytes_of(MOD_META);

#[cfg(unix)]
const MOD_META: &str = concat!(
    r#"{"name":"Villain-FPS","author":"Villain-GH","version":""#,
    env!("CARGO_PKG_VERSION"), // concat! takes literals only, so not VERSION
    r#"","repo":"Villain-GH/Villain-FPS","description":"First-person driving camera (fp-drivecam v0.5.3), 4-style speedometer with custom color zones, Manual 6 + clutch, 4-camera FOV, and phone focus fix."}"#
);

#[cfg(unix)]
const fn bytes_of<const N: usize>(s: &str) -> [u8; N] {
    let b = s.as_bytes();
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N {
        out[i] = b[i];
        i += 1;
    }
    out
}

/// PengVIn mod entry point.
///
/// # Safety
///
/// Called once by the PengVIn loader: `ini_path` is null or a NUL-terminated path, and
/// `session`, `install` and `listeners` are valid for the call.
#[cfg(unix)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pengvin_mod_v2(
    session: &Session,
    ini_path: *const c_char,
    install: &mut Install,
    listeners: &mut Listeners,
) -> bool {
    let _ = HOST.set(session.host);
    let ini = if ini_path.is_null() {
        PathBuf::from("villain_fps.ini")
    } else {
        let s = unsafe { CStr::from_ptr(ini_path) }.to_string_lossy();
        PathBuf::from(s.into_owned())
    };
    let mod_dir = ini
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let watcher = IniWatcher::new(ini.clone());
    apply_all(&watcher.current, true);
    let _ = INI.set(Mutex::new(watcher));

    let base = session.host.base;
    TITLE_BASE.store(base, std::sync::atomic::Ordering::Relaxed);
    let mg = manual_gearbox::install(base, install);
    let dc = drivecam::install(base, install, mod_dir);
    shop::install(base, install);
    let exp = exposure::install(base, install);
    let pf = phone_focus::start(base).is_ok();
    let fovs = fov::install(base);

    listeners.input.reload = Some(on_reload);
    listeners.gamepad_mut = Some(on_gamepad_mut);
    listeners.overlay = Some(on_overlay);

    log(&format!(
        "villain-fps v{VERSION} loaded (ini={}, manual6={}, drivecam={}, exposure={}, phone_focus={}, fov={}/3)",
        ini.display(),
        mg,
        dc,
        exp,
        pf,
        fovs
    ));
    true
}

#[cfg(test)]
mod tests {
    use super::config::{Config, SpeedoLayout, SpeedoUnits};
    use super::fov;

    #[test]
    fn default_ini_parses_to_defaults() {
        assert_eq!(Config::parse(Config::default_ini()), Config::default());
    }

    #[test]
    fn custom_ini_parses_all_sections() {
        let text = "\
            speedometer = kmh\n\
            speedometer_layout = man6\n\
            speedometer_scale = 1.4\n\
            speedometer_opacity = 0.65\n\
            speedometer_x = 50\n\
            speedometer_y = 92.5\n\
            speedometer_demo = true\n\
            manual_start_on = true\n\
            manual_up = RB\n\
            manual_down = LB\n\
            manual_clutch = off\n\
            drivecam_enabled = false\n\
            third_person_foot = 90\n\
            first_person_vehicle = 108deg\n";
        let cfg = Config::parse(text);
        assert_eq!(cfg.speedometer, SpeedoUnits::Kmh);
        assert_eq!(cfg.speedometer_layout, SpeedoLayout::Man6);
        assert!((cfg.speedometer_scale - 1.4).abs() < 1e-4);
        assert!((cfg.speedometer_opacity - 0.65).abs() < 1e-4);
        assert!((cfg.speedometer_x - 50.0).abs() < 1e-4);
        assert!((cfg.speedometer_y - 92.5).abs() < 1e-4);
        assert!(cfg.speedometer_demo);
        assert!(cfg.manual_start_on);
        assert_eq!(cfg.manual_clutch, 0);
        assert!(!cfg.drivecam_enabled);
        assert_eq!(cfg.third_person_foot, 90.0);
        assert_eq!(cfg.first_person_vehicle, 108.0);
        assert_eq!(cfg.first_person_foot, 0.0);
    }

    #[test]
    fn fov_remap_preserves_default_and_maps_hipfire() {
        assert_eq!(fov::remap(49.55, 49.55, 0.0), None);
        let out = fov::remap(49.55, 49.55, 95.0).unwrap();
        let expected = fov::hfov_to_vfov(95.0);
        assert!((out - expected).abs() < 0.02);
    }
}
