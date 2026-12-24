//! Anti-aliased CPU RGBA8 speedometer dial renderers:
//! - `Classic` (`speedometer_layout = dial`): original round dial with ticks, numbers, redline band,
//!   needle, gear ring, MAN/AUTO, slanted digital speed, and curved NOS + Fuel/Charge bars.
//! - `Forza` (`speedometer_layout = forza`): Forza Horizon/Motorsport-inspired sweeping tach arc
//!   with solid glowing fill, bold gear badge, and oversized digital speed readout.
//! - `Nfs` (`speedometer_layout = nfs`): Need for Speed-inspired segmented neon cyan/magenta/red
//!   RPM blocks, glowing NOS bar, angled gear badge, and shift-light flash at redline.

pub(crate) mod drums;
pub(crate) mod font;
mod forza;
mod nfs;

pub use drums::Odometer;

pub(crate) const CELL_W: u32 = 12;

/// The dial's square, in the units it is designed in.
pub(super) const SIZE: f32 = 156.0;
/// The panel's pixels before scaling for one of the designed units.
pub(super) const ZOOM: f32 = 4.0 / 3.0;
const READOUT_H: f32 = 26.0;
/// The dial and the strip, in the panel's units before scaling.
pub const HEIGHT: u32 = ((SIZE + READOUT_H) * ZOOM + 0.5) as u32;
pub(super) const READOUT_W: f32 = 41.0;
pub(super) const READOUT_GAP: f32 = 5.0;
pub(super) const ICON: f32 = 14.0;

pub(super) const RADIUS: f32 = SIZE * 0.5 * 0.96;
pub(super) const BAR: f32 = 5.0;
pub(super) const BAR_GAP: f32 = 4.0;
pub(super) const BAR_FROM: f32 = 125.0 * std::f32::consts::PI / 180.0;
pub(super) const BAR_TO: f32 = 235.0 * std::f32::consts::PI / 180.0;

