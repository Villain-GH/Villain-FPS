//! Vehicle speedometer overlay for PengVIn (`Listeners::overlay`):
//! - Round dial layout (default): RPM/speed arc, redline band, ticks & numbers, eased needle,
//!   center gear ring, MAN/AUTO tag, big speed readout, and curved NOS + Fuel/Charge side arcs.
//! - Compact `man6` layout: gear, mode, RPM, speed, segmented rev bar, NOS & Fuel/Charge bars.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::hud::{Overlay, Utf8};

use crate::config::{Config, SpeedoLayout, SpeedoUnits};
use crate::dial::{
    self, Colors as DialColors, Dial, Kind as GaugeKind, Level as GaugeLevel, Style as DialStyle,
};
use crate::manual_gearbox::{self, GEAR_PARK, GEAR_REVERSE, GearboxShown};

const ABOARD: usize = 0x856_87f7;
const SPEED: usize = 0x9e2_a960;
const VELOCITY: usize = 0x9e2_a954;
const HEADING: usize = 0x856_8800;
const NOS: usize = 0x74d_fc8c;
const FUEL: usize = 0x74d_fc80;
const ENGINE: usize = 0x74d_fc9c;
const ENGINE_ELECTRIC: u8 = 4;
const AT_WHEEL: usize = 0x74e_1760;

const MAX_SPEED: f32 = 150.0;
const MOVING: f32 = 0.1;
const EVERY: Duration = Duration::from_millis(33);
const NEEDLE_EASE: f32 = 0.35;

#[derive(Clone, Copy)]
struct Scale {
    top: u16,
    step: u16,
    per: u16,
    red_frac: f32,
}

#[derive(Clone, Copy)]
struct Reading {
    speed: f32,
    forward: Option<f32>,
    gearbox: Option<GearboxShown>,
    reversing: bool,
    nos: Option<f32>,
    fuel: Option<(f32, bool)>,
}

const DEMO: Reading = Reading {
    speed: 42.5,
    forward: Some(42.5),
    gearbox: Some(GearboxShown {
        gear: 3,
        manual: true,
        rpm: 7100,
        redline_rpm: 7000,
        refused: false,
        stalled: false,
    }),
    reversing: false,
    nos: Some(0.64),
    fuel: Some((0.38, false)),
};

/// The odometer as the Manual 6 layout draws it.
#[derive(Clone, Copy)]
struct OdoStrip {
    id: u32,
    w: u32,
    h: u32,
    shown: dial::Odometer,
}

struct CanvasCache {
    id: u32,
    w: u32,
    h: u32,
    style: DialStyle,
    dial: Dial,
    k_bits: u32,
}

struct State {
    units: SpeedoUnits,
    layout: SpeedoLayout,
    scale: f32,
    opacity: f32,
    pos_x: f32,
    pos_y: f32,
    demo: bool,
    odometer: bool,
    odometer_per_vehicle: bool,
    odometer_realism: bool,
    colors: DialColors,
    last: Option<Instant>,
    last_draw: Option<Instant>,
    needle: f32,
    needle_revs: bool,
    gearbox: Option<GearboxShown>,
    reading: Option<Reading>,
    nos_seen: bool,
    fuel_start: Option<f32>,
    fuel_seen: bool,
    canvas: Option<CanvasCache>,
    odo_strip: Option<OdoStrip>,
    painter: dial::Painter,
}

static STATE: Mutex<State> = Mutex::new(State {
    units: SpeedoUnits::Mph,
    layout: SpeedoLayout::Dial,
    scale: 1.0,
    opacity: 0.80,
    pos_x: 98.0,
    pos_y: 84.0,
    demo: false,
    odometer: true,
    odometer_per_vehicle: false,
    odometer_realism: false,
    colors: DialColors {
        low: None,
        mid: None,
        redline: None,
        needle: None,
        gear: None,
        nos: None,
        fuel: None,
    },
    last: None,
    last_draw: None,
    needle: 0.0,
    needle_revs: false,
    gearbox: None,
    reading: None,
    nos_seen: false,
    fuel_start: None,
    fuel_seen: false,
    canvas: None,
    odo_strip: None,
    painter: dial::Painter::new(),
});

