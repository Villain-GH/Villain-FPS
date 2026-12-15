//! Vehicle speedometer overlay for PengVIn (`Listeners::overlay`):
//! - Round dial layout (default): RPM/speed arc, redline band, ticks & numbers, eased needle,
//!   center gear ring, MAN/AUTO tag, big speed readout, and curved NOS + Fuel/Charge side arcs.
//! - Compact `man6` layout: gear, mode, RPM, speed, segmented rev bar, NOS & Fuel/Charge bars.

use std::f32::consts::PI;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::hud::{Overlay, Utf8};

use crate::config::{Config, SpeedoLayout, SpeedoUnits};
use crate::manual_gearbox::{self, GearboxShown};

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
    speed: 25.5,
    forward: Some(25.5),
    gearbox: Some(GearboxShown {
        gear: 3,
        manual: true,
        rpm: 3400,
        redline_rpm: 7000,
        refused: false,
    }),
    reversing: false,
    nos: Some(0.64),
    fuel: Some((0.38, false)),
};

struct State {
    units: SpeedoUnits,
    layout: SpeedoLayout,
    scale: f32,
    demo: bool,
    last: Option<Instant>,
    needle: f32,
    needle_revs: bool,
    gearbox: Option<GearboxShown>,
    reading: Option<Reading>,
    nos_seen: bool,
    fuel_start: Option<f32>,
    fuel_seen: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    units: SpeedoUnits::Mph,
    layout: SpeedoLayout::Dial,
    scale: 1.0,
    demo: false,
    last: None,
    needle: 0.0,
    needle_revs: false,
    gearbox: None,
    reading: None,
    nos_seen: false,
    fuel_start: None,
    fuel_seen: false,
});

