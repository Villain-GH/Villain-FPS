//! Live-reloading `villain_fps.ini` configuration for Villain-FPS on PengVIn.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::dial::Colors as DialColors;
use crate::fov::{MAX_DEG, MIN_DEG};
use crate::manual_gearbox::pad;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedoUnits {
    Off,
    Mph,
    Kmh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedoLayout {
    Dial,
    Forza,
    Nfs,
    Man6,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub speedometer: SpeedoUnits,
    pub speedometer_layout: SpeedoLayout,
    pub speedometer_scale: f32,
    pub speedometer_opacity: f32,
    pub speedometer_x: f32,
    pub speedometer_y: f32,
    pub speedometer_demo: bool,
    pub hdr_paper_white_nits: f32,
    pub dial_colors: DialColors,

    pub manual_enabled: bool,
    pub manual_start_on: bool,
    pub manual_up: u32,
    pub manual_down: u32,
    pub manual_clutch: u32,

    pub first_person: bool,
    pub phone_focus: bool,
    pub fp_vehicle_exposure_ev: f32,
    pub fp_vehicle_speed_exposure_ev: f32,

    pub drivecam_enabled: bool,

    pub fov_enabled: bool,
    pub third_person_foot: f32,
    pub third_person_vehicle: f32,
    pub first_person_foot: f32,
    pub first_person_vehicle: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            speedometer: SpeedoUnits::Mph,
            speedometer_layout: SpeedoLayout::Dial,
            speedometer_scale: 1.0,
            speedometer_opacity: 0.80,
            speedometer_x: 98.0,
            speedometer_y: 84.0,
            speedometer_demo: false,
            hdr_paper_white_nits: 250.0,
            dial_colors: DialColors::default(),

            manual_enabled: true,
            manual_start_on: false,
            manual_up: pad::B,
            manual_down: pad::X,
            manual_clutch: pad::LB,

            first_person: true,
            phone_focus: true,
            fp_vehicle_exposure_ev: 0.0,
            fp_vehicle_speed_exposure_ev: -1.2,

            drivecam_enabled: true,

            fov_enabled: true,
            third_person_foot: 0.0,
            third_person_vehicle: 0.0,
            first_person_foot: 0.0,
            first_person_vehicle: 0.0,
        }
    }
}