pub fn apply_config(cfg: &Config) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    s.units = cfg.speedometer;
    s.layout = cfg.speedometer_layout;
    s.scale = cfg.speedometer_scale;
    s.opacity = cfg.speedometer_opacity;
    s.pos_x = cfg.speedometer_x;
    s.pos_y = cfg.speedometer_y;
    s.demo = cfg.speedometer_demo;
    s.odometer = cfg.speedometer_odometer;
    s.odometer_per_vehicle = cfg.speedometer_odometer_per_vehicle;
    s.odometer_realism = cfg.speedometer_odometer_realism;
    s.colors = cfg.dial_colors;
}

/// Computes the top-left `(x, y)` of a `w x h` speedometer on a `screen_w x screen_h` canvas
/// for percentage position `(pos_x, pos_y)` in `0..=100`.
pub fn position_rect(
    screen_w: f32,
    screen_h: f32,
    w: f32,
    h: f32,
    ui_scale: f32,
    pos_x: f32,
    pos_y: f32,
) -> (f32, f32) {
    let margin = 20.0 * ui_scale;
    let span_x = (screen_w - 2.0 * margin - w).max(0.0);
    let span_y = (screen_h - 2.0 * margin - h).max(0.0);
    let x =
        (margin + span_x * (pos_x.clamp(0.0, 100.0) / 100.0)).clamp(0.0, (screen_w - w).max(0.0));
    let y =
        (margin + span_y * (pos_y.clamp(0.0, 100.0) / 100.0)).clamp(0.0, (screen_h - h).max(0.0));
    (x, y)
}

/// Computes the top-left `(ox, oy)` for a `buf_w x buf_h` sub-region canvas (Windows DX12 overlay)
/// so the configured `(speedometer_x, speedometer_y)` always falls inside the sub-region.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn canvas_origin(screen_w: u32, screen_h: u32, buf_w: u32, buf_h: u32) -> (u32, u32) {
    let (pos_x, pos_y) = {
        let s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        (s.pos_x, s.pos_y)
    };
    let max_ox = screen_w.saturating_sub(buf_w);
    let max_oy = screen_h.saturating_sub(buf_h);
    let ox = ((max_ox as f32) * (pos_x.clamp(0.0, 100.0) / 100.0)).round() as u32;
    let oy = ((max_oy as f32) * (pos_y.clamp(0.0, 100.0) / 100.0)).round() as u32;
    (ox.min(max_ox), oy.min(max_oy))
}

impl SpeedoUnits {
    fn per_mps(self) -> f32 {
        match self {
            SpeedoUnits::Mph => 2.236_936,
            SpeedoUnits::Kmh => 3.6,
            SpeedoUnits::Off => 0.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SpeedoUnits::Mph => "MPH",
            SpeedoUnits::Kmh => "KM/H",
            SpeedoUnits::Off => "",
        }
    }

    fn speed_scale(self) -> Scale {
        let top = match self {
            SpeedoUnits::Mph => 160,
            SpeedoUnits::Kmh => 260,
            SpeedoUnits::Off => 160,
        };
        Scale {
            top,
            step: 20,
            per: 1,
            red_frac: 0.72,
        }
    }
}

fn rpm_scale(redline: u32) -> Scale {
    let thousands = redline.div_ceil(1000).max(3) + 1;
    let (top, step) = if thousands > 9 {
        (thousands.next_multiple_of(2) * 1000, 2000)
    } else {
        (thousands * 1000, 1000)
    };
    let top = top.min(u32::from(u16::MAX)) as u16;
    Scale {
        top,
        step: step as u16,
        per: 1000,
        red_frac: (redline as f32 / f32::from(top)).clamp(0.5, 0.96),
    }
}

/// Cycles speedometer layout in-game (`dial -> forza -> nfs -> man6 -> gear -> off`)
/// and persists the choice to `villain_fpv.ini`.
pub fn cycle_layout() {
    let cfg = crate::config::update_live(
        |c| {
            c.speedometer_layout = c.speedometer_layout.next_cycle();
        },
        true,
    );
    crate::log(&format!(
        "speedometer: cycled layout -> {}",
        cfg.speedometer_layout.as_ini()
    ));
}