const START: f32 = 135.0 * std::f32::consts::PI / 180.0;
const SWEEP: f32 = 270.0 * std::f32::consts::PI / 180.0;
pub(super) const TAU: f32 = std::f32::consts::TAU;
const SUBS: f32 = 5.0;
pub(super) const SLANT: f32 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Classic,
    Forza,
    Nfs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scale {
    pub top: u16,
    pub step: u16,
    pub per: u16,
    pub red: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Nos,
    Fuel,
    Charge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    pub kind: Kind,
    pub percent: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Colors {
    pub low: Option<[u8; 3]>,
    pub mid: Option<[u8; 3]>,
    pub redline: Option<[u8; 3]>,
    pub needle: Option<[u8; 3]>,
    pub gear: Option<[u8; 3]>,
    pub nos: Option<[u8; 3]>,
    pub fuel: Option<[u8; 3]>,
}

pub(super) fn rgb_or(custom: Option<[u8; 3]>, fallback: Rgb) -> Rgb {
    match custom {
        Some([r, g, b]) => [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ],
        None => fallback,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dial {
    pub scale: Scale,
    /// Where the needle stands on the sweep, in thousandths.
    pub needle: u16,
    pub gear: String,
    /// Manual or automatic, when the gearbox is read.
    pub manual: Option<bool>,
    /// The speed, in the units `unit` names.
    pub speed: u32,
    pub unit: &'static str,
    /// The total distance, or `None` when the odometer is off.
    pub odometer: Option<Odometer>,
    /// A downshift was refused: the gear's ring goes red.
    pub alert: bool,
    /// The bars, the first nearest the dial.
    pub gauges: Vec<Level>,
    /// Optional per-zone custom colors (`None` uses the style's built-in palette).
    pub colors: Colors,
}

/// The middle of bar `i`'s width, from the dial's centre.
pub(super) fn bar_radius(i: usize) -> f32 {
    RADIUS + BAR_GAP + BAR / 2.0 + (BAR + BAR_GAP) * i as f32
}

impl Dial {
    /// The width of the dial and the bars round it in the panel's units before scaling.
    pub fn width(&self) -> u32 {
        let out = match self.gauges.len() {
            0 => 0.0,
            n => {
                let readouts = n as f32 * (READOUT_W + READOUT_GAP) + READOUT_GAP - SIZE / 2.0;
                (bar_radius(n - 1) + BAR / 2.0 - SIZE / 2.0)
                    .max(readouts)
                    .ceil()
                    + 1.0
            }
        };
        ((SIZE + out) * ZOOM).round() as u32
    }
}

pub(super) type Rgb = [f32; 3];

pub(super) const DIM: Rgb = [0.17, 0.19, 0.25];
pub(super) const TICK: Rgb = [0.82, 0.84, 0.88];
pub(super) const BAND: Rgb = [0.93, 0.27, 0.35];
pub(super) const NEEDLE: Rgb = [0.96, 0.97, 0.99];
pub(super) const GEAR: Rgb = [0.24, 0.90, 0.60];
pub(super) const GEAR_ALERT: Rgb = [1.0, 0.30, 0.26];
pub(super) const WHITE: Rgb = [240.0 / 255.0, 244.0 / 255.0, 250.0 / 255.0];
pub(super) const ZEROS: Rgb = [0.43, 0.45, 0.50];
pub(super) const LABEL: Rgb = [176.0 / 255.0, 184.0 / 255.0, 198.0 / 255.0];
pub(super) const MANUAL: Rgb = [1.0, 150.0 / 255.0, 60.0 / 255.0];
pub(super) const NOS: Rgb = [120.0 / 255.0, 190.0 / 255.0, 1.0];
pub(super) const FUEL: Rgb = [1.0, 196.0 / 255.0, 92.0 / 255.0];
pub(super) const CHARGE: Rgb = [110.0 / 255.0, 235.0 / 255.0, 140.0 / 255.0];
pub(super) const GLASS: Rgb = [0.0, 0.0, 0.0];

pub(super) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|n| a[n] + (b[n] - a[n]) * t)
}

pub(super) fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 inside, 0 outside, a pixel wide edge at `edge` from the shape's middle.
pub(super) fn inside(dist: f32, edge: f32) -> f32 {
    1.0 - smooth(edge - 0.75, edge + 0.75, dist)
}

/// How far along a sweep `(start, sweep)` a direction `(dx, dy)` from centre is.
pub(super) fn along_sweep(dx: f32, dy: f32, start: f32, sweep: f32) -> f32 {
    let mut angle = (dy.atan2(dx) - start).rem_euclid(TAU);
    if angle > TAU - 0.06 {
        angle -= TAU;
    }
    angle / sweep
}

fn along_scale(dx: f32, dy: f32) -> f32 {
    along_sweep(dx, dy, START, SWEEP)
}

/// `v` rounded to the nearest byte value, clamped to `0..=255`; `as` saturates, and adding a half
/// then truncating rounds like `round()` for everything that is not clamped.
#[inline(always)]
fn to_u8(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// Straight-RGBA8 CPU canvas.
pub(super) struct Canvas<'a> {
    rgba: &'a mut [u8],
    pub(super) width: i32,
    pub(super) height: i32,
    /// Rows that may be painted, the first and one past the last.
    rows: (i32, i32),
}

impl<'a> Canvas<'a> {
    fn new(rgba: &'a mut [u8], width: i32, height: i32) -> Self {
        Self {
            rgba,
            width,
            height,
            rows: (0, height),
        }
    }
}

impl Canvas<'_> {
    /// `colour` at coverage `alpha` over the pixel at `(x, y)` (straight alpha).
    pub(super) fn over(&mut self, x: i32, y: i32, colour: Rgb, alpha: f32) {
        let shown = (0..self.width).contains(&x)
            && (0..self.height).contains(&y)
            && (self.rows.0..self.rows.1).contains(&y);
        if alpha <= 0.0 || !shown {
            return;
        }
        let at = (y * self.width + x) as usize * 4;
        let px = &mut self.rgba[at..at + 4];
        let a = alpha.min(1.0);
        // Opaque paint, or paint over nothing: the colour as it is.
        if a >= 1.0 || px[3] == 0 {
            for n in 0..3 {
                px[n] = to_u8(colour[n] * 255.0);
            }
            px[3] = to_u8(a * 255.0);
            return;
        }
        let keep = f32::from(px[3]) / 255.0 * (1.0 - a);
        let per = 1.0 / (a + keep);
        let (paint, under) = (a * 255.0 * per, keep * per);
        for n in 0..3 {
            px[n] = to_u8(colour[n] * paint + f32::from(px[n]) * under);
        }
        px[3] = to_u8((a + keep) * 255.0);
    }

    /// Calls `each(canvas, x, y, dx, dy, r)` for pixels whose centre is `inner..=outer` from
    /// `centre`. With `arc`, only pixels in the box round that sector (angles `a0 <= a1`) are tried.
    pub(super) fn ring(
        &mut self,
        (cx, cy): (f32, f32),
        inner: f32,
        outer: f32,
        arc: Option<(f32, f32)>,
        mut each: impl FnMut(&mut Self, i32, i32, f32, f32, f32),
    ) {
        if outer <= 0.0 {
            return;
        }
        let inner = inner.max(0.0);
        let (lo, hi) = match arc {
            Some((a0, a1)) if a1 - a0 < TAU => sector_box(inner, outer, a0, a1),
            _ => ((-outer, -outer), (outer, outer)),
        };
        let x0 = ((cx + lo.0 - 1.0).floor() as i32).max(0);
        let y0 = ((cy + lo.1 - 1.0).floor() as i32).max(0);
        let x1 = ((cx + hi.0 + 1.0).ceil() as i32).min(self.width - 1);
        let y1 = ((cy + hi.1 + 1.0).ceil() as i32).min(self.height - 1);
        let (in2, out2) = (inner * inner, outer * outer);
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy;
            if dy2 > out2 {
                continue;
            }
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let r2 = dx * dx + dy2;
                if r2 <= out2 && r2 >= in2 {
                    each(self, x, y, dx, dy, r2.sqrt());
                }
            }
        }
    }

    /// Calls `each(canvas, x, y, along, across)` for pixels within `reach` of the line out of
    /// `centre` along `dir` (a unit vector), `from - 1` to `to + 1` along it.
    pub(super) fn strip(
        &mut self,
        (cx, cy): (f32, f32),
        (dir_x, dir_y): (f32, f32),
        (from, to): (f32, f32),
        reach: f32,
        mut each: impl FnMut(&mut Self, i32, i32, f32, f32),
    ) {
        let (ax, ay) = (cx + dir_x * (from - 1.0), cy + dir_y * (from - 1.0));
        let (bx, by) = (cx + dir_x * (to + 1.0), cy + dir_y * (to + 1.0));
        let x0 = ((ax.min(bx) - reach - 1.0).floor() as i32).max(0);
        let y0 = ((ay.min(by) - reach - 1.0).floor() as i32).max(0);
        let x1 = ((ax.max(bx) + reach + 1.0).ceil() as i32).min(self.width - 1);
        let y1 = ((ay.max(by) + reach + 1.0).ceil() as i32).min(self.height - 1);
        for y in y0..=y1 {
            let dy = y as f32 + 0.5 - cy;
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let along = dx * dir_x + dy * dir_y;
                let across = (dx * dir_y - dy * dir_x).abs();
                if along > from - 1.0 && along < to + 1.0 && across < reach {
                    each(self, x, y, along, across);
                }
            }
        }
    }

    /// The rectangle from `(x0, y0)` to `(x1, y1)`, its edges anti-aliased.
    pub(super) fn rect(
        &mut self,
        (x0, y0): (f32, f32),
        (x1, y1): (f32, f32),
        colour: Rgb,
        alpha: f32,
    ) {
        for y in y0.floor() as i32..y1.ceil() as i32 {
            let high = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).max(0.0);
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let wide = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).max(0.0);
                self.over(x, y, colour, wide * high * alpha);
            }
        }
    }

    /// Rounded rectangle filled with `colour` at `alpha` (and optional outline thickness).
    pub(super) fn rrect(
        &mut self,
        (x0, y0): (f32, f32),
        (x1, y1): (f32, f32),
        radius: f32,
        colour: Rgb,
        alpha: f32,
        stroke: Option<f32>,
    ) {
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let hx = ((x1 - x0) * 0.5 - radius).max(0.0);
        let hy = ((y1 - y0) * 0.5 - radius).max(0.0);
        let pad = stroke.unwrap_or(0.0) + 2.0;
        for y in (y0 - pad).floor() as i32..=(y1 + pad).ceil() as i32 {
            for x in (x0 - pad).floor() as i32..=(x1 + pad).ceil() as i32 {
                let dx = (x as f32 + 0.5 - cx).abs() - hx;
                let dy = (y as f32 + 0.5 - cy).abs() - hy;
                let dist = (dx.max(0.0).hypot(dy.max(0.0))) + dx.max(dy).min(0.0) - radius;
                let cov = match stroke {
                    Some(t) => inside(dist.abs(), t * 0.5),
                    None => inside(dist, 0.0),
                };
                if cov > 0.0 {
                    self.over(x, y, colour, cov * alpha);
                }
            }
        }
    }

    /// The polygon of `points` (even-odd), four samples a pixel each way.
    pub(super) fn polygon(&mut self, points: &[(f32, f32)], colour: Rgb) {
        self.polygon_alpha(points, colour, 1.0);
    }

    pub(super) fn polygon_alpha(&mut self, points: &[(f32, f32)], colour: Rgb, alpha: f32) {
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for &(x, y) in points {
            lo = (lo.0.min(x), lo.1.min(y));
            hi = (hi.0.max(x), hi.1.max(y));
        }
        // Where each edge crosses a sample row; a sample is inside when an odd number lie right of it.
        let mut cross: Vec<f32> = Vec::with_capacity(points.len());
        for y in lo.1.floor() as i32..hi.1.ceil() as i32 {
            let (x0, x1) = (lo.0.floor() as i32, hi.0.ceil() as i32);
            let mut hits = vec![0u32; (x1 - x0).max(0) as usize];
            for sy in 0..4 {
                let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                cross.clear();
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay > py) != (by > py) {
                        cross.push(ax + (py - ay) / (by - ay) * (bx - ax));
                    }
                }
                if cross.is_empty() {
                    continue;
                }
                for (n, x) in (x0..x1).enumerate() {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let right = cross.iter().filter(|&&cx| px < cx).count();
                        hits[n] += (right % 2) as u32;
                    }
                }
            }
            for (n, x) in (x0..x1).enumerate() {
                if hits[n] > 0 {
                    self.over(x, y, colour, (hits[n] as f32 / 16.0) * alpha);
                }
            }
        }
    }

    /// Calls `each` for pixels within `radius + 1.5` of `centre`.
    pub(super) fn disc(
        &mut self,
        (cx, cy): (f32, f32),
        radius: f32,
        each: impl FnMut(&mut Self, i32, i32, f32, f32, f32),
    ) {
        self.ring((cx, cy), 0.0, radius + 1.5, None, each);
    }

    pub(super) fn text(
        &mut self,
        runs: &[(&str, Rgb)],
        centre: f32,
        top: f32,
        size: f32,
        slant: f32,
    ) {
        let cell = CELL_W as f32 * size;
        let count: usize = runs.iter().map(|(text, _)| text.chars().count()).sum();
        let mut left = centre - cell * count as f32 / 2.0;
        for (text, colour) in runs {
            for c in text.chars() {
                if c != ' ' {
                    self.glyph(font::glyph(c), left + size, top, size, slant, *colour);
                }
                left += cell;
            }
        }
    }

    fn glyph(
        &mut self,
        glyph: [[bool; 10]; 18],
        left: f32,
        top: f32,
        size: f32,
        slant: f32,
        colour: Rgb,
    ) {
        let (wide, tall) = (glyph[0].len() as f32, glyph.len() as f32);
        let lean = |v: f32| slant * (14.0 - v);
        let spread = (slant * 14.0 * size).ceil() as i32 + 1;
        for y in top.floor() as i32..(top + tall * size).ceil() as i32 {
            let (v0, v1) = ((y as f32 - top) / size, (y as f32 + 1.0 - top) / size);
            let shift = lean((v0 + v1) / 2.0);
            for x in left.floor() as i32 - spread..(left + wide * size).ceil() as i32 + spread {
                let (u0, u1) = (
                    (x as f32 - left) / size - shift,
                    (x as f32 + 1.0 - left) / size - shift,
                );
                let mut cover = 0.0f32;
                for (gy, row) in glyph
                    .iter()
                    .enumerate()
                    .take(v1.ceil().max(0.0) as usize)
                    .skip(v0.max(0.0) as usize)
                {
                    let high = v1.min(gy as f32 + 1.0) - v0.max(gy as f32);
                    for (gx, &set) in row
                        .iter()
                        .enumerate()
                        .take(u1.ceil().max(0.0) as usize)
                        .skip(u0.max(0.0) as usize)
                    {
                        if set {
                            cover += high * (u1.min(gx as f32 + 1.0) - u0.max(gx as f32));
                        }
                    }
                }
                self.over(x, y, colour, cover / ((u1 - u0) * (v1 - v0)));
            }
        }
    }
}

