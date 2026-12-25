//! Cross-platform live in-game settings & color selector overlay for Villain-FPV v1.4.8-beta.5.
//!
//! Draws through `pengvin_mod::hud::Overlay`, so it renders identically on Linux (PengVIn)
//! and Windows (DX12 `d3d12_overlay` HDR-aware compositor) with zero extra swapchains,
//! zero ImGui/Win32 window hooks, and zero framegen/HDR conflicts.
//!
//! Opens/closes with `F6` (keyboard) or `Hold D-Pad Down + RB` (gamepad) during gameplay.
//! Supports full mouse cursor interaction (click tabs/toggles/color swatches, drag sliders,
//! scroll wheel), `WASD` + `Q`/`E` (+ arrows/Tab/Space/Enter/Esc), and gamepad D-Pad/LB/RB/A/B.
//! Automatically closes if Pause Menu, Map, Mod Shop, Cutscene, or Photo Studio opens.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::hud::{Overlay, Utf8};

use crate::config::{self, Config, InputMode, SpeedoLayout};
use crate::dial::Colors as DialColors;
use crate::drivecam::{self, DriveCamConfig, EyeOffset, VehicleClass};
use crate::manual_gearbox::{self, pad};

const VK_BACK: u8 = 0x08;
const VK_TAB: u8 = 0x09;
const VK_RETURN: u8 = 0x0D;
const VK_ESCAPE: u8 = 0x1B;
const VK_SPACE: u8 = 0x20;
const VK_DELETE: u8 = 0x2E;
const VK_LEFT: u8 = 0x25;
const VK_UP: u8 = 0x26;
const VK_RIGHT: u8 = 0x27;
const VK_DOWN: u8 = 0x28;

const PAD_CHOICES: [u32; 14] = [
    0,
    pad::RB,
    pad::LB,
    pad::Y,
    pad::X,
    pad::A,
    pad::B,
    pad::LS,
    pad::RS,
    pad::UP,
    pad::DOWN,
    pad::LEFT,
    pad::RIGHT,
    pad::VIEW,
];

/// A key or button on the CONTROLS tab, in row order: keyboard first, then gamepad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BindTarget {
    MenuKey,
    ShiftUpKey,
    ShiftDownKey,
    ClutchKey,
    ManualKey,
    HudKey,
    RepairKey,
    FuelKey,
    VisorKey,
    HazardsKey,
    WindowsKey,
    HoldPad,
    MenuPad,
    ShiftUpPad,
    ShiftDownPad,
    ClutchPad,
    HudPad,
    RepairPad,
    FuelPad,
    VisorPad,
    HazardsPad,
    WindowsPad,
}

/// Where a bind lives in the settings.
enum Slot<'a> {
    Key(&'a mut u8),
    Pad(&'a mut u32),
}

impl BindTarget {
    const ALL: [Self; 22] = [
        Self::MenuKey,
        Self::ShiftUpKey,
        Self::ShiftDownKey,
        Self::ClutchKey,
        Self::ManualKey,
        Self::HudKey,
        Self::RepairKey,
        Self::FuelKey,
        Self::VisorKey,
        Self::HazardsKey,
        Self::WindowsKey,
        Self::HoldPad,
        Self::MenuPad,
        Self::ShiftUpPad,
        Self::ShiftDownPad,
        Self::ClutchPad,
        Self::HudPad,
        Self::RepairPad,
        Self::FuelPad,
        Self::VisorPad,
        Self::HazardsPad,
        Self::WindowsPad,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::MenuKey => "Overlay Menu (KB)",
            Self::ShiftUpKey => "Shift Up (KB)",
            Self::ShiftDownKey => "Shift Down (KB)",
            Self::ClutchKey => "Clutch (KB)",
            Self::ManualKey => "Manual / Auto (KB)",
            Self::HudKey => "Cycle Speedo (KB)",
            Self::RepairKey => "Repair Vehicle (KB)",
            Self::FuelKey => "Fill Fuel (KB)",
            Self::VisorKey => "Sunvisor (KB)",
            Self::HazardsKey => "Hazard Lights (KB)",
            Self::WindowsKey => "All Windows (KB)",
            Self::HoldPad => "Combo Hold (Pad)",
            Self::MenuPad => "Overlay Menu (Pad)",
            Self::ShiftUpPad => "Shift Up (Pad)",
            Self::ShiftDownPad => "Shift Down (Pad)",
            Self::ClutchPad => "Clutch (Pad)",
            Self::HudPad => "Cycle Speedo (Pad)",
            Self::RepairPad => "Repair Vehicle (Pad)",
            Self::FuelPad => "Fill Fuel (Pad)",
            Self::VisorPad => "Sunvisor (Pad)",
            Self::HazardsPad => "Hazard Lights (Pad)",
            Self::WindowsPad => "All Windows (Pad)",
        }
    }

    fn slot(self, c: &mut Config) -> Slot<'_> {
        match self {
            Self::MenuKey => Slot::Key(&mut c.menu_key),
            Self::ShiftUpKey => Slot::Key(&mut c.manual_key_up),
            Self::ShiftDownKey => Slot::Key(&mut c.manual_key_down),
            Self::ClutchKey => Slot::Key(&mut c.manual_key_clutch),
            Self::ManualKey => Slot::Key(&mut c.manual_key_toggle),
            Self::HudKey => Slot::Key(&mut c.manual_key_hud_cycle),
            Self::RepairKey => Slot::Key(&mut c.repair_key),
            Self::FuelKey => Slot::Key(&mut c.fuel_key),
            Self::VisorKey => Slot::Key(&mut c.visor_key),
            Self::HazardsKey => Slot::Key(&mut c.hazards_key),
            Self::WindowsKey => Slot::Key(&mut c.windows_key),
            Self::HoldPad => Slot::Pad(&mut c.manual_hands_off),
            Self::MenuPad => Slot::Pad(&mut c.menu_button),
            Self::ShiftUpPad => Slot::Pad(&mut c.manual_up),
            Self::ShiftDownPad => Slot::Pad(&mut c.manual_down),
            Self::ClutchPad => Slot::Pad(&mut c.manual_clutch),
            Self::HudPad => Slot::Pad(&mut c.manual_hud_cycle),
            Self::RepairPad => Slot::Pad(&mut c.repair_button),
            Self::FuelPad => Slot::Pad(&mut c.fuel_button),
            Self::VisorPad => Slot::Pad(&mut c.visor_button),
            Self::HazardsPad => Slot::Pad(&mut c.hazards_button),
            Self::WindowsPad => Slot::Pad(&mut c.windows_button),
        }
    }

    fn is_pad(self) -> bool {
        self as usize >= Self::HoldPad as usize
    }

    /// Pressed on its own, without the combo hold button.
    fn is_single_pad(self) -> bool {
        matches!(
            self,
            Self::ShiftUpPad | Self::ShiftDownPad | Self::ClutchPad
        )
    }

    /// The key code or button mask, 0 when off.
    fn get(self, c: &Config) -> u32 {
        let mut c = *c;
        match self.slot(&mut c) {
            Slot::Key(k) => u32::from(*k),
            Slot::Pad(b) => *b,
        }
    }

    fn set(self, c: &mut Config, v: u32) {
        match self.slot(c) {
            Slot::Key(k) => *k = v as u8,
            Slot::Pad(b) => *b = v,
        }
    }

    /// Whether both would react to the same press. A combo may share its button with a single one.
    fn clashes(self, other: Self) -> bool {
        self != other
            && self.is_pad() == other.is_pad()
            && (!self.is_pad()
                || self == Self::HoldPad
                || other == Self::HoldPad
                || self.is_single_pad() == other.is_single_pad())
    }

    fn taken(self, c: &Config, v: u32) -> bool {
        Self::ALL
            .iter()
            .any(|&other| self.clashes(other) && other.get(c) == v)
    }

    /// Sets a new key or button. Whatever used it before gets the old one, so none is used twice.
    fn assign(self, c: &mut Config, v: u32) {
        let old = self.get(c);
        for other in Self::ALL {
            if v != 0 && self.clashes(other) && other.get(c) == v {
                other.set(c, old);
            }
        }
        self.set(c, v);
    }

    /// Steps to the next button that nothing else uses.
    fn cycle(self, c: &mut Config, dir: i32) {
        let n = PAD_CHOICES.len() as isize;
        let cur = self.get(c);
        let mut i = PAD_CHOICES.iter().position(|&b| b == cur).unwrap_or(0) as isize;
        loop {
            i = (i + dir as isize).rem_euclid(n);
            let v = PAD_CHOICES[i as usize];
            if v == 0 || v == cur || !self.taken(c, v) {
                self.set(c, v);
                return;
            }
        }
    }

    fn value(self, c: &Config, binding: Option<Self>) -> String {
        let v = self.get(c);
        if binding == Some(self) {
            return if self.is_pad() {
                "Press button (Esc: OFF)".into()
            } else {
                "Press key (Esc: OFF)".into()
            };
        }
        if !self.is_pad() {
            return config::key::name(v as u8).to_ascii_uppercase();
        }
        let name = config::button_name(v);
        if v == 0 {
            "< OFF >".into()
        } else if self == Self::HoldPad || self.is_single_pad() {
            format!("< {name} >")
        } else if c.manual_hands_off == 0 {
            "< NEEDS COMBO HOLD >".into()
        } else {
            format!("< {}+{name} >", config::button_name(c.manual_hands_off))
        }
    }
}

/// Returns true if `vk` is allowed as a keyboard hotkey (rejects LMB/mouse buttons, modifiers,
/// Enter/Space/Esc/Backspace/Del, and unknown keys).
fn is_bindable_vk(vk: u8) -> bool {
    if vk == 0
        || (0x01..=0x06).contains(&vk) // LMB, RMB, Cancel, MMB, X1, X2 — never allowed
        || matches!(
            vk,
            VK_BACK
                | VK_RETURN
                | VK_ESCAPE
                | VK_SPACE
                | VK_DELETE
                | 0x10..=0x12 // Shift, Ctrl, Alt
                | 0x14 // CapsLock
                | 0x5B..=0x5D // Win / Apps
                | 0xA0..=0xA5 // L/R Shift/Ctrl/Alt
        )
    {
        return false;
    }
    let name = config::key::name(vk);
    !name.starts_with("0x") && config::key::parse(&name) == Some(vk)
}

const REPEAT_DELAY: Duration = Duration::from_millis(320);
const REPEAT_RATE: Duration = Duration::from_millis(65);
const VISIBLE_ROWS: usize = 11;

/// What the live adjust mode is moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AimTarget {
    Mirror(AimMirror),
    Camera,
}

/// Camera travel at full stick or trigger, and with a key held, in m/s.
const CAMERA_STICK_M_PER_SEC: f32 = 0.12;
const CAMERA_KEY_M_PER_SEC: f32 = 0.08;
/// Camera travel per D-Pad press, in metres.
const CAMERA_DPAD_STEP_M: f32 = 0.005;

/// Stick and trigger response in `-1.0..=1.0`: axial deadzone (0.18 per axis) so pure horizontal or
/// vertical pushes don't drift on the other axis, plus cubic fine curve.
fn stick_curve(v: f32) -> f32 {
    let av = v.abs();
    if av <= 0.18 {
        0.0
    } else {
        let n = ((av - 0.18) / 0.82).clamp(0.0, 1.0);
        v.signum() * (0.12 * n + 0.88 * n * n * n)
    }
}

fn axis(neg: bool, pos: bool) -> f32 {
    f32::from(i8::from(pos) - i8::from(neg))
}

/// Camera travel for one pad poll: Left Stick left/right and up/down, LT/RT back/forward.
fn camera_pad_delta(left_x: f32, left_y: f32, (lt, rt): (f32, f32), dt: f32) -> EyeOffset {
    EyeOffset {
        side: stick_curve(left_x) * CAMERA_STICK_M_PER_SEC * dt,
        up: stick_curve(left_y) * CAMERA_STICK_M_PER_SEC * dt,
        fwd: (stick_curve(rt) - stick_curve(lt)) * CAMERA_STICK_M_PER_SEC * dt,
    }
}

/// Camera travel for one keyboard poll: WASD/arrows left/right and up/down, Q/E back/forward.
fn camera_key_delta(has: impl Fn(u8) -> bool, dt: f32) -> EyeOffset {
    let step = CAMERA_KEY_M_PER_SEC * dt;
    EyeOffset {
        side: axis(has(b'A') || has(VK_LEFT), has(b'D') || has(VK_RIGHT)) * step,
        up: axis(has(b'S') || has(VK_DOWN), has(b'W') || has(VK_UP)) * step,
        fwd: axis(has(b'Q'), has(b'E')) * step,
    }
}

fn nudge_camera(delta: EyeOffset) {
    if delta != EyeOffset::default() {
        drivecam::nudge_vehicle_eye(delta);
    }
}

/// Puts the current vehicle back on its class seat default.
fn reset_camera() {
    if let Some((_, hash)) = drivecam::current_vehicle_seat() {
        drivecam::set_vehicle_eye_override(hash, None);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AimMirror {
    Left,
    Right,
    Rear,
}

impl AimMirror {
    fn bone_kind(self) -> crate::mirrors::BoneKind {
        match self {
            Self::Left => crate::mirrors::BoneKind::MirrorL,
            Self::Right => crate::mirrors::BoneKind::MirrorR,
            Self::Rear => crate::mirrors::BoneKind::MirrorC,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Left => "LEFT MIRROR",
            Self::Right => "RIGHT MIRROR",
            Self::Rear => "REARVIEW MIRROR",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Rear,
            Self::Rear => Self::Left,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Left => Self::Rear,
            Self::Right => Self::Left,
            Self::Rear => Self::Right,
        }
    }

    fn flip_side(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Rear => Self::Left,
        }
    }

    fn angles(self, adj: crate::mirrors::MirrorAdjust) -> (f32, f32) {
        match self {
            Self::Left => (adj.left_yaw_deg, adj.left_pitch_deg),
            Self::Right => (adj.right_yaw_deg, adj.right_pitch_deg),
            Self::Rear => (adj.rear_yaw_deg, adj.rear_pitch_deg),
        }
    }
}

pub(crate) fn is_aim_vk(vk: u8) -> bool {
    matches!(
        vk,
        b'W' | b'A'
            | b'S'
            | b'D'
            | b'Q'
            | b'E'
            | b'R'
            | VK_UP
            | VK_DOWN
            | VK_LEFT
            | VK_RIGHT
            | VK_RETURN
            | VK_SPACE
            | VK_TAB
            | VK_BACK
            | VK_DELETE
            | VK_ESCAPE
    )
}

static OPEN: AtomicBool = AtomicBool::new(false);
/// Live adjust mode in progress: `AIM_NONE`, `AIM_MIRROR` or `AIM_CAMERA`.
static AIM_MODE: AtomicU32 = AtomicU32::new(AIM_NONE);
const AIM_NONE: u32 = 0;
const AIM_MIRROR: u32 = 1;
const AIM_CAMERA: u32 = 2;
static MENU_VK: AtomicU32 = AtomicU32::new(crate::config::key::F6 as u32);
static VISOR_VK: AtomicU32 = AtomicU32::new(0);
static HAZARDS_VK: AtomicU32 = AtomicU32::new(0);
static WINDOWS_VK: AtomicU32 = AtomicU32::new(0);
static FUEL_VK: AtomicU32 = AtomicU32::new(0);
static STATE: Mutex<MenuState> = Mutex::new(MenuState::new());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Hud = 0,
    Colors = 1,
    Shifting = 2,
    CamFov = 3,
    Seats = 4,
    Mirrors = 5,
    Controls = 6,
}

const TABS: [Tab; 7] = [
    Tab::Hud,
    Tab::Colors,
    Tab::Shifting,
    Tab::CamFov,
    Tab::Seats,
    Tab::Mirrors,
    Tab::Controls,
];

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Hud => "HUD",
            Self::Colors => "COLORS",
            Self::Shifting => "SHIFTING",
            Self::CamFov => "CAM/FOV",
            Self::Seats => "VEHICLE",
            Self::Mirrors => "MIRRORS",
            Self::Controls => "CONTROLS",
        }
    }

    fn next(self) -> Self {
        TABS[(self as usize + 1) % TABS.len()]
    }

    fn prev(self) -> Self {
        TABS[(self as usize + TABS.len() - 1) % TABS.len()]
    }
}

#[derive(Clone, Copy)]
struct Preset {
    name: &'static str,
    rgb: Option<[u8; 3]>,
}

