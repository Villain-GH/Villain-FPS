//! Live-reloading `villain_fpv.ini` configuration for Villain-FPV (PengVIn + Windows).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::dial::Colors as DialColors;
use crate::fov::{MAX_DEG, MIN_DEG};
use crate::manual_gearbox::pad;
use crate::settings_file::{self, Part, Stamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedoUnits {
    Off,
    Mph,
    Kmh,
}

impl SpeedoUnits {
    pub fn as_ini(self) -> &'static str {
        match self {
            Self::Mph => "mph",
            Self::Kmh => "kmh",
            Self::Off => "off",
        }
    }

    pub fn next_cycle(self) -> Self {
        match self {
            Self::Mph => Self::Kmh,
            Self::Kmh => Self::Off,
            Self::Off => Self::Mph,
        }
    }

    pub fn prev_cycle(self) -> Self {
        match self {
            Self::Mph => Self::Off,
            Self::Kmh => Self::Mph,
            Self::Off => Self::Kmh,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedoLayout {
    Dial,
    Forza,
    Nfs,
    Man6,
    Gear,
    Off,
}

impl SpeedoLayout {
    pub fn next_cycle(self) -> Self {
        match self {
            Self::Dial => Self::Forza,
            Self::Forza => Self::Nfs,
            Self::Nfs => Self::Man6,
            Self::Man6 => Self::Gear,
            Self::Gear => Self::Off,
            Self::Off => Self::Dial,
        }
    }

    pub fn prev_cycle(self) -> Self {
        match self {
            Self::Dial => Self::Off,
            Self::Forza => Self::Dial,
            Self::Nfs => Self::Forza,
            Self::Man6 => Self::Nfs,
            Self::Gear => Self::Man6,
            Self::Off => Self::Gear,
        }
    }

    pub fn as_ini(self) -> &'static str {
        match self {
            Self::Dial => "dial",
            Self::Forza => "forza",
            Self::Nfs => "nfs",
            Self::Man6 => "man6",
            Self::Gear => "gear",
            Self::Off => "off",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Dial => "Dial",
            Self::Forza => "Forza",
            Self::Nfs => "NFS",
            Self::Man6 => "Man6 Box",
            Self::Gear => "Gear Only",
            Self::Off => "Off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    Auto,
    Gamepad,
    Keyboard,
}

impl InputMode {
    pub fn as_ini(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gamepad => "gamepad",
            Self::Keyboard => "keyboard",
        }
    }
}

pub mod key {
    pub const MINUS: u8 = 0xBD;
    pub const EQUALS: u8 = 0xBB;
    pub const LBRACKET: u8 = 0xDB;
    pub const RBRACKET: u8 = 0xDD;
    pub const F6: u8 = 0x75;
    pub const INSERT: u8 = 0x2D;
    pub const HOME: u8 = 0x24;
    pub const END: u8 = 0x23;
    pub const PGUP: u8 = 0x21;
    pub const PGDN: u8 = 0x22;
    pub const BACKTICK: u8 = 0xC0;

    const PUNCT: [(char, u8); 11] = [
        ('-', MINUS),
        ('=', EQUALS),
        ('[', LBRACKET),
        (']', RBRACKET),
        ('\\', 0xDC),
        (';', 0xBA),
        ('\'', 0xDE),
        (',', 0xBC),
        ('.', 0xBE),
        ('/', 0xBF),
        ('`', BACKTICK),
    ];

    const NAMED: [(&str, u8); 22] = [
        ("INSERT", INSERT),
        ("DELETE", 0x2E),
        ("HOME", HOME),
        ("END", END),
        ("PGUP", PGUP),
        ("PGDN", PGDN),
        ("TAB", 0x09),
        ("PAUSE", 0x13),
        ("SCROLL", 0x91),
        ("NUMLOCK", 0x90),
        ("PRTSC", 0x2C),
        ("BACKTICK", BACKTICK),
        ("SEMICOLON", 0xBA),
        ("NUM*", 0x6A),
        ("NUM+", 0x6B),
        ("NUM-", 0x6D),
        ("NUM.", 0x6E),
        ("NUM/", 0x6F),
        ("LEFT", 0x25),
        ("UP", 0x26),
        ("RIGHT", 0x27),
        ("DOWN", 0x28),
    ];

    pub fn parse(raw: &str) -> Option<u8> {
        let s = raw.trim();
        let lo = s.to_ascii_lowercase();
        if matches!(lo.as_str(), "0x0" | "off" | "none" | "false") {
            return Some(0);
        }
        match lo.as_str() {
            "ins" | "insert" => return Some(INSERT),
            "del" | "delete" => return Some(0x2E),
            "home" => return Some(HOME),
            "end" => return Some(END),
            "pgup" | "pageup" | "page_up" => return Some(PGUP),
            "pgdn" | "pagedown" | "page_down" => return Some(PGDN),
            "tab" => return Some(0x09),
            "pause" => return Some(0x13),
            "scroll" | "scrolllock" => return Some(0x91),
            "numlock" => return Some(0x90),
            "prtsc" | "printscreen" => return Some(0x2C),
            "backtick" | "tilde" | "grave" => return Some(BACKTICK),
            "semicolon" => return Some(0xBA),
            "num*" | "numpad*" | "nummul" | "multiply" => return Some(0x6A),
            "num+" | "numpad+" | "numadd" | "numplus" | "add" => return Some(0x6B),
            "num-" | "numpad-" | "numsub" | "numminus" | "subtract" => return Some(0x6D),
            "num." | "numpad." | "numdec" | "numdot" | "decimal" => return Some(0x6E),
            "num/" | "numpad/" | "numdiv" | "divide" => return Some(0x6F),
            "left" => return Some(0x25),
            "up" => return Some(0x26),
            "right" => return Some(0x27),
            "down" => return Some(0x28),
            _ => {}
        }
        if let Some(rest) = lo.strip_prefix("numpad").or_else(|| lo.strip_prefix("num"))
            && rest.len() == 1
        {
            let b = rest.as_bytes()[0];
            if b.is_ascii_digit() {
                return Some(0x60 + (b - b'0'));
            }
        }
        if let Some(hex) = lo.strip_prefix("0x")
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            return Some(v);
        }
        let bytes = s.as_bytes();
        if bytes.len() == 1 {
            let c = (bytes[0] as char).to_ascii_uppercase();
            if c.is_ascii_uppercase() || c.is_ascii_digit() {
                return Some(c as u8);
            }
            for &(pc, vk) in &PUNCT {
                if pc == c {
                    return Some(vk);
                }
            }
            return None;
        }
        if (bytes.len() == 2 || bytes.len() == 3) && (bytes[0] as char).eq_ignore_ascii_case(&'F') {
            if bytes[1] == b'0' {
                return None;
            }
            let n: u8 = s[1..].parse().ok()?;
            if (1..=24).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
        None
    }

    pub fn name(vk: u8) -> String {
        if vk == 0 {
            return "off".to_owned();
        }
        if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
            return (vk as char).to_string();
        }
        if (0x70..=0x87).contains(&vk) {
            return format!("F{}", vk - 0x70 + 1);
        }
        if (0x60..=0x69).contains(&vk) {
            return format!("NUM{}", vk - 0x60);
        }
        for &(label, nvk) in &NAMED {
            if nvk == vk {
                return label.to_owned();
            }
        }
        for &(pc, pvk) in &PUNCT {
            if pvk == vk {
                return pc.to_string();
            }
        }
        format!("0x{vk:02X}")
    }
}

pub fn button_name(mask: u32) -> &'static str {
    match mask {
        0 => "off",
        pad::A => "A",
        pad::B => "B",
        pad::X => "X",
        pad::Y => "Y",
        pad::LB => "LB",
        pad::RB => "RB",
        pad::LS => "LS",
        pad::RS => "RS",
        pad::UP => "UP",
        pad::DOWN => "DOWN",
        pad::LEFT => "LEFT",
        pad::RIGHT => "RIGHT",
        pad::VIEW => "VIEW",
        _ => "off",
    }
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
    pub speedometer_odometer: bool,
    pub speedometer_odometer_per_vehicle: bool,
    pub speedometer_odometer_realism: bool,
    pub hdr_paper_white_nits: f32,
    pub dial_colors: DialColors,

    // NativeTransmission gearbox (defaults keep Villain-FPV / Manual-6 B up, X down)
    pub manual_enabled: bool,
    pub manual_start_on: bool,
    pub manual_input: InputMode,
    pub manual_up: u32,
    pub manual_down: u32,
    pub manual_clutch: u32,
    pub manual_hands_off: u32,
    pub manual_hud_cycle: u32,
    pub manual_key_up: u8,
    pub manual_key_down: u8,
    pub manual_key_clutch: u8,
    pub manual_key_toggle: u8,
    pub manual_key_hud_cycle: u8,
    pub manual_over_rev_limit: f32,
    pub manual_idle_creep: bool,
    pub manual_creep_strength: f32,
    pub manual_shift_throttle_cut: bool,
    pub manual_shift_throttle_cut_ms: u32,
    pub manual_auto_clutch_when_armed: bool,
    pub manual_engine_damage: bool,
    pub manual_engine_damage_scale: f32,
    pub manual_stall_engine: bool,

    // In-game settings overlay menu, quick repair, and sunvisor hotkeys
    pub menu_key: u8,
    pub menu_button: u32,
    pub repair_key: u8,
    pub repair_button: u32,
    pub visor_key: u8,
    pub visor_button: u32,
    pub hazards_key: u8,
    pub hazards_button: u32,
    pub windows_key: u8,
    pub windows_button: u32,

    pub first_person: bool,
    pub phone_focus: bool,
    pub fov_lod_fix: bool,
    pub vehicle_entry_forward: bool,
    pub traffic_density: f32,
    pub parked_density: f32,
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
            speedometer_odometer: true,
            speedometer_odometer_per_vehicle: false,
            speedometer_odometer_realism: false,
            hdr_paper_white_nits: 250.0,
            dial_colors: DialColors::default(),

            manual_enabled: true,
            manual_start_on: false,
            manual_input: InputMode::Auto,
            manual_up: pad::B,
            manual_down: pad::X,
            manual_clutch: pad::LB,
            manual_hands_off: pad::DOWN,
            manual_hud_cycle: pad::B,
            manual_key_up: key::LBRACKET,
            manual_key_down: key::RBRACKET,
            manual_key_clutch: key::MINUS,
            manual_key_toggle: key::EQUALS,
            manual_key_hud_cycle: b'0',
            manual_over_rev_limit: 1.15,
            manual_idle_creep: true,
            manual_creep_strength: 1.0,
            manual_shift_throttle_cut: true,
            manual_shift_throttle_cut_ms: 120,
            manual_auto_clutch_when_armed: true,
            manual_engine_damage: true,
            manual_engine_damage_scale: 1.0,
            manual_stall_engine: false,

            menu_key: key::F6,
            menu_button: pad::RB,
            repair_key: 0,
            repair_button: 0,
            visor_key: 0,
            visor_button: 0,
            hazards_key: 0,
            hazards_button: 0,
            windows_key: 0,
            windows_button: 0,

            first_person: true,
            phone_focus: true,
            fov_lod_fix: true,
            vehicle_entry_forward: true,
            traffic_density: 1.0,
            parked_density: 1.0,
            fp_vehicle_exposure_ev: 0.0,
            fp_vehicle_speed_exposure_ev: -1.5,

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
            "# Villain-FPV v1.4.2 configuration (edits reload live within about 2 seconds, or press F6 / D-Pad Down+RB in-game)\n",
            "# All settings are in this file, with [camera] and [mirrors] at the end. Copy it to move them.\n",
            "# Bundle: Speedometer (dial / forza / nfs / man6 / gear + live overlay & color selector),\n",
            "#         Gated Manual Shifting (ported from 0xAuro/NativeTransmission v0.2.1),\n",
            "#         fp-drivecam v0.6.3 (Stygia) + per-vehicle seat offsets, exposure ramp, and 4-camera FOV.\n",
            "\n",
            "# --- Speedometer ---\n",
            "# units: mph | kmh | off\n",
            "speedometer = mph\n",
            "# layout: dial | forza | nfs | man6 | gear | off\n",
            "# Hold D-Pad Down + press B (or press 0 on keyboard) in a vehicle to cycle layouts.\n",
            "speedometer_layout = dial\n",
            "# scale: HUD size multiplier (0.5 to 2.5)\n",
            "speedometer_scale = 1.0\n",
            "# opacity: HUD opacity (0.1 to 1.0; default 0.80)\n",
            "speedometer_opacity = 0.80\n",
            "# position: screen placement in percent (0 = left/top, 50 = center, 100 = right/bottom)\n",
            "speedometer_x = 98.0\n",
            "speedometer_y = 84.0\n",
            "# demo: show speedometer on foot with sample values (true | false)\n",
            "speedometer_demo = false\n",
            "# odometer: show the distance travelled (true | false)\n",
            "speedometer_odometer = true\n",
            "# per_vehicle: true = each vehicle's own distance, false = one total for all vehicles\n",
            "speedometer_odometer_per_vehicle = false\n",
            "# realism: vehicles start with random mileage, low on new ones and high on old ones\n",
            "# (true | false, needs speedometer_odometer_per_vehicle = true)\n",
            "speedometer_odometer_realism = false\n",
            "# hdr_paper_white_nits: Windows HDR overlay brightness in nits (80 to 1000, default 250)\n",
            "hdr_paper_white_nits = 250\n",
            "\n",
            "# --- Custom Speedometer Color Zones (#RRGGBB hex or \"default\"; editable live via F6 / Down+RB) ---\n",
            "dial_color_low = default\n",
            "dial_color_mid = default\n",
            "dial_color_redline = default\n",
            "dial_color_needle = default\n",
            "dial_color_gear = default\n",
            "dial_color_nos = default\n",
            "dial_color_fuel = default\n",
            "\n",
            "# --- In-Game Settings Overlay ---\n",
            "# Open live HUD, Color Selector, Gearbox, Camera, and Vehicle overlay during gameplay.\n",
            "# menu_key: keyboard toggle (F1-F24, INSERT, HOME, END, PGUP, PGDN, TAB, BACKTICK, A-Z, 0-9, NUM0-NUM9, 0xNN, or off)\n",
            "# menu_button: gamepad button pressed while holding manual_hands_off (default RB -> Down+RB, or off)\n",
            "menu_key = F6\n",
            "menu_button = RB\n",
            "# repair_key: keyboard hotkey to instantly repair your current vehicle (same key names as menu_key, or off)\n",
            "# repair_button: gamepad button pressed while holding manual_hands_off (e.g. Y -> Down+Y, or off)\n",
            "repair_key = off\n",
            "repair_button = off\n",
            "# visor_key: keyboard hotkey to flip the driver sunvisor down/up in a vehicle (same key names as menu_key, or off)\n",
            "# visor_button: gamepad button pressed while holding manual_hands_off (e.g. X -> Down+X, or off)\n",
            "visor_key = off\n",
            "visor_button = off\n",
            "# hazards_key / hazards_button: turn the hazard lights on or off (button is pressed while holding manual_hands_off)\n",
            "hazards_key = off\n",
            "hazards_button = off\n",
            "# windows_key / windows_button: roll all windows down or up (button is pressed while holding manual_hands_off)\n",
            "windows_key = off\n",
            "windows_button = off\n",
            "\n",
            "# --- NativeTransmission Gearbox (ported from 0xAuro/NativeTransmission v0.2.1) ---\n",
            "# Tap manual_up / manual_down to shift (1st <-> R); hold manual_down ~1.2s while stopped for Park (P).\n",
            "# Press manual_up + manual_down together in a vehicle to toggle MANUAL / AUTO.\n",
            "# RT accelerates in forward AND reverse; LT brakes in all gears.\n",
            "# Button names: A B X Y LB RB LS RS UP DOWN LEFT RIGHT VIEW (or CROSS CIRCLE SQUARE TRIANGLE L1 R1 L3 R3 CREATE; or off)\n",
            "manual_enabled = true\n",
            "manual_start_on = false\n",
            "manual_input = auto\n",
            "manual_up = B\n",
            "manual_down = X\n",
            "manual_clutch = LB\n",
            "manual_hands_off = DOWN\n",
            "manual_hud_cycle = B\n",
            "# Keyboard bindings (active when manual_input = auto or keyboard): A-Z, 0-9, F1-F24, - = [ ] \\ ' , . / ` or off\n",
            "manual_key_up = [\n",
            "manual_key_down = ]\n",
            "manual_key_clutch = -\n",
            "manual_key_toggle = =\n",
            "manual_key_hud_cycle = 0\n",
            "# Driving feel & realism\n",
            "manual_idle_creep = true\n",
            "manual_creep_strength = 1.0\n",
            "manual_shift_throttle_cut = true\n",
            "manual_shift_throttle_cut_ms = 120\n",
            "manual_auto_clutch_when_armed = true\n",
            "manual_over_rev_limit = 1.15\n",
            "manual_engine_damage = true\n",
            "manual_engine_damage_scale = 1.0\n",
            "manual_stall_engine = false\n",
            "\n",
            "# --- First Person (View's 4th step, Windows VODKA/Tequila/Jaxe/LARP) ---\n",
            "first_person = true\n",
            "# phone_focus: keep the world sharp during first-person phone calls (true | false)\n",
            "phone_focus = true\n",
            "# fov_lod_fix: keep distant textures and LODs sharp at high FOV (90+) while driving (true | false)\n",
            "fov_lod_fix = true\n",
            "# vehicle_entry_forward: re-center 1P camera forward when entering a vehicle (true | false)\n",
            "vehicle_entry_forward = true\n",
            "# First-person vehicle exposure compensation (EV, -4.0 to 2.0; 0 = off)\n",
            "fp_vehicle_exposure_ev = 0.0\n",
            "fp_vehicle_speed_exposure_ev = -1.5\n",
            "\n",
            "# --- World Traffic Density (0.0 = empty, 1.0 = default, up to 3.0 = heavy) ---\n",
            "traffic_density = 1.00\n",
            "parked_density = 1.00\n",
            "\n",
            "# --- First-Person Driving Camera (fp-drivecam v0.6.3 by Stygia) ---\n",
            "# Fine-tune all camera physics in the [camera] section below.\n",
            "drivecam_enabled = true\n",
            "\n",
            "# --- Gameplay Camera FOV (horizontal degrees at 16:9) ---\n",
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
                "speedometer" | "speed_unit" => match val.to_ascii_lowercase().as_str() {
                    "mph" | "1" | "on" | "true" => cfg.speedometer = SpeedoUnits::Mph,
                    "kmh" | "km/h" | "kph" => cfg.speedometer = SpeedoUnits::Kmh,
                    "off" | "0" | "false" | "none" => cfg.speedometer = SpeedoUnits::Off,
                    _ => {}
                },
                "speedometer_layout" => match val.to_ascii_lowercase().as_str() {
                    "dial" | "classic" | "verbose" => cfg.speedometer_layout = SpeedoLayout::Dial,
                    "forza" => cfg.speedometer_layout = SpeedoLayout::Forza,
                    "nfs" | "needforspeed" | "street" => cfg.speedometer_layout = SpeedoLayout::Nfs,
                    "man6" | "box" => cfg.speedometer_layout = SpeedoLayout::Man6,
                    "gear" | "gear_only" | "minimal" => cfg.speedometer_layout = SpeedoLayout::Gear,
                    "off" | "none" | "hidden" => cfg.speedometer_layout = SpeedoLayout::Off,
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
                "speedometer_odometer" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.speedometer_odometer = b;
                    }
                }
                "speedometer_odometer_per_vehicle" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.speedometer_odometer_per_vehicle = b;
                    }
                }
                "speedometer_odometer_realism" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.speedometer_odometer_realism = b;
                    }
                }
                "menu_key" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.menu_key = vk;
                    }
                }
                "menu_button" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.menu_button = b;
                    }
                }
                "repair_key" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.repair_key = vk;
                    }
                }
                "repair_button" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.repair_button = b;
                    }
                }
                "visor_key" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.visor_key = vk;
                    }
                }
                "visor_button" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.visor_button = b;
                    }
                }
                "hazards_key" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.hazards_key = vk;
                    }
                }
                "hazards_button" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.hazards_button = b;
                    }
                }
                "windows_key" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.windows_key = vk;
                    }
                }
                "windows_button" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.windows_button = b;
                    }
                }
                "manual_enabled" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_enabled = b;
                    }
                }
                "manual_start_on" | "start_manual" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_start_on = b;
                    }
                }
                "manual_input" => match val.to_ascii_lowercase().as_str() {
                    "auto" | "both" => cfg.manual_input = InputMode::Auto,
                    "gamepad" | "controller" | "pad" => cfg.manual_input = InputMode::Gamepad,
                    "keyboard" | "kb" => cfg.manual_input = InputMode::Keyboard,
                    _ => {}
                },
                "manual_up" | "shift_up" => {
                    if let Some(b) = pad::named(val) {
                        cfg.manual_up = b;
                    }
                }
                "manual_down" | "shift_down" => {
                    if let Some(b) = pad::named(val) {
                        cfg.manual_down = b;
                    }
                }
                "manual_clutch" | "clutch" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.manual_clutch = b;
                    }
                }
                "manual_hands_off" | "hands_off" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.manual_hands_off = b;
                    }
                }
                "manual_hud_cycle" | "gauge_toggle" => {
                    if let Some(b) = parse_pad_or_off(val) {
                        cfg.manual_hud_cycle = b;
                    }
                }
                "manual_key_up" | "key_up" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.manual_key_up = vk;
                    }
                }
                "manual_key_down" | "key_down" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.manual_key_down = vk;
                    }
                }
                "manual_key_clutch" | "key_clutch" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.manual_key_clutch = vk;
                    }
                }
                "manual_key_toggle" | "key_toggle" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.manual_key_toggle = vk;
                    }
                }
                "manual_key_hud_cycle" | "key_gauge" => {
                    if let Some(vk) = key::parse(val) {
                        cfg.manual_key_hud_cycle = vk;
                    }
                }
                "manual_over_rev_limit" | "over_rev_limit" => {
                    let lo = val.to_ascii_lowercase();
                    if matches!(lo.as_str(), "off" | "none" | "0" | "false") {
                        cfg.manual_over_rev_limit = 0.0;
                    } else if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.manual_over_rev_limit = v.clamp(1.0, 2.0);
                    }
                }
                "manual_idle_creep" | "idle_creep" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_idle_creep = b;
                    }
                }
                "manual_creep_strength" | "creep_strength" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.manual_creep_strength = v.clamp(0.2, 2.0);
                    }
                }
                "manual_shift_throttle_cut" | "shift_throttle_cut" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_shift_throttle_cut = b;
                    }
                }
                "manual_shift_throttle_cut_ms" | "shift_throttle_cut_ms" => {
                    if let Ok(v) = val.parse::<u32>() {
                        cfg.manual_shift_throttle_cut_ms = v.clamp(20, 500);
                    }
                }
                "manual_auto_clutch_when_armed" | "auto_clutch_when_armed" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_auto_clutch_when_armed = b;
                    }
                }
                "manual_engine_damage" | "engine_damage" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_engine_damage = b;
                    }
                }
                "manual_engine_damage_scale" | "engine_damage_scale" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.manual_engine_damage_scale = v.clamp(0.1, 5.0);
                    }
                }
                "manual_stall_engine" | "stall_engine" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.manual_stall_engine = b;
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
                "fov_lod_fix" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.fov_lod_fix = b;
                    }
                }
                "vehicle_entry_forward" => {
                    if let Some(b) = parse_bool(val) {
                        cfg.vehicle_entry_forward = b;
                    }
                }
                "traffic_density" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.traffic_density = v.clamp(0.0, 3.0);
                    }
                }
                "parked_density" => {
                    if let Ok(v) = val.parse::<f32>()
                        && v.is_finite()
                    {
                        cfg.parked_density = v.clamp(0.0, 3.0);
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

    /// Updates editable HUD, color, and gearbox keys inside existing INI text, preserving
    /// comments, ordering, and untouched sections (FOV, drivecam, exposure, custom binds).
    pub fn update_ini_text(existing: &str, cfg: &Config) -> String {
        let fmt_color = |c: Option<[u8; 3]>| match c {
            Some([r, g, b]) => format!("#{r:02X}{g:02X}{b:02X}"),
            None => "default".to_owned(),
        };
        let fmt_over_rev = if cfg.manual_over_rev_limit <= 0.0 {
            "off".to_owned()
        } else {
            format!("{:.2}", cfg.manual_over_rev_limit)
        };
        let fmt_fov = |v: f32| {
            if v <= 0.0 {
                "default".to_owned()
            } else {
                format!("{v:.0}")
            }
        };
        let updates: Vec<(&str, String)> = vec![
            ("speedometer", cfg.speedometer.as_ini().to_owned()),
            (
                "speedometer_layout",
                cfg.speedometer_layout.as_ini().to_owned(),
            ),
            ("speedometer_scale", format!("{:.2}", cfg.speedometer_scale)),
            (
                "speedometer_opacity",
                format!("{:.2}", cfg.speedometer_opacity),
            ),
            ("speedometer_x", format!("{:.1}", cfg.speedometer_x)),
            ("speedometer_y", format!("{:.1}", cfg.speedometer_y)),
            ("speedometer_demo", cfg.speedometer_demo.to_string()),
            ("speedometer_odometer", cfg.speedometer_odometer.to_string()),
            (
                "speedometer_odometer_per_vehicle",
                cfg.speedometer_odometer_per_vehicle.to_string(),
            ),
            (
                "speedometer_odometer_realism",
                cfg.speedometer_odometer_realism.to_string(),
            ),
            (
                "hdr_paper_white_nits",
                format!("{:.0}", cfg.hdr_paper_white_nits),
            ),
            ("dial_color_low", fmt_color(cfg.dial_colors.low)),
            ("dial_color_mid", fmt_color(cfg.dial_colors.mid)),
            ("dial_color_redline", fmt_color(cfg.dial_colors.redline)),
            ("dial_color_needle", fmt_color(cfg.dial_colors.needle)),
            ("dial_color_gear", fmt_color(cfg.dial_colors.gear)),
            ("dial_color_nos", fmt_color(cfg.dial_colors.nos)),
            ("dial_color_fuel", fmt_color(cfg.dial_colors.fuel)),
            ("menu_key", key::name(cfg.menu_key)),
            ("menu_button", button_name(cfg.menu_button).to_owned()),
            ("repair_key", key::name(cfg.repair_key)),
            ("repair_button", button_name(cfg.repair_button).to_owned()),
            ("visor_key", key::name(cfg.visor_key)),
            ("visor_button", button_name(cfg.visor_button).to_owned()),
            ("hazards_key", key::name(cfg.hazards_key)),
            ("hazards_button", button_name(cfg.hazards_button).to_owned()),
            ("windows_key", key::name(cfg.windows_key)),
            ("windows_button", button_name(cfg.windows_button).to_owned()),
            ("manual_enabled", cfg.manual_enabled.to_string()),
            ("manual_start_on", cfg.manual_start_on.to_string()),
            ("manual_input", cfg.manual_input.as_ini().to_owned()),
            ("manual_idle_creep", cfg.manual_idle_creep.to_string()),
            (
                "manual_creep_strength",
                format!("{:.2}", cfg.manual_creep_strength),
            ),
            (
                "manual_shift_throttle_cut",
                cfg.manual_shift_throttle_cut.to_string(),
            ),
            (
                "manual_shift_throttle_cut_ms",
                cfg.manual_shift_throttle_cut_ms.to_string(),
            ),
            (
                "manual_auto_clutch_when_armed",
                cfg.manual_auto_clutch_when_armed.to_string(),
            ),
            ("manual_over_rev_limit", fmt_over_rev),
            ("manual_engine_damage", cfg.manual_engine_damage.to_string()),
            (
                "manual_engine_damage_scale",
                format!("{:.2}", cfg.manual_engine_damage_scale),
            ),
            ("manual_stall_engine", cfg.manual_stall_engine.to_string()),
            ("first_person", cfg.first_person.to_string()),
            ("phone_focus", cfg.phone_focus.to_string()),
            ("fov_lod_fix", cfg.fov_lod_fix.to_string()),
            (
                "vehicle_entry_forward",
                cfg.vehicle_entry_forward.to_string(),
            ),
            ("traffic_density", format!("{:.2}", cfg.traffic_density)),
            ("parked_density", format!("{:.2}", cfg.parked_density)),
            (
                "fp_vehicle_exposure_ev",
                format!("{:.2}", cfg.fp_vehicle_exposure_ev),
            ),
            (
                "fp_vehicle_speed_exposure_ev",
                format!("{:.2}", cfg.fp_vehicle_speed_exposure_ev),
            ),
            ("drivecam_enabled", cfg.drivecam_enabled.to_string()),
            ("fov_enabled", cfg.fov_enabled.to_string()),
            ("third_person_foot", fmt_fov(cfg.third_person_foot)),
            ("third_person_vehicle", fmt_fov(cfg.third_person_vehicle)),
            ("first_person_foot", fmt_fov(cfg.first_person_foot)),
            ("first_person_vehicle", fmt_fov(cfg.first_person_vehicle)),
        ];

        let mut map: HashMap<&str, (&str, bool)> = HashMap::with_capacity(updates.len());
        for (k, v) in &updates {
            map.insert(*k, (v.as_str(), false));
        }

        let newline = if existing.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut out_lines: Vec<String> = Vec::new();
        for line in existing.lines() {
            if let Some((k, _)) = ini_key_val(line) {
                let lo = k.to_ascii_lowercase();
                if let Some((new_val, seen)) = map.get_mut(lo.as_str()) {
                    *seen = true;
                    out_lines.push(format!("{k} = {new_val}"));
                    continue;
                }
            }
            out_lines.push(line.to_owned());
        }

        let mut missing: Vec<String> = Vec::new();
        for (k, v) in &updates {
            if map.get(*k).is_some_and(|(_, seen)| !*seen) {
                missing.push(format!("{k} = {v}"));
            }
        }
        if !missing.is_empty() {
            if out_lines.last().is_some_and(|l| !l.trim().is_empty()) {
                out_lines.push(String::new());
            }
            out_lines.push("# --- Added by Villain-FPV v1.4.2 ---".to_owned());
            out_lines.extend(missing);
        }

        let mut out = out_lines.join(newline);
        out.push_str(newline);
        out
    }
}

fn parse_pad_or_off(val: &str) -> Option<u32> {
    let lo = val.to_ascii_lowercase();
    if matches!(lo.as_str(), "0" | "off" | "none" | "false") {
        Some(0)
    } else {
        pad::named(val)
    }
}

fn ini_key_val(raw: &str) -> Option<(&str, &str)> {
    let s = raw.trim_start_matches('\u{feff}').trim();
    if s.is_empty() || s.starts_with('#') || s.starts_with(';') || s.starts_with('[') {
        return None;
    }
    let (k, v) = s.split_once('=')?;
    let key = k.trim();
    if key.is_empty() {
        return None;
    }
    // Preserve literal `;` or `#` when it's a single-char semicolon binding or #RRGGBB hex color.
    let v_trim = v.trim();
    let val = if let Some(rest) = v_trim.strip_prefix('#') {
        let hex = rest.split_whitespace().next().unwrap_or("");
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            &v_trim[..7]
        } else {
            ""
        }
    } else if let Some(rest) = v_trim.strip_prefix(';') {
        let after = rest.trim_start();
        if after.is_empty() || after.starts_with('#') {
            ";"
        } else {
            ""
        }
    } else {
        let v = v_trim.split(';').next().unwrap_or("").trim();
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

/// Shared live config + INI path so the in-game overlay and Cycle HUD can mutate and persist
/// settings cleanly without fighting the 1-second `IniWatcher`.
struct SharedConfig {
    path: Option<PathBuf>,
    current: Config,
    /// Our part of the file as last loaded or saved, to tell outside edits from our own saves.
    file_text: Option<String>,
}

static SHARED: Mutex<SharedConfig> = Mutex::new(SharedConfig {
    path: None,
    current: Config {
        speedometer: SpeedoUnits::Mph,
        speedometer_layout: SpeedoLayout::Dial,
        speedometer_scale: 1.0,
        speedometer_opacity: 0.80,
        speedometer_x: 98.0,
        speedometer_y: 84.0,
        speedometer_demo: false,
        speedometer_odometer: true,
        speedometer_odometer_per_vehicle: false,
        speedometer_odometer_realism: false,
        hdr_paper_white_nits: 250.0,
        dial_colors: DialColors {
            low: None,
            mid: None,
            redline: None,
            needle: None,
            gear: None,
            nos: None,
            fuel: None,
        },
        manual_enabled: true,
        manual_start_on: false,
        manual_input: InputMode::Auto,
        manual_up: pad::B,
        manual_down: pad::X,
        manual_clutch: pad::LB,
        manual_hands_off: pad::DOWN,
        manual_hud_cycle: pad::B,
        manual_key_up: key::LBRACKET,
        manual_key_down: key::RBRACKET,
        manual_key_clutch: key::MINUS,
        manual_key_toggle: key::EQUALS,
        manual_key_hud_cycle: b'0',
        manual_over_rev_limit: 1.15,
        manual_idle_creep: true,
        manual_creep_strength: 1.0,
        manual_shift_throttle_cut: true,
        manual_shift_throttle_cut_ms: 120,
        manual_auto_clutch_when_armed: true,
        manual_engine_damage: true,
        manual_engine_damage_scale: 1.0,
        manual_stall_engine: false,
        menu_key: key::F6,
        menu_button: pad::RB,
        repair_key: 0,
        repair_button: 0,
        visor_key: 0,
        visor_button: 0,
        hazards_key: 0,
        hazards_button: 0,
        windows_key: 0,
        windows_button: 0,
        first_person: true,
        phone_focus: true,
        fov_lod_fix: true,
        vehicle_entry_forward: true,
        traffic_density: 1.0,
        parked_density: 1.0,
        fp_vehicle_exposure_ev: 0.0,
        fp_vehicle_speed_exposure_ev: -1.5,
        drivecam_enabled: true,
        fov_enabled: true,
        third_person_foot: 0.0,
        third_person_vehicle: 0.0,
        first_person_foot: 0.0,
        first_person_vehicle: 0.0,
    },
    file_text: None,
});

pub fn snapshot() -> Config {
    SHARED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .current
}

/// Applies an in-memory edit from the overlay menu or Cycle HUD immediately, optionally saving
/// to `villain_fpv.ini`.
pub fn update_live(mutator: impl FnOnce(&mut Config), persist: bool) -> Config {
    let (cfg, path) = {
        let mut g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        mutator(&mut g.current);
        (g.current, g.path.clone())
    };
    crate::apply_all(&cfg, false);
    if persist && let Some(p) = path {
        persist_to_disk(&p, &cfg);
    }
    cfg
}

pub fn save_now() {
    let (cfg, path) = {
        let g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        (g.current, g.path.clone())
    };
    if let Some(p) = path {
        persist_to_disk(&p, &cfg);
    }
}

pub(crate) fn write_file_atomic(path: &Path, content: &str) -> std::io::Result<()> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("villain_fpv.ini");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, content)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            fs::write(path, content)
        }
    }
}