/// The box `(min, max)`, from the centre, round the ring sector `inner..outer`, angles `a0..=a1`.
fn sector_box(inner: f32, outer: f32, a0: f32, a1: f32) -> ((f32, f32), (f32, f32)) {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    let mut take = |r: f32, a: f32| {
        let (x, y) = (r * a.cos(), r * a.sin());
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    };
    for a in [a0, a1] {
        take(inner, a);
        take(outer, a);
    }
    let quarter = std::f32::consts::FRAC_PI_2;
    let mut n = (a0 / quarter).ceil();
    while n * quarter <= a1 {
        take(outer, n * quarter);
        n += 1.0;
    }
    (lo, hi)
}

/// Which parts of the dial a pass draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Layer {
    /// What does not move: drawn once and kept while scale, colours, units and bars stay.
    Back,
    /// Needle, gear, speed, bar fill and percentages: drawn each time over a copy of `Back`.
    Front,
}

/// The dial with what moves taken out: the key the kept `Back` layer is drawn for.
fn fixed_parts(dial: &Dial) -> Dial {
    Dial {
        needle: 0,
        gear: String::new(),
        speed: 0,
        odometer: None,
        alert: false,
        gauges: dial
            .gauges
            .iter()
            .map(|g| Level {
                kind: g.kind,
                percent: 0,
            })
            .collect(),
        ..dial.clone()
    }
}