impl Config {
    pub fn default_ini() -> &'static str {
        concat!(
            "# Villain-FPS configuration for PengVIn (edits reload live in-game every second)\n",
            "# Bundle: Speedometer (round dial / man6 box), Manual 6 gearbox with clutch,\n",
            "#         fp-drivecam v0.5.2 (Stygia), and 4-camera Gameplay FOV.\n",
            "# Note: PengVIn already provides First Person (View's 4th step) built-in.\n",
            "\n",
            "# --- Speedometer ---\n",
            "# units: mph | kmh | off\n",
            "speedometer = mph\n",
            "# layout:\n",
            "#   dial  (default: crisp classic round dial + curved NOS/fuel bars)\n",
            "#   forza (Forza Horizon/Motorsport sweeping tach arc + gear badge)\n",
            "#   nfs   (Need for Speed segmented neon RPM blocks + shift light)\n",
            "#   man6  (compact digital box)\n",
            "speedometer_layout = dial\n",
            "# scale: HUD size multiplier (0.5 to 2.5)\n",
            "speedometer_scale = 1.0\n",
            "# opacity: HUD opacity (0.1 to 1.0; default 0.80)\n",
            "speedometer_opacity = 0.80\n",
            "# position: screen placement in percent (0 = left/top, 50 = center, 100 = right/bottom)\n",
            "# default (98, 84) sits above the bottom-right Camera Menu / story prompts\n",
            "speedometer_x = 98.0\n",
            "speedometer_y = 84.0\n",
            "# demo: show speedometer on foot with sample values (true | false)\n",
            "speedometer_demo = false\n",
            "# hdr_paper_white_nits: Windows HDR overlay brightness in nits (80 to 1000, default 250)\n",
            "hdr_paper_white_nits = 250\n",
            "\n",
            "# --- Custom Speedometer Color Zones (optional #RRGGBB hex; \"default\" uses the layout palette) ---\n",
            "dial_color_low = default\n",
            "dial_color_mid = default\n",
            "dial_color_redline = default\n",
            "dial_color_needle = default\n",
            "dial_color_gear = default\n",
            "dial_color_nos = default\n",
            "dial_color_fuel = default\n",
            "\n",
            "# --- Manual 6 Gearbox (by jackonick) ---\n",
            "# Press manual_up + manual_down together in a vehicle to toggle manual/auto.\n",
            "# Button names: A B X Y LB RB LS RS UP DOWN LEFT RIGHT VIEW (or PlayStation: CROSS CIRCLE SQUARE TRIANGLE L1 R1 L3 R3 CREATE; clutch: or off)\n",
            "manual_enabled = true\n",
            "manual_start_on = false\n",
            "manual_up = B\n",
            "manual_down = X\n",
            "manual_clutch = LB\n",
            "\n",
            "# --- First Person (View's 4th step, Windows VODKA/LARP/GIMZZY) ---\n",
            "first_person = true\n",
            "# phone_focus: keep the world sharp during first-person phone calls (true | false)\n",
            "phone_focus = true\n",
            "# First-person vehicle exposure compensation (EV, -4.0 to 2.0; 0 = off)\n",
            "# Counteracts exterior overexposure when driving fast in 1st person.\n",
            "fp_vehicle_exposure_ev = 0.0\n",
            "fp_vehicle_speed_exposure_ev = -1.2\n",
            "\n",
            "# --- First-Person Driving Camera (fp-drivecam v0.5.2 by Stygia) ---\n",
            "# Fine-tune all camera physics in fp-drivecam.ini beside villain_fps.so.\n",
            "drivecam_enabled = true\n",
            "\n",
            "# --- Gameplay Camera FOV (horizontal degrees at 16:9) ---\n",
            "# Values:\n",
            "#   default (or 0) = leave untouched (uses game default or PengVIn Pause Menu FOV)\n",
            "#   60 to 130      = custom horizontal FOV (aiming, scopes, sprint & drivecam speed FOV scale proportionally)\n",
            "#\n",
            "# Suggested values:\n",
            "#   Game default:    ~79 (third person on foot), ~84 (first person)\n",
            "#   Comfortable:     85 - 95  (third person),  90 - 105 (first person)\n",
            "#   Wide / PC feel:  95 - 105 (third person), 100 - 115 (first person)\n",
            "#   Ultrawide / max: 110 - 130\n",
            "fov_enabled = true\n",
            "third_person_foot = default\n",
            "third_person_vehicle = default\n",
            "first_person_foot = default\n",
            "first_person_vehicle = default\n",
        )
    }

    pub fn parse(text: &str) -> Self {
        let mut cfg = Self::default();
        for raw in text.lines() {
            let Some((key, val)) = ini_key_val(raw) else {
                continue;
            };
            match key.to_ascii_lowercase().as_str() {
                "speedometer" => match val.to_ascii_lowercase().as_str() {
                    "mph" | "1" | "on" | "true" => cfg.speedometer = SpeedoUnits::Mph,
                    "kmh" | "km/h" | "kph" => cfg.speedometer = SpeedoUnits::Kmh,
                    "off" | "0" | "false" | "none" => cfg.speedometer = SpeedoUnits::Off,
                    _ => {}
                },
                "speedometer_layout" => match val.to_ascii_lowercase().as_str() {
                    "dial" | "classic" => cfg.speedometer_layout = SpeedoLayout::Dial,
                    "forza" => cfg.speedometer_layout = SpeedoLayout::Forza,
                    "nfs" | "needforspeed" | "street" => cfg.speedometer_layout = SpeedoLayout::Nfs,
                    "man6" | "box" => cfg.speedometer_layout = SpeedoLayout::Man6,
                    _ => {}
                },
                "dial_color_low" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.low = c;
                    }
                }
                "hdr_paper_white_nits" | "hdr_paper_white" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.hdr_paper_white_nits = v.clamp(80.0, 1000.0);
                    }
                }
                "dial_color_mid" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.mid = c;
                    }
                }
                "dial_color_redline" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.redline = c;
                    }
                }
                "dial_color_needle" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.needle = c;
                    }
                }
                "dial_color_gear" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.gear = c;
                    }
                }
                "dial_color_nos" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.nos = c;
                    }
                }
                "dial_color_fuel" => {
                    if let Some(c) = parse_hex_color(val) {
                        cfg.dial_colors.fuel = c;
                    }
                }
                "speedometer_scale" => {
                    if let Ok(n) = val.parse::<f32>()
                        && n.is_finite()
                    {
                        cfg.speedometer_scale = n.clamp(0.5, 2.5);
                    }
                }
                "speedometer_opacity" | "speedometer_alpha" => {
                    if let Ok(n) = val.parse::<f32>()
                        && n.is_finite()
                    {
                        cfg.speedometer_opacity = n.clamp(0.1, 1.0);
                    }
                }
                "speedometer_x" | "speedometer_pos_x" => {
                    if let Ok(n) = val.parse::<f32>()
                        && n.is_finite()
                    {
                        cfg.speedometer_x = n.clamp(0.0, 100.0);
                    }
                }
                "speedometer_y" | "speedometer_pos_y" => {
                    if let Ok(n) = val.parse::<f32>()
                        && n.is_finite()
                    {
                        cfg.speedometer_y = n.clamp(0.0, 100.0);
                    }
                }
                "speedometer_demo" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.speedometer_demo = b;
                    }
                }
                "manual_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_enabled = b;
                    }
                }
                "manual_start_on" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_start_on = b;
                    }
                }
                "manual_up" => {
                    if let Some(b) = pad::named(val) {
                        cfg.manual_up = b;
                    }
                }
                "manual_down" => {
                    if let Some(b) = pad::named(val) {
                        cfg.manual_down = b;
                    }
                }
                "manual_clutch" => {
                    let lo = val.to_ascii_lowercase();
                    if matches!(lo.as_str(), "0" | "off" | "none" | "false") {
                        cfg.manual_clutch = 0;
                    } else if let Some(b) = pad::named(val) {
                        cfg.manual_clutch = b;
                    }
                }
                "first_person" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.first_person = b;
                    }
                }
                "phone_focus" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.phone_focus = b;
                    }
                }
                "fp_vehicle_exposure_ev" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.fp_vehicle_exposure_ev = v.clamp(-4.0, 2.0);
                    }
                }
                "fp_vehicle_speed_exposure_ev" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.fp_vehicle_speed_exposure_ev = v.clamp(-4.0, 2.0);
                    }
                }
                "drivecam_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.drivecam_enabled = b;
                    }
                }
                "fov_enabled" | "enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.fov_enabled = b;
                    }
                }
                "third_person_foot" | "fov_third_person_foot" => {
                    if let Some(v) = parse_fov_value(val) {
                        cfg.third_person_foot = v;
                    }
                }
                "third_person_vehicle" | "fov_third_person_vehicle" => {
                    if let Some(v) = parse_fov_value(val) {
                        cfg.third_person_vehicle = v;
                    }
                }
                "first_person_foot" | "fov_first_person_foot" => {
                    if let Some(v) = parse_fov_value(val) {
                        cfg.first_person_foot = v;
                    }
                }
                "first_person_vehicle" | "fov_first_person_vehicle" => {
                    if let Some(v) = parse_fov_value(val) {
                        cfg.first_person_vehicle = v;
                    }
                }
                _ => {}
            }
        }
        if cfg.manual_up == cfg.manual_down {
            cfg.manual_up = pad::B;
            cfg.manual_down = pad::X;
        }
        cfg
    }
}