fn gear_text(r: &Reading) -> String {
    match r.gearbox {
        Some(g) if g.gear == GEAR_PARK => "P".to_owned(),
        Some(g) if g.gear == GEAR_REVERSE => "R".to_owned(),
        Some(g) if g.gear == 0 => "N".to_owned(),
        Some(g) if !g.manual && r.speed <= MOVING => "P".to_owned(),
        Some(g) => g.gear.to_string(),
        None => match r.forward {
            Some(f) if f < -MOVING && r.reversing => "R".to_owned(),
            Some(f) if f.abs() > MOVING => "D".to_owned(),
            Some(_) => "P".to_owned(),
            None if r.speed > MOVING => "D".to_owned(),
            None => "P".to_owned(),
        },
    }
}

impl State {
    fn odometer(&self) -> Option<dial::Odometer> {
        self.odometer.then(|| {
            crate::odometer::reading(self.units, self.odometer_per_vehicle, self.odometer_realism)
        })
    }

    /// Brings the odometer's canvas up to date, or returns `None` when it is off.
    fn odometer_strip(&mut self, ov: &Overlay, ui_scale: f32) -> Option<OdoStrip> {
        let shown = self.odometer()?;
        let h = (15.0 * ui_scale).round().max(8.0) as u32;
        let old = self.odo_strip.take();
        if let Some(strip) = old.filter(|o| o.shown == shown && o.h == h) {
            self.odo_strip = Some(strip);
            return self.odo_strip;
        }
        let (rgba, w) = dial::drums::strip(&shown, h);
        let id = match old {
            Some(o) if (o.w, o.h) == (w, h) => o.id,
            _ => {
                if let Some(o) = old {
                    unsafe { (ov.canvas_destroy)(ov.ctx, o.id) };
                }
                unsafe { (ov.canvas_create)(ov.ctx, w, h) }
            }
        };
        if id == 0 {
            return None;
        }
        if unsafe { (ov.canvas_update)(ov.ctx, id, rgba.as_ptr(), rgba.len(), w * 4) } == 0 {
            unsafe { (ov.canvas_destroy)(ov.ctx, id) };
            return None;
        }
        self.odo_strip = Some(OdoStrip { id, w, h, shown });
        self.odo_strip
    }

    fn sample(&mut self, base: usize, menu_open: bool) -> Option<Reading> {
        let aboard = crate::read_mem::<u8>(base + ABOARD);
        let speed = if aboard == Some(1) {
            crate::read_mem::<f32>(base + SPEED)
                .map(f32::abs)
                .filter(|&v| v.is_finite() && v <= MAX_SPEED)
        } else {
            None
        };
        let Some(speed) = speed else {
            self.gearbox = None;
            self.nos_seen = false;
            self.fuel_start = None;
            self.fuel_seen = false;
            if self.demo || menu_open {
                return Some(DEMO);
            }
            self.needle = 0.0;
            return None;
        };
        let forward = crate::read_mem::<[f32; 3]>(base + VELOCITY)
            .zip(crate::read_mem::<[f32; 3]>(base + HEADING))
            .map(|(v, h)| v[0] * h[0] + v[1] * h[1] + v[2] * h[2])
            .filter(|d| d.is_finite());
        let nos = crate::read_mem::<f32>(base + NOS)
            .filter(|l| l.is_finite())
            .map_or(0.0, |l| l.clamp(0.0, 1.0));
        self.nos_seen |= nos > 0.0;
        let fuel = (crate::read_mem::<u8>(base + AT_WHEEL) == Some(1))
            .then(|| crate::read_mem::<f32>(base + FUEL))
            .flatten()
            .filter(|l| l.is_finite())
            .map(|l| l.clamp(0.0, 1.0))
            .and_then(|level| {
                let start = *self.fuel_start.get_or_insert(level);
                self.fuel_seen |= (level - start).abs() > 1e-4;
                self.fuel_seen.then_some((
                    level,
                    crate::read_mem::<u8>(base + ENGINE) == Some(ENGINE_ELECTRIC),
                ))
            });
        let gearbox = if manual_gearbox::non_land_vehicle() {
            self.gearbox = None;
            None
        } else {
            match manual_gearbox::gearbox_shown() {
                Some(g) => {
                    self.gearbox = Some(g);
                    Some(g)
                }
                None => self.gearbox.map(|g| GearboxShown {
                    refused: false,
                    ..g
                }),
            }
        };
        Some(Reading {
            speed,
            forward,
            gearbox,
            reversing: manual_gearbox::brake_held(),
            nos: self.nos_seen.then_some(nos),
            fuel,
        })
    }
}

