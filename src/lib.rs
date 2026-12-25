//! Villain-FPV: Drop-in PengVIn native mod (`villain_fpv.so`).
//!
//! Combines:
//! - Speedometer (round dial with RPM/speed scale, gear, MAN/AUTO, curved NOS & Fuel/Charge bars,
//!   or compact `man6` box layout)
//! - Gated Manual Shifting (ported from 0xAuro/NativeTransmission v0.2.1)
//! - First-person driving camera dynamics (Stygia/fp-drivecam v0.6.3 + eye offsets, `553b364`)
//! - 4-camera Gameplay FOV override (`villain_fpv.ini`, live-reloaded)
//!
//! Drop `villain_fpv.so` into PengVIn's `mods/` folder. `villain_fpv.ini`
//! is created automatically beside it on first launch.

mod config;
mod dial;
mod drivecam;
mod driving_view;
mod exposure;
mod fov;
mod fuel;
mod manual_gearbox;
mod mileage;
mod mirror_lod;
mod mirrors;
mod odometer;
mod overlay_menu;
mod phone_focus;
mod settings_file;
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
use pengvin_mod::session::{BLOCK_ALL_PAD, BLOCK_KEYBOARD, BLOCK_MOUSE, Listeners, Pad, Session};

#[cfg(unix)]
use crate::config::IniWatcher;

#[cfg(unix)]
struct SyncSession(Session);
#[cfg(unix)]
unsafe impl Send for SyncSession {}
#[cfg(unix)]
unsafe impl Sync for SyncSession {}

pub(crate) static HOST: OnceLock<Host> = OnceLock::new();
#[cfg(unix)]
static SESSION: OnceLock<SyncSession> = OnceLock::new();
#[cfg(unix)]
static INI: OnceLock<Mutex<IniWatcher>> = OnceLock::new();
#[cfg(unix)]
static BACKUP: OnceLock<Mutex<settings_file::Backup>> = OnceLock::new();
#[cfg(unix)]
static MOUSE_LMB: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(unix)]
static MOUSE_WHEEL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Platform input/cursor bridge for `overlay_menu` (PengVIn ABI 2.5 on Linux, Win32 on Windows).
pub(crate) mod platform_input {
    #[cfg(unix)]
    use super::SyncSession;
    #[cfg(unix)]
    use std::sync::atomic::Ordering;

    #[cfg(unix)]
    pub fn set_overlay_focus(open: bool) {
        if let Some(SyncSession(s)) = super::SESSION.get() {
            let _ = s.focus(open);
            if s.major > 2 || (s.major == 2 && s.minor >= 5) {
                (s.input_v25.set_cursor_visible)(s.input_v25.ctx, open);
            }
            if open {
                s.input_ext
                    .block(super::BLOCK_KEYBOARD | super::BLOCK_ALL_PAD | super::BLOCK_MOUSE);
            } else {
                s.input_ext.block(0);
            }
        }
        if !open {
            super::MOUSE_LMB.store(false, Ordering::Release);
            super::MOUSE_WHEEL.store(0, Ordering::Release);
        }
    }

    #[cfg(unix)]
    pub fn set_aim_mode(aiming: bool) {
        if let Some(SyncSession(s)) = super::SESSION.get() {
            if aiming {
                let _ = s.focus(false);
                s.input_ext.block(0);
                if s.major > 2 || (s.major == 2 && s.minor >= 5) {
                    (s.input_v25.set_cursor_visible)(s.input_v25.ctx, false);
                }
            } else if crate::overlay_menu::is_open() {
                set_overlay_focus(true);
            }
        }
        if aiming {
            super::MOUSE_LMB.store(false, Ordering::Release);
            super::MOUSE_WHEEL.store(0, Ordering::Release);
        }
    }

    #[cfg(unix)]
    pub fn keep_overlay_blocked() {
        if crate::overlay_menu::is_aiming() {
            return;
        }
        if let Some(SyncSession(s)) = super::SESSION.get() {
            s.input_ext
                .block(super::BLOCK_KEYBOARD | super::BLOCK_ALL_PAD | super::BLOCK_MOUSE);
        }
    }