fn ini_key_val(raw: &str) -> Option<(&str, &str)> {
    let s = raw.trim_start_matches('\u{feff}').trim();
    if s.is_empty() || s.starts_with('#') || s.starts_with(';') {
        return None;
    }
    let (k, v) = s.split_once('=')?;
    let key = k.trim();
    if key.is_empty() {
        return None;
    }
    let v = v.split(';').next().unwrap_or("").trim();
    let val = if let Some(rest) = v.strip_prefix('#') {
        let hex = rest.split_whitespace().next().unwrap_or("");
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            &v[..7]
        } else {
            ""
        }
    } else {
        v.split('#').next().unwrap_or("").trim()
    };
    Some((key, val))
}

fn parse_hex_color(raw: &str) -> Option<Option<[u8; 3]>> {
    let s = raw.trim();
    if matches!(
        s.to_ascii_lowercase().as_str(),
        "default" | "auto" | "none" | "off"
    ) {
        return Some(None);
    }
    let hex = s
        .strip_prefix('#')
        .or_else(|| s.strip_prefix("0x"))
        .unwrap_or(s);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Some([r, g, b]))
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_fov_value(raw: &str) -> Option<f32> {
    let s = raw.trim().to_ascii_lowercase();
    if matches!(s.as_str(), "default" | "game" | "off" | "none") {
        return Some(0.0);
    }
    let cleaned = s
        .trim_end_matches("degrees")
        .trim_end_matches("deg")
        .trim_end_matches('\u{b0}')
        .trim();
    let n: f32 = cleaned.parse().ok()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    if n == 0.0 {
        Some(0.0)
    } else {
        Some(n.clamp(MIN_DEG, MAX_DEG))
    }
}

pub struct IniWatcher {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    pub current: Config,
}

impl IniWatcher {
    pub fn new(path: PathBuf) -> Self {
        if !path.exists() {
            let _ = fs::write(&path, Config::default_ini());
        }
        let mut w = Self {
            path,
            stamp: None,
            current: Config::default(),
        };
        w.reload(true);
        w
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reload(&mut self, force: bool) -> bool {
        let Ok(meta) = fs::metadata(&self.path) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };
        let stamp = (mtime, meta.len());
        if !force && self.stamp == Some(stamp) {
            return false;
        }
        if let Ok(text) = fs::read_to_string(&self.path) {
            let parsed = Config::parse(&text);
            let changed = force || parsed != self.current;
            self.current = parsed;
            self.stamp = Some(stamp);
            return changed;
        }
        false
    }
}