pub fn draw(ov: &Overlay, base: usize) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let menu_open = crate::overlay_menu::is_open();
    if s.units == SpeedoUnits::Off
        || s.layout == SpeedoLayout::Off
        || ov.width <= 0.0
        || ov.height <= 0.0
    {
        return;
    }
    // Hidden in the pause menu and map, cutscenes and Photo Studio (demo mode keeps it for placement).
    if !s.demo && !menu_open && !crate::drivecam::gameplay_view(base) {
        return;
    }
    // Hidden in mod shops, Pay 'n' Spray and other shops; clear if on foot or actively driving
    // away in gameplay view (guards against missed `_TELEMETRY_SHOP_EXIT` calls).
    if !s.demo && !menu_open && crate::shop::open() {
        if crate::drivecam::player_in_vehicle() == Some(false) {
            crate::shop::clear();
        } else if crate::read_mem::<f32>(base + SPEED)
            .map(f32::abs)
            .is_some_and(|v| v.is_finite() && v > 2.5 && v <= MAX_SPEED)
        {
            crate::shop::clear_driving();
        } else {
            return;
        }
    }
    let now = Instant::now();
    if s.last.is_none_or(|t| now.duration_since(t) >= EVERY) {
        s.last = Some(now);
        s.reading = s.sample(base, menu_open);
    }
    let Some(r) = s.reading else {
        return;
    };
    let (scale, target_val, revs) = match r.gearbox.filter(|g| g.redline_rpm >= 1000) {
        Some(g) => (rpm_scale(g.redline_rpm), g.rpm as f32, true),
        None => (s.units.speed_scale(), r.speed * s.units.per_mps(), false),
    };
    if s.needle_revs != revs {
        s.needle = target_val;
        s.needle_revs = revs;
    } else {
        let dt = s
            .last_draw
            .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32());
        s.needle = ease_needle(s.needle, target_val, dt);
    }
    s.last_draw = Some(now);
    let frac = (s.needle / f32::from(scale.top)).clamp(0.0, 1.0);
    let ui_scale = (ov.height / 1080.0).max(0.5) * s.scale;
    match s.layout {
        SpeedoLayout::Dial => {
            draw_dial_canvas(ov, &mut s, &r, scale, frac, ui_scale, DialStyle::Classic)
        }
        SpeedoLayout::Forza => {
            draw_dial_canvas(ov, &mut s, &r, scale, frac, ui_scale, DialStyle::Forza)
        }
        SpeedoLayout::Nfs => {
            draw_dial_canvas(ov, &mut s, &r, scale, frac, ui_scale, DialStyle::Nfs)
        }
        SpeedoLayout::Man6 => draw_man6(
            ov,
            &r,
            s.units,
            s.odometer_strip(ov, ui_scale),
            s.colors,
            ui_scale,
            s.opacity,
            s.pos_x,
            s.pos_y,
        ),
        SpeedoLayout::Gear => {
            draw_gear_only(ov, &r, s.colors, ui_scale, s.opacity, s.pos_x, s.pos_y)
        }
        SpeedoLayout::Off => {}
    }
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