/// One pixel of a face's moving band, found once while drawing the back layer so the front can
/// draw it from this list instead of searching the ring (and taking angles) again. What `at`, `a`
/// and `b` hold is up to the face.
pub(super) struct Mark {
    pub(super) x: u16,
    pub(super) y: u16,
    pub(super) at: f32,
    pub(super) a: f32,
    pub(super) b: f32,
}

impl Mark {
    pub(super) fn new(x: i32, y: i32, at: f32, a: f32, b: f32) -> Self {
        Self {
            x: x as u16,
            y: y as u16,
            at,
            a,
            b,
        }
    }

    pub(super) fn xy(&self) -> (i32, i32) {
        (i32::from(self.x), i32::from(self.y))
    }
}

/// Band pixels kept with the back layer: `band` for the face's fill, `ticks` drawn over it.
#[derive(Default)]
pub(super) struct Marks {
    pub(super) band: Vec<Mark>,
    pub(super) ticks: Vec<Mark>,
}

/// Draws dials, keeping the parts that do not move between calls.
pub struct Painter {
    key: Option<(Style, u32, Dial)>,
    back: Vec<u8>,
    frame: Vec<u8>,
    marks: Marks,
}

impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

impl Painter {
    pub const fn new() -> Self {
        Self {
            key: None,
            back: Vec::new(),
            frame: Vec::new(),
            marks: Marks {
                band: Vec::new(),
                ticks: Vec::new(),
            },
        }
    }