    #[cfg(unix)]
    pub fn pointer_state(ov_w: f32, ov_h: f32) -> Option<(f32, f32, bool, i32)> {
        let SyncSession(s) = super::SESSION.get()?;
        if !(s.major > 2 || (s.major == 2 && s.minor >= 5)) {
            return None;
        }
        let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        unsafe { (s.input_v25.pointer_abs)(&mut x, &mut y, &mut w, &mut h) };
        let px = if w > 1.0 && ov_w > 1.0 {
            x * (ov_w / w)
        } else {
            x
        };
        let py = if h > 1.0 && ov_h > 1.0 {
            y * (ov_h / h)
        } else {
            y
        };
        let lmb = super::MOUSE_LMB.load(Ordering::Acquire);
        let wheel = super::MOUSE_WHEEL.swap(0, Ordering::AcqRel);
        Some((px, py, lmb, wheel))
    }

    #[cfg(not(unix))]
    pub fn set_overlay_focus(open: bool) {
        #[cfg(windows)]
        if !open {
            crate::win::pad::clear_mouse_wheel();
        }
        #[cfg(not(windows))]
        let _ = open;
    }

    #[cfg(not(unix))]
    pub fn set_aim_mode(aiming: bool) {
        #[cfg(windows)]
        if aiming {
            crate::win::pad::clear_mouse_wheel();
        }
        #[cfg(not(windows))]
        let _ = aiming;
    }

    #[cfg(not(unix))]
    pub fn keep_overlay_blocked() {}

    #[cfg(windows)]
    pub fn pointer_state(ov_w: f32, ov_h: f32) -> Option<(f32, f32, bool, i32)> {
        use std::ffi::c_void;

        #[repr(C)]
        struct Point {
            x: i32,
            y: i32,
        }
        #[repr(C)]
        struct Rect {
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetForegroundWindow() -> *mut c_void;
            fn GetWindowThreadProcessId(hwnd: *mut c_void, lpdw_process_id: *mut u32) -> u32;
            fn GetCursorPos(pt: *mut Point) -> i32;
            fn ScreenToClient(hwnd: *mut c_void, pt: *mut Point) -> i32;
            fn GetClientRect(hwnd: *mut c_void, rc: *mut Rect) -> i32;
            fn GetAsyncKeyState(vkey: i32) -> i16;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcessId() -> u32;
        }
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        let mut fg_pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut fg_pid) };
        if fg_pid != unsafe { GetCurrentProcessId() } {
            return None;
        }
        let mut pt = Point { x: 0, y: 0 };
        let mut rc = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe {
            GetCursorPos(&mut pt) == 0
                || ScreenToClient(hwnd, &mut pt) == 0
                || GetClientRect(hwnd, &mut rc) == 0
        } {
            return None;
        }
        let cw = (rc.right - rc.left) as f32;
        let ch = (rc.bottom - rc.top) as f32;
        if cw <= 1.0 || ch <= 1.0 {
            return None;
        }
        let px = (pt.x as f32) * (ov_w / cw);
        let py = (pt.y as f32) * (ov_h / ch);
        let lmb = unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 };
        let wheel = crate::win::pad::take_mouse_wheel();
        Some((px, py, lmb, wheel))
    }

    #[cfg(not(any(unix, windows)))]
    pub fn pointer_state(_ov_w: f32, _ov_h: f32) -> Option<(f32, f32, bool, i32)> {
        None
    }
}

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

pub(crate) fn write_mem<T: Copy>(addr: usize, val: T) -> bool {
    if addr < 0x10000 {
        return false;
    }
    #[cfg(unix)]
    if let Some(SyncSession(s)) = SESSION.get()
        && (s.major > 2 || (s.major == 2 && s.minor >= 5))
    {
        let bytes =
            unsafe { std::slice::from_raw_parts((&val as *const T).cast::<u8>(), size_of::<T>()) };
        return unsafe { (s.host_ext.write)(addr, bytes.as_ptr(), bytes.len()) };
    }
    if read_mem::<T>(addr).is_none() {
        return false;
    }
    unsafe { (addr as *mut T).write_volatile(val) };
    true
}