fn draw_dial_canvas(
    ov: &Overlay,
    s: &mut State,
    r: &Reading,
    scale: Scale,
    frac: f32,
    ui_scale: f32,
    style: DialStyle,
) {
    let mut gauges = Vec::with_capacity(2);
    if let Some(nos) = r.nos {
        gauges.push(GaugeLevel {
            kind: GaugeKind::Nos,
            percent: (nos.clamp(0.0, 1.0) * 100.0).round() as u8,
        });
    }
    if let Some((fuel, electric)) = r.fuel {
        gauges.push(GaugeLevel {
            kind: if electric {
                GaugeKind::Charge
            } else {
                GaugeKind::Fuel
            },
            percent: (fuel.clamp(0.0, 1.0) * 100.0).round() as u8,
        });
    }
    let d = Dial {
        scale: dial::Scale {
            top: scale.top,
            step: scale.step,
            per: scale.per,
            red: (scale.red_frac * 1000.0).round().clamp(0.0, 1000.0) as u16,
        },
        needle: (frac * 1000.0).round().clamp(0.0, 1000.0) as u16,
        gear: gear_text(r),
        manual: r.gearbox.map(|g| g.manual),
        speed: (r.speed * s.units.per_mps()).round().max(0.0) as u32,
        unit: s.units.label(),
        odometer: s.odometer(),
        alert: r.gearbox.is_some_and(|g| g.refused),
        gauges,
        colors: s.colors,
    };
    let k = (ui_scale * 0.90).clamp(0.45, 2.5);
    let k_bits = k.to_bits();

    let needs_render = match s.canvas.as_ref() {
        Some(c) => c.style != style || c.dial != d || c.k_bits != k_bits,
        None => true,
    };

    if needs_render {
        let (rgba, w, h) = s.painter.render(style, &d, k);
        let recreate = s.canvas.as_ref().is_none_or(|c| c.w != w || c.h != h);
        let id = if recreate {
            if let Some(old) = s.canvas.take() {
                unsafe { (ov.canvas_destroy)(ov.ctx, old.id) };
            }
            unsafe { (ov.canvas_create)(ov.ctx, w, h) }
        } else {
            s.canvas.as_ref().map_or(0, |c| c.id)
        };
        if id == 0 {
            return;
        }
        let ok = unsafe { (ov.canvas_update)(ov.ctx, id, rgba.as_ptr(), rgba.len(), w * 4) };
        if ok == 0 {
            unsafe { (ov.canvas_destroy)(ov.ctx, id) };
            s.canvas = None;
            return;
        }
        s.canvas = Some(CanvasCache {
            id,
            w,
            h,
            style,
            dial: d,
            k_bits,
        });
    }

    if let Some(c) = s.canvas.as_ref() {
        let (x, y) = position_rect(
            ov.width, ov.height, c.w as f32, c.h as f32, ui_scale, s.pos_x, s.pos_y,
        );
        unsafe {
            (ov.canvas_draw)(
                ov.ctx, c.id, x, y, c.w as f32, c.h as f32, 1.0, 1.0, 1.0, s.opacity,
            );
        }
    }
}

fn rgb_f(c: Option<[u8; 3]>, fallback: [f32; 4]) -> [f32; 4] {
    match c {
        Some([r, g, b]) => [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            fallback[3],
        ],
        None => fallback,
    }
}