fn persist_to_disk(path: &Path, cfg: &Config) {
    let saved = settings_file::update(path, Part::Main, |old| Config::update_ini_text(old, cfg));
    if let Some(saved) = saved {
        let mut g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        g.file_text = Some(saved.text);
    }
}

pub struct IniWatcher {
    path: PathBuf,
    stamp: Option<Stamp>,
    /// Changed text seen once, applied when the next read still matches it.
    unsettled: Option<String>,
    pub current: Config,
}

impl IniWatcher {
    pub fn new(path: PathBuf) -> Self {
        if settings_file::is_blank(&path) {
            let migrated = path
                .parent()
                .map(|dir| dir.join("villain_fps.ini"))
                .filter(|legacy| legacy != &path && legacy.exists())
                .and_then(|legacy| fs::read_to_string(legacy).ok());
            if let Some(old) = migrated {
                let _ = fs::write(&path, old);
            } else {
                let _ = fs::write(&path, Config::default_ini());
            }
        }
        if let Some(dir) = path.parent() {
            let legacy_ini = dir.join("villain_fps.ini");
            if legacy_ini != path && path.exists() && legacy_ini.exists() {
                let _ = fs::remove_file(&legacy_ini);
            }
        }
        let mut w = Self {
            path: path.clone(),
            stamp: None,
            unsettled: None,
            current: Config::default(),
        };
        w.reload(true);
        {
            let mut g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
            g.path = Some(path);
            g.current = w.current;
        }
        w
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reload(&mut self, force: bool) -> bool {
        let _io = settings_file::lock();
        let Some(stamp) = settings_file::stamp(&self.path) else {
            return false;
        };
        if !force && self.stamp == Some(stamp) {
            self.unsettled = None;
            return false;
        }
        let Ok(text) = settings_file::read_part(&self.path, Part::Main) else {
            return false;
        };
        if !force {
            let (ours, shared_current) = {
                let g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
                (
                    g.file_text
                        .as_deref()
                        .is_some_and(|ours| settings_file::same_text(ours, &text)),
                    g.current,
                )
            };
            if ours {
                self.unsettled = None;
                // Keep watcher's baseline synced with our own overlay write so a subsequent
                // external revert back to the pre-overlay value is detected as a change.
                self.current = shared_current;
                self.stamp = Some(stamp);
                return false;
            }
            // An editor may still be writing the file, so wait until two reads in a row match.
            if text.trim().is_empty() || self.unsettled.as_ref() != Some(&text) {
                self.unsettled = Some(text);
                return false;
            }
        }
        self.unsettled = None;
        let parsed = Config::parse(&text);
        let changed = force || parsed != self.current;
        self.current = parsed;
        self.stamp = Some(stamp);
        let mut g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        g.current = parsed;
        g.file_text = Some(text);
        changed
    }
}

/// Removes any leftover legacy `villain_fps` / `villain-fps` binaries, folders, logs, and
/// PengVIn `state.toml` entries beside `villain_fpv` so old versions never double-load.
/// Never deletes `self_filename` if the user manually renamed our binary.
pub fn cleanup_legacy_install(mod_dir: &Path, self_filename: Option<&str>) {
    let self_lo = self_filename.map(|s| s.to_ascii_lowercase());
    let is_self = |name: &str| {
        self_lo
            .as_deref()
            .is_some_and(|s| s == name.to_ascii_lowercase())
    };

    // Delete stale `.old` leftovers first so Windows renames of active locked `.dll`s succeed.
    const LEGACY_FILES: &[&str] = &[
        "villain_fps.dll.old",
        "villain-fps.dll.old",
        "villain_fps.so",
        "libvillain_fps.so",
        "villain-fps.so",
        "libvillain-fps.so",
        "villain_fps.dll",
        "villain-fps.dll",
        "villain_fps.log",
    ];

    for &name in LEGACY_FILES {
        if is_self(name) {
            continue;
        }
        let path = mod_dir.join(name);
        if !path.is_file() {
            continue;
        }
        match fs::remove_file(&path) {
            Ok(()) => crate::log(&format!("villain-fpv: removed legacy {name}")),
            Err(_) if !name.ends_with(".old") => {
                // On Windows a loaded DLL cannot be unlinked in place, but NTFS allows renaming it
                // so the launcher skips it next launch and we delete the `.old` file then.
                let disabled = mod_dir.join(format!("{name}.old"));
                let _ = fs::remove_file(&disabled);
                if fs::rename(&path, &disabled).is_ok() {
                    crate::log(&format!(
                        "villain-fpv: disabled active legacy {name} -> {name}.old (will delete next launch)"
                    ));
                }
            }
            Err(_) => {}
        }
    }

    for dir_name in ["villain-fps", "villain_fps"] {
        let dir = mod_dir.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        const SUB_BINS: &[&str] = &[
            "villain_fps.so",
            "libvillain_fps.so",
            "villain-fps.so",
            "libvillain-fps.so",
            "villain_fps.dll",
            "villain-fps.dll",
        ];
        let has_legacy_bin = SUB_BINS.iter().any(|f| dir.join(f).is_file());
        if has_legacy_bin {
            if fs::remove_dir_all(&dir).is_ok() {
                crate::log(&format!("villain-fpv: removed legacy folder {dir_name}/"));
            } else {
                // On Windows a DLL inside a legacy subfolder may be loaded; rename it to `.old`.
                for &bin in SUB_BINS {
                    let p = dir.join(bin);
                    if !p.is_file() {
                        continue;
                    }
                    let disabled = dir.join(format!("{bin}.old"));
                    let _ = fs::remove_file(&disabled);
                    if fs::remove_file(&p).is_err() && fs::rename(&p, &disabled).is_ok() {
                        crate::log(&format!(
                            "villain-fpv: disabled active legacy {dir_name}/{bin} -> {bin}.old"
                        ));
                    }
                }
            }
        }
    }

    let state_path = mod_dir.join(".pengvin").join("state.toml");
    if let Ok(text) = fs::read_to_string(&state_path)
        && let Some(updated) = migrate_pengvin_state_toml(&text)
        && fs::write(&state_path, updated).is_ok()
    {
        crate::log("villain-fpv: migrated PengVIn state.toml entry from villain_fps");
    }
}

/// Section-aware TOML migration for PengVIn's `.pengvin/state.toml` `[enabled]` table:
/// removes `villain_fps` / `villain-fps` (unquoted or quoted) and inserts `villain_fpv = true`
/// inside `[enabled]` before any subsequent `[section]` header if the legacy entry was `true`.
fn migrate_pengvin_state_toml(text: &str) -> Option<String> {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut in_enabled = false;
    let mut saw_legacy_enabled = false;
    let mut saw_fpv = false;
    let mut changed = false;
    let mut enabled_insert_idx: Option<usize> = None;
    let mut out_lines: Vec<String> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let no_comment = strip_toml_comment(trimmed).trim();
        if let Some(sec) = no_comment
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
        {
            in_enabled = sec.trim().eq_ignore_ascii_case("enabled");
            out_lines.push(line.to_owned());
            if in_enabled {
                enabled_insert_idx = Some(out_lines.len());
            }
            continue;
        }
        if in_enabled && let Some((raw_k, raw_v)) = no_comment.split_once('=') {
            let key = raw_k
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_ascii_lowercase();
            let val = raw_v.trim();
            if matches!(key.as_str(), "villain_fps" | "villain-fps") {
                if val.eq_ignore_ascii_case("true") {
                    saw_legacy_enabled = true;
                }
                changed = true;
                continue;
            }
            if matches!(key.as_str(), "villain_fpv" | "villain-fpv") {
                saw_fpv = true;
            }
        }
        out_lines.push(line.to_owned());
        if in_enabled && !trimmed.is_empty() {
            enabled_insert_idx = Some(out_lines.len());
        }
    }