    /// Renders `dial` in `style` at scale `k` into a tight straight-RGBA8 buffer.
    /// Returns `(rgba_bytes, pixel_w, pixel_h)`.
    pub fn render(&mut self, style: Style, dial: &Dial, k: f32) -> (&[u8], u32, u32) {
        let k = k.clamp(0.4, 3.0);
        let pad = 6.0;
        let logical_w = dial.width() as f32 + pad * 2.0;
        let logical_h = HEIGHT as f32 + pad * 2.0;
        let w = (logical_w * k).ceil().max(8.0) as u32;
        let h = (logical_h * k).ceil().max(8.0) as u32;
        let unit = k * ZOOM;
        let dial_x = dial.width() as f32 / ZOOM - SIZE;
        let origin = (pad * k + dial_x * unit, pad * k);
        let centre = (origin.0 + SIZE * unit / 2.0, origin.1 + SIZE * unit / 2.0);
        let paint = |rgba: &mut [u8], marks: &mut Marks, layer: Layer| {
            let mut c = Canvas::new(rgba, w as i32, h as i32);
            draw_side_bars(
                &mut c,
                origin,
                centre,
                unit,
                dial,
                style == Style::Nfs,
                layer,
            );
            match style {
                Style::Classic => face_classic(&mut c, centre, unit, dial, layer),
                Style::Forza => forza::face(&mut c, centre, unit, dial, layer, marks),
                Style::Nfs => nfs::face(&mut c, centre, unit, dial, layer, marks),
            }
        };
        let fixed = fixed_parts(dial);
        if self
            .key
            .as_ref()
            .is_none_or(|(s, kb, d)| *s != style || *kb != k.to_bits() || *d != fixed)
        {
            self.back.clear();
            self.back.resize((w as usize) * (h as usize) * 4, 0);
            self.marks.band.clear();
            self.marks.ticks.clear();
            paint(&mut self.back, &mut self.marks, Layer::Back);
            self.key = Some((style, k.to_bits(), fixed));
        }
        self.frame.clear();
        self.frame.extend_from_slice(&self.back);
        paint(&mut self.frame, &mut self.marks, Layer::Front);
        (&self.frame, w, h)
    }
}

/// Renders `dial` in the requested `style` at scale `k` into a tight straight-RGBA8 buffer.
/// Returns `(rgba_bytes, pixel_w, pixel_h)`.
#[cfg(test)]
pub fn render_rgba(style: Style, dial: &Dial, k: f32) -> (Vec<u8>, u32, u32) {
    let mut painter = Painter::new();
    let (rgba, w, h) = painter.render(style, dial, k);
    (rgba.to_vec(), w, h)
}

pub(super) fn draw_side_bars(
    c: &mut Canvas,
    origin: (f32, f32),
    centre: (f32, f32),
    unit: f32,
    dial: &Dial,
    neon_nos: bool,
    layer: Layer,
) {
    for (i, level) in dial.gauges.iter().enumerate() {
        let rc = bar_radius(i) * unit;
        match layer {
            Layer::Back => bar_track(c, centre, rc, unit, *level, neon_nos),
            Layer::Front => bar_lit(c, centre, rc, unit, *level, neon_nos, &dial.colors),
        }
        let right =
            (centre.0 - origin.0) / unit - READOUT_GAP - i as f32 * (READOUT_W + READOUT_GAP);
        readout(
            c,
            (
                origin.0 + (right - READOUT_W) * unit,
                origin.1 + (SIZE + 4.0) * unit,
            ),
            unit,
            *level,
            &dial.colors,
            layer,
        );
    }
}

pub(super) fn readout(
    c: &mut Canvas,
    (x, y): (f32, f32),
    unit: f32,
    level: Level,
    colors: &Colors,
    layer: Layer,
) {
    if layer == Layer::Front {
        let size = 0.5 * unit;
        let text = format!("{}%", level.percent.min(100));
        let wide = text.chars().count() as f32 * CELL_W as f32 * size;
        c.text(
            &[(&text, WHITE)],
            x + (ICON + 4.0) * unit + wide / 2.0,
            y + 3.5 * unit,
            size,
            0.0,
        );
        return;
    }
    let at = |dx: f32, dy: f32| (x + dx * unit, y + dy * unit);
    match level.kind {
        Kind::Nos => {
            let col = rgb_or(colors.nos, NOS);
            c.rect(at(3.0, 5.0), at(11.0, 16.0), col, 1.0);
            c.rect(at(5.5, 2.0), at(8.5, 5.0), col, 1.0);
            c.rect(at(4.5, 0.5), at(9.5, 2.0), col, 1.0);
            c.rect(at(5.0, 8.0), at(9.0, 9.2), GLASS, 0.7);
        }
        Kind::Fuel => {
            let col = rgb_or(colors.fuel, FUEL);
            c.rect(at(1.0, 0.0), at(9.0, 14.0), col, 1.0);
            c.rect(at(2.5, 2.0), at(7.5, 6.0), GLASS, 0.75);
            c.rect(at(0.0, 14.0), at(10.0, 16.0), col, 1.0);
            c.rect(at(9.0, 3.0), at(11.0, 5.0), col, 1.0);
            c.rect(at(11.0, 3.0), at(13.0, 12.0), col, 1.0);
            c.rect(at(10.0, 10.5), at(14.0, 12.5), col, 1.0);
        }
        Kind::Charge => {
            let col = rgb_or(colors.fuel, CHARGE);
            let points: Vec<(f32, f32)> = [
                (9.0, 0.0),
                (1.0, 9.0),
                (6.0, 9.0),
                (4.0, 16.0),
                (13.0, 6.0),
                (8.0, 6.0),
                (11.0, 0.0),
            ]
            .iter()
            .map(|&(dx, dy)| at(dx, dy))
            .collect();
            c.polygon(&points, col);
        }
    }
}