pub(crate) fn apply_all(cfg: &config::Config, initial: bool) {
    speedometer::apply_config(cfg);
    manual_gearbox::apply_config(cfg, initial);
    overlay_menu::apply_config(cfg);
    drivecam::set_enabled(cfg.drivecam_enabled);
    drivecam::set_entry_forward(cfg.vehicle_entry_forward);
    driving_view::set_enabled(cfg.first_person_driving_only);
    exposure::apply_config(cfg);
    phone_focus::set_enabled(cfg.phone_focus);
    fov::apply_config(cfg);
    mirror_lod::apply_config(cfg);
    #[cfg(windows)]
    {
        win::first_person::set_enabled(cfg.first_person);
        win::d3d12_overlay::set_hdr_paper_white_nits(cfg.hdr_paper_white_nits);
    }
}

/// Title image base, for work done in the once-a-second reload callback.
#[cfg(unix)]
static TITLE_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(unix)]
extern "C" fn on_reload() {
    // The title's GameInput keyboard reading exists only after it starts polling input.
    unsafe { view_key::try_hook(TITLE_BASE.load(std::sync::atomic::Ordering::Relaxed)) };
    if let Some(Ok(mut backup)) = BACKUP.get().map(Mutex::try_lock) {
        backup.tick();
    }
    let Some(lock) = INI.get() else { return };
    if let Ok(mut watcher) = lock.try_lock()
        && watcher.reload(false)
    {
        apply_all(&watcher.current, false);
        log(&format!(
            "villain-fpv: reloaded {}",
            watcher.path().display()
        ));
    }
}

#[cfg(unix)]
extern "C" fn on_gamepad_mut(_slot: u32, connected: bool, pad: &mut Pad) -> u32 {
    if !connected {
        return 0;
    }
    let filtered = manual_gearbox::filter_pad(
        pad.buttons,
        pad.left_trigger,
        pad.right_trigger,
        pad.left_x,
        pad.left_y,
        pad.right_x,
        pad.right_y,
        Instant::now(),
    );
    pad.buttons = filtered.buttons;
    pad.left_trigger = filtered.left_trigger;
    pad.right_trigger = filtered.right_trigger;
    pad.left_x = filtered.left_x;
    pad.left_y = filtered.left_y;
    pad.right_x = filtered.right_x;
    pad.right_y = filtered.right_y;
    0
}

#[cfg(unix)]
unsafe extern "C" fn on_keys(ptr: *const u8, len: usize) {
    let held = if ptr.is_null() || len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len.min(256)) }
    };
    let modifier = held
        .iter()
        .any(|&vk| matches!(vk, 0x11 | 0x12 | 0xA2 | 0xA3 | 0xA4 | 0xA5));
    let now = Instant::now();
    let (open, _) = overlay_menu::filter_keyboard(held, modifier, now);
    if !open {
        let _ = manual_gearbox::filter_keyboard(held, modifier, now);
    }
}

#[cfg(unix)]
extern "C" fn on_captures(vk: u8) -> bool {
    if overlay_menu::captures_key(vk) {
        return true;
    }
    manual_gearbox::captures_key(vk)
}

#[cfg(unix)]
extern "C" fn on_mouse(buttons: u8, _dx: i32, _dy: i32, wheel: i32) -> bool {
    use std::sync::atomic::Ordering;
    if overlay_menu::is_aiming() {
        MOUSE_LMB.store(false, Ordering::Release);
        return false;
    }
    MOUSE_LMB.store((buttons & 1) != 0, Ordering::Release);
    if overlay_menu::is_open() {
        if wheel != 0 {
            MOUSE_WHEEL.fetch_add(wheel, Ordering::AcqRel);
        }
        return true;
    }
    false
}

#[cfg(unix)]
extern "C" fn on_wheel(delta: i32) -> bool {
    use std::sync::atomic::Ordering;
    if overlay_menu::is_open() && !overlay_menu::is_aiming() {
        MOUSE_WHEEL.fetch_add(delta, Ordering::AcqRel);
        return true;
    }
    false
}

#[cfg(unix)]
extern "C" fn on_overlay(ov: &Overlay) {
    let Some(host) = HOST.get() else { return };
    speedometer::draw(ov, host.base);
    overlay_menu::draw(ov, host.base);
}

pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(unix)]
#[used]
#[unsafe(link_section = ".pengvin.mod")]
static PENGVIN_MOD_META: [u8; MOD_META.len()] = bytes_of(MOD_META);