const COLOR_PRESETS: [Preset; 20] = [
    Preset {
        name: "Default",
        rgb: None,
    },
    Preset {
        name: "White",
        rgb: Some([0xF5, 0xF7, 0xFA]),
    },
    Preset {
        name: "Ice",
        rgb: Some([0xB8, 0xEC, 0xFF]),
    },
    Preset {
        name: "Cyan",
        rgb: Some([0x00, 0xE5, 0xFF]),
    },
    Preset {
        name: "Sky",
        rgb: Some([0x38, 0xB6, 0xFF]),
    },
    Preset {
        name: "Electric",
        rgb: Some([0x2B, 0x7A, 0xFF]),
    },
    Preset {
        name: "Cobalt",
        rgb: Some([0x3D, 0x5A, 0xFE]),
    },
    Preset {
        name: "Indigo",
        rgb: Some([0x7C, 0x4D, 0xFF]),
    },
    Preset {
        name: "Purple",
        rgb: Some([0xB3, 0x47, 0xFF]),
    },
    Preset {
        name: "Magenta",
        rgb: Some([0xFF, 0x2E, 0xD1]),
    },
    Preset {
        name: "Hot Pink",
        rgb: Some([0xFF, 0x4D, 0x94]),
    },
    Preset {
        name: "Crimson",
        rgb: Some([0xFF, 0x17, 0x44]),
    },
    Preset {
        name: "Red",
        rgb: Some([0xF4, 0x3F, 0x3A]),
    },
    Preset {
        name: "Orange",
        rgb: Some([0xFF, 0x6D, 0x00]),
    },
    Preset {
        name: "Amber",
        rgb: Some([0xFF, 0x9E, 0x1B]),
    },
    Preset {
        name: "Gold",
        rgb: Some([0xFF, 0xC4, 0x00]),
    },
    Preset {
        name: "Yellow",
        rgb: Some([0xFF, 0xEE, 0x32]),
    },
    Preset {
        name: "Lime",
        rgb: Some([0xA6, 0xF7, 0x24]),
    },
    Preset {
        name: "Neon Green",
        rgb: Some([0x2E, 0xE8, 0x6C]),
    },
    Preset {
        name: "Mint",
        rgb: Some([0x2D, 0xF5, 0xB8]),
    },
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorZone {
    Low = 0,
    Mid = 1,
    Redline = 2,
    Needle = 3,
    Gear = 4,
    Nos = 5,
    Fuel = 6,
}

const COLOR_ZONES: [ColorZone; 7] = [
    ColorZone::Low,
    ColorZone::Mid,
    ColorZone::Redline,
    ColorZone::Needle,
    ColorZone::Gear,
    ColorZone::Nos,
    ColorZone::Fuel,
];

impl ColorZone {
    fn label(self) -> &'static str {
        match self {
            Self::Low => "Low RPM",
            Self::Mid => "Mid RPM",
            Self::Redline => "Redline",
            Self::Needle => "Needle",
            Self::Gear => "Gear Text",
            Self::Nos => "NOS Bar",
            Self::Fuel => "Fuel / Charge",
        }
    }

    fn get(self, c: &DialColors) -> Option<[u8; 3]> {
        match self {
            Self::Low => c.low,
            Self::Mid => c.mid,
            Self::Redline => c.redline,
            Self::Needle => c.needle,
            Self::Gear => c.gear,
            Self::Nos => c.nos,
            Self::Fuel => c.fuel,
        }
    }

    fn set(self, c: &mut DialColors, v: Option<[u8; 3]>) {
        match self {
            Self::Low => c.low = v,
            Self::Mid => c.mid = v,
            Self::Redline => c.redline = v,
            Self::Needle => c.needle = v,
            Self::Gear => c.gear = v,
            Self::Nos => c.nos = v,
            Self::Fuel => c.fuel = v,
        }
    }

    fn fallback_rgb(self) -> [u8; 3] {
        match self {
            Self::Low => [0x5C, 0xDF, 0x82],
            Self::Mid => [0xFF, 0xC4, 0x5C],
            Self::Redline => [0xEB, 0x54, 0x47],
            Self::Needle => [0xF5, 0x47, 0x3D],
            Self::Gear => [0xF5, 0xFA, 0xFF],
            Self::Nos => [0x78, 0xBF, 0xFF],
            Self::Fuel => [0xFF, 0xC4, 0x5C],
        }
    }
}

#[derive(Clone, Copy)]
struct RepeatKey {
    held: bool,
    since: Option<Instant>,
    last_fire: Option<Instant>,
}

impl RepeatKey {
    const fn new() -> Self {
        Self {
            held: false,
            since: None,
            last_fire: None,
        }
    }

    fn step(&mut self, down: bool, now: Instant, repeatable: bool) -> bool {
        if !down {
            self.held = false;
            self.since = None;
            self.last_fire = None;
            return false;
        }
        if !self.held {
            self.held = true;
            self.since = Some(now);
            self.last_fire = Some(now);
            return true;
        }
        if !repeatable {
            return false;
        }
        if let (Some(since), Some(last)) = (self.since, self.last_fire)
            && now.duration_since(since) >= REPEAT_DELAY
            && now.duration_since(last) >= REPEAT_RATE
        {
            self.last_fire = Some(now);
            return true;
        }
        false
    }

    fn reset(&mut self) {
        self.held = false;
        self.since = None;
        self.last_fire = None;
    }
}

struct MenuState {
    tab: Tab,
    selected: usize,
    scroll: usize,
    rgb_open: Option<ColorZone>,
    dirty: bool,
    last_edit: Option<Instant>,
    // Input edge/repeat trackers: [up, down, left, right, confirm, back, prev_tab, next_tab]
    pad_keys: [RepeatKey; 8],
    kb_keys: [RepeatKey; 8],
    kb_toggle_held: bool,
    /// Sunvisor, hazards, windows.
    kb_car_held: [bool; 4],
    kb_esc_swallow: bool,
    binding: Option<BindTarget>,
    bind_wait_kb_release: bool,
    bind_wait_pad_release: bool,
    bind_swallow_vk: u8,
    // Interactive live mirror / camera adjust mode (Left Stick / WASD)
    aim: Option<AimTarget>,
    aim_wait_kb_release: bool,
    aim_wait_pad_release: bool,
    aim_swallow_vk: u8,
    aim_last_pad: Option<Instant>,
    aim_last_kb: Option<Instant>,
    aim_dirty: bool,
    aim_pad_x_held: bool,
    aim_pad_y_held: bool,
    aim_kb_r_held: bool,
    aim_kb_reset_held: bool,
    // Mouse tracking
    mouse_lmb_was_down: bool,
    dragging_row: Option<(Tab, usize)>,
}

impl MenuState {
    const fn new() -> Self {
        Self {
            tab: Tab::Hud,
            selected: 0,
            scroll: 0,
            rgb_open: None,
            dirty: false,
            last_edit: None,
            pad_keys: [RepeatKey::new(); 8],
            kb_keys: [RepeatKey::new(); 8],
            kb_toggle_held: false,
            kb_car_held: [false; 4],
            kb_esc_swallow: false,
            binding: None,
            bind_wait_kb_release: false,
            bind_wait_pad_release: false,
            bind_swallow_vk: 0,
            aim: None,
            aim_wait_kb_release: false,
            aim_wait_pad_release: false,
            aim_swallow_vk: 0,
            aim_last_pad: None,
            aim_last_kb: None,
            aim_dirty: false,
            aim_pad_x_held: false,
            aim_pad_y_held: false,
            aim_kb_r_held: false,
            aim_kb_reset_held: false,
            mouse_lmb_was_down: false,
            dragging_row: None,
        }
    }

    fn reset_inputs(&mut self) {
        for k in &mut self.pad_keys {
            k.reset();
        }
        for k in &mut self.kb_keys {
            k.reset();
        }
        self.binding = None;
        self.bind_wait_kb_release = false;
        self.bind_wait_pad_release = false;
        self.bind_swallow_vk = 0;
        self.aim = None;
        self.aim_wait_kb_release = false;
        self.aim_wait_pad_release = false;
        self.aim_swallow_vk = 0;
        self.aim_last_pad = None;
        self.aim_last_kb = None;
        self.aim_dirty = false;
        self.aim_pad_x_held = false;
        self.aim_pad_y_held = false;
        self.aim_kb_r_held = false;
        self.aim_kb_reset_held = false;
        self.mouse_lmb_was_down = false;
        self.dragging_row = None;
    }

    fn begin_aim(&mut self, target: AimTarget, now: Instant) {
        self.aim = Some(target);
        self.aim_wait_kb_release = true;
        self.aim_wait_pad_release = true;
        self.aim_last_pad = Some(now);
        self.aim_last_kb = Some(now);
        self.aim_dirty = false;
        self.aim_pad_x_held = false;
        self.aim_pad_y_held = false;
        self.aim_kb_r_held = false;
        self.aim_kb_reset_held = false;
        let mode = match target {
            AimTarget::Mirror(_) => AIM_MIRROR,
            AimTarget::Camera => AIM_CAMERA,
        };
        AIM_MODE.store(mode, Relaxed);
        crate::log(&format!("overlay: live adjust started ({target:?})"));
    }

    fn begin_bind(&mut self, target: BindTarget) {
        self.binding = Some(target);
        self.bind_wait_kb_release = !target.is_pad();
        self.bind_wait_pad_release = target.is_pad();
    }

    fn end_bind(&mut self) {
        self.binding = None;
        self.bind_wait_kb_release = false;
        self.bind_wait_pad_release = false;
    }

    /// Ignores the buttons held now until they are released, so a bind press does not also
    /// navigate the menu.
    fn swallow_pad_press(&mut self) {
        for k in &mut self.pad_keys {
            k.reset();
            k.held = true;
        }
    }

    fn row_count(&self) -> usize {
        match self.tab {
            Tab::Hud => 12,
            Tab::Colors => {
                if self.rgb_open.is_some() {
                    8 + 3
                } else {
                    8
                }
            }
            Tab::Shifting => 14,
            Tab::CamFov => 21,
            Tab::Seats => 19,
            Tab::Mirrors => 7,
            Tab::Controls => BindTarget::ALL.len() + 1,
        }
    }