/// Distance from `(dx, dy)`, at `angle` (`atan2` in `0..TAU`), to the arc of radius `rc` from `from` to `to`.
fn arc_distance(angle: f32, dx: f32, dy: f32, rc: f32, from: f32, to: f32) -> f32 {
    if angle >= from && angle <= to {
        return ((dx * dx + dy * dy).sqrt() - rc).abs();
    }
    let end = |a: f32| ((dx - rc * a.cos()).powi(2) + (dy - rc * a.sin()).powi(2)).sqrt();
    end(from).min(end(to))
}

/// Half the bar's width, and how far its glow reaches past that.
fn bar_half(unit: f32, level: Level, neon_nos: bool) -> (f32, f32) {
    let neon = neon_nos && level.kind == Kind::Nos;
    let half = (if neon { BAR * 1.2 } else { BAR }) * unit / 2.0;
    (half, if neon { 2.2 * unit } else { 0.0 })
}

/// Bars sit left of the dial's centre, `BAR_FROM..=BAR_TO`, with half a radian either side.
fn on_bar_side(x: i32, cx: f32, dx: f32, dy: f32) -> Option<f32> {
    if x > cx.ceil() as i32 {
        return None;
    }
    let angle = dy.atan2(dx).rem_euclid(TAU);
    (BAR_FROM - 0.5..=BAR_TO + 0.5)
        .contains(&angle)
        .then_some(angle)
}

/// The bar's empty track.
fn bar_track(c: &mut Canvas, centre: (f32, f32), rc: f32, unit: f32, level: Level, neon_nos: bool) {
    let (half, _) = bar_half(unit, level, neon_nos);
    let arc = Some((BAR_FROM - 0.5, BAR_TO + 0.5));
    c.ring(
        centre,
        rc - half - 1.0,
        rc + half + 1.0,
        arc,
        |c, x, y, dx, dy, _| {
            if let Some(angle) = on_bar_side(x, centre.0, dx, dy) {
                c.over(
                    x,
                    y,
                    DIM,
                    inside(arc_distance(angle, dx, dy, rc, BAR_FROM, BAR_TO), half) * 0.65,
                );
            }
        },
    );
}

/// The bar's lit part, up to its level.
fn bar_lit(
    c: &mut Canvas,
    centre: (f32, f32),
    rc: f32,
    unit: f32,
    level: Level,
    neon_nos: bool,
    colors: &Colors,
) {
    if level.percent == 0 {
        return;
    }
    let (half, glow) = bar_half(unit, level, neon_nos);
    let fill = f32::from(level.percent.min(100)) / 100.0;
    let lit_to = BAR_FROM + (BAR_TO - BAR_FROM) * fill;
    let reach = half + glow + 1.0;
    // Past `lit_to` the distance is to the bar's end: nothing lit beyond this angle.
    let past = (reach * 1.6 / (rc - reach).max(1.0)).min(std::f32::consts::PI);
    let arc = Some((BAR_FROM - 0.5, (lit_to + past).min(BAR_TO + 0.5)));
    c.ring(centre, rc - reach, rc + reach, arc, |c, x, y, dx, dy, _| {
        let Some(angle) = on_bar_side(x, centre.0, dx, dy) else {
            return;
        };
        let d_lit = arc_distance(angle, dx, dy, rc, BAR_FROM, lit_to);
        let (core, halo) = (
            inside(d_lit, half),
            if glow > 0.0 {
                inside(d_lit, half + glow) * 0.28
            } else {
                0.0
            },
        );
        if core <= 0.0 && halo <= 0.0 {
            return;
        }
        let t = ((angle - BAR_FROM) / (BAR_TO - BAR_FROM)).clamp(0.0, 1.0);
        let lit = match level.kind {
            Kind::Nos => {
                if let Some(custom) = colors.nos {
                    let base = rgb_or(Some(custom), NOS);
                    mix(mix(base, [0.0, 0.0, 0.0], 0.25), mix(base, WHITE, 0.25), t)
                } else if neon_nos {
                    mix([0.05, 0.72, 1.0], [0.55, 0.96, 1.0], t)
                } else {
                    mix([0.20, 0.45, 1.0], [0.55, 0.85, 1.0], t)
                }
            }
            Kind::Fuel | Kind::Charge => {
                let own = if level.kind == Kind::Charge {
                    CHARGE
                } else {
                    FUEL
                };
                if let Some(custom) = colors.fuel {
                    let base = rgb_or(Some(custom), own);
                    mix(mix(base, [0.0, 0.0, 0.0], 0.25), mix(base, WHITE, 0.2), t)
                } else {
                    mix([0.95, 0.20, 0.15], own, (t * 2.0).min(1.0))
                }
            }
        };
        c.over(x, y, lit, halo);
        c.over(x, y, lit, core);
    });
}