fn draw_gear_only(
    ov: &Overlay,
    r: &Reading,
    colors: DialColors,
    s: f32,
    opacity: f32,
    pos_x: f32,
    pos_y: f32,
) {
    let w = 78.0 * s;
    let h = 76.0 * s;
    let (x, y) = position_rect(ov.width, ov.height, w, h, s, pos_x, pos_y);
    let a = opacity.clamp(0.1, 1.0);
    let fade = |col: [f32; 4]| [col[0], col[1], col[2], col[3] * a];
    let alert = r.gearbox.is_some_and(|g| g.refused || g.stalled);

    let border = if alert {
        [0.95, 0.30, 0.25, 0.90]
    } else {
        [0.35, 0.42, 0.52, 0.72]
    };
    unsafe {
        (ov.rect)(ov.ctx, x, y, w, h, 0.05, 0.06, 0.08, 0.84 * a, 10.0 * s);
        (ov.outline)(
            ov.ctx,
            x,
            y,
            w,
            h,
            border[0],
            border[1],
            border[2],
            border[3] * a,
            10.0 * s,
            1.6 * s,
        );
    }

    let g_col = if alert {
        [0.95, 0.32, 0.28, 1.0]
    } else {
        rgb_f(colors.gear, [0.96, 0.98, 1.0, 1.0])
    };
    draw_text(
        ov,
        x + w * 0.5,
        y + 8.0 * s,
        &gear_text(r),
        2.15 * s,
        fade(g_col),
        1,
    );

    let tag = match r.gearbox {
        Some(g) if g.stalled => "STALL",
        Some(g) if g.manual => "MAN",
        Some(_) => "AUTO",
        None => "",
    };
    if !tag.is_empty() {
        let tag_col = if r.gearbox.is_some_and(|g| g.stalled) {
            [0.96, 0.32, 0.26, 0.98]
        } else if r.gearbox.is_some_and(|g| g.manual) {
            [1.0, 0.68, 0.26, 0.95]
        } else {
            [0.62, 0.72, 0.84, 0.88]
        };
        draw_text(
            ov,
            x + w * 0.5,
            y + 47.0 * s,
            tag,
            0.72 * s,
            fade(tag_col),
            1,
        );
    }

    // Thin RPM strip at the bottom of the gear badge.
    let pad = 8.0 * s;
    let bar_x = x + pad;
    let bar_w = w - pad * 2.0;
    let bar_y = y + h - 10.0 * s;
    let bar_h = 4.5 * s;
    let share = match r.gearbox {
        Some(g) if g.redline_rpm > 0 => (g.rpm as f32 / g.redline_rpm as f32).clamp(0.0, 1.0),
        _ => 0.0,
    };
    let bar_col = if share >= 0.92 {
        rgb_f(colors.redline, [0.94, 0.30, 0.26, 0.98])
    } else if share >= 0.78 {
        rgb_f(colors.mid, [1.0, 0.77, 0.36, 0.95])
    } else {
        rgb_f(colors.low, [0.36, 0.87, 0.51, 0.95])
    };
    unsafe {
        (ov.rect)(
            ov.ctx,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            0.16,
            0.19,
            0.24,
            0.85 * a,
            2.0 * s,
        );
        if share > 0.01 {
            (ov.rect)(
                ov.ctx,
                bar_x,
                bar_y,
                bar_w * share,
                bar_h,
                bar_col[0],
                bar_col[1],
                bar_col[2],
                bar_col[3] * a,
                2.0 * s,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_man6(
    ov: &Overlay,
    r: &Reading,
    units: SpeedoUnits,
    odometer: Option<OdoStrip>,
    colors: DialColors,
    s: f32,
    opacity: f32,
    pos_x: f32,
    pos_y: f32,
) {
    let w = 186.0 * s;
    let extra_rows = usize::from(r.nos.is_some()) + usize::from(r.fuel.is_some());
    let odo_h = if odometer.is_some() { 22.0 } else { 0.0 };
    let h = (84.0 + odo_h + extra_rows as f32 * 26.0) * s;
    let (x, y) = position_rect(ov.width, ov.height, w, h, s, pos_x, pos_y);
    let pad = 10.0 * s;
    let a = opacity.clamp(0.1, 1.0);
    let fade = |col: [f32; 4]| [col[0], col[1], col[2], col[3] * a];

    unsafe {
        (ov.rect)(ov.ctx, x, y, w, h, 0.05, 0.06, 0.08, 0.82 * a, 8.0 * s);
        (ov.outline)(
            ov.ctx,
            x,
            y,
            w,
            h,
            0.35,
            0.40,
            0.48,
            0.65 * a,
            8.0 * s,
            1.5 * s,
        );
    }

    let alert = r.gearbox.is_some_and(|g| g.refused || g.stalled);
    let g_col = if alert {
        [0.95, 0.32, 0.28, 1.0]
    } else {
        rgb_f(colors.gear, [0.96, 0.98, 1.0, 1.0])
    };
    draw_text(
        ov,
        x + pad,
        y + 8.0 * s,
        &gear_text(r),
        1.35 * s,
        fade(g_col),
        0,
    );
    if let Some(g) = r.gearbox {
        let mode = if g.stalled {
            "STALLED"
        } else if g.manual {
            "MANUAL"
        } else {
            "AUTO"
        };
        let m_col = if alert {
            [0.95, 0.32, 0.28, 1.0]
        } else {
            [1.0, 0.62, 0.26, 0.95]
        };
        draw_text(
            ov,
            x + 42.0 * s,
            y + 11.0 * s,
            mode,
            0.82 * s,
            fade(m_col),
            0,
        );
        let rpm_s = format!("{:>4}", (g.rpm + 5) / 10 * 10);
        draw_text(
            ov,
            x + w - pad,
            y + 11.0 * s,
            &rpm_s,
            0.85 * s,
            fade([0.85, 0.90, 0.96, 0.95]),
            2,
        );
    }

    let spd = (r.speed * units.per_mps()).round() as u32;
    draw_text(
        ov,
        x + pad,
        y + 36.0 * s,
        &format!("{spd:>3}"),
        1.40 * s,
        fade([0.96, 0.98, 1.0, 1.0]),
        0,
    );
    draw_text(
        ov,
        x + 74.0 * s,
        y + 44.0 * s,
        units.label(),
        0.85 * s,
        fade(rgb_f(colors.low, [0.36, 0.88, 0.52, 0.95])),
        0,
    );

    // Segmented rev bar (low -> mid -> redline).
    let bar_x = x + pad;
    let bar_w = w - pad * 2.0;
    let mut bar_y = y + 66.0 * s;
    let bar_h = 8.0 * s;
    let share = match r.gearbox {
        Some(g) if g.redline_rpm > 0 => (g.rpm as f32 / g.redline_rpm as f32).clamp(0.0, 1.0),
        _ => (r.speed * units.per_mps() / f32::from(units.speed_scale().top)).clamp(0.0, 1.0),
    };
    let low_c = rgb_f(colors.low, [0.36, 0.87, 0.51, 0.95]);
    let mid_c = rgb_f(colors.mid, [1.0, 0.77, 0.36, 0.95]);
    let red_c = rgb_f(colors.redline, [0.92, 0.33, 0.28, 0.98]);
    unsafe {
        (ov.rect)(
            ov.ctx,
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            0.16,
            0.19,
            0.24,
            0.85 * a,
            3.0 * s,
        );
    }
    let g_part = share.min(0.8);
    if g_part > 0.001 {
        unsafe {
            (ov.rect)(
                ov.ctx,
                bar_x,
                bar_y,
                bar_w * g_part,
                bar_h,
                low_c[0],
                low_c[1],
                low_c[2],
                low_c[3] * a,
                2.0 * s,
            );
        }
    }
    if share > 0.8 {
        let y_part = share.min(0.92) - 0.8;
        unsafe {
            (ov.rect)(
                ov.ctx,
                bar_x + bar_w * 0.8,
                bar_y,
                bar_w * y_part,
                bar_h,
                mid_c[0],
                mid_c[1],
                mid_c[2],
                mid_c[3] * a,
                2.0 * s,
            );
        }
    }
    if share > 0.92 {
        let r_part = share - 0.92;
        unsafe {
            (ov.rect)(
                ov.ctx,
                bar_x + bar_w * 0.92,
                bar_y,
                bar_w * r_part,
                bar_h,
                red_c[0],
                red_c[1],
                red_c[2],
                red_c[3] * a,
                2.0 * s,
            );
        }
    }

    if let Some(strip) = odometer {
        bar_y += 14.0 * s;
        let col = fade([0.69, 0.72, 0.78, 0.95]);
        draw_text(ov, bar_x, bar_y, "ODO", 0.72 * s, col, 0);
        let (sw, sh) = (strip.w as f32, strip.h as f32);
        let (sx, sy) = ((bar_x + bar_w - sw).round(), (bar_y - 1.5 * s).round());
        unsafe { (ov.canvas_draw)(ov.ctx, strip.id, sx, sy, sw, sh, 1.0, 1.0, 1.0, a) };
        bar_y += 6.0 * s;
    }

    let mut draw_bar = |label: &str, lvl: f32, col: [f32; 4]| {
        bar_y += 14.0 * s;
        draw_text(ov, bar_x, bar_y, label, 0.72 * s, fade(col), 0);
        let pct = format!("{}%", (lvl * 100.0).round() as u32);
        draw_text(
            ov,
            bar_x + bar_w,
            bar_y,
            &pct,
            0.72 * s,
            fade([0.94, 0.96, 0.98, 0.95]),
            2,
        );
        bar_y += 14.0 * s;
        unsafe {
            (ov.rect)(
                ov.ctx,
                bar_x,
                bar_y,
                bar_w,
                6.0 * s,
                0.16,
                0.19,
                0.24,
                0.85 * a,
                2.0 * s,
            );
            if lvl > 0.005 {
                (ov.rect)(
                    ov.ctx,
                    bar_x,
                    bar_y,
                    bar_w * lvl.clamp(0.0, 1.0),
                    6.0 * s,
                    col[0],
                    col[1],
                    col[2],
                    col[3] * a,
                    2.0 * s,
                );
            }
        }
    };
    if let Some(nos) = r.nos {
        draw_bar("NOS", nos, rgb_f(colors.nos, [0.47, 0.75, 1.0, 0.95]));
    }
    if let Some((fuel, electric)) = r.fuel {
        let def = if electric {
            [0.36, 0.87, 0.51, 0.95]
        } else {
            [1.0, 0.77, 0.36, 0.95]
        };
        draw_bar(
            if electric { "CHARGE" } else { "FUEL" },
            fuel,
            rgb_f(colors.fuel, def),
        );
    }
}

fn ease_needle(current: f32, target: f32, dt_secs: f32) -> f32 {
    let diff = target - current;
    if diff.abs() <= 0.25 {
        return target;
    }
    if dt_secs <= 0.0 {
        return current;
    }
    let steps = (dt_secs * 60.0).clamp(0.0, 4.0);
    let alpha = 1.0 - (1.0 - NEEDLE_EASE).powf(steps);
    let next = current + diff * alpha;
    if (target - next).abs() <= 0.25 {
        target
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_needle_is_frame_rate_independent_and_snaps_when_converged() {
        // One 60 Hz step matches the original NEEDLE_EASE factor.
        let one_60 = ease_needle(0.0, 1000.0, 1.0 / 60.0);
        assert!((one_60 - 350.0).abs() < 1e-2);
        // Four 240 Hz steps (e.g. 4x frame gen) match one 60 Hz step.
        let mut four_240 = 0.0;
        for _ in 0..4 {
            four_240 = ease_needle(four_240, 1000.0, 1.0 / 240.0);
        }
        assert!((four_240 - one_60).abs() < 1e-2);
        // Zero-dt burst present leaves needle untouched; tiny residual snaps cleanly.
        assert_eq!(ease_needle(500.0, 1000.0, 0.0), 500.0);
        assert_eq!(ease_needle(999.8, 1000.0, 1.0 / 240.0), 1000.0);
    }

    #[test]
    fn position_rect_maps_percentage_across_screen() {
        // 1920x1080, 300x300 dial, ui_scale=1.0 -> margin=20, span_x=1580, span_y=740
        assert_eq!(
            position_rect(1920.0, 1080.0, 300.0, 300.0, 1.0, 0.0, 0.0),
            (20.0, 20.0)
        );
        assert_eq!(
            position_rect(1920.0, 1080.0, 300.0, 300.0, 1.0, 100.0, 100.0),
            (1600.0, 760.0)
        );
        assert_eq!(
            position_rect(1920.0, 1080.0, 300.0, 300.0, 1.0, 50.0, 50.0),
            (810.0, 390.0)
        );
        // Default (98, 84) lifts cleanly above the bottom-right corner prompts.
        let (dx, dy) = position_rect(1920.0, 1080.0, 300.0, 300.0, 1.0, 98.0, 84.0);
        assert!(dx < 1600.0 && dx > 1550.0);
        assert!(dy < 660.0 && dy > 620.0);
    }
}