    if !changed {
        return None;
    }
    if saw_legacy_enabled && !saw_fpv {
        if let Some(idx) = enabled_insert_idx {
            out_lines.insert(idx, "villain_fpv = true".to_owned());
        } else {
            out_lines.push("[enabled]".to_owned());
            out_lines.push("villain_fpv = true".to_owned());
        }
    }
    let mut out = out_lines.join(eol);
    out.push_str(eol);
    Some(out)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..i],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_parse_and_name_roundtrip() {
        assert_eq!(key::parse("["), Some(key::LBRACKET));
        assert_eq!(key::parse("]"), Some(key::RBRACKET));
        assert_eq!(key::parse("-"), Some(key::MINUS));
        assert_eq!(key::parse("="), Some(key::EQUALS));
        assert_eq!(key::parse("0"), Some(b'0'));
        assert_eq!(key::parse("F6"), Some(key::F6));
        assert_eq!(key::parse("off"), Some(0));
        assert_eq!(key::name(key::LBRACKET), "[");
        assert_eq!(key::name(key::F6), "F6");
        assert_eq!(key::name(0), "off");
    }

    #[test]
    fn update_ini_preserves_comments_and_roundtrips() {
        let mut cfg = Config {
            speedometer_layout: SpeedoLayout::Gear,
            speedometer_scale: 1.35,
            manual_idle_creep: false,
            manual_over_rev_limit: 0.0,
            ..Config::default()
        };
        cfg.dial_colors.low = Some([0x11, 0x22, 0x33]);
        let updated = Config::update_ini_text(Config::default_ini(), &cfg);
        assert!(updated.contains("# --- Speedometer ---"));
        assert!(updated.contains("dial_color_low = #112233"));
        assert!(updated.contains("manual_over_rev_limit = off"));
        let parsed = Config::parse(&updated);
        assert_eq!(parsed.speedometer_layout, SpeedoLayout::Gear);
        assert!((parsed.speedometer_scale - 1.35).abs() < 1e-4);
        assert_eq!(parsed.dial_colors.low, Some([0x11, 0x22, 0x33]));
        assert!(!parsed.manual_idle_creep);
        assert_eq!(parsed.manual_over_rev_limit, 0.0);
    }

    #[test]
    fn cleanup_legacy_install_removes_old_files_folders_and_state() {
        let dir =
            std::env::temp_dir().join(format!("villain_fpv_legacy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".pengvin")).unwrap();
        fs::create_dir_all(dir.join("villain-fps")).unwrap();
        fs::write(dir.join("villain_fps.so"), b"old").unwrap();
        fs::write(dir.join("villain_fps.dll"), b"old").unwrap();
        fs::write(dir.join("villain_fps.dll.old"), b"old").unwrap();
        fs::write(dir.join("villain_fpv.so"), b"new").unwrap();
        fs::write(dir.join("villain-fps/libvillain_fps.so"), b"old").unwrap();
        fs::write(
            dir.join(".pengvin/state.toml"),
            "[enabled]\nvillain-wear = true\nvillain_fps = true\n",
        )
        .unwrap();

        cleanup_legacy_install(&dir, Some("villain_fpv.so"));

        assert!(!dir.join("villain_fps.so").exists());
        assert!(!dir.join("villain_fps.dll").exists());
        assert!(!dir.join("villain_fps.dll.old").exists());
        assert!(!dir.join("villain-fps").exists());
        assert!(dir.join("villain_fpv.so").exists());
        let st = fs::read_to_string(dir.join(".pengvin/state.toml")).unwrap();
        assert!(st.contains("villain-wear = true"));
        assert!(st.contains("villain_fpv = true"));
        assert!(!st.contains("villain_fps"));

        // Self-protection: never delete self if renamed to villain_fps.so.
        fs::write(dir.join("villain_fps.so"), b"self").unwrap();
        cleanup_legacy_install(&dir, Some("villain_fps.so"));
        assert!(dir.join("villain_fps.so").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn semicolon_binding_roundtrips_through_ini() {
        assert_eq!(key::name(0xBA), "SEMICOLON");
        assert_eq!(key::parse("SEMICOLON"), Some(0xBA));
        assert_eq!(key::parse(";"), Some(0xBA));

        // Literal `;` in user-edited INI must parse as 0xBA (not stripped as comment).
        let cfg_lit = Config::parse("menu_key = ;\nvisor_key = ; # comment\n");
        assert_eq!(cfg_lit.menu_key, 0xBA);
        assert_eq!(cfg_lit.visor_key, 0xBA);

        // Serializing writes SEMICOLON and round-trips cleanly.
        let updated = Config::update_ini_text(Config::default_ini(), &cfg_lit);
        assert!(updated.contains("menu_key = SEMICOLON"));
        assert!(updated.contains("visor_key = SEMICOLON"));
        let reparsed = Config::parse(&updated);
        assert_eq!(reparsed.menu_key, 0xBA);
        assert_eq!(reparsed.visor_key, 0xBA);
    }

    #[test]
    fn state_toml_migration_stays_in_enabled_section_with_quotes_and_comments() {
        let toml = concat!(
            "[enabled]\n",
            "\"villain-fps\" = true # legacy mod\n",
            "other = true\n",
            "\n",
            "[order]\n",
            "villain_fps = 1\n",
        );
        let migrated = migrate_pengvin_state_toml(toml).expect("should migrate");
        let enabled_pos = migrated.find("[enabled]").unwrap();
        let fpv_pos = migrated.find("villain_fpv = true").unwrap();
        let order_pos = migrated.find("[order]").unwrap();
        assert!(
            enabled_pos < fpv_pos && fpv_pos < order_pos,
            "villain_fpv must be placed inside [enabled], got:\n{migrated}"
        );
        assert!(
            migrated.contains("villain_fps = 1"),
            "other sections untouched"
        );
        assert!(!migrated[..order_pos].contains("villain-fps"));
    }

    #[test]
    fn hazard_and_window_keys_round_trip() {
        let text = "hazards_key = H\nhazards_button = LB\nwindows_key = J\nwindows_button = X\n";
        let c = Config::parse(text);
        assert_eq!((c.hazards_key, c.windows_key), (b'H', b'J'));
        assert_eq!((c.hazards_button, c.windows_button), (pad::LB, pad::X));
        let d = Config::parse(Config::default_ini());
        assert_eq!((d.hazards_key, d.hazards_button), (0, 0));
        assert_eq!((d.windows_key, d.windows_button), (0, 0));
    }

    #[test]
    fn ini_watcher_detects_external_revert_after_self_write() {
        // Menu tests save to the file of the newest watcher, so they must not run alongside this.
        let _guard = crate::overlay_menu::TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let dir =
            std::env::temp_dir().join(format!("villain_fpv_revert_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("villain_fpv.ini");
        fs::write(&path, Config::default_ini()).unwrap();

        let mut watcher = IniWatcher::new(path.clone());
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Mph);

        // Simulate overlay writing a change (`kmh`).
        let mut modified = watcher.current;
        modified.speedometer = SpeedoUnits::Kmh;
        {
            let mut g = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
            g.current = modified;
        }
        persist_to_disk(&path, &modified);
        // Self-write returns false (no reload) but syncs watcher.current -> kmh.
        assert!(!watcher.reload(false));
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Kmh);

        // External user reverts the file back to `mph` (with different len/content so stamp differs).
        let reverted = format!("{}\n# user reverted\n", Config::default_ini());
        fs::write(&path, reverted).unwrap();
        // The first read only notes the change, the second matching one applies it.
        assert!(!watcher.reload(false));
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Kmh);
        assert!(watcher.reload(false));
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Mph);

        // A file caught half written never replaces the settings.
        let kmh = Config::default_ini().replace("speedometer = mph", "speedometer = kmh");
        fs::write(&path, kmh).unwrap();
        assert!(!watcher.reload(false) && watcher.reload(false));
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Kmh);
        for half in ["", "speedometer_"] {
            fs::write(&path, half).unwrap();
            assert!(!watcher.reload(false));
            assert_eq!(watcher.current.speedometer, SpeedoUnits::Kmh);
        }
        fs::write(&path, "").unwrap();
        assert!(!watcher.reload(false) && !watcher.reload(false));
        assert_eq!(watcher.current.speedometer, SpeedoUnits::Kmh);

        // Another part saving to the same file keeps live edits that are not saved yet.
        let mut live = watcher.current;
        live.speedometer = SpeedoUnits::Off;
        persist_to_disk(&path, &watcher.current);
        SHARED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .current = live;
        settings_file::update(&path, Part::Camera, |_| "enabled = false\n".into()).unwrap();
        assert!(!watcher.reload(false) && !watcher.reload(false));
        assert_eq!(snapshot().speedometer, SpeedoUnits::Off);
        persist_to_disk(&path, &live);
        let camera = settings_file::read_part(&path, Part::Camera).unwrap();
        assert_eq!(camera, "enabled = false\n");

        let _ = fs::remove_dir_all(&dir);
    }
}