/// Original classic round dial face.
fn face_classic(c: &mut Canvas, centre: (f32, f32), unit: f32, dial: &Dial, layer: Layer) {
    let radius = RADIUS * unit;
    let ring = radius * 0.97;
    let top = f32::from(dial.scale.top.max(1));
    let steps = (top / f32::from(dial.scale.step.max(1))).max(1.0);
    let red = f32::from(dial.scale.red) / 1000.0;
    let low_col = rgb_or(dial.colors.low, TICK);
    let mid_col = rgb_or(dial.colors.mid, low_col);
    let red_col = rgb_or(dial.colors.redline, BAND);
    let needle_col = rgb_or(dial.colors.needle, NEEDLE);
    let gear_col = rgb_or(dial.colors.gear, GEAR);
    let alert_col = rgb_or(dial.colors.redline, GEAR_ALERT);
    if layer == Layer::Back {
        c.disc(centre, radius, |c, x, y, _, _, r| {
            c.over(x, y, GLASS, inside(r, radius * 0.99) * 0.3);
        });
        c.ring(
            centre,
            ring - 12.0 * unit,
            radius + 1.5,
            None,
            |c, x, y, dx, dy, r| {
                let t = along_scale(dx, dy);
                if !(-0.012..=1.012).contains(&t) {
                    return;
                }
                let zone_col = if t >= red {
                    red_col
                } else if t >= 0.55 {
                    mix(
                        low_col,
                        mid_col,
                        ((t - 0.55) / (red - 0.55).max(0.05)).clamp(0.0, 1.0),
                    )
                } else {
                    low_col
                };
                let on_arc = inside((r - ring).abs(), 0.6 * unit);
                c.over(x, y, zone_col, on_arc);
                if t >= red && t <= 1.0 {
                    c.over(x, y, red_col, inside((r - ring).abs(), 2.2 * unit));
                }
                let seg = t * steps * SUBS;
                let near = seg.round();
                if near < 0.0 || near > steps * SUBS {
                    return;
                }
                let major = near % SUBS < 0.5;
                let (length, half, strength) = if major {
                    (10.0, 0.8, 1.0)
                } else {
                    (5.0, 0.5, 0.7)
                };
                let across = (seg - near).abs() * SWEEP / (steps * SUBS) * r;
                let inner = smooth(ring - length * unit - 0.75, ring - length * unit + 0.75, r);
                c.over(
                    x,
                    y,
                    zone_col,
                    inside(across, half * unit)
                        * inner
                        * (1.0 - smooth(ring - 0.75, ring + 0.75, r))
                        * strength,
                );
            },
        );
        let label = 0.7 * unit;
        for n in (0..=dial.scale.top).step_by(usize::from(dial.scale.step.max(1))) {
            let angle = START + SWEEP * f32::from(n) / top;
            let at = (
                centre.0 + angle.cos() * radius * 0.72,
                centre.1 + angle.sin() * radius * 0.72,
            );
            c.text(
                &[(&(n / dial.scale.per.max(1)).to_string(), LABEL)],
                at.0,
                at.1 - 7.0 * label,
                label,
                0.0,
            );
        }
        return;
    }
    let gear_radius = radius * 0.2;
    let angle = START + SWEEP * f32::from(dial.needle.min(1000)) / 1000.0;
    let (from, to) = (gear_radius + 2.0 * unit, radius * 0.86);
    c.strip(
        centre,
        (angle.cos(), angle.sin()),
        (from, to),
        3.0 * unit,
        |c, x, y, along, across| {
            let half = (1.1 + (0.6 - 1.1) * ((along - from) / (to - from)).clamp(0.0, 1.0)) * unit;
            let ends = smooth(from - 0.75, from + 0.75, along)
                * (1.0 - smooth(to - 0.75, to + 0.75, along));
            c.over(x, y, needle_col, inside(across, half) * ends);
        },
    );
    let colour = if dial.alert { alert_col } else { gear_col };
    c.disc(centre, gear_radius, |c, x, y, _, _, r| {
        c.over(x, y, colour, inside((r - gear_radius).abs(), 1.2 * unit));
    });
    c.text(
        &[(&dial.gear, colour)],
        centre.0,
        centre.1 - 7.7 * unit,
        1.1 * unit,
        SLANT,
    );
    // The needle passes under these: they stay in front of it.
    if let Some(manual) = dial.manual {
        let (text, colour) = if manual {
            ("MAN", MANUAL)
        } else {
            ("AUTO", LABEL)
        };
        c.text(
            &[(text, colour)],
            centre.0 - radius * 0.46,
            centre.1 - 3.5 * unit,
            0.5 * unit,
            0.0,
        );
    }
    c.text(
        &[(dial.unit, LABEL)],
        centre.0 + radius * 0.46,
        centre.1 - 3.5 * unit,
        0.5 * unit,
        SLANT,
    );
    let digits = format!("{:03}", dial.speed.min(9999));
    let zeros = digits
        .bytes()
        .take(digits.len() - 1)
        .take_while(|&b| b == b'0')
        .count();
    let (zeros, rest) = digits.split_at(zeros);
    c.text(
        &[(zeros, ZEROS), (rest, WHITE)],
        centre.0,
        centre.1 + 22.0 * unit,
        1.6 * unit,
        SLANT,
    );
    drums::on_dial(c, centre, unit, dial.odometer.as_ref(), 53.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dial() -> Dial {
        Dial {
            scale: Scale {
                top: 8000,
                step: 1000,
                per: 1000,
                red: 860,
            },
            needle: 620,
            gear: "3".to_owned(),
            manual: Some(true),
            speed: 87,
            unit: "MPH",
            odometer: Some(Odometer {
                steps: 12_345 * 64,
                unit: "MI",
            }),
            alert: false,
            gauges: vec![
                Level {
                    kind: Kind::Nos,
                    percent: 64,
                },
                Level {
                    kind: Kind::Fuel,
                    percent: 38,
                },
            ],
            colors: Colors::default(),
        }
    }

    #[test]
    fn all_styles_render_nonempty_rgba() {
        let d = sample_dial();
        for style in [Style::Classic, Style::Forza, Style::Nfs] {
            let (rgba, w, h) = render_rgba(style, &d, 1.0);
            assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
            let lit = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 200)
                .count();
            assert!(lit > 400, "{style:?} drew only {lit} opaque pixels");
            assert_eq!(
                rgba[3], 0,
                "{style:?} top-left corner should stay transparent"
            );
        }
    }

    #[test]
    #[ignore = "writes docs preview images as raw RGBA when VILLAIN_FPV_DOCS_OUT is set"]
    fn render_docs_previews() {
        let Ok(dir) = std::env::var("VILLAIN_FPV_DOCS_OUT") else {
            return;
        };
        let cases: [(&str, Style, Dial); 4] = [
            (
                "speedometer-dial",
                Style::Classic,
                Dial {
                    scale: Scale {
                        top: 8000,
                        step: 1000,
                        per: 1000,
                        red: 860,
                    },
                    needle: 460,
                    gear: "3".to_owned(),
                    manual: Some(true),
                    speed: 68,
                    unit: "MPH",
                    odometer: Some(Odometer {
                        steps: 12_345 * 64,
                        unit: "MI",
                    }),
                    alert: false,
                    gauges: vec![
                        Level {
                            kind: Kind::Nos,
                            percent: 64,
                        },
                        Level {
                            kind: Kind::Fuel,
                            percent: 72,
                        },
                    ],
                    colors: Colors::default(),
                },
            ),
            (
                "speedometer-forza",
                Style::Forza,
                Dial {
                    scale: Scale {
                        top: 9000,
                        step: 1000,
                        per: 1000,
                        red: 850,
                    },
                    needle: 780,
                    gear: "4".to_owned(),
                    manual: Some(true),
                    speed: 124,
                    unit: "MPH",
                    odometer: Some(Odometer {
                        steps: 12_345 * 64,
                        unit: "MI",
                    }),
                    alert: false,
                    gauges: vec![
                        Level {
                            kind: Kind::Nos,
                            percent: 82,
                        },
                        Level {
                            kind: Kind::Fuel,
                            percent: 54,
                        },
                    ],
                    colors: Colors::default(),
                },
            ),
            (
                "speedometer-nfs",
                Style::Nfs,
                Dial {
                    scale: Scale {
                        top: 8000,
                        step: 1000,
                        per: 1000,
                        red: 850,
                    },
                    needle: 910,
                    gear: "5".to_owned(),
                    manual: Some(true),
                    speed: 158,
                    unit: "MPH",
                    odometer: Some(Odometer {
                        steps: 12_345 * 64,
                        unit: "MI",
                    }),
                    alert: false,
                    gauges: vec![
                        Level {
                            kind: Kind::Nos,
                            percent: 90,
                        },
                        Level {
                            kind: Kind::Fuel,
                            percent: 41,
                        },
                    ],
                    colors: Colors::default(),
                },
            ),
            (
                "speedometer-custom",
                Style::Forza,
                Dial {
                    scale: Scale {
                        top: 8000,
                        step: 1000,
                        per: 1000,
                        red: 850,
                    },
                    needle: 760,
                    gear: "4".to_owned(),
                    manual: Some(true),
                    speed: 112,
                    unit: "MPH",
                    odometer: Some(Odometer {
                        steps: 12_345 * 64,
                        unit: "MI",
                    }),
                    alert: false,
                    gauges: vec![
                        Level {
                            kind: Kind::Nos,
                            percent: 75,
                        },
                        Level {
                            kind: Kind::Charge,
                            percent: 88,
                        },
                    ],
                    colors: Colors {
                        low: Some([0x39, 0xFF, 0x88]),
                        mid: Some([0xFF, 0xD4, 0x26]),
                        redline: Some([0xFF, 0x2E, 0x93]),
                        needle: Some([0xFF, 0xFF, 0xFF]),
                        gear: Some([0x39, 0xFF, 0x88]),
                        nos: Some([0x00, 0xE5, 0xFF]),
                        fuel: Some([0x7A, 0xFF, 0x5C]),
                    },
                },
            ),
        ];
        for (name, style, d) in cases {
            let (rgba, w, h) = render_rgba(style, &d, 2.0);
            let path = format!("{dir}/{name}.pam");
            let mut out = format!(
                "P7\nWIDTH {w}\nHEIGHT {h}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n"
            )
            .into_bytes();
            out.extend_from_slice(&rgba);
            std::fs::write(path, out).expect("write preview pam");
        }
    }
}