    fn clamp_cursor(&mut self) {
        let count = self.row_count();
        if count == 0 {
            self.selected = 0;
            self.scroll = 0;
            return;
        }
        if self.selected >= count {
            self.selected = count - 1;
        }
        let max_scroll = count.saturating_sub(VISIBLE_ROWS);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    fn ensure_selected_visible(&mut self) {
        self.clamp_cursor();
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + VISIBLE_ROWS {
            self.scroll = self.selected + 1 - VISIBLE_ROWS;
        }
    }
}

pub fn apply_config(cfg: &Config) {
    MENU_VK.store(u32::from(cfg.menu_key), Relaxed);
    VISOR_VK.store(u32::from(cfg.visor_key), Relaxed);
    HAZARDS_VK.store(u32::from(cfg.hazards_key), Relaxed);
    WINDOWS_VK.store(u32::from(cfg.windows_key), Relaxed);
    FUEL_VK.store(u32::from(cfg.fuel_key), Relaxed);
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

/// True while a mirror or the camera is being adjusted live (menu collapsed, look input free).
pub fn is_aiming() -> bool {
    OPEN.load(Relaxed) && AIM_MODE.load(Relaxed) != AIM_NONE
}

#[cfg(test)]
fn is_aiming_mirror() -> bool {
    OPEN.load(Relaxed) && AIM_MODE.load(Relaxed) == AIM_MIRROR
}

/// True when PengVIn's `on_captures` should consume `vk` so it never reaches the game.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn captures_key(vk: u8) -> bool {
    if vk == 0 {
        return false;
    }
    if vk == MENU_VK.load(Relaxed) as u8 {
        return true;
    }
    if [&VISOR_VK, &HAZARDS_VK, &WINDOWS_VK, &FUEL_VK]
        .iter()
        .any(|k| vk == k.load(Relaxed) as u8)
        && crate::drivecam::unpaused()
        && !crate::shop::open()
        && crate::mirrors::in_vehicle()
    {
        return true;
    }
    if is_aiming() {
        return is_aim_vk(vk);
    }
    if is_open() {
        return true;
    }
    let swallow = STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .kb_esc_swallow;
    swallow && vk == VK_ESCAPE
}

pub fn toggle() {
    if OPEN.load(Relaxed) {
        close_if_open();
    } else if !crate::shop::open() && crate::drivecam::unpaused() {
        {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.ensure_selected_visible();
        }
        OPEN.store(true, Relaxed);
        crate::platform_input::set_overlay_focus(true);
        crate::log("overlay: opened Villain-FPV settings menu");
    }
}

pub fn close_if_open() {
    if OPEN.swap(false, Relaxed) {
        AIM_MODE.store(AIM_NONE, Relaxed);
        crate::platform_input::set_overlay_focus(false);
        let (should_save, should_save_mirrors) = {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            let m = st.aim_dirty;
            st.reset_inputs();
            let d = st.dirty;
            st.dirty = false;
            st.last_edit = None;
            (d, m)
        };
        if should_save {
            config::save_now();
        }
        drivecam::flush_pending_save(true);
        if should_save_mirrors {
            crate::mirrors::save_now();
        }
        crate::log("overlay: closed Villain-FPV settings menu");
    }
}

#[allow(clippy::too_many_arguments)]
fn step_nav(
    st: &mut MenuState,
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    confirm: bool,
    back: bool,
    prev_tab: bool,
    next_tab: bool,
    now: Instant,
) -> bool {
    if back {
        if st.rgb_open.is_some() {
            st.rgb_open = None;
            st.ensure_selected_visible();
            return false;
        }
        return true;
    }
    if prev_tab {
        st.tab = st.tab.prev();
        st.selected = 0;
        st.scroll = 0;
        st.rgb_open = None;
        st.dragging_row = None;
        return false;
    }
    if next_tab {
        st.tab = st.tab.next();
        st.selected = 0;
        st.scroll = 0;
        st.rgb_open = None;
        st.dragging_row = None;
        return false;
    }
    let count = st.row_count();
    if up && count > 0 {
        st.selected = if st.selected == 0 {
            count - 1
        } else {
            st.selected - 1
        };
        st.ensure_selected_visible();
    }
    if down && count > 0 {
        st.selected = (st.selected + 1) % count;
        st.ensure_selected_visible();
    }
    if left {
        adjust_selected(st, -1, false, now);
    }
    if right {
        adjust_selected(st, 1, false, now);
    }
    if confirm {
        adjust_selected(st, 0, true, now);
    }
    false
}

fn pick_active_mirror(start: AimMirror, dir: i32) -> Option<AimMirror> {
    let live = crate::mirrors::live_status()?;
    let mut cur = start;
    for _ in 0..3 {
        if live.bones[cur.bone_kind() as usize] == crate::mirrors::BoneStatus::Active {
            return Some(cur);
        }
        cur = if dir >= 0 { cur.next() } else { cur.prev() };
    }
    None
}

/// Filters gamepad buttons & left stick while the settings overlay is open. Navigation buttons
/// are consumed; `MENU` (Start) passes through so pausing immediately opens the game Pause Menu.
/// In Mirror Aim Mode, Left Stick smoothly aims the selected mirror (zeroed to the game) while
/// Right Stick passes straight through so you can look at the mirror.
/// `triggers` (left, right) move the camera back/forward while its position is being adjusted.
pub fn filter_pad(
    buttons: u32,
    left_x: f32,
    left_y: f32,
    triggers: (f32, f32),
    now: Instant,
) -> (u32, f32, f32) {
    if !is_open() {
        return (buttons, left_x, left_y);
    }
    const CAPTURED: u32 = pad::UP
        | pad::DOWN
        | pad::LEFT
        | pad::RIGHT
        | pad::A
        | pad::B
        | pad::X
        | pad::Y
        | pad::LB
        | pad::RB
        | pad::LS
        | pad::RS
        | pad::VIEW;

    let mut aim_mode_change: Option<bool> = None;
    let mut save_mirrors = false;

    let close = {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(target) = st.aim {
            if st.aim_wait_pad_release {
                if buttons & (pad::A | pad::B | pad::X) == 0 {
                    st.aim_wait_pad_release = false;
                }
                st.aim_last_pad = Some(now);
                return (buttons & !CAPTURED, 0.0, 0.0);
            }
            let dt = st
                .aim_last_pad
                .map(|p| {
                    now.saturating_duration_since(p)
                        .as_secs_f32()
                        .clamp(0.0, 0.05)
                })
                .unwrap_or(0.016);
            st.aim_last_pad = Some(now);

            // Exit Aim Mode on A or B.
            let exit_a = st.pad_keys[4].step(buttons & pad::A != 0, now, false);
            let exit_b = st.pad_keys[5].step(buttons & pad::B != 0, now, false);
            if exit_a || exit_b {
                st.aim = None;
                st.aim_last_pad = None;
                st.aim_last_kb = None;
                save_mirrors = st.aim_dirty;
                st.aim_dirty = false;
                AIM_MODE.store(AIM_NONE, Relaxed);
                aim_mode_change = Some(false);
                false
            } else if let AimTarget::Mirror(target) = target {
                // Switch active mirror on LB / RB (cycle all 3) or Y (quick Left <-> Right swap).
                let prev_m = st.pad_keys[6].step(buttons & pad::LB != 0, now, false);
                let next_m = st.pad_keys[7].step(buttons & pad::RB != 0, now, false);
                let y_down = buttons & pad::Y != 0;
                let flip_side = y_down && !st.aim_pad_y_held;
                st.aim_pad_y_held = y_down;
                let mut cur = target;
                if flip_side && let Some(m) = pick_active_mirror(cur.flip_side(), 1) {
                    cur = m;
                    st.aim = Some(AimTarget::Mirror(cur));
                } else if prev_m && let Some(m) = pick_active_mirror(cur.prev(), -1) {
                    cur = m;
                    st.aim = Some(AimTarget::Mirror(cur));
                } else if next_m && let Some(m) = pick_active_mirror(cur.next(), 1) {
                    cur = m;
                    st.aim = Some(AimTarget::Mirror(cur));
                }

                // Reset single mirror on X.
                let x_down = buttons & pad::X != 0;
                if x_down && !st.aim_pad_x_held {
                    crate::mirrors::reset_single_mirror(cur.bone_kind());
                    st.aim_dirty = false;
                }
                st.aim_pad_x_held = x_down;

                // Left Stick analog aiming, 18 deg/s at full deflection.
                let dyaw = stick_curve(left_x) * 18.0 * dt;
                let dpitch = -stick_curve(left_y) * 18.0 * dt;
                if dyaw != 0.0 || dpitch != 0.0 {
                    crate::mirrors::nudge_mirror(cur.bone_kind(), dyaw, dpitch);
                    st.aim_dirty = true;
                }

                // D-Pad 0.5-degree precision nudges (vertical inverted to match stick).
                let up = st.pad_keys[0].step(buttons & pad::UP != 0, now, true);
                let down = st.pad_keys[1].step(buttons & pad::DOWN != 0, now, true);
                let left = st.pad_keys[2].step(buttons & pad::LEFT != 0, now, true);
                let right = st.pad_keys[3].step(buttons & pad::RIGHT != 0, now, true);
                let dyaw = 0.5 * f32::from(i8::from(right) - i8::from(left));
                let dpitch = 0.5 * f32::from(i8::from(down) - i8::from(up));
                if dyaw != 0.0 || dpitch != 0.0 {
                    crate::mirrors::nudge_mirror(cur.bone_kind(), dyaw, dpitch);
                    st.aim_dirty = true;
                }
                false
            } else {
                let x_down = buttons & pad::X != 0;
                if x_down && !st.aim_pad_x_held {
                    reset_camera();
                }
                st.aim_pad_x_held = x_down;

                nudge_camera(camera_pad_delta(left_x, left_y, triggers, dt));

                // D-Pad 5 mm precision nudges.
                let up = st.pad_keys[0].step(buttons & pad::UP != 0, now, true);
                let down = st.pad_keys[1].step(buttons & pad::DOWN != 0, now, true);
                let left = st.pad_keys[2].step(buttons & pad::LEFT != 0, now, true);
                let right = st.pad_keys[3].step(buttons & pad::RIGHT != 0, now, true);
                nudge_camera(EyeOffset {
                    side: axis(left, right) * CAMERA_DPAD_STEP_M,
                    up: axis(down, up) * CAMERA_DPAD_STEP_M,
                    fwd: 0.0,
                });
                false
            }
        } else if let Some(target) = st.binding {
            // The combo hold button belongs to the combos, so no other row can take it. Pressing
            // the whole combo binds its other button.
            let ignored = if target == BindTarget::HoldPad {
                0
            } else {
                config::snapshot().manual_hands_off
            };
            if buttons & pad::VIEW != 0 {
                st.end_bind();
                st.swallow_pad_press();
            } else if !target.is_pad() {
                // Keyboard bind in progress: B on gamepad cancels cleanly.
                if st.pad_keys[5].step(buttons & pad::B != 0, now, false) {
                    st.end_bind();
                }
            } else if st.bind_wait_pad_release {
                st.bind_wait_pad_release = buttons & CAPTURED != 0;
            } else if let Some(&btn) = PAD_CHOICES.iter().find(|&&b| buttons & !ignored & b != 0) {
                config::update_live(|c| target.assign(c, btn), true);
                st.end_bind();
                st.swallow_pad_press();
            }
            return (buttons & !CAPTURED, 0.0, 0.0);
        } else {
            let was_aiming = st.aim.is_some();
            let up = st.pad_keys[0].step(buttons & pad::UP != 0, now, true);
            let down = st.pad_keys[1].step(buttons & pad::DOWN != 0, now, true);
            let left = st.pad_keys[2].step(buttons & pad::LEFT != 0, now, true);
            let right = st.pad_keys[3].step(buttons & pad::RIGHT != 0, now, true);
            let confirm = st.pad_keys[4].step(buttons & pad::A != 0, now, false);
            let back = st.pad_keys[5].step(buttons & pad::B != 0, now, false);
            let prev_tab = st.pad_keys[6].step(buttons & pad::LB != 0, now, false);
            let next_tab = st.pad_keys[7].step(buttons & pad::RB != 0, now, false);
            let should_close = step_nav(
                &mut st, up, down, left, right, confirm, back, prev_tab, next_tab, now,
            );
            if !was_aiming && st.aim.is_some() {
                aim_mode_change = Some(true);
            }
            should_close
        }
    };
    if save_mirrors {
        crate::mirrors::save_now();
    }
    if let Some(aiming) = aim_mode_change {
        crate::platform_input::set_aim_mode(aiming);
    }
    if close {
        close_if_open();
    }
    (buttons & !CAPTURED, 0.0, 0.0)
}

/// Filters keyboard state for overlay toggle (`menu_key`), interactive hotkey binding, and
/// navigation (`WASD`, `Q`/`E`, arrows, `Tab`, `Space`/`Enter`, `Backspace`/`Esc`).
/// Returns `(overlay_open, vks_to_strip)`.
pub fn filter_keyboard(held_vks: &[u8], modifier_held: bool, now: Instant) -> (bool, [u8; 16]) {
    let mut strip = [0u8; 16];
    let mut sn = 0usize;
    let mut push = |vk: u8| {
        if vk != 0 && sn < strip.len() {
            strip[sn] = vk;
            sn += 1;
        }
    };

    let has = |vk: u8| !modifier_held && vk != 0 && held_vks.contains(&vk);
    let esc_down = has(VK_ESCAPE);

    // Interactive press-to-bind mode takes priority over toggle & navigation.
    if is_open() {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if st.bind_swallow_vk != 0 {
            if held_vks.contains(&st.bind_swallow_vk) {
                push(st.bind_swallow_vk);
                st.kb_toggle_held = held_vks.contains(&(MENU_VK.load(Relaxed) as u8));
                return (true, strip);
            }
            st.bind_swallow_vk = 0;
        }
        if let Some(target) = st.binding {
            for &vk in held_vks {
                push(vk);
            }
            if !target.is_pad() && st.bind_wait_kb_release {
                let trigger_still_down = held_vks
                    .iter()
                    .any(|&vk| matches!(vk, VK_RETURN | VK_SPACE));
                if !trigger_still_down {
                    st.bind_wait_kb_release = false;
                }
                return (true, strip);
            }
            if esc_down || held_vks.contains(&VK_BACK) || held_vks.contains(&VK_DELETE) {
                let clear_vk = if esc_down {
                    VK_ESCAPE
                } else if held_vks.contains(&VK_BACK) {
                    VK_BACK
                } else {
                    VK_DELETE
                };
                config::update_live(|c| target.set(c, 0), true);
                st.end_bind();
                st.bind_swallow_vk = clear_vk;
                if esc_down {
                    st.kb_keys[5].held = true;
                }
                return (true, strip);
            }
            if !target.is_pad()
                && let Some(&vk) = held_vks.iter().find(|&&vk| is_bindable_vk(vk))
            {
                config::update_live(|c| target.assign(c, u32::from(vk)), true);
                if target == BindTarget::MenuKey {
                    st.kb_toggle_held = true;
                }
                st.end_bind();
                st.bind_swallow_vk = vk;
            }
            return (true, strip);
        }
    }

    let toggle_vk = MENU_VK.load(Relaxed) as u8;
    let toggle_down = has(toggle_vk);

    let toggle_edge = {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        let edge = toggle_down && !st.kb_toggle_held;
        st.kb_toggle_held = toggle_down;
        if !esc_down {
            st.kb_esc_swallow = false;
        }
        edge
    };
    if toggle_down {
        push(toggle_vk);
    }
    if toggle_edge {
        toggle();
    }

    let car_active = !is_open()
        && crate::drivecam::unpaused()
        && !crate::shop::open()
        && crate::mirrors::in_vehicle();
    for (i, key) in [&VISOR_VK, &HAZARDS_VK, &WINDOWS_VK, &FUEL_VK]
        .into_iter()
        .enumerate()
    {
        let vk = key.load(Relaxed) as u8;
        let down = has(vk);
        let edge = {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            down && !std::mem::replace(&mut st.kb_car_held[i], down)
        };
        if down && car_active {
            push(vk);
        }
        if edge && car_active {
            match i {
                0 => {
                    crate::mirrors::toggle_seat_visor();
                }
                1 => crate::mirrors::request_hazards(),
                2 => crate::mirrors::request_windows(),
                _ => crate::fuel::request_fill(),
            }
        }
    }

    if !is_open() {
        let swallow_esc = STATE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .kb_esc_swallow;
        if swallow_esc && esc_down {
            push(VK_ESCAPE);
        }
        return (false, strip);
    }

    for &vk in &[
        b'W', b'A', b'S', b'D', b'Q', b'E', b'R', VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN,
        VK_SPACE, VK_TAB, VK_BACK, VK_DELETE, VK_ESCAPE,
    ] {
        if held_vks.contains(&vk) {
            push(vk);
        }
    }

    let mut aim_mode_change: Option<bool> = None;
    let mut save_mirrors = false;

    let close = {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if st.aim_swallow_vk != 0 {
            if held_vks.contains(&st.aim_swallow_vk) {
                return (true, strip);
            }
            st.aim_swallow_vk = 0;
        }
        if let Some(target) = st.aim {
            if st.aim_wait_kb_release {
                if !held_vks
                    .iter()
                    .any(|&vk| matches!(vk, VK_RETURN | VK_SPACE | VK_ESCAPE))
                {
                    st.aim_wait_kb_release = false;
                    st.kb_keys[4].reset();
                    st.kb_keys[5].reset();
                }
                st.aim_last_kb = Some(now);
                false
            } else {
                let dt = st
                    .aim_last_kb
                    .map(|p| {
                        now.saturating_duration_since(p)
                            .as_secs_f32()
                            .clamp(0.0, 0.05)
                    })
                    .unwrap_or(0.016);
                st.aim_last_kb = Some(now);

                let confirm_exit = st.kb_keys[4].step(has(VK_RETURN) || has(VK_SPACE), now, false);
                let esc_exit = st.kb_keys[5].step(esc_down, now, false);
                let exit_key = if confirm_exit {
                    if has(VK_RETURN) {
                        Some(VK_RETURN)
                    } else {
                        Some(VK_SPACE)
                    }
                } else if esc_exit {
                    Some(VK_ESCAPE)
                } else {
                    None
                };
                if let Some(ek) = exit_key {
                    st.aim = None;
                    st.aim_last_kb = None;
                    st.aim_last_pad = None;
                    st.aim_swallow_vk = ek;
                    st.aim_kb_reset_held = false;
                    st.kb_keys[4].held = true;
                    st.kb_keys[5].held = true;
                    save_mirrors = st.aim_dirty;
                    st.aim_dirty = false;
                    AIM_MODE.store(AIM_NONE, Relaxed);
                    aim_mode_change = Some(false);
                } else if let AimTarget::Mirror(target) = target {
                    let mut cur = target;
                    let r_down = has(b'R');
                    let flip_side = r_down && !st.aim_kb_r_held;
                    st.aim_kb_r_held = r_down;
                    let prev_m = st.kb_keys[6].step(has(b'Q'), now, false);
                    let next_m = st.kb_keys[7].step(has(b'E') || has(VK_TAB), now, false);
                    if flip_side && let Some(m) = pick_active_mirror(cur.flip_side(), 1) {
                        cur = m;
                        st.aim = Some(AimTarget::Mirror(cur));
                    } else if prev_m && let Some(m) = pick_active_mirror(cur.prev(), -1) {
                        cur = m;
                        st.aim = Some(AimTarget::Mirror(cur));
                    } else if next_m && let Some(m) = pick_active_mirror(cur.next(), 1) {
                        cur = m;
                        st.aim = Some(AimTarget::Mirror(cur));
                    }

                    let reset_down = has(VK_BACK) || has(VK_DELETE);
                    if reset_down && !st.aim_kb_reset_held {
                        crate::mirrors::reset_single_mirror(cur.bone_kind());
                        st.aim_dirty = false;
                    }
                    st.aim_kb_reset_held = reset_down;

                    let vx = f32::from(
                        i8::from(has(b'D') || has(VK_RIGHT)) - i8::from(has(b'A') || has(VK_LEFT)),
                    );
                    let vy = f32::from(
                        i8::from(has(b'S') || has(VK_DOWN)) - i8::from(has(b'W') || has(VK_UP)),
                    );
                    if vx != 0.0 || vy != 0.0 {
                        const KB_AIM_DEG_PER_SEC: f32 = 16.0;
                        crate::mirrors::nudge_mirror(
                            cur.bone_kind(),
                            vx * KB_AIM_DEG_PER_SEC * dt,
                            vy * KB_AIM_DEG_PER_SEC * dt,
                        );
                        st.aim_dirty = true;
                    }
                } else {
                    let reset_down = has(VK_BACK) || has(VK_DELETE);
                    if reset_down && !st.aim_kb_reset_held {
                        reset_camera();
                    }
                    st.aim_kb_reset_held = reset_down;
                    nudge_camera(camera_key_delta(has, dt));
                }
                false
            }
        } else {
            let was_aiming = st.aim.is_some();
            let up = st.kb_keys[0].step(has(b'W') || has(VK_UP), now, true);
            let down = st.kb_keys[1].step(has(b'S') || has(VK_DOWN), now, true);
            let left = st.kb_keys[2].step(has(b'A') || has(VK_LEFT), now, true);
            let right = st.kb_keys[3].step(has(b'D') || has(VK_RIGHT), now, true);
            let confirm = st.kb_keys[4].step(has(VK_RETURN) || has(VK_SPACE), now, false);
            let back = st.kb_keys[5].step(has(VK_BACK) || esc_down, now, false);
            let prev_tab = st.kb_keys[6].step(has(b'Q'), now, false);
            let next_tab = st.kb_keys[7].step(has(b'E') || has(VK_TAB), now, false);
            let should_close = step_nav(
                &mut st, up, down, left, right, confirm, back, prev_tab, next_tab, now,
            );
            if !was_aiming && st.aim.is_some() {
                aim_mode_change = Some(true);
            }
            if should_close && esc_down {
                st.kb_esc_swallow = true;
            }
            should_close
        }
    };
    if save_mirrors {
        crate::mirrors::save_now();
    }
    if let Some(aiming) = aim_mode_change {
        crate::platform_input::set_aim_mode(aiming);
    }
    if close {
        close_if_open();
    }
    (true, strip)
}

// ---- Editing logic -----------------------------------------------------------

fn color_row_kind(st: &MenuState, row: usize) -> ColorRow {
    if let Some(open_zone) = st.rgb_open {
        let zi = open_zone as usize;
        if row <= zi {
            ColorRow::Zone(COLOR_ZONES[row])
        } else if row <= zi + 3 {
            ColorRow::Rgb(open_zone, (row - zi - 1) as u8)
        } else {
            let rem = row - 3;
            if rem < COLOR_ZONES.len() {
                ColorRow::Zone(COLOR_ZONES[rem])
            } else {
                ColorRow::ResetAll
            }
        }
    } else if row < COLOR_ZONES.len() {
        ColorRow::Zone(COLOR_ZONES[row])
    } else {
        ColorRow::ResetAll
    }
}

#[derive(Clone, Copy)]
enum ColorRow {
    Zone(ColorZone),
    Rgb(ColorZone, u8),
    ResetAll,
}

fn find_preset_index(rgb: Option<[u8; 3]>) -> Option<usize> {
    COLOR_PRESETS.iter().position(|p| p.rgb == rgb)
}

fn cycle_preset(cur: Option<[u8; 3]>, dir: i32) -> Option<[u8; 3]> {
    let n = COLOR_PRESETS.len() as isize;
    let idx = match find_preset_index(cur) {
        Some(i) => (i as isize + dir as isize).rem_euclid(n) as usize,
        None => {
            if dir >= 0 {
                1
            } else {
                COLOR_PRESETS.len() - 1
            }
        }
    };
    COLOR_PRESETS[idx].rgb
}

fn adjust_fov(cur: f32, dir: i32) -> f32 {
    if cur <= 0.0 {
        if dir > 0 {
            80.0
        } else if dir < 0 {
            130.0
        } else {
            0.0
        }
    } else {
        let next = cur + dir as f32;
        if next < 60.0 || next > 130.0 {
            0.0
        } else {
            next
        }
    }
}

/// True when `(st.tab, row)` is a draggable slider row.
fn is_slider_row(st: &MenuState, row: usize) -> bool {
    match st.tab {
        Tab::Hud => matches!(row, 2 | 3 | 4 | 5 | 10),
        Tab::Colors => matches!(color_row_kind(st, row), ColorRow::Rgb(_, _)),
        Tab::Shifting => matches!(row, 5 | 7 | 9 | 11),
        Tab::CamFov => matches!(row, 5 | 6 | 9 | 12 | 14 | 15 | 17..=20),
        Tab::Seats => matches!(row, 2 | 3 | 6..=15),
        Tab::Mirrors => row == 2 && crate::mirrors::live_status().is_some(),
        Tab::Controls => false,
    }
}

/// Directly sets a slider row from a normalized `0.0..=1.0` mouse drag position.
/// Returns `true` if `(st.tab, row)` is a slider row and was updated.
fn set_slider_frac(st: &mut MenuState, row: usize, frac: f32, now: Instant) -> bool {
    let f = frac.clamp(0.0, 1.0);
    let mut cfg_dirty = false;
    let mut handled = true;

    match st.tab {
        Tab::Hud => match row {
            2 => {
                let v = ((0.5 + f * 2.0) * 20.0).round() / 20.0;
                config::update_live(|c| c.speedometer_scale = v.clamp(0.5, 2.5), false);
                cfg_dirty = true;
            }
            3 => {
                let v = ((0.1 + f * 0.9) * 20.0).round() / 20.0;
                config::update_live(|c| c.speedometer_opacity = v.clamp(0.1, 1.0), false);
                cfg_dirty = true;
            }
            4 => {
                let v = (f * 100.0).round().clamp(0.0, 100.0);
                config::update_live(|c| c.speedometer_x = v, false);
                cfg_dirty = true;
            }
            5 => {
                let v = (f * 100.0).round().clamp(0.0, 100.0);
                config::update_live(|c| c.speedometer_y = v, false);
                cfg_dirty = true;
            }
            10 => {
                let v = ((80.0 + f * 920.0) / 10.0).round() * 10.0;
                config::update_live(|c| c.hdr_paper_white_nits = v.clamp(80.0, 1000.0), false);
                cfg_dirty = true;
            }
            _ => handled = false,
        },

        Tab::Colors => match color_row_kind(st, row) {
            ColorRow::Rgb(zone, ch) => {
                let v = (f * 255.0).round().clamp(0.0, 255.0) as u8;
                config::update_live(
                    |c| {
                        let mut rgb = zone
                            .get(&c.dial_colors)
                            .unwrap_or_else(|| zone.fallback_rgb());
                        rgb[ch as usize] = v;
                        zone.set(&mut c.dial_colors, Some(rgb));
                    },
                    false,
                );
                cfg_dirty = true;
            }
            _ => handled = false,
        },

        Tab::Shifting => match row {
            5 => {
                let v = ((0.2 + f * 1.8) * 20.0).round() / 20.0;
                config::update_live(|c| c.manual_creep_strength = v.clamp(0.2, 2.0), false);
                cfg_dirty = true;
            }
            7 => {
                let v = (((20.0 + f * 480.0) / 10.0).round() * 10.0).clamp(20.0, 500.0) as u32;
                config::update_live(|c| c.manual_shift_throttle_cut_ms = v, false);
                cfg_dirty = true;
            }
            9 => {
                let v = if f < 0.03 {
                    0.0
                } else {
                    (((1.0 + f) * 20.0).round() / 20.0).clamp(1.0, 2.0)
                };
                config::update_live(|c| c.manual_over_rev_limit = v, false);
                cfg_dirty = true;
            }
            11 => {
                let v = (((0.1 + f * 4.9) * 10.0).round() / 10.0).clamp(0.1, 5.0);
                config::update_live(|c| c.manual_engine_damage_scale = v, false);
                cfg_dirty = true;
            }
            _ => handled = false,
        },

        Tab::CamFov => match row {
            5 => {
                let v = (((-4.0 + f * 6.0) * 10.0).round() / 10.0).clamp(-4.0, 2.0);
                config::update_live(|c| c.fp_vehicle_exposure_ev = v, false);
                cfg_dirty = true;
            }
            6 => {
                let v = (((-4.0 + f * 6.0) * 10.0).round() / 10.0).clamp(-4.0, 2.0);
                config::update_live(|c| c.fp_vehicle_speed_exposure_ev = v, false);
                cfg_dirty = true;
            }
            9 => {
                let v = ((f * 20.0).round() / 20.0).clamp(0.0, 1.0);
                drivecam::update_config(
                    |d| d.motion_scale = v,
                    &[("motion_scale", format!("{v:.2}"))],
                );
            }
            12 => {
                let v = (((f * 3.0) * 10.0).round() / 10.0).clamp(0.0, 3.0);
                drivecam::update_config(
                    |d| d.shift_jolt_scale = v,
                    &[("shift_jolt_scale", format!("{v:.2}"))],
                );
            }
            14 => {
                let v = (((f * 15.0) * 2.0).round() / 2.0).clamp(0.0, 15.0);
                drivecam::update_config(
                    |d| d.speed_fov_deg = v,
                    &[("speed_fov_deg", format!("{v:.1}"))],
                );
            }
            15 => {
                let v = (((f * 2.0) * 10.0).round() / 10.0).clamp(0.0, 2.0);
                drivecam::update_config(
                    |d| d.brake_fov_scale = v,
                    &[("brake_fov_scale", format!("{v:.2}"))],
                );
            }
            17..=20 => {
                let v = if f < 0.03 {
                    0.0
                } else {
                    (60.0 + f * 70.0).round().clamp(60.0, 130.0)
                };
                config::update_live(
                    |c| match row {
                        17 => c.third_person_foot = v,
                        18 => c.third_person_vehicle = v,
                        19 => c.first_person_foot = v,
                        _ => c.first_person_vehicle = v,
                    },
                    false,
                );
                cfg_dirty = true;
            }
            _ => handled = false,
        },

        Tab::Seats => {
            if row == 2 {
                let v = (((f * 3.0) * 10.0).round() / 10.0).clamp(0.0, 3.0);
                config::update_live(|c| c.traffic_density = v, false);
                cfg_dirty = true;
            } else if row == 3 {
                let v = (((f * 3.0) * 10.0).round() / 10.0).clamp(0.0, 3.0);
                config::update_live(|c| c.parked_density = v, false);
                cfg_dirty = true;
            } else if (6..16).contains(&row) {
                let ci = row - 6;
                let v = (((-0.25 + f * 0.50) * 200.0).round() / 200.0).clamp(-0.25, 0.25);
                let key = match ci {
                    0 => "car_eye_up_m",
                    1 => "car_eye_fwd_m",
                    2 => "bike_eye_up_m",
                    3 => "bike_eye_fwd_m",
                    4 => "quad_eye_up_m",
                    5 => "quad_eye_fwd_m",
                    6 => "boat_eye_up_m",
                    7 => "boat_eye_fwd_m",
                    8 => "aircraft_eye_up_m",
                    _ => "aircraft_eye_fwd_m",
                };
                drivecam::update_config(
                    |d| match ci {
                        0 => d.car_eye_up_m = v,
                        1 => d.car_eye_fwd_m = v,
                        2 => d.bike_eye_up_m = v,
                        3 => d.bike_eye_fwd_m = v,
                        4 => d.quad_eye_up_m = v,
                        5 => d.quad_eye_fwd_m = v,
                        6 => d.boat_eye_up_m = v,
                        7 => d.boat_eye_fwd_m = v,
                        8 => d.aircraft_eye_up_m = v,
                        _ => d.aircraft_eye_fwd_m = v,
                    },
                    &[(key, format!("{v:.3}"))],
                );
            } else {
                handled = false;
            }
        }

        Tab::Mirrors => {
            if crate::mirrors::live_status().is_some() && row == 2 {
                let max = crate::mirrors::MAX_VISOR_ANGLE_DEG;
                let v = (((-max + f * (2.0 * max)) / 5.0).round() * 5.0).clamp(-max, max);
                crate::mirrors::update_current(|m| m.visor_angle_deg = v);
            } else {
                handled = false;
            }
        }

        Tab::Controls => handled = false,
    }

    if cfg_dirty {
        st.dirty = true;
        st.last_edit = Some(now);
    }
    handled
}

fn adjust_selected(st: &mut MenuState, dir: i32, confirm: bool, now: Instant) {
    let step_dir = if confirm && dir == 0 { 1 } else { dir };
    let mut cfg_dirty = false;

    match st.tab {
        Tab::Hud => match st.selected {
            0 => {
                config::update_live(
                    |c| {
                        c.speedometer_layout = if step_dir >= 0 {
                            c.speedometer_layout.next_cycle()
                        } else {
                            c.speedometer_layout.prev_cycle()
                        };
                    },
                    false,
                );
                cfg_dirty = true;
            }
            1 => {
                config::update_live(
                    |c| {
                        c.speedometer = if step_dir >= 0 {
                            c.speedometer.next_cycle()
                        } else {
                            c.speedometer.prev_cycle()
                        };
                    },
                    false,
                );
                cfg_dirty = true;
            }
            2 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.speedometer_scale =
                            ((c.speedometer_scale + dir as f32 * 0.05) * 20.0).round() / 20.0;
                        c.speedometer_scale = c.speedometer_scale.clamp(0.5, 2.5);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            3 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.speedometer_opacity =
                            ((c.speedometer_opacity + dir as f32 * 0.05) * 20.0).round() / 20.0;
                        c.speedometer_opacity = c.speedometer_opacity.clamp(0.1, 1.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            4 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.speedometer_x = (c.speedometer_x + dir as f32).round().clamp(0.0, 100.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            5 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.speedometer_y = (c.speedometer_y + dir as f32).round().clamp(0.0, 100.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            6 => {
                config::update_live(|c| c.speedometer_demo = !c.speedometer_demo, false);
                cfg_dirty = true;
            }
            7 => {
                config::update_live(|c| c.speedometer_odometer = !c.speedometer_odometer, false);
                cfg_dirty = true;
            }
            8 => {
                config::update_live(
                    |c| {
                        c.speedometer_odometer_per_vehicle = !c.speedometer_odometer_per_vehicle;
                    },
                    false,
                );
                cfg_dirty = true;
            }
            9 if config::snapshot().speedometer_odometer_per_vehicle => {
                config::update_live(
                    |c| c.speedometer_odometer_realism = !c.speedometer_odometer_realism,
                    false,
                );
                cfg_dirty = true;
            }
            10 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.hdr_paper_white_nits =
                            (c.hdr_paper_white_nits + dir as f32 * 10.0).clamp(80.0, 1000.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            11 if confirm => {
                let def = Config::default();
                config::update_live(
                    |c| {
                        c.speedometer = def.speedometer;
                        c.speedometer_layout = def.speedometer_layout;
                        c.speedometer_scale = def.speedometer_scale;
                        c.speedometer_opacity = def.speedometer_opacity;
                        c.speedometer_x = def.speedometer_x;
                        c.speedometer_y = def.speedometer_y;
                        c.speedometer_demo = def.speedometer_demo;
                        c.speedometer_odometer = def.speedometer_odometer;
                        c.speedometer_odometer_per_vehicle = def.speedometer_odometer_per_vehicle;
                        c.speedometer_odometer_realism = def.speedometer_odometer_realism;
                        c.hdr_paper_white_nits = def.hdr_paper_white_nits;
                    },
                    true,
                );
            }
            _ => {}
        },

        Tab::Colors => match color_row_kind(st, st.selected) {
            ColorRow::Zone(zone) => {
                if confirm {
                    st.rgb_open = if st.rgb_open == Some(zone) {
                        None
                    } else {
                        Some(zone)
                    };
                    st.ensure_selected_visible();
                } else if dir != 0 {
                    config::update_live(
                        |c| {
                            let cur = zone.get(&c.dial_colors);
                            let next = cycle_preset(cur, dir);
                            zone.set(&mut c.dial_colors, next);
                        },
                        false,
                    );
                    cfg_dirty = true;
                }
            }
            ColorRow::Rgb(zone, ch) if dir != 0 => {
                config::update_live(
                    |c| {
                        let mut rgb = zone
                            .get(&c.dial_colors)
                            .unwrap_or_else(|| zone.fallback_rgb());
                        let v = (i32::from(rgb[ch as usize]) + dir * 5).clamp(0, 255) as u8;
                        rgb[ch as usize] = v;
                        zone.set(&mut c.dial_colors, Some(rgb));
                    },
                    false,
                );
                cfg_dirty = true;
            }
            ColorRow::ResetAll if confirm => {
                st.rgb_open = None;
                config::update_live(|c| c.dial_colors = DialColors::default(), true);
                st.ensure_selected_visible();
            }
            _ => {}
        },

        Tab::Shifting => match st.selected {
            0 => {
                config::update_live(|c| c.manual_enabled = !c.manual_enabled, false);
                cfg_dirty = true;
            }
            1 => {
                manual_gearbox::set_manual(!manual_gearbox::is_manual());
            }
            2 => {
                config::update_live(|c| c.manual_start_on = !c.manual_start_on, false);
                cfg_dirty = true;
            }
            3 => {
                config::update_live(
                    |c| {
                        c.manual_input = match (c.manual_input, step_dir >= 0) {
                            (InputMode::Auto, true) | (InputMode::Keyboard, false) => {
                                InputMode::Gamepad
                            }
                            (InputMode::Gamepad, true) | (InputMode::Auto, false) => {
                                InputMode::Keyboard
                            }
                            (InputMode::Keyboard, true) | (InputMode::Gamepad, false) => {
                                InputMode::Auto
                            }
                        };
                    },
                    false,
                );
                cfg_dirty = true;
            }
            4 => {
                config::update_live(|c| c.manual_idle_creep = !c.manual_idle_creep, false);
                cfg_dirty = true;
            }
            5 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.manual_creep_strength =
                            ((c.manual_creep_strength + dir as f32 * 0.05) * 20.0).round() / 20.0;
                        c.manual_creep_strength = c.manual_creep_strength.clamp(0.2, 2.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            6 => {
                config::update_live(
                    |c| c.manual_shift_throttle_cut = !c.manual_shift_throttle_cut,
                    false,
                );
                cfg_dirty = true;
            }
            7 if dir != 0 => {
                config::update_live(
                    |c| {
                        let next =
                            (c.manual_shift_throttle_cut_ms as i32 + dir * 10).clamp(20, 500);
                        c.manual_shift_throttle_cut_ms = next as u32;
                    },
                    false,
                );
                cfg_dirty = true;
            }
            8 => {
                config::update_live(
                    |c| c.manual_auto_clutch_when_armed = !c.manual_auto_clutch_when_armed,
                    false,
                );
                cfg_dirty = true;
            }
            9 if dir != 0 || confirm => {
                config::update_live(
                    |c| {
                        if c.manual_over_rev_limit <= 0.0 {
                            c.manual_over_rev_limit = if step_dir > 0 { 1.0 } else { 2.0 };
                        } else {
                            let next = ((c.manual_over_rev_limit + step_dir as f32 * 0.05) * 20.0)
                                .round()
                                / 20.0;
                            if !(1.0..=2.0).contains(&next) {
                                c.manual_over_rev_limit = 0.0;
                            } else {
                                c.manual_over_rev_limit = next;
                            }
                        }
                    },
                    false,
                );
                cfg_dirty = true;
            }
            10 => {
                config::update_live(|c| c.manual_engine_damage = !c.manual_engine_damage, false);
                cfg_dirty = true;
            }
            11 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.manual_engine_damage_scale =
                            ((c.manual_engine_damage_scale + dir as f32 * 0.1) * 10.0).round()
                                / 10.0;
                        c.manual_engine_damage_scale = c.manual_engine_damage_scale.clamp(0.1, 5.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            12 => {
                config::update_live(|c| c.manual_stall_engine = !c.manual_stall_engine, false);
                cfg_dirty = true;
            }
            13 => {
                config::update_live(
                    |c| c.manual_brake_reverses = !c.manual_brake_reverses,
                    false,
                );
                cfg_dirty = true;
            }
            _ => {}
        },

        Tab::CamFov => match st.selected {
            0 => {
                config::update_live(|c| c.first_person = !c.first_person, false);
                cfg_dirty = true;
            }
            1 => {
                config::update_live(
                    |c| c.first_person_driving_only = !c.first_person_driving_only,
                    false,
                );
                cfg_dirty = true;
            }
            2 => {
                config::update_live(|c| c.phone_focus = !c.phone_focus, false);
                cfg_dirty = true;
            }
            3 => {
                config::update_live(|c| c.fov_lod_fix = !c.fov_lod_fix, false);
                cfg_dirty = true;
            }
            4 => {
                config::update_live(
                    |c| c.vehicle_entry_forward = !c.vehicle_entry_forward,
                    false,
                );
                cfg_dirty = true;
            }
            5 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.fp_vehicle_exposure_ev =
                            ((c.fp_vehicle_exposure_ev + dir as f32 * 0.1) * 10.0).round() / 10.0;
                        c.fp_vehicle_exposure_ev = c.fp_vehicle_exposure_ev.clamp(-4.0, 2.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            6 if dir != 0 => {
                config::update_live(
                    |c| {
                        c.fp_vehicle_speed_exposure_ev =
                            ((c.fp_vehicle_speed_exposure_ev + dir as f32 * 0.1) * 10.0).round()
                                / 10.0;
                        c.fp_vehicle_speed_exposure_ev =
                            c.fp_vehicle_speed_exposure_ev.clamp(-4.0, 2.0);
                    },
                    false,
                );
                cfg_dirty = true;
            }
            7 => {
                config::update_live(|c| c.drivecam_enabled = !c.drivecam_enabled, false);
                cfg_dirty = true;
            }
            8 => {
                let cur = drivecam::config_snapshot();
                let next = !cur.drivecam_active;
                drivecam::update_config(
                    |d| d.drivecam_active = next,
                    &[("drivecam_active", next.to_string())],
                );
            }
            9 if dir != 0 => {
                let cur = drivecam::config_snapshot();
                let next = (((cur.motion_scale + dir as f32 * 0.05) * 20.0).round() / 20.0)
                    .clamp(0.0, 1.0);
                drivecam::update_config(
                    |d| d.motion_scale = next,
                    &[("motion_scale", format!("{next:.2}"))],
                );
            }
            10 => {
                let cur = drivecam::config_snapshot();
                let next = !cur.vertical_look_enabled;
                drivecam::update_config(
                    |d| d.vertical_look_enabled = next,
                    &[("vertical_look_enabled", next.to_string())],
                );
            }
            11 => {
                let cur = drivecam::config_snapshot();
                let next = !cur.shift_jolt_enabled;
                drivecam::update_config(
                    |d| d.shift_jolt_enabled = next,
                    &[("shift_jolt_enabled", next.to_string())],
                );
            }
            12 if dir != 0 => {
                let cur = drivecam::config_snapshot();
                let next = (((cur.shift_jolt_scale + dir as f32 * 0.1) * 10.0).round() / 10.0)
                    .clamp(0.0, 3.0);
                drivecam::update_config(
                    |d| d.shift_jolt_scale = next,
                    &[("shift_jolt_scale", format!("{next:.2}"))],
                );
            }
            13 => {
                let cur = drivecam::config_snapshot();
                let next = !cur.speed_fov_enabled;
                drivecam::update_config(
                    |d| d.speed_fov_enabled = next,
                    &[("speed_fov_enabled", next.to_string())],
                );
            }
            14 if dir != 0 => {
                let cur = drivecam::config_snapshot();
                let next =
                    (((cur.speed_fov_deg + dir as f32 * 0.5) * 2.0).round() / 2.0).clamp(0.0, 15.0);
                drivecam::update_config(
                    |d| d.speed_fov_deg = next,
                    &[("speed_fov_deg", format!("{next:.1}"))],
                );
            }
            15 if dir != 0 => {
                let cur = drivecam::config_snapshot();
                let next = (((cur.brake_fov_scale + dir as f32 * 0.1) * 10.0).round() / 10.0)
                    .clamp(0.0, 2.0);
                drivecam::update_config(
                    |d| d.brake_fov_scale = next,
                    &[("brake_fov_scale", format!("{next:.2}"))],
                );
            }
            16 => {
                config::update_live(|c| c.fov_enabled = !c.fov_enabled, false);
                cfg_dirty = true;
            }
            17 if dir != 0 || confirm => {
                config::update_live(
                    |c| c.third_person_foot = adjust_fov(c.third_person_foot, step_dir),
                    false,
                );
                cfg_dirty = true;
            }
            18 if dir != 0 || confirm => {
                config::update_live(
                    |c| c.third_person_vehicle = adjust_fov(c.third_person_vehicle, step_dir),
                    false,
                );
                cfg_dirty = true;
            }
            19 if dir != 0 || confirm => {
                config::update_live(
                    |c| c.first_person_foot = adjust_fov(c.first_person_foot, step_dir),
                    false,
                );
                cfg_dirty = true;
            }
            20 if dir != 0 || confirm => {
                config::update_live(
                    |c| c.first_person_vehicle = adjust_fov(c.first_person_vehicle, step_dir),
                    false,
                );
                cfg_dirty = true;
            }
            _ => {}
        },

        Tab::Seats => {
            if st.selected == 0 {
                if confirm {
                    crate::fov::queue_repair_vehicle();
                }
            } else if st.selected == 1 {
                if confirm {
                    crate::fuel::request_fill();
                }
            } else if st.selected == 17 {
                if confirm {
                    crate::mirrors::request_hazards();
                }
            } else if st.selected == 18 {
                if confirm {
                    crate::mirrors::request_windows();
                }
            } else if st.selected == 2 && dir != 0 {
                config::update_live(
                    |c| {
                        c.traffic_density =
                            (((c.traffic_density + dir as f32 * 0.1) * 10.0).round() / 10.0)
                                .clamp(0.0, 3.0);
                    },
                    false,
                );
                cfg_dirty = true;
            } else if st.selected == 3 && dir != 0 {
                config::update_live(
                    |c| {
                        c.parked_density = (((c.parked_density + dir as f32 * 0.1) * 10.0).round()
                            / 10.0)
                            .clamp(0.0, 3.0);
                    },
                    false,
                );
                cfg_dirty = true;
            } else if st.selected == 4 {
                if confirm
                    && let Some((cls, hash)) = drivecam::current_vehicle_seat()
                    && hash != 0
                {
                    if drivecam::saved_vehicle_eye(hash).is_some() {
                        drivecam::use_vehicle_eye(cls, hash, true);
                    }
                    st.begin_aim(AimTarget::Camera, now);
                }
            } else if st.selected == 5 {
                if (confirm || dir != 0)
                    && let Some((cls, hash)) = drivecam::current_vehicle_seat()
                    && hash != 0
                {
                    let own = drivecam::vehicle_eye_override(hash).is_some();
                    drivecam::use_vehicle_eye(cls, hash, !own);
                }
            } else if st.selected == 16 {
                if confirm {
                    let def = DriveCamConfig::default();
                    let pairs = [
                        ("car_eye_up_m", format!("{:.3}", def.car_eye_up_m)),
                        ("car_eye_fwd_m", format!("{:.3}", def.car_eye_fwd_m)),
                        ("bike_eye_up_m", format!("{:.3}", def.bike_eye_up_m)),
                        ("bike_eye_fwd_m", format!("{:.3}", def.bike_eye_fwd_m)),
                        ("quad_eye_up_m", format!("{:.3}", def.quad_eye_up_m)),
                        ("quad_eye_fwd_m", format!("{:.3}", def.quad_eye_fwd_m)),
                        ("boat_eye_up_m", format!("{:.3}", def.boat_eye_up_m)),
                        ("boat_eye_fwd_m", format!("{:.3}", def.boat_eye_fwd_m)),
                        ("aircraft_eye_up_m", format!("{:.3}", def.aircraft_eye_up_m)),
                        (
                            "aircraft_eye_fwd_m",
                            format!("{:.3}", def.aircraft_eye_fwd_m),
                        ),
                    ];
                    drivecam::update_config(
                        |d| {
                            d.car_eye_up_m = def.car_eye_up_m;
                            d.car_eye_fwd_m = def.car_eye_fwd_m;
                            d.bike_eye_up_m = def.bike_eye_up_m;
                            d.bike_eye_fwd_m = def.bike_eye_fwd_m;
                            d.quad_eye_up_m = def.quad_eye_up_m;
                            d.quad_eye_fwd_m = def.quad_eye_fwd_m;
                            d.boat_eye_up_m = def.boat_eye_up_m;
                            d.boat_eye_fwd_m = def.boat_eye_fwd_m;
                            d.aircraft_eye_up_m = def.aircraft_eye_up_m;
                            d.aircraft_eye_fwd_m = def.aircraft_eye_fwd_m;
                        },
                        &pairs,
                    );
                }
            } else if (6..16).contains(&st.selected) && dir != 0 {
                let ci = st.selected - 6;
                let delta = dir as f32 * 0.005;
                let step = |v: f32| (((v + delta) * 200.0).round() / 200.0).clamp(-0.25, 0.25);
                let cur = drivecam::config_snapshot();
                let (key, next) = match ci {
                    0 => ("car_eye_up_m", step(cur.car_eye_up_m)),
                    1 => ("car_eye_fwd_m", step(cur.car_eye_fwd_m)),
                    2 => ("bike_eye_up_m", step(cur.bike_eye_up_m)),
                    3 => ("bike_eye_fwd_m", step(cur.bike_eye_fwd_m)),
                    4 => ("quad_eye_up_m", step(cur.quad_eye_up_m)),
                    5 => ("quad_eye_fwd_m", step(cur.quad_eye_fwd_m)),
                    6 => ("boat_eye_up_m", step(cur.boat_eye_up_m)),
                    7 => ("boat_eye_fwd_m", step(cur.boat_eye_fwd_m)),
                    8 => ("aircraft_eye_up_m", step(cur.aircraft_eye_up_m)),
                    _ => ("aircraft_eye_fwd_m", step(cur.aircraft_eye_fwd_m)),
                };
                drivecam::update_config(
                    |d| match ci {
                        0 => d.car_eye_up_m = next,
                        1 => d.car_eye_fwd_m = next,
                        2 => d.bike_eye_up_m = next,
                        3 => d.bike_eye_fwd_m = next,
                        4 => d.quad_eye_up_m = next,
                        5 => d.quad_eye_fwd_m = next,
                        6 => d.boat_eye_up_m = next,
                        7 => d.boat_eye_fwd_m = next,
                        8 => d.aircraft_eye_up_m = next,
                        _ => d.aircraft_eye_fwd_m = next,
                    },
                    &[(key, format!("{next:.3}"))],
                );
            }
        }

        Tab::Mirrors => match st.selected {
            0 => {
                if confirm || dir != 0 {
                    crate::mirrors::toggle_driver_visor();
                }
            }
            1 => {
                if confirm || dir != 0 {
                    crate::mirrors::toggle_passenger_visor();
                }
            }
            2 if dir != 0 => {
                crate::mirrors::update_current(|m| {
                    let max = crate::mirrors::MAX_VISOR_ANGLE_DEG;
                    m.visor_angle_deg = (m.visor_angle_deg + dir as f32 * 5.0).clamp(-max, max);
                });
            }
            3..=5 if confirm => {
                let target = match st.selected {
                    3 => AimMirror::Left,
                    4 => AimMirror::Right,
                    _ => AimMirror::Rear,
                };
                if let Some(live) = crate::mirrors::live_status()
                    && live.bones[target.bone_kind() as usize] == crate::mirrors::BoneStatus::Active
                {
                    st.begin_aim(AimTarget::Mirror(target), now);
                }
            }
            6 if confirm => {
                crate::mirrors::reset_current();
            }
            _ => {}
        },

        Tab::Controls => match BindTarget::ALL.get(st.selected) {
            Some(&target) if confirm && (dir == 0 || !target.is_pad()) => st.begin_bind(target),
            Some(&target) if dir != 0 && target.is_pad() => {
                config::update_live(|c| target.cycle(c, dir), false);
                cfg_dirty = true;
            }
            None if confirm => {
                let def = Config::default();
                config::update_live(
                    |c| {
                        for target in BindTarget::ALL {
                            target.set(c, target.get(&def));
                        }
                    },
                    true,
                );
            }
            _ => {}
        },
    }

    if cfg_dirty {
        st.dirty = true;
        st.last_edit = Some(now);
    }
}

// ---- Rendering & Mouse Hit-Testing -------------------------------------------

fn in_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

fn draw_text(ov: &Overlay, x: f32, y: f32, text: &str, scale: f32, rgba: [f32; 4], align: i32) {
    unsafe {
        (ov.text)(
            ov.ctx,
            x,
            y,
            Utf8::new(text),
            scale,
            rgba[0],
            rgba[1],
            rgba[2],
            rgba[3],
            align,
        );
    }
}

fn draw_rect(ov: &Overlay, x: f32, y: f32, w: f32, h: f32, rgba: [f32; 4], r: f32) {
    unsafe { (ov.rect)(ov.ctx, x, y, w, h, rgba[0], rgba[1], rgba[2], rgba[3], r) };
}

#[allow(clippy::too_many_arguments)]
fn draw_outline(ov: &Overlay, x: f32, y: f32, w: f32, h: f32, rgba: [f32; 4], r: f32, t: f32) {
    unsafe { (ov.outline)(ov.ctx, x, y, w, h, rgba[0], rgba[1], rgba[2], rgba[3], r, t) };
}

struct RowRender {
    label: String,
    value: String,
    swatch: Option<[u8; 3]>,
    bar: Option<(f32, [f32; 4])>,
    highlight: bool,
}

fn fmt_on_off(b: bool) -> String {
    if b { "ON" } else { "OFF" }.to_owned()
}

fn fmt_fov(v: f32) -> String {
    if v <= 0.0 {
        "Default".to_owned()
    } else {
        format!("{v:.0} deg")
    }
}

fn fmt_m(v: f32) -> String {
    format!("{v:+.3} m")
}

/// The fill button, named after what the current vehicle runs on.
fn fuel_row(in_vehicle: bool) -> RowRender {
    let tank = crate::fuel::current();
    let filled = crate::fuel::filled_recently();
    let electric = tank.is_some_and(|t| t.electric);
    RowRender {
        label: if electric {
            "Charge Battery".into()
        } else {
            "Fill Fuel".into()
        },
        value: match tank {
            Some(_) if filled && electric => "CHARGED!".into(),
            Some(_) if filled => "FILLED!".into(),
            Some(t) => format!("{:.0}% [Click / Enter]", t.level * 100.0),
            None if in_vehicle => "No Tank".into(),
            None => "(Enter Vehicle)".into(),
        },
        swatch: None,
        bar: None,
        highlight: tank.is_some(),
    }
}

fn build_rows(
    st: &MenuState,
    cfg: &Config,
    dc: &DriveCamConfig,
    cur_seat: Option<(VehicleClass, u32)>,
) -> Vec<RowRender> {
    let mut rows = Vec::new();
    match st.tab {
        Tab::Hud => {
            rows.push(RowRender {
                label: "Layout".into(),
                value: format!("< {} >", cfg.speedometer_layout.display_name()),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Units".into(),
                value: format!("< {} >", cfg.speedometer.as_ini().to_ascii_uppercase()),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Scale".into(),
                value: format!("{:.2}x", cfg.speedometer_scale),
                swatch: None,
                bar: Some(((cfg.speedometer_scale - 0.5) / 2.0, [0.25, 0.78, 1.0, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Opacity".into(),
                value: format!("{}%", (cfg.speedometer_opacity * 100.0).round() as u32),
                swatch: None,
                bar: Some((
                    (cfg.speedometer_opacity - 0.1) / 0.9,
                    [0.25, 0.78, 1.0, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Position X".into(),
                value: format!("{:.0}%", cfg.speedometer_x),
                swatch: None,
                bar: Some((cfg.speedometer_x / 100.0, [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Position Y".into(),
                value: format!("{:.0}%", cfg.speedometer_y),
                swatch: None,
                bar: Some((cfg.speedometer_y / 100.0, [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Demo Preview on Foot".into(),
                value: fmt_on_off(cfg.speedometer_demo),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Odometer".into(),
                value: fmt_on_off(cfg.speedometer_odometer),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Odometer Counts".into(),
                value: if cfg.speedometer_odometer_per_vehicle {
                    "< PER VEHICLE >".into()
                } else {
                    "< ALL VEHICLES >".into()
                },
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Realistic Mileage".into(),
                value: if cfg.speedometer_odometer_per_vehicle {
                    fmt_on_off(cfg.speedometer_odometer_realism)
                } else {
                    "Per vehicle only".into()
                },
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "HDR Paper White".into(),
                value: format!("{:.0} nits", cfg.hdr_paper_white_nits),
                swatch: None,
                bar: Some((
                    (cfg.hdr_paper_white_nits - 80.0) / 920.0,
                    [1.0, 0.78, 0.32, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Reset HUD Defaults".into(),
                value: "[Click / Enter]".into(),
                swatch: None,
                bar: None,
                highlight: false,
            });
        }

        Tab::Colors => {
            for &zone in &COLOR_ZONES {
                let cur = zone.get(&cfg.dial_colors);
                let swatch_rgb = cur.unwrap_or_else(|| zone.fallback_rgb());
                let val = match cur {
                    None => "< Default >".to_owned(),
                    Some([r, g, b]) => {
                        let name = find_preset_index(cur)
                            .map(|i| COLOR_PRESETS[i].name)
                            .unwrap_or("Custom");
                        format!("< {name} #{r:02X}{g:02X}{b:02X} >")
                    }
                };
                let expanded = st.rgb_open == Some(zone);
                rows.push(RowRender {
                    label: if expanded {
                        format!("v {}", zone.label())
                    } else {
                        format!("> {}", zone.label())
                    },
                    value: val,
                    swatch: Some(swatch_rgb),
                    bar: None,
                    highlight: expanded,
                });
                if expanded {
                    let [r, g, b] = swatch_rgb;
                    rows.push(RowRender {
                        label: "    Red".into(),
                        value: format!("{r}"),
                        swatch: None,
                        bar: Some((f32::from(r) / 255.0, [0.96, 0.30, 0.28, 0.95])),
                        highlight: false,
                    });
                    rows.push(RowRender {
                        label: "    Green".into(),
                        value: format!("{g}"),
                        swatch: None,
                        bar: Some((f32::from(g) / 255.0, [0.28, 0.92, 0.48, 0.95])),
                        highlight: false,
                    });
                    rows.push(RowRender {
                        label: "    Blue".into(),
                        value: format!("{b}"),
                        swatch: None,
                        bar: Some((f32::from(b) / 255.0, [0.28, 0.62, 1.0, 0.95])),
                        highlight: false,
                    });
                }
            }
            rows.push(RowRender {
                label: "Reset All Colors".into(),
                value: "[Click / Enter]".into(),
                swatch: None,
                bar: None,
                highlight: false,
            });
        }

        Tab::Shifting => {
            rows.push(RowRender {
                label: "Gated Shifting".into(),
                value: fmt_on_off(cfg.manual_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Active Mode".into(),
                value: if manual_gearbox::is_manual() {
                    "MANUAL".into()
                } else {
                    "AUTO".into()
                },
                swatch: None,
                bar: None,
                highlight: manual_gearbox::is_manual(),
            });
            rows.push(RowRender {
                label: "Start in Manual".into(),
                value: fmt_on_off(cfg.manual_start_on),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Input Mode".into(),
                value: format!("< {} >", cfg.manual_input.as_ini().to_ascii_uppercase()),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Idle Creep (1st/2nd/R)".into(),
                value: fmt_on_off(cfg.manual_idle_creep),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Creep Strength".into(),
                value: format!("{:.2}x", cfg.manual_creep_strength),
                swatch: None,
                bar: Some((
                    (cfg.manual_creep_strength - 0.2) / 1.8,
                    [0.25, 0.78, 1.0, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Upshift Throttle Cut".into(),
                value: fmt_on_off(cfg.manual_shift_throttle_cut),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Throttle Cut Time".into(),
                value: format!("{} ms", cfg.manual_shift_throttle_cut_ms),
                swatch: None,
                bar: Some((
                    (cfg.manual_shift_throttle_cut_ms.saturating_sub(20)) as f32 / 480.0,
                    [0.25, 0.78, 1.0, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Armed Auto-Clutch (LB)".into(),
                value: fmt_on_off(cfg.manual_auto_clutch_when_armed),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Over-Rev Guard".into(),
                value: if cfg.manual_over_rev_limit <= 0.0 {
                    "OFF (Money-Shift)".into()
                } else {
                    format!("{:.0}%", cfg.manual_over_rev_limit * 100.0)
                },
                swatch: None,
                bar: Some((
                    if cfg.manual_over_rev_limit <= 0.0 {
                        0.0
                    } else {
                        (cfg.manual_over_rev_limit - 1.0).clamp(0.0, 1.0)
                    },
                    [1.0, 0.65, 0.25, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Engine Wear".into(),
                value: fmt_on_off(cfg.manual_engine_damage),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Engine Wear Scale".into(),
                value: format!("{:.1}x", cfg.manual_engine_damage_scale),
                swatch: None,
                bar: Some((
                    (cfg.manual_engine_damage_scale - 0.1) / 4.9,
                    [0.95, 0.40, 0.30, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Engine Stall (2nd+)".into(),
                value: fmt_on_off(cfg.manual_stall_engine),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Hold Brake to Reverse".into(),
                value: fmt_on_off(cfg.manual_brake_reverses),
                swatch: None,
                bar: None,
                highlight: false,
            });
        }

        Tab::CamFov => {
            rows.push(RowRender {
                label: "First Person (4th View)".into(),
                value: fmt_on_off(cfg.first_person),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "First Person Driving Only".into(),
                value: fmt_on_off(cfg.first_person_driving_only),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Phone Focus Fix".into(),
                value: fmt_on_off(cfg.phone_focus),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Distant LOD Fix (High FOV)".into(),
                value: fmt_on_off(cfg.fov_lod_fix),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Vehicle Entry Forward Fix".into(),
                value: fmt_on_off(cfg.vehicle_entry_forward),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "1P Base Exposure (EV)".into(),
                value: format!("{:+.1} EV", cfg.fp_vehicle_exposure_ev),
                swatch: None,
                bar: Some((
                    (cfg.fp_vehicle_exposure_ev + 4.0) / 6.0,
                    [1.0, 0.80, 0.35, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Speed Exposure Value (EV)".into(),
                value: format!("{:+.1} EV", cfg.fp_vehicle_speed_exposure_ev),
                swatch: None,
                bar: Some((
                    (cfg.fp_vehicle_speed_exposure_ev + 4.0) / 6.0,
                    [1.0, 0.80, 0.35, 0.95],
                )),
                highlight: false,
            });
            rows.push(RowRender {
                label: "DriveCam Enabled".into(),
                value: fmt_on_off(cfg.drivecam_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "DriveCam Active".into(),
                value: fmt_on_off(dc.drivecam_active),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Camera Motion".into(),
                value: format!("{:.0}%", dc.motion_scale * 100.0),
                swatch: None,
                bar: Some((dc.motion_scale, [0.25, 0.78, 1.0, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Look Over Crests & Dips".into(),
                value: fmt_on_off(dc.vertical_look_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Shift Head Jolt".into(),
                value: fmt_on_off(dc.shift_jolt_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Shift Jolt Scale".into(),
                value: format!("{:.1}x", dc.shift_jolt_scale),
                swatch: None,
                bar: Some((dc.shift_jolt_scale / 3.0, [0.25, 0.78, 1.0, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Speed FOV Boost".into(),
                value: fmt_on_off(dc.speed_fov_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            rows.push(RowRender {
                label: "Speed FOV Max".into(),
                value: format!("{:.1} deg", dc.speed_fov_deg),
                swatch: None,
                bar: Some((dc.speed_fov_deg / 15.0, [0.25, 0.78, 1.0, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Brake FOV Scale".into(),
                value: format!("{:.1}x", dc.brake_fov_scale),
                swatch: None,
                bar: Some((dc.brake_fov_scale / 2.0, [0.25, 0.78, 1.0, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Gameplay FOV Override".into(),
                value: fmt_on_off(cfg.fov_enabled),
                swatch: None,
                bar: None,
                highlight: false,
            });
            let fov_bar = |v: f32| {
                if v <= 0.0 {
                    0.0
                } else {
                    ((v - 60.0) / 70.0).clamp(0.0, 1.0)
                }
            };
            rows.push(RowRender {
                label: "3P Foot FOV".into(),
                value: fmt_fov(cfg.third_person_foot),
                swatch: None,
                bar: Some((fov_bar(cfg.third_person_foot), [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "3P Vehicle FOV".into(),
                value: fmt_fov(cfg.third_person_vehicle),
                swatch: None,
                bar: Some((fov_bar(cfg.third_person_vehicle), [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "1P Foot FOV".into(),
                value: fmt_fov(cfg.first_person_foot),
                swatch: None,
                bar: Some((fov_bar(cfg.first_person_foot), [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "1P Vehicle FOV".into(),
                value: fmt_fov(cfg.first_person_vehicle),
                swatch: None,
                bar: Some((fov_bar(cfg.first_person_vehicle), [0.45, 0.85, 0.55, 0.95])),
                highlight: false,
            });
        }

        Tab::Seats => {
            let cur_class = cur_seat.map(|(c, _)| c);
            let repaired = crate::fov::repaired_recently();
            rows.push(RowRender {
                label: "Repair Current Vehicle".into(),
                value: if repaired {
                    "REPAIRED!".into()
                } else if cur_seat.is_some() {
                    "[Click / Enter]".into()
                } else {
                    "(Enter Vehicle)".into()
                },
                swatch: None,
                bar: None,
                highlight: repaired || cur_seat.is_some(),
            });
            rows.push(fuel_row(cur_seat.is_some()));
            rows.push(RowRender {
                label: "Traffic Density".into(),
                value: format!("{:.1}x", cfg.traffic_density),
                swatch: None,
                bar: Some((cfg.traffic_density / 3.0, [0.35, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            rows.push(RowRender {
                label: "Parked Vehicle Density".into(),
                value: format!("{:.1}x", cfg.parked_density),
                swatch: None,
                bar: Some((cfg.parked_density / 3.0, [0.35, 0.85, 0.55, 0.95])),
                highlight: false,
            });
            let eye = cur_seat
                .filter(|&(_, hash)| hash != 0)
                .map(|(cls, hash)| drivecam::vehicle_eye(cls, hash));
            let saved = cur_seat.is_some_and(|(_, h)| drivecam::vehicle_eye_override(h).is_some());
            rows.push(RowRender {
                label: "Adjust This Vehicle's Camera".into(),
                value: eye.map_or_else(
                    || "(Enter Vehicle)".into(),
                    |e| {
                        let cm = |v: f32| v * 100.0;
                        format!(
                            "S:{:+.0} U:{:+.0} F:{:+.0} [Aim]",
                            cm(e.side),
                            cm(e.up),
                            cm(e.fwd)
                        )
                    },
                ),
                swatch: None,
                bar: None,
                highlight: saved,
            });
            rows.push(RowRender {
                label: "Camera Position From".into(),
                value: match eye {
                    None => "(Enter Vehicle)",
                    Some(_) if saved => "< This Vehicle >",
                    Some(_) => "< Class >",
                }
                .into(),
                swatch: None,
                bar: None,
                highlight: false,
            });
            let is_cur = |c: VehicleClass| cur_class == Some(c);
            let air_cur = matches!(
                cur_class,
                Some(VehicleClass::Plane | VehicleClass::Helicopter)
            );
            let seat_rows: [(&str, f32, bool); 10] = [
                (
                    if is_cur(VehicleClass::Car) {
                        "Car Seat Height *"
                    } else {
                        "Car Seat Height"
                    },
                    dc.car_eye_up_m,
                    is_cur(VehicleClass::Car),
                ),
                (
                    if is_cur(VehicleClass::Car) {
                        "Car Seat Forward *"
                    } else {
                        "Car Seat Forward"
                    },
                    dc.car_eye_fwd_m,
                    is_cur(VehicleClass::Car),
                ),
                (
                    if is_cur(VehicleClass::Motorbike) {
                        "Bike Seat Height *"
                    } else {
                        "Bike Seat Height"
                    },
                    dc.bike_eye_up_m,
                    is_cur(VehicleClass::Motorbike),
                ),
                (
                    if is_cur(VehicleClass::Motorbike) {
                        "Bike Seat Forward *"
                    } else {
                        "Bike Seat Forward"
                    },
                    dc.bike_eye_fwd_m,
                    is_cur(VehicleClass::Motorbike),
                ),
                (
                    if is_cur(VehicleClass::Quad) {
                        "Quad Seat Height *"
                    } else {
                        "Quad Seat Height"
                    },
                    dc.quad_eye_up_m,
                    is_cur(VehicleClass::Quad),
                ),
                (
                    if is_cur(VehicleClass::Quad) {
                        "Quad Seat Forward *"
                    } else {
                        "Quad Seat Forward"
                    },
                    dc.quad_eye_fwd_m,
                    is_cur(VehicleClass::Quad),
                ),
                (
                    if is_cur(VehicleClass::Watercraft) {
                        "Boat Seat Height *"
                    } else {
                        "Boat Seat Height"
                    },
                    dc.boat_eye_up_m,
                    is_cur(VehicleClass::Watercraft),
                ),
                (
                    if is_cur(VehicleClass::Watercraft) {
                        "Boat Seat Forward *"
                    } else {
                        "Boat Seat Forward"
                    },
                    dc.boat_eye_fwd_m,
                    is_cur(VehicleClass::Watercraft),
                ),
                (
                    if air_cur {
                        "Aircraft Seat Height *"
                    } else {
                        "Aircraft Seat Height"
                    },
                    dc.aircraft_eye_up_m,
                    air_cur,
                ),
                (
                    if air_cur {
                        "Aircraft Seat Forward *"
                    } else {
                        "Aircraft Seat Forward"
                    },
                    dc.aircraft_eye_fwd_m,
                    air_cur,
                ),
            ];
            for (lbl, val, hi) in seat_rows {
                rows.push(RowRender {
                    label: lbl.into(),
                    value: fmt_m(val),
                    swatch: None,
                    bar: Some(((val + 0.25) / 0.50, [0.35, 0.85, 0.98, 0.95])),
                    highlight: hi,
                });
            }
            rows.push(RowRender {
                label: "Reset All Seat Offsets".into(),
                value: "[Click / Enter]".into(),
                swatch: None,
                bar: None,
                highlight: false,
            });
            let state = crate::mirrors::hazards_on();
            rows.push(RowRender {
                label: "Hazard Lights".into(),
                value: match state {
                    Some(true) => "ON".into(),
                    Some(false) => "OFF".into(),
                    None if cur_seat.is_some() => "Not available".into(),
                    None => "(Enter Vehicle)".into(),
                },
                swatch: None,
                bar: None,
                highlight: state == Some(true),
            });
            let state = crate::mirrors::windows_down();
            rows.push(RowRender {
                label: "All Windows".into(),
                value: match state {
                    Some(true) => "DOWN".into(),
                    Some(false) => "UP".into(),
                    None if cur_seat.is_some() => "Not available".into(),
                    None => "(Enter Vehicle)".into(),
                },
                swatch: None,
                bar: None,
                highlight: state == Some(true),
            });
        }

        Tab::Mirrors => {
            use crate::mirrors::{BoneKind, BoneStatus, SeatRole};
            let live = crate::mirrors::live_status();
            let seat_role = live.map(|l| l.seat_role);
            let bone_tag = |kind: BoneKind| -> &'static str {
                match live.map(|l| l.bones[kind as usize]) {
                    Some(BoneStatus::Active) => "",
                    Some(BoneStatus::Static) => " [STATIC]",
                    Some(BoneStatus::Missing) => " [N/A]",
                    None => "",
                }
            };
            let visor_val = |down: bool, kind: BoneKind| -> String {
                match live.map(|l| l.bones[kind as usize]) {
                    Some(BoneStatus::Active) => {
                        if down {
                            "< DOWN >".into()
                        } else {
                            "< UP >".into()
                        }
                    }
                    Some(BoneStatus::Static) => "STATIC".into(),
                    Some(BoneStatus::Missing) => "N/A".into(),
                    None => "(Enter Vehicle)".into(),
                }
            };
            let adj = live.map(|l| l.adjust).unwrap_or_default();
            let in_veh = live.is_some();
            let drv_star = if seat_role == Some(SeatRole::Driver) {
                " *"
            } else {
                ""
            };
            let pax_star = if seat_role == Some(SeatRole::FrontPassenger) {
                " *"
            } else {
                ""
            };
            rows.push(RowRender {
                label: format!("Driver Sunvisor{drv_star}{}", bone_tag(BoneKind::VisorL)),
                value: visor_val(live.is_some_and(|l| l.visor_l_down), BoneKind::VisorL),
                swatch: None,
                bar: None,
                highlight: live.is_some_and(|l| l.visor_l_down)
                    || seat_role == Some(SeatRole::Driver),
            });
            rows.push(RowRender {
                label: format!("Passenger Sunvisor{pax_star}{}", bone_tag(BoneKind::VisorR)),
                value: visor_val(live.is_some_and(|l| l.visor_r_down), BoneKind::VisorR),
                swatch: None,
                bar: None,
                highlight: live.is_some_and(|l| l.visor_r_down)
                    || seat_role == Some(SeatRole::FrontPassenger),
            });
            rows.push(RowRender {
                label: "Sunvisor Flip Angle".into(),
                value: if in_veh {
                    format!("{:+.0} deg", adj.visor_angle_deg)
                } else {
                    "(Enter Vehicle)".into()
                },
                swatch: None,
                bar: in_veh.then_some((
                    (adj.visor_angle_deg + crate::mirrors::MAX_VISOR_ANGLE_DEG)
                        / (2.0 * crate::mirrors::MAX_VISOR_ANGLE_DEG),
                    [1.0, 0.78, 0.28, 0.98],
                )),
                highlight: false,
            });
            let aim_rows = [
                ("Adjust Left Mirror", AimMirror::Left),
                ("Adjust Right Mirror", AimMirror::Right),
                ("Adjust Rearview Mirror", AimMirror::Rear),
            ];
            for (lbl, target) in aim_rows {
                let kind = target.bone_kind();
                let active = live.is_some_and(|l| l.bones[kind as usize] == BoneStatus::Active);
                let (yaw, pitch) = target.angles(adj);
                rows.push(RowRender {
                    label: format!("{lbl}{}", bone_tag(kind)),
                    value: if active {
                        format!("Y:{yaw:+.0} P:{pitch:+.0} [Aim]")
                    } else if in_veh {
                        bone_tag(kind).trim().into()
                    } else {
                        "(Enter Vehicle)".into()
                    },
                    swatch: None,
                    bar: None,
                    highlight: active && (yaw.abs() > 1e-2 || pitch.abs() > 1e-2),
                });
            }
            rows.push(RowRender {
                label: if let Some(l) = live {
                    format!("Reset Mirrors (0x{:08X})", l.model_hash)
                } else {
                    "Reset Mirrors & Visors".into()
                },
                value: if live.is_some_and(|l| l.has_saved || l.visor_l_down || l.visor_r_down) {
                    "[Click / Enter]".into()
                } else {
                    "Default".into()
                },
                swatch: None,
                bar: None,
                highlight: false,
            });
        }

        Tab::Controls => {
            for target in BindTarget::ALL {
                rows.push(RowRender {
                    label: target.label().into(),
                    value: target.value(cfg, st.binding),
                    swatch: None,
                    bar: None,
                    highlight: st.binding == Some(target),
                });
            }
            rows.push(RowRender {
                label: "Reset Controls".into(),
                value: "[Click / Enter]".into(),
                swatch: None,
                bar: None,
                highlight: false,
            });
        }
    }
    rows
}

pub fn draw(ov: &Overlay, _base: usize) {
    if !is_open() || ov.width <= 0.0 || ov.height <= 0.0 {
        return;
    }
    // Auto-close on actual Pause Menu / Map / Mod Shop, NOT on AFK idle/cinematic camera.
    if crate::shop::open() || !crate::drivecam::unpaused() {
        close_if_open();
        return;
    }
    // Refresh auto-lapsing input block on PengVIn so no keys/mouse/pad leak to the game.
    crate::platform_input::keep_overlay_blocked();

    // Live adjust mode: collapse full panel into a compact bottom-center HUD pill so the view
    // stays unobstructed while adjusting with Left Stick / WASD and looking around.
    if is_aiming() {
        let aim = STATE.lock().unwrap_or_else(PoisonError::into_inner).aim;
        if let Some(target) = aim {
            let drawn = match target {
                AimTarget::Mirror(m) => crate::mirrors::live_status()
                    .map(|live| draw_aim_hud(ov, m, &live))
                    .is_some(),
                AimTarget::Camera => drivecam::current_vehicle_seat()
                    .filter(|&(_, hash)| hash != 0)
                    .map(|(class, hash)| {
                        draw_camera_hud(ov, drivecam::vehicle_eye(class, hash));
                        drivecam::flush_pending_save(false);
                    })
                    .is_some(),
            };
            if drawn {
                return;
            }
            // Exited vehicle while adjusting: leave the mode cleanly.
            let should_save = {
                let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
                st.aim = None;
                let d = st.aim_dirty;
                st.aim_dirty = false;
                AIM_MODE.store(AIM_NONE, Relaxed);
                d
            };
            if should_save {
                crate::mirrors::save_now();
            }
            crate::platform_input::set_aim_mode(false);
        }
    }

    // Debounced auto-save to villain_fpv.ini 400ms after last edit.
    let save_due = {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if st.dirty
            && st
                .last_edit
                .is_some_and(|t| t.elapsed() >= Duration::from_millis(400))
        {
            st.dirty = false;
            st.last_edit = None;
            true
        } else {
            false
        }
    };
    if save_due {
        config::save_now();
    }
    drivecam::flush_pending_save(false);

    let now = Instant::now();
    let ptr = crate::platform_input::pointer_state(ov.width, ov.height);

    // Compute layout geometry identically for hit-testing and drawing.
    let s = (ov.height / 1080.0).clamp(0.65, 2.0);
    let panel_w = (700.0 * s).min(ov.width - 32.0 * s);
    let row_h = 40.0 * s;
    let header_h = 84.0 * s;
    let footer_h = 48.0 * s;
    let pad = 16.0 * s;

    let mut request_close = false;
    let mut entered_aim = false;
    let mut hover_swatch: Option<usize> = None;

    // First pass: handle mouse clicks, drags, hovers, and wheel using exact panel geometry.
    if let Some((mx, my, lmb, wheel)) = ptr {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        st.clamp_cursor();
        let total_rows = st.row_count();
        let palette_h = if st.tab == Tab::Colors { 40.0 * s } else { 0.0 };
        let shown_rows = total_rows.min(VISIBLE_ROWS);
        let list_h = (shown_rows.max(1) as f32) * row_h + 10.0 * s;
        let panel_h = header_h + list_h + palette_h + footer_h;
        let x = 28.0 * s;
        let y = ((ov.height - panel_h) * 0.42).max(24.0 * s);

        let clicked = lmb && !st.mouse_lmb_was_down;
        if !lmb {
            st.dragging_row = None;
        }
        st.mouse_lmb_was_down = lmb;

        let tab_y = y + 44.0 * s;
        let tab_h = 30.0 * s;
        let tab_gap = 6.0 * s;
        let tab_w = (panel_w - pad * 2.0 - tab_gap * (TABS.len() as f32 - 1.0)) / TABS.len() as f32;
        let list_y = y + header_h + 4.0 * s;
        let row_x = x + pad;
        let row_w = panel_w
            - pad * 2.0
            - if total_rows > VISIBLE_ROWS {
                10.0 * s
            } else {
                0.0
            };
        let slider_x = row_x + row_w * 0.50;
        let slider_w = 128.0 * s;

        // Scroll wheel over panel.
        if wheel != 0 && total_rows > VISIBLE_ROWS && in_rect(mx, my, x, y, panel_w, panel_h) {
            let max_scroll = total_rows - VISIBLE_ROWS;
            if wheel > 0 {
                st.scroll = st.scroll.saturating_sub(1);
            } else {
                st.scroll = (st.scroll + 1).min(max_scroll);
            }
        }

        // While waiting for a key/pad bind, LMB is never allowed as a bind; only [X] closes.
        if st.binding.is_some() {
            let close_w = 28.0 * s;
            let close_x = x + panel_w - pad - close_w;
            let close_y = y + 10.0 * s;
            if clicked && in_rect(mx, my, close_x, close_y, close_w, 26.0 * s) {
                st.binding = None;
                request_close = true;
            }
        } else if let Some((drag_tab, drag_row)) = st.dragging_row {
            if lmb && drag_tab == st.tab {
                let frac = ((mx - slider_x) / slider_w).clamp(0.0, 1.0);
                set_slider_frac(&mut st, drag_row, frac, now);
            } else {
                st.dragging_row = None;
            }
        } else {
            // Close button [X] top-right.
            let close_w = 28.0 * s;
            let close_x = x + panel_w - pad - close_w;
            let close_y = y + 10.0 * s;
            if clicked && in_rect(mx, my, close_x, close_y, close_w, 26.0 * s) {
                request_close = true;
            }

            // Tab strip click.
            if clicked && my >= tab_y && my <= tab_y + tab_h {
                for (i, &t) in TABS.iter().enumerate() {
                    let tx = x + pad + (tab_w + tab_gap) * i as f32;
                    if mx >= tx && mx <= tx + tab_w {
                        st.tab = t;
                        st.selected = 0;
                        st.scroll = 0;
                        st.rgb_open = None;
                        break;
                    }
                }
            }

            // Row hover & click.
            if in_rect(mx, my, row_x, list_y, row_w, shown_rows as f32 * row_h) {
                let vis_i = ((my - list_y) / row_h).floor() as usize;
                let idx = st.scroll + vis_i;
                if idx < total_rows {
                    st.selected = idx;
                    if clicked {
                        // Clicking directly on slider bar region jumps & begins dragging.
                        let in_slider_x =
                            mx >= slider_x - 6.0 * s && mx <= slider_x + slider_w + 6.0 * s;
                        if in_slider_x
                            && set_slider_frac(&mut st, idx, (mx - slider_x) / slider_w, now)
                        {
                            st.dragging_row = Some((st.tab, idx));
                        } else if st.tab == Tab::Colors
                            && matches!(color_row_kind(&st, idx), ColorRow::Zone(_))
                        {
                            // Clicking right half cycles presets; clicking label/left expands RGB.
                            if mx >= row_x + row_w * 0.56 {
                                let dir = if mx < row_x + row_w * 0.78 { -1 } else { 1 };
                                adjust_selected(&mut st, dir, false, now);
                            } else {
                                adjust_selected(&mut st, 0, true, now);
                            }
                        } else if !in_slider_x && is_slider_row(&st, idx) {
                            // Clicking left label only selects the row; clicking the value area
                            // to the right of the slider steps by +/-1 without slamming to 0%/100%.
                            if mx > slider_x + slider_w + 6.0 * s {
                                let val_mid = slider_x
                                    + slider_w
                                    + ((row_x + row_w) - (slider_x + slider_w)) * 0.5;
                                let dir = if mx < val_mid { -1 } else { 1 };
                                adjust_selected(&mut st, dir, false, now);
                            }
                        } else {
                            // Toggle, cycle, or confirm action row.
                            let dir = if mx >= row_x + row_w * 0.55 && mx < row_x + row_w * 0.77 {
                                -1
                            } else {
                                1
                            };
                            let was_aiming = st.aim.is_some();
                            adjust_selected(&mut st, dir, true, now);
                            if st.binding.is_some() {
                                // Clicked with mouse (not Enter/Space or pad A), so no release wait.
                                st.bind_wait_kb_release = false;
                                st.bind_wait_pad_release = false;
                            }
                            if !was_aiming && st.aim.is_some() {
                                st.aim_wait_kb_release = false;
                                st.aim_wait_pad_release = false;
                                entered_aim = true;
                            }
                        }
                    }
                }
            }

            // Color swatch strip hover & click (COLORS tab).
            if st.tab == Tab::Colors {
                let py = list_y + list_h;
                let strip_w = panel_w - pad * 2.0;
                let n = COLOR_PRESETS.len();
                let gap = 3.0 * s;
                let sw = (strip_w - gap * (n as f32 - 1.0)) / n as f32;
                let sh = 20.0 * s;
                if my >= py + 2.0 * s && my <= py + 6.0 * s + sh {
                    for (i, preset) in COLOR_PRESETS.iter().enumerate() {
                        let sx = x + pad + (sw + gap) * i as f32;
                        if mx >= sx && mx <= sx + sw {
                            hover_swatch = Some(i);
                            if clicked {
                                let target_zone = match color_row_kind(&st, st.selected) {
                                    ColorRow::Zone(z) | ColorRow::Rgb(z, _) => Some(z),
                                    ColorRow::ResetAll => st.rgb_open.or(Some(ColorZone::Low)),
                                };
                                if let Some(zone) = target_zone {
                                    config::update_live(
                                        |c| zone.set(&mut c.dial_colors, preset.rgb),
                                        false,
                                    );
                                    st.dirty = true;
                                    st.last_edit = Some(now);
                                }
                            }
                            break;
                        }
                    }
                }
            }
        }
    }

    if entered_aim {
        crate::platform_input::set_aim_mode(true);
        return;
    }
    if request_close {
        close_if_open();
        return;
    }

    let cfg = config::snapshot();
    let dc = drivecam::config_snapshot();
    let cur_seat = drivecam::current_vehicle_seat();
    let (tab, selected, scroll, rows, active_swatch_idx, binding) = {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        st.clamp_cursor();
        let rows = build_rows(&st, &cfg, &dc, cur_seat);
        let swatch_idx = if st.tab == Tab::Colors {
            match color_row_kind(&st, st.selected) {
                ColorRow::Zone(z) | ColorRow::Rgb(z, _) => {
                    find_preset_index(z.get(&cfg.dial_colors))
                }
                ColorRow::ResetAll => None,
            }
        } else {
            None
        };
        (st.tab, st.selected, st.scroll, rows, swatch_idx, st.binding)
    };

    let palette_h = if tab == Tab::Colors { 40.0 * s } else { 0.0 };
    let shown_rows = rows.len().min(VISIBLE_ROWS);
    let list_h = (shown_rows.max(1) as f32) * row_h + 10.0 * s;
    let panel_h = header_h + list_h + palette_h + footer_h;

    let x = 28.0 * s;
    let y = ((ov.height - panel_h) * 0.42).max(24.0 * s);

    // Main panel background + border.
    draw_rect(
        ov,
        x,
        y,
        panel_w,
        panel_h,
        [0.05, 0.06, 0.09, 0.92],
        10.0 * s,
    );
    draw_outline(
        ov,
        x,
        y,
        panel_w,
        panel_h,
        [0.32, 0.46, 0.64, 0.78],
        10.0 * s,
        1.5 * s,
    );

    // Title bar + clickable [X] close button.
    draw_text(
        ov,
        x + pad,
        y + 11.0 * s,
        &format!("VILLAIN-FPV v{}", crate::VERSION),
        1.18 * s,
        [0.95, 0.98, 1.0, 0.98],
        0,
    );
    let close_w = 28.0 * s;
    let close_x = x + panel_w - pad - close_w;
    let close_y = y + 10.0 * s;
    let close_hover =
        ptr.is_some_and(|(mx, my, _, _)| in_rect(mx, my, close_x, close_y, close_w, 26.0 * s));
    draw_rect(
        ov,
        close_x,
        close_y,
        close_w,
        26.0 * s,
        if close_hover {
            [0.78, 0.22, 0.24, 0.95]
        } else {
            [0.16, 0.19, 0.26, 0.85]
        },
        4.0 * s,
    );
    draw_text(
        ov,
        close_x + close_w * 0.5,
        close_y + 4.0 * s,
        "X",
        0.90 * s,
        [1.0, 1.0, 1.0, 0.95],
        1,
    );
    let layout_hint = if cfg.speedometer_layout == SpeedoLayout::Off {
        "HUD: OFF"
    } else {
        "LIVE PREVIEW"
    };
    draw_text(
        ov,
        close_x - 12.0 * s,
        y + 14.0 * s,
        layout_hint,
        0.86 * s,
        [0.45, 0.85, 1.0, 0.92],
        2,
    );

    // Tab strip.
    let tab_y = y + 44.0 * s;
    let tab_h = 30.0 * s;
    let tab_gap = 6.0 * s;
    let tab_w = (panel_w - pad * 2.0 - tab_gap * (TABS.len() as f32 - 1.0)) / TABS.len() as f32;
    for (i, &t) in TABS.iter().enumerate() {
        let tx = x + pad + (tab_w + tab_gap) * i as f32;
        let active = t == tab;
        let hovered = ptr.is_some_and(|(mx, my, _, _)| in_rect(mx, my, tx, tab_y, tab_w, tab_h));
        let bg = if active {
            [0.18, 0.46, 0.76, 0.95]
        } else if hovered {
            [0.18, 0.23, 0.32, 0.95]
        } else {
            [0.11, 0.13, 0.18, 0.88]
        };
        let fg = if active || hovered {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.70, 0.76, 0.84, 0.90]
        };
        draw_rect(ov, tx, tab_y, tab_w, tab_h, bg, 5.0 * s);
        draw_text(
            ov,
            tx + tab_w * 0.5,
            tab_y + 6.0 * s,
            t.label(),
            0.86 * s,
            fg,
            1,
        );
    }

    // Rows.
    let list_y = y + header_h + 4.0 * s;
    let row_x = x + pad;
    let row_w = panel_w
        - pad * 2.0
        - if rows.len() > VISIBLE_ROWS {
            10.0 * s
        } else {
            0.0
        };
    let slider_x = row_x + row_w * 0.50;
    let slider_w = 128.0 * s;

    for vis_i in 0..shown_rows {
        let idx = scroll + vis_i;
        let Some(row) = rows.get(idx) else {
            break;
        };
        let ry = list_y + vis_i as f32 * row_h;
        let is_sel = idx == selected;
        if is_sel {
            draw_rect(
                ov,
                row_x,
                ry,
                row_w,
                row_h - 3.0 * s,
                [0.16, 0.34, 0.56, 0.88],
                5.0 * s,
            );
            draw_outline(
                ov,
                row_x,
                ry,
                row_w,
                row_h - 3.0 * s,
                [0.45, 0.78, 1.0, 0.85],
                5.0 * s,
                1.0 * s,
            );
        } else if vis_i % 2 == 1 {
            draw_rect(
                ov,
                row_x,
                ry,
                row_w,
                row_h - 3.0 * s,
                [0.09, 0.10, 0.14, 0.55],
                4.0 * s,
            );
        }

        let lbl_col = if is_sel {
            [1.0, 1.0, 1.0, 1.0]
        } else if row.highlight {
            [0.52, 0.92, 1.0, 0.96]
        } else {
            [0.85, 0.89, 0.95, 0.97]
        };
        draw_text(
            ov,
            row_x + 10.0 * s,
            ry + 9.0 * s,
            &row.label,
            0.96 * s,
            lbl_col,
            0,
        );

        let val_right = row_x + row_w - 10.0 * s;
        if let Some([r, g, b]) = row.swatch {
            let sw = 18.0 * s;
            let sx = val_right - sw;
            let sy = ry + 9.0 * s;
            draw_rect(
                ov,
                sx,
                sy,
                sw,
                sw,
                [
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    1.0,
                ],
                3.0 * s,
            );
            draw_outline(ov, sx, sy, sw, sw, [1.0, 1.0, 1.0, 0.75], 3.0 * s, 1.0 * s);
            draw_text(
                ov,
                sx - 8.0 * s,
                ry + 9.0 * s,
                &row.value,
                0.90 * s,
                [0.95, 0.97, 1.0, 0.98],
                2,
            );
        } else {
            draw_text(
                ov,
                val_right,
                ry + 9.0 * s,
                &row.value,
                0.96 * s,
                if is_sel {
                    [1.0, 0.96, 0.78, 1.0]
                } else {
                    [0.92, 0.96, 1.0, 0.97]
                },
                2,
            );
        }

        if let Some((frac, col)) = row.bar {
            let bh = 8.0 * s;
            let by = ry + (row_h - 3.0 * s - bh) * 0.5;
            draw_rect(
                ov,
                slider_x,
                by,
                slider_w,
                bh,
                [0.16, 0.19, 0.26, 0.95],
                4.0 * s,
            );
            let f = frac.clamp(0.0, 1.0);
            if f > 0.005 {
                draw_rect(ov, slider_x, by, slider_w * f, bh, col, 4.0 * s);
            }
            // Slider knob for easy drag feedback.
            let kx = slider_x + slider_w * f - 4.0 * s;
            draw_rect(
                ov,
                kx.clamp(slider_x, slider_x + slider_w - 8.0 * s),
                by - 2.0 * s,
                8.0 * s,
                bh + 4.0 * s,
                [0.96, 0.98, 1.0, 0.96],
                3.0 * s,
            );
        }
    }

    // Scrollbar when tab has more rows than VISIBLE_ROWS.
    if rows.len() > VISIBLE_ROWS {
        let track_x = x + panel_w - pad - 4.0 * s;
        let track_y = list_y;
        let track_h = shown_rows as f32 * row_h - 3.0 * s;
        draw_rect(
            ov,
            track_x,
            track_y,
            4.0 * s,
            track_h,
            [0.16, 0.19, 0.25, 0.85],
            2.0 * s,
        );
        let thumb_h = (track_h * (VISIBLE_ROWS as f32 / rows.len() as f32)).max(18.0 * s);
        let max_scroll = (rows.len() - VISIBLE_ROWS) as f32;
        let thumb_y = track_y + (track_h - thumb_h) * (scroll as f32 / max_scroll);
        draw_rect(
            ov,
            track_x,
            thumb_y,
            4.0 * s,
            thumb_h,
            [0.42, 0.76, 1.0, 0.92],
            2.0 * s,
        );
    }

    // Clickable color swatch strip on COLORS tab.
    if tab == Tab::Colors {
        let py = list_y + list_h;
        let strip_w = panel_w - pad * 2.0;
        let n = COLOR_PRESETS.len();
        let gap = 3.0 * s;
        let sw = (strip_w - gap * (n as f32 - 1.0)) / n as f32;
        let sh = 20.0 * s;
        for (i, preset) in COLOR_PRESETS.iter().enumerate() {
            let sx = x + pad + (sw + gap) * i as f32;
            let col = match preset.rgb {
                Some([r, g, b]) => [
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    1.0,
                ],
                None => [0.22, 0.26, 0.34, 0.95],
            };
            draw_rect(ov, sx, py + 4.0 * s, sw, sh, col, 3.0 * s);
            if active_swatch_idx == Some(i) || hover_swatch == Some(i) {
                draw_outline(
                    ov,
                    sx - 1.0 * s,
                    py + 3.0 * s,
                    sw + 2.0 * s,
                    sh + 2.0 * s,
                    [1.0, 1.0, 1.0, 1.0],
                    3.0 * s,
                    1.5 * s,
                );
            }
        }
    }

    // Footer hints.
    let fy = y + panel_h - footer_h + 6.0 * s;
    draw_rect(
        ov,
        x + pad,
        fy - 5.0 * s,
        panel_w - pad * 2.0,
        1.0 * s,
        [0.25, 0.32, 0.42, 0.60],
        0.0,
    );
    let hint1 = if tab == Tab::Colors {
        "Click Swatch/Slider  |  WASD: Nav  |  Enter/Click: RGB  |  Q/E: Tabs"
    } else if tab == Tab::Mirrors {
        "Enter / A / Click Mirror: Live Aim (L-Stick/WASD + R-Stick/Mouse Look)"
    } else if tab == Tab::Controls {
        "Enter / A: Press to Bind  |  Left/Right: Change Pad Button"
    } else {
        "Mouse: Click & Drag  |  WASD: Move/Adjust  |  Q/E or LB/RB: Tabs"
    };
    draw_text(
        ov,
        x + pad,
        fy + 1.0 * s,
        hint1,
        0.76 * s,
        [0.74, 0.82, 0.92, 0.95],
        0,
    );
    let menu_key_label = config::key::name(cfg.menu_key).to_ascii_uppercase();
    let hint2 = if tab == Tab::Mirrors {
        "Note: Crisp mirror reflections need full-resolution reflections.".to_owned()
    } else if binding.is_some() {
        "Esc: OFF  |  View / Back / Select: Cancel".to_owned()
    } else {
        format!("Esc / B / {menu_key_label} / [X]: Close  |  Change Keys: CONTROLS tab")
    };
    draw_text(
        ov,
        x + pad,
        fy + 20.0 * s,
        &hint2,
        0.72 * s,
        if tab == Tab::Mirrors {
            [1.0, 0.80, 0.36, 0.95]
        } else {
            [0.60, 0.70, 0.82, 0.90]
        },
        0,
    );

    // On Windows where the game hides the OS cursor, draw a crisp pointer dot at `(mx, my)`.
    #[cfg(windows)]
    if let Some((mx, my, _, _)) = ptr {
        draw_rect(
            ov,
            mx - 5.0,
            my - 5.0,
            10.0,
            10.0,
            [0.05, 0.06, 0.09, 0.95],
            5.0,
        );
        draw_rect(ov, mx - 3.5, my - 3.5, 7.0, 7.0, [1.0, 1.0, 1.0, 0.98], 3.5);
    }
}

fn draw_aim_hud(ov: &Overlay, target: AimMirror, live: &crate::mirrors::LiveStatus) {
    let (yaw, pitch) = target.angles(live.adjust);
    let help = if live.folded[target.bone_kind() as usize] {
        "This mirror is folded. Start the engine and wait for it to open."
    } else {
        "L-Stick / WASD: Aim   |   R-Stick / Mouse: Look   |   Y / R: Left<->Right"
    };
    draw_adjust_pill(
        ov,
        ((yaw + 35.0) / 70.0, (pitch + 25.0) / 50.0),
        &format!("AIMING {}", target.label()),
        &format!("Yaw {yaw:+5.1} deg   Pitch {pitch:+5.1} deg"),
        [
            help,
            "LB/RB or Q/E: Cycle All   |   X / Backspace: Reset   |   A/B/Enter: Save",
        ],
    );
}

fn draw_camera_hud(ov: &Overlay, eye: EyeOffset) {
    let dc = drivecam::config_snapshot();
    let help = if dc.enabled {
        "L-Stick / WASD: Move   |   R-Stick / Mouse: Look   |   LT/RT or Q/E: Back / Forward"
    } else {
        "Turn on DriveCam Enabled in the CAM/FOV tab to see camera changes"
    };
    let cm = |v: f32| v * 100.0;
    draw_adjust_pill(
        ov,
        ((eye.side + 0.25) / 0.50, (0.25 - eye.up) / 0.50),
        "CAMERA POSITION",
        &format!(
            "Side {:+.1}   Up {:+.1}   Fwd {:+.1} cm",
            cm(eye.side),
            cm(eye.up),
            cm(eye.fwd)
        ),
        [
            help,
            "D-Pad: Fine Step   |   X / Backspace: Reset   |   A/B/Enter: Save",
        ],
    );
}

/// Bottom-center pill of the live adjust mode. `dot` is the marker position, `0.0..=1.0` from the
/// left and top of the crosshair box.
fn draw_adjust_pill(ov: &Overlay, dot: (f32, f32), title: &str, values: &str, help: [&str; 2]) {
    let s = (ov.height / 1080.0).clamp(0.65, 2.0);
    let w = (660.0 * s).min(ov.width - 32.0 * s);
    let h = 86.0 * s;
    let x = (ov.width - w) * 0.5;
    let y = ov.height - h - 26.0 * s;
    let pad = 16.0 * s;

    draw_rect(ov, x, y, w, h, [0.06, 0.08, 0.12, 0.86], 10.0 * s);
    draw_outline(ov, x, y, w, h, [0.32, 0.78, 1.0, 0.85], 10.0 * s, 1.5 * s);

    // Compact 2D crosshair pad on the right side of the pill.
    let box_w = 58.0 * s;
    let box_h = 42.0 * s;
    let bx = x + w - pad - box_w;
    let by = y + (h - box_h) * 0.5;
    draw_rect(ov, bx, by, box_w, box_h, [0.11, 0.15, 0.22, 0.95], 5.0 * s);
    draw_outline(
        ov,
        bx,
        by,
        box_w,
        box_h,
        [0.35, 0.45, 0.58, 0.75],
        5.0 * s,
        1.0 * s,
    );
    draw_rect(
        ov,
        bx + 3.0 * s,
        by + box_h * 0.5,
        box_w - 6.0 * s,
        1.0 * s,
        [0.35, 0.45, 0.58, 0.45],
        0.0,
    );
    draw_rect(
        ov,
        bx + box_w * 0.5,
        by + 3.0 * s,
        1.0 * s,
        box_h - 6.0 * s,
        [0.35, 0.45, 0.58, 0.45],
        0.0,
    );
    let nx = dot.0.clamp(0.0, 1.0);
    let ny = dot.1.clamp(0.0, 1.0);
    let dot_r = 4.0 * s;
    let dx = bx + 4.0 * s + nx * (box_w - 8.0 * s) - dot_r;
    let dy = by + 4.0 * s + ny * (box_h - 8.0 * s) - dot_r;
    draw_rect(
        ov,
        dx,
        dy,
        dot_r * 2.0,
        dot_r * 2.0,
        [0.35, 0.90, 1.0, 1.0],
        dot_r,
    );

    // Top row: what is being adjusted + live values.
    draw_text(
        ov,
        x + pad,
        y + 12.0 * s,
        title,
        0.96 * s,
        [0.35, 0.88, 1.0, 1.0],
        0,
    );
    draw_text(
        ov,
        bx - 16.0 * s,
        y + 12.0 * s,
        values,
        0.92 * s,
        [1.0, 0.88, 0.45, 1.0],
        2,
    );

    // Bottom row: concise live controls.
    draw_text(
        ov,
        x + pad,
        y + 42.0 * s,
        help[0],
        0.74 * s,
        [0.82, 0.88, 0.96, 0.95],
        0,
    );
    draw_text(
        ov,
        x + pad,
        y + 58.0 * s,
        help[1],
        0.70 * s,
        [0.64, 0.74, 0.86, 0.92],
        0,
    );
}

#[cfg(test)]
pub(crate) static TEST_OVERLAY_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_preset_cycling_wraps_cleanly() {
        assert_eq!(cycle_preset(None, 1), COLOR_PRESETS[1].rgb);
        assert_eq!(
            cycle_preset(None, -1),
            COLOR_PRESETS[COLOR_PRESETS.len() - 1].rgb
        );
        assert_eq!(cycle_preset(COLOR_PRESETS[1].rgb, -1), None);
    }

    #[test]
    fn fov_adjust_steps_and_wraps_to_default() {
        assert_eq!(adjust_fov(0.0, 1), 80.0);
        assert_eq!(adjust_fov(90.0, 1), 91.0);
        assert_eq!(adjust_fov(60.0, -1), 0.0);
        assert_eq!(adjust_fov(130.0, 1), 0.0);
    }

    #[test]
    fn bindable_vk_rejects_mouse_buttons_and_modifiers() {
        for vk in [
            0x00, 0x01, 0x02, 0x04, 0x05, 0x06, 0x08, 0x0D, 0x10, 0x11, 0x12, 0x1B, 0x20, 0x2E,
        ] {
            assert!(!is_bindable_vk(vk), "vk {vk:#x} must not be bindable");
        }
        for vk in [
            0x75,
            0x77,
            b'R',
            b'0',
            0x60,
            0x6A,
            0x6B,
            0x6D,
            0x6E,
            0x6F,
            0xBA,
            config::key::INSERT,
            config::key::HOME,
            config::key::BACKTICK,
        ] {
            assert!(is_bindable_vk(vk), "vk {vk:#x} should be bindable");
        }
    }

    #[test]
    fn cross_device_aim_and_bind_wait_flags_do_not_race() {
        let _guard = TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();

        // Open menu and enter Aim Mode as if triggered by keyboard Enter.
        OPEN.store(true, Relaxed);
        AIM_MODE.store(AIM_MIRROR, Relaxed);
        {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.aim = Some(AimTarget::Mirror(AimMirror::Left));
            st.aim_wait_kb_release = true;
            st.aim_wait_pad_release = true;
            st.aim_last_kb = Some(now);
            st.aim_last_pad = Some(now);
        }

        // Idle gamepad polls first: clears aim_wait_pad_release only, NOT aim_wait_kb_release.
        let (_, lx, ly) = filter_pad(0, 0.5, -0.5, (0.0, 0.0), now + Duration::from_millis(16));
        assert_eq!((lx, ly), (0.0, 0.0));
        assert!(is_aiming_mirror());

        // Keyboard still holds Enter: must STAY in Aim Mode (no immediate kick-out).
        let (open, _) = filter_keyboard(&[VK_RETURN], false, now + Duration::from_millis(16));
        assert!(open);
        assert!(is_aiming_mirror());

        // Release Enter, then press Enter fresh -> edge-triggered exit leaves Aim Mode cleanly.
        let _ = filter_keyboard(&[], false, now + Duration::from_millis(32));
        assert!(is_aiming_mirror());
        let _ = filter_keyboard(&[VK_RETURN], false, now + Duration::from_millis(48));
        assert!(!is_aiming_mirror());

        // Now test cross-device bind wait: enter pad bind while pad A is held, KB is idle.
        {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.binding = Some(BindTarget::RepairPad);
            st.bind_wait_pad_release = true;
            st.bind_wait_kb_release = false;
        }
        // Keyboard idle poll must NOT clear bind_wait_pad_release.
        let _ = filter_keyboard(&[], false, now + Duration::from_millis(64));
        // Gamepad still holding A must wait for release instead of immediately auto-binding A.
        let (_, lx2, ly2) = filter_pad(
            pad::A,
            0.8,
            0.8,
            (0.0, 0.0),
            now + Duration::from_millis(80),
        );
        assert_eq!((lx2, ly2), (0.0, 0.0));
        {
            let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            assert_eq!(st.binding, Some(BindTarget::RepairPad));
            assert!(st.bind_wait_pad_release);
        }

        // Enter Aim Mode and verify manual_gearbox::filter_pad zeros triggers/L-stick
        // while passing Right Stick through for mirror look.
        OPEN.store(true, Relaxed);
        AIM_MODE.store(AIM_MIRROR, Relaxed);
        {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.aim = Some(AimTarget::Mirror(AimMirror::Left));
            st.aim_wait_kb_release = false;
            st.aim_wait_pad_release = false;
            st.aim_last_pad = Some(now);
        }
        let aim_out = crate::manual_gearbox::filter_pad(
            pad::A,
            0.9,
            0.8,
            0.7,
            -0.6,
            0.42,
            -0.33,
            now + Duration::from_millis(96),
        );
        assert_eq!(aim_out.left_trigger, 0.0);
        assert_eq!(aim_out.right_trigger, 0.0);
        assert_eq!((aim_out.left_x, aim_out.left_y), (0.0, 0.0));
        // Note: pressing A exited Aim Mode, so let's test with buttons=0 while aiming.
        OPEN.store(true, Relaxed);
        AIM_MODE.store(AIM_MIRROR, Relaxed);
        {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.aim = Some(AimTarget::Mirror(AimMirror::Left));
            st.aim_last_pad = Some(now);
        }
        let aim_look = crate::manual_gearbox::filter_pad(
            0,
            0.9,
            0.8,
            0.5,
            -0.5,
            0.42,
            -0.33,
            now + Duration::from_millis(112),
        );
        assert_eq!(aim_look.left_trigger, 0.0);
        assert_eq!(aim_look.right_trigger, 0.0);
        assert_eq!((aim_look.left_x, aim_look.left_y), (0.0, 0.0));
        assert_eq!((aim_look.right_x, aim_look.right_y), (0.42, -0.33));

        close_if_open();
    }

    #[test]
    fn camera_adjust_routes_axes_and_leaves_mirrors_alone() {
        let near = |a: EyeOffset, side: f32, up: f32, fwd: f32| {
            (a.side - side).abs() < 1e-5 && (a.up - up).abs() < 1e-5 && (a.fwd - fwd).abs() < 1e-5
        };
        // Stick right / up move right / up; inside the deadzone nothing moves.
        assert!(near(
            camera_pad_delta(1.0, 0.1, (0.0, 0.0), 0.05),
            0.006,
            0.0,
            0.0
        ));
        assert!(near(
            camera_pad_delta(0.1, -1.0, (0.0, 0.0), 0.05),
            0.0,
            -0.006,
            0.0
        ));
        // RT moves forward, LT back; a light touch does nothing and both together cancel out.
        let triggers = |lt: f32, rt: f32| camera_pad_delta(0.0, 0.0, (lt, rt), 0.05);
        assert!(near(triggers(0.0, 1.0), 0.0, 0.0, 0.006));
        assert!(near(triggers(1.0, 0.0), 0.0, 0.0, -0.006));
        assert!(near(triggers(0.1, 0.1), 0.0, 0.0, 0.0));
        assert!(near(triggers(1.0, 1.0), 0.0, 0.0, 0.0));
        assert!(near(
            camera_key_delta(|k| k == b'A', 0.05),
            -0.004,
            0.0,
            0.0
        ));
        assert!(near(camera_key_delta(|k| k == b'W', 0.05), 0.0, 0.004, 0.0));
        assert!(near(camera_key_delta(|k| k == b'E', 0.05), 0.0, 0.0, 0.004));

        let _guard = TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        OPEN.store(true, Relaxed);
        let start = |at: Instant| {
            let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
            st.reset_inputs();
            st.begin_aim(AimTarget::Camera, at);
        };

        // Entered with A still held: stays in until A is released and pressed again.
        start(now);
        let _ = filter_pad(
            pad::A,
            0.0,
            0.0,
            (0.0, 0.0),
            now + Duration::from_millis(16),
        );
        assert!(is_aiming() && !is_aiming_mirror());
        let _ = filter_pad(0, 0.0, 0.0, (0.0, 0.0), now + Duration::from_millis(32));
        // LB/RB must not switch to a mirror here.
        let (b, lx, ly) = filter_pad(
            pad::RB,
            0.9,
            0.9,
            (0.0, 1.0),
            now + Duration::from_millis(48),
        );
        assert_eq!((b, lx, ly), (0, 0.0, 0.0));
        assert!(is_aiming() && !is_aiming_mirror());
        let _ = filter_pad(
            pad::A,
            0.0,
            0.0,
            (0.0, 0.0),
            now + Duration::from_millis(64),
        );
        assert!(!is_aiming() && is_open());

        // Keyboard: Q/E keep the mode, Esc leaves it without closing the menu.
        let later = now + Duration::from_secs(1);
        start(later);
        let _ = filter_keyboard(&[], false, later + Duration::from_millis(16));
        let _ = filter_keyboard(b"E", false, later + Duration::from_millis(32));
        assert!(is_aiming() && !is_aiming_mirror());
        let _ = filter_keyboard(&[VK_ESCAPE], false, later + Duration::from_millis(48));
        assert!(!is_aiming() && is_open());

        close_if_open();
    }

    #[test]
    fn vehicle_tab_rows_match_their_numbers() {
        let mut st = MenuState::new();
        st.tab = Tab::Seats;
        for seat in [None, Some((VehicleClass::Car, 0xD3E3_CCE2))] {
            let rows = build_rows(&st, &Config::default(), &DriveCamConfig::default(), seat);
            assert_eq!(rows.len(), st.row_count());
            for (i, label) in [
                (0, "Repair"),
                (1, "Fill Fuel"),
                (2, "Traffic Density"),
                (4, "Adjust This Vehicle's Camera"),
                (5, "Camera Position From"),
                (6, "Car Seat Height"),
                (15, "Aircraft Seat Forward"),
                (16, "Reset All Seat Offsets"),
                (17, "Hazard Lights"),
                (18, "All Windows"),
            ] {
                assert!(rows[i].label.starts_with(label), "{i}: {}", rows[i].label);
            }
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(row.bar.is_some(), is_slider_row(&st, i), "{i}");
            }
        }
    }

    #[test]
    fn fill_row_is_named_after_what_the_vehicle_runs_on() {
        use crate::fuel::{Tank, set_for_test};
        let _guard = TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let car = Some((0x1_0000, 1));
        let shown = |tank: Option<Tank>, in_vehicle| {
            set_for_test(car.filter(|_| in_vehicle), tank);
            let row = fuel_row(in_vehicle);
            (row.label, row.value)
        };
        let tank = |level, electric| Some(Tank { level, electric });
        let row = |label: &str, value: &str| (label.to_owned(), value.to_owned());
        assert_eq!(
            shown(tank(0.42, false), true),
            row("Fill Fuel", "42% [Click / Enter]")
        );
        assert_eq!(
            shown(tank(1.0, true), true),
            row("Charge Battery", "100% [Click / Enter]")
        );
        assert_eq!(shown(None, true), row("Fill Fuel", "No Tank"));
        assert_eq!(shown(None, false), row("Fill Fuel", "(Enter Vehicle)"));
        set_for_test(None, None);
    }

    #[test]
    fn every_tab_draws_the_rows_it_counts() {
        let mut st = MenuState::new();
        for tab in TABS {
            st.tab = tab;
            let rows = build_rows(&st, &Config::default(), &DriveCamConfig::default(), None);
            assert_eq!(rows.len(), st.row_count(), "{tab:?}");
            if tab == Tab::CamFov {
                assert!(rows[1].label.starts_with("First Person Driving Only"));
                for (i, row) in rows.iter().enumerate() {
                    assert_eq!(row.bar.is_some(), is_slider_row(&st, i), "{}", row.label);
                }
            }
        }
    }

    #[test]
    fn controls_rows_edit_their_own_setting() {
        for (i, target) in BindTarget::ALL.into_iter().enumerate() {
            assert_eq!(target as usize, i);
            let mut c = Config::default();
            assert_eq!(matches!(target.slot(&mut c), Slot::Pad(_)), target.is_pad());
            target.set(&mut c, 0x20);
            let changed = BindTarget::ALL
                .into_iter()
                .filter(|t| t.get(&c) != t.get(&Config::default()));
            assert_eq!(changed.collect::<Vec<_>>(), [target]);
            // Label and prompt share one line, with 48 characters of room on Windows.
            assert!(target.label().len() + target.value(&c, Some(target)).len() < 46);
        }
    }

    #[test]
    fn a_new_bind_trades_places_with_the_old_one() {
        let mut c = Config::default();
        BindTarget::ShiftUpPad.assign(&mut c, pad::X);
        assert_eq!((c.manual_up, c.manual_down), (pad::X, pad::B));
        // The speedometer combo keeps its own B.
        assert_eq!(c.manual_hud_cycle, pad::B);
        BindTarget::ShiftDownKey.assign(&mut c, u32::from(b'0'));
        assert_eq!(c.manual_key_down, b'0');
        assert_eq!(c.manual_key_hud_cycle, config::key::RBRACKET);
        BindTarget::HoldPad.assign(&mut c, pad::RB);
        assert_eq!((c.manual_hands_off, c.menu_button), (pad::RB, pad::DOWN));

        // Left / right skips buttons already in use and can always reach OFF.
        let mut seen = Vec::new();
        loop {
            BindTarget::ClutchPad.cycle(&mut c, 1);
            if seen.contains(&c.manual_clutch) {
                break;
            }
            seen.push(c.manual_clutch);
        }
        assert!(seen.contains(&0) && seen.contains(&pad::LB) && seen.contains(&pad::A));
        assert!(![pad::X, pad::B, pad::RB].iter().any(|b| seen.contains(b)));
    }

    #[test]
    fn a_bind_press_is_not_also_a_menu_press() {
        let _guard = TEST_OVERLAY_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let press = |buttons: u32, ms: u64| filter_pad(buttons, 0.0, 0.0, (0.0, 0.0), at(ms));
        let state = || STATE.lock().unwrap_or_else(PoisonError::into_inner);
        let before = config::snapshot();
        OPEN.store(true, Relaxed);
        {
            let mut st = state();
            st.reset_inputs();
            st.tab = Tab::Controls;
            st.selected = BindTarget::RepairPad as usize;
            adjust_selected(&mut st, 0, true, start);
            assert_eq!(st.binding, Some(BindTarget::RepairPad));
        }
        // A opened the bind and is still held, then View cancels it.
        press(pad::A, 16);
        press(0, 32);
        press(pad::VIEW, 48);
        assert_eq!(state().binding, None);
        assert_eq!(config::snapshot(), before);

        press(0, 52);
        state().begin_bind(BindTarget::RepairKey);
        press(pad::VIEW, 56);
        assert_eq!(state().binding, None);

        // The hold button alone changes nothing; pressed as a combo, the other button is bound.
        press(0, 64);
        state().begin_bind(BindTarget::RepairPad);
        press(0, 80);
        press(before.manual_hands_off, 88);
        assert_eq!(state().binding, Some(BindTarget::RepairPad));
        assert_eq!(config::snapshot(), before);
        press(before.manual_hands_off | pad::LS, 96);
        press(before.manual_hands_off | pad::LS, 112);
        assert_eq!(config::snapshot().repair_button, pad::LS);
        assert_eq!(config::snapshot().manual_hands_off, before.manual_hands_off);

        // LB binds, and holding it must not change tab.
        press(0, 128);
        state().begin_bind(BindTarget::RepairPad);
        press(0, 144);
        press(pad::LB, 160);
        press(pad::LB, 176);
        assert_eq!(config::snapshot().repair_button, pad::LB);
        assert_eq!(state().tab, Tab::Controls);
        assert_eq!(state().binding, None);
        assert!(is_open());

        config::update_live(|c| *c = before, false);
        state().tab = Tab::Hud;
        close_if_open();
    }
}