pub fn apply_config(cfg: &Config) {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    s.units = cfg.speedometer;
    s.layout = cfg.speedometer_layout;
    s.scale = cfg.speedometer_scale;
    s.demo = cfg.speedometer_demo;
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

fn gear_text(r: &Reading) -> String {
    match r.gearbox {
        Some(g) if g.gear == 0 => "R".to_owned(),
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
    fn sample(&mut self, base: usize) -> Option<Reading> {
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
            self.needle = 0.0;
            self.nos_seen = false;
            self.fuel_start = None;
            self.fuel_seen = false;
            return self.demo.then_some(DEMO);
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
        let gearbox = match manual_gearbox::gearbox_shown() {
            Some(g) => {
                self.gearbox = Some(g);
                Some(g)
            }
            None => self.gearbox.map(|g| GearboxShown {
                refused: false,
                ..g
            }),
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
    if s.units == SpeedoUnits::Off || ov.width <= 0.0 || ov.height <= 0.0 {
        return;
    }
    let now = Instant::now();
    if s.last.is_none_or(|t| now.duration_since(t) >= EVERY) {
        s.last = Some(now);
        s.reading = s.sample(base);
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
        s.needle += (target_val - s.needle) * NEEDLE_EASE;
    }
    let frac = (s.needle / f32::from(scale.top)).clamp(0.0, 1.0);
    let ui_scale = (ov.height / 1080.0).max(0.5) * s.scale;
    match s.layout {
        SpeedoLayout::Dial => draw_dial(ov, &r, s.units, scale, frac, ui_scale),
        SpeedoLayout::Man6 => draw_man6(ov, &r, s.units, ui_scale),
    }
}

fn draw_arc(
    ov: &Overlay,
    cx: f32,
    cy: f32,
    radius: f32,
    a0: f32,
    a1: f32,
    steps: usize,
    thickness: f32,
    rgba: [f32; 4],
) {
    if steps == 0 || (a1 - a0).abs() < 1e-4 {
        return;
    }
    for i in 0..steps {
        let t0 = a0 + (a1 - a0) * (i as f32 / steps as f32);
        let t1 = a0 + (a1 - a0) * ((i + 1) as f32 / steps as f32);
        let x0 = cx + radius * t0.cos();
        let y0 = cy + radius * t0.sin();
        let x1 = cx + radius * t1.cos();
        let y1 = cy + radius * t1.sin();
        unsafe {
            (ov.line)(
                ov.ctx, x0, y0, x1, y1, rgba[0], rgba[1], rgba[2], rgba[3], thickness,
            );
        }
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

fn draw_dial(ov: &Overlay, r: &Reading, units: SpeedoUnits, scale: Scale, frac: f32, s: f32) {
    let radius = 84.0 * s;
    let margin = 34.0 * s;
    let cx = ov.width - margin - radius;
    let cy = ov.height - margin - radius;

    // Backing disc + outer bezel ring.
    unsafe {
        (ov.circle)(ov.ctx, cx, cy, radius, 0.05, 0.06, 0.08, 0.80, 0.0);
        (ov.circle)(ov.ctx, cx, cy, radius, 0.35, 0.40, 0.48, 0.70, 2.0 * s);
    }

    // Main sweep: 135 deg (bottom-left) clockwise 270 deg to 405 deg (bottom-right).
    let start_ang = 135.0_f32.to_radians();
    let sweep = 270.0_f32.to_radians();
    let arc_r = radius * 0.83;

    // Dim track + redline segment.
    let red_start = start_ang + sweep * scale.red_frac;
    let end_ang = start_ang + sweep;
    draw_arc(ov, cx, cy, arc_r, start_ang, red_start, 36, 4.0 * s, [0.30, 0.34, 0.40, 0.55]);
    draw_arc(ov, cx, cy, arc_r, red_start, end_ang, 16, 4.5 * s, [0.92, 0.28, 0.25, 0.85]);

    // Active filled sweep up to needle.
    if frac > 0.005 {
        let cur_ang = start_ang + sweep * frac;
        let fill_col = if frac >= scale.red_frac {
            [0.95, 0.33, 0.28, 0.95]
        } else {
            [0.95, 0.97, 1.0, 0.90]
        };
        draw_arc(
            ov,
            cx,
            cy,
            arc_r,
            start_ang,
            cur_ang,
            ((frac * 44.0) as usize).max(2),
            4.5 * s,
            fill_col,
        );
    }

    // Ticks & scale numbers.
    let steps = (scale.top / scale.step.max(1)) as usize;
    for i in 0..=steps {
        let f = i as f32 / steps.max(1) as f32;
        let ang = start_ang + sweep * f;
        let in_red = f >= scale.red_frac;
        let col = if in_red {
            [0.95, 0.34, 0.30, 0.95]
        } else {
            [0.85, 0.89, 0.95, 0.85]
        };
        let r0 = radius * 0.72;
        let r1 = radius * 0.86;
        unsafe {
            (ov.line)(
                ov.ctx,
                cx + r0 * ang.cos(),
                cy + r0 * ang.sin(),
                cx + r1 * ang.cos(),
                cy + r1 * ang.sin(),
                col[0],
                col[1],
                col[2],
                col[3],
                2.0 * s,
            );
        }
        let label_r = radius * 0.59;
        let val = (i as u32 * u32::from(scale.step)) / u32::from(scale.per.max(1));
        let lbl = val.to_string();
        draw_text(
            ov,
            cx + label_r * ang.cos(),
            cy + label_r * ang.sin() - 6.0 * s,
            &lbl,
            0.72 * s,
            col,
            1,
        );
    }

    // Curved NOS & Fuel/Charge side arcs wrapping the left rim.
    let mut side_gauges: [Option<(f32, [f32; 4], &'static str)>; 2] = [None, None];
    let mut idx = 0;
    if let Some(nos) = r.nos {
        side_gauges[idx] = Some((nos, [0.45, 0.76, 1.0, 0.95], "N"));
        idx += 1;
    }
    if let Some((fuel, electric)) = r.fuel {
        let col = if electric {
            [0.36, 0.88, 0.52, 0.95]
        } else {
            [1.0, 0.77, 0.36, 0.95]
        };
        side_gauges[idx] = Some((fuel, col, if electric { "E" } else { "F" }));
    }
    for (g_idx, item) in side_gauges.iter().flatten().enumerate() {
        let (lvl, col, tag) = *item;
        let gr = radius + (10.0 + g_idx as f32 * 10.0) * s;
        let g_start = 152.0_f32.to_radians();
        let g_end = 216.0_f32.to_radians();
        draw_arc(ov, cx, cy, gr, g_start, g_end, 16, 4.5 * s, [0.16, 0.19, 0.24, 0.75]);
        if lvl > 0.01 {
            draw_arc(
                ov,
                cx,
                cy,
                gr,
                g_start,
                g_start + (g_end - g_start) * lvl.clamp(0.0, 1.0),
                ((lvl * 16.0) as usize).max(2),
                4.5 * s,
                col,
            );
        }
        draw_text(
            ov,
            cx + (gr + 2.0 * s) * (g_end + 0.08).cos(),
            cy + (gr + 2.0 * s) * (g_end + 0.08).sin() - 6.0 * s,
            tag,
            0.65 * s,
            col,
            1,
        );
    }

    // Needle.
    let n_ang = start_ang + sweep * frac;
    let tail = -radius * 0.14;
    let tip = radius * 0.76;
    let n_col = if r.gearbox.is_some_and(|g| g.refused) || frac >= scale.red_frac {
        [0.98, 0.32, 0.28, 1.0]
    } else {
        [1.0, 0.56, 0.22, 1.0]
    };
    unsafe {
        (ov.line)(
            ov.ctx,
            cx + tail * n_ang.cos(),
            cy + tail * n_ang.sin(),
            cx + tip * n_ang.cos(),
            cy + tip * n_ang.sin(),
            n_col[0],
            n_col[1],
            n_col[2],
            n_col[3],
            3.0 * s,
        );
    }

    // Center gear ring.
    let alert = r.gearbox.is_some_and(|g| g.refused);
    let ring_col = if alert {
        [0.95, 0.30, 0.26, 1.0]
    } else {
        [0.86, 0.90, 0.96, 0.85]
    };
    let gear_r = 18.0 * s;
    unsafe {
        (ov.circle)(ov.ctx, cx, cy, gear_r, 0.07, 0.08, 0.11, 0.95, 0.0);
        (ov.circle)(ov.ctx, cx, cy, gear_r, ring_col[0], ring_col[1], ring_col[2], ring_col[3], 1.8 * s);
    }
    let gtxt = gear_text(r);
    draw_text(ov, cx, cy - 10.0 * s, &gtxt, 1.15 * s, ring_col, 1);

    // Mode tag (MAN / AUTO) just below gear ring.
    if let Some(g) = r.gearbox {
        let mode = if g.manual { "MAN" } else { "AUTO" };
        let mcol = if alert {
            [0.95, 0.30, 0.26, 1.0]
        } else if g.manual {
            [1.0, 0.62, 0.26, 0.95]
        } else {
            [0.65, 0.72, 0.80, 0.90]
        };
        draw_text(ov, cx, cy + 21.0 * s, mode, 0.68 * s, mcol, 1);
    }

    // Big speed digits + units at bottom cutout.
    let spd = (r.speed * units.per_mps()).round() as u32;
    let spd_s = spd.to_string();
    draw_text(ov, cx, cy + 36.0 * s, &spd_s, 1.45 * s, [0.96, 0.98, 1.0, 1.0], 1);
    draw_text(
        ov,
        cx,
        cy + 61.0 * s,
        units.label(),
        0.65 * s,
        [0.36, 0.88, 0.52, 0.92],
        1,
    );
}

fn draw_man6(ov: &Overlay, r: &Reading, units: SpeedoUnits, s: f32) {
    let w = 186.0 * s;
    let extra_rows = usize::from(r.nos.is_some()) + usize::from(r.fuel.is_some());
    let h = (84.0 + extra_rows as f32 * 26.0) * s;
    let x = ov.width - 28.0 * s - w;
    let y = ov.height - 28.0 * s - h;
    let pad = 10.0 * s;

    unsafe {
        (ov.rect)(ov.ctx, x, y, w, h, 0.05, 0.06, 0.08, 0.82, 8.0 * s);
        (ov.outline)(ov.ctx, x, y, w, h, 0.35, 0.40, 0.48, 0.65, 8.0 * s, 1.5 * s);
    }

    let alert = r.gearbox.is_some_and(|g| g.refused);
    let g_col = if alert {
        [0.95, 0.32, 0.28, 1.0]
    } else {
        [0.96, 0.98, 1.0, 1.0]
    };
    draw_text(ov, x + pad, y + 8.0 * s, &gear_text(r), 1.35 * s, g_col, 0);
    if let Some(g) = r.gearbox {
        let mode = if g.manual { "MANUAL" } else { "AUTO" };
        let m_col = if alert {
            [0.95, 0.32, 0.28, 1.0]
        } else {
            [1.0, 0.62, 0.26, 0.95]
        };
        draw_text(ov, x + 42.0 * s, y + 11.0 * s, mode, 0.82 * s, m_col, 0);
        let rpm_s = format!("{:>4}", (g.rpm + 5) / 10 * 10);
        draw_text(ov, x + w - pad, y + 11.0 * s, &rpm_s, 0.85 * s, [0.85, 0.90, 0.96, 0.95], 2);
    }

    let spd = (r.speed * units.per_mps()).round() as u32;
    draw_text(ov, x + pad, y + 36.0 * s, &format!("{spd:>3}"), 1.40 * s, [0.96, 0.98, 1.0, 1.0], 0);
    draw_text(
        ov,
        x + 74.0 * s,
        y + 44.0 * s,
        units.label(),
        0.85 * s,
        [0.36, 0.88, 0.52, 0.95],
        0,
    );

    // Segmented rev bar (green -> gold -> red).
    let bar_x = x + pad;
    let bar_w = w - pad * 2.0;
    let mut bar_y = y + 66.0 * s;
    let bar_h = 8.0 * s;
    let share = match r.gearbox {
        Some(g) if g.redline_rpm > 0 => (g.rpm as f32 / g.redline_rpm as f32).clamp(0.0, 1.0),
        _ => (r.speed * units.per_mps() / f32::from(units.speed_scale().top)).clamp(0.0, 1.0),
    };
    unsafe {
        (ov.rect)(ov.ctx, bar_x, bar_y, bar_w, bar_h, 0.16, 0.19, 0.24, 0.85, 3.0 * s);
    }
    let g_part = share.min(0.8);
    if g_part > 0.001 {
        unsafe {
            (ov.rect)(ov.ctx, bar_x, bar_y, bar_w * g_part, bar_h, 0.36, 0.87, 0.51, 0.95, 2.0 * s);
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
                1.0,
                0.77,
                0.36,
                0.95,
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
                0.92,
                0.33,
                0.28,
                0.98,
                2.0 * s,
            );
        }
    }

    let mut draw_bar = |label: &str, lvl: f32, col: [f32; 4]| {
        bar_y += 14.0 * s;
        draw_text(ov, bar_x, bar_y, label, 0.72 * s, col, 0);
        let pct = format!("{}%", (lvl * 100.0).round() as u32);
        draw_text(ov, bar_x + bar_w, bar_y, &pct, 0.72 * s, [0.94, 0.96, 0.98, 0.95], 2);
        bar_y += 14.0 * s;
        unsafe {
            (ov.rect)(ov.ctx, bar_x, bar_y, bar_w, 6.0 * s, 0.16, 0.19, 0.24, 0.85, 2.0 * s);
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
                    col[3],
                    2.0 * s,
                );
            }
        }
    };
    if let Some(nos) = r.nos {
        draw_bar("NOS", nos, [0.47, 0.75, 1.0, 0.95]);
    }
    if let Some((fuel, electric)) = r.fuel {
        draw_bar(
            if electric { "CHARGE" } else { "FUEL" },
            fuel,
            if electric {
                [0.36, 0.87, 0.51, 0.95]
            } else {
                [1.0, 0.77, 0.36, 0.95]
            },
        );
    }
    let _ = PI;
}