#[cfg(unix)]
const MOD_META: &str = concat!(
    r#"{"name":"Villain-FPV","author":"Villain-GH","version":""#,
    env!("CARGO_PKG_VERSION"), // concat! takes literals only, so not VERSION
    r#"","repo":"Villain-GH/Villain-FPV","description":"First-person driving camera (fp-drivecam v0.6.3 + per-vehicle seats), adjustable vehicle mirrors & flip-down sunvisors, 5-layout speedometer with live overlay/color selector, gated manual shifting (NativeTransmission v0.2.1), 4-camera FOV, exposure ramp, and phone focus fix."}"#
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

#[cfg(unix)]
fn detect_self_so_filename() -> Option<String> {
    use std::ffi::{c_int, c_void};
    use std::path::Path;

    #[repr(C)]
    struct DlInfo {
        dli_fname: *const c_char,
        dli_fbase: *mut c_void,
        dli_sname: *const c_char,
        dli_saddr: *mut c_void,
    }
    unsafe extern "C" {
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
    }

    let mut info = DlInfo {
        dli_fname: std::ptr::null(),
        dli_fbase: std::ptr::null_mut(),
        dli_sname: std::ptr::null(),
        dli_saddr: std::ptr::null_mut(),
    };
    let ok = unsafe { dladdr(pengvin_mod_v2 as *const () as *const c_void, &mut info) };
    if ok == 0 || info.dli_fname.is_null() {
        return None;
    }
    let path_str = unsafe { CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    Path::new(path_str.as_ref())
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned)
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
    let _ = SESSION.set(SyncSession(*session));
    let ini = if ini_path.is_null() {
        PathBuf::from("villain_fpv.ini")
    } else {
        let s = unsafe { CStr::from_ptr(ini_path) }.to_string_lossy();
        PathBuf::from(s.into_owned())
    };
    let mod_dir = ini
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let self_so = detect_self_so_filename().or_else(|| {
        ini.file_stem()
            .and_then(|s| s.to_str())
            .map(|s| format!("{s}.so"))
    });
    config::cleanup_legacy_install(&mod_dir, self_so.as_deref());

    // ABI 2.3 added `data_dir`.
    let has_data_dir = session.major > 2 || (session.major == 2 && session.minor >= 3);
    let data_dir = (has_data_dir && !session.data_dir.is_null())
        .then(|| unsafe { CStr::from_ptr(session.data_dir) }.to_string_lossy())
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir.into_owned()));
    let backup = data_dir
        .as_deref()
        .and_then(|dir| settings_file::Backup::restore(&ini, dir));
    if let Some(backup) = backup {
        let _ = BACKUP.set(Mutex::new(backup));
    }
    let watcher = IniWatcher::new(ini.clone());
    apply_all(&watcher.current, true);
    let _ = INI.set(Mutex::new(watcher));

    let base = session.host.base;
    TITLE_BASE.store(base, std::sync::atomic::Ordering::Relaxed);
    odometer::start(&mod_dir, data_dir.as_deref());
    let mg = manual_gearbox::install(base, install);
    let dc = drivecam::install(base, install, ini.clone());
    let dv = driving_view::install(base, install);
    let mir = mirrors::install(base, install, ini.clone());
    shop::install(base, install);
    let exp = exposure::install(base, install);
    let pf = phone_focus::start(base).is_ok();
    let fovs = fov::install(base);
    let lod = fov::install_lod_fix(base, install);
    let mlod = mirror_lod::install(base, install);

    listeners.input.reload = Some(on_reload);
    listeners.input.keys = Some(on_keys);
    listeners.input.captures = Some(on_captures);
    listeners.input.wheel = Some(on_wheel);
    listeners.mouse = Some(on_mouse);
    listeners.gamepad_mut = Some(on_gamepad_mut);
    listeners.overlay = Some(on_overlay);

    log(&format!(
        "villain-fpv v{VERSION} loaded (ini={}, transmission={}, drivecam={}, driving_view={}, mirrors={}, exposure={}, phone_focus={}, fov={}/3, lod_fix={}, mirror_lod={}/3)",
        ini.display(),
        mg,
        dc,
        dv,
        mir,
        exp,
        pf,
        fovs,
        lod,
        mlod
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
