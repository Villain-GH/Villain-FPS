//! Need for Speed (Underground / Heat / Unbound)-inspired speedometer face:
//! Segmented neon cyan -> magenta -> hot-red RPM blocks, redline shift-light flash,
//! angled gear badge, and bold slanted digital speed readout.

use super::{
    Canvas, Dial, GEAR_ALERT, GLASS, LABEL, Layer, MANUAL, Mark, Marks, RADIUS, Rgb, SLANT, WHITE,
    ZEROS, along_sweep, inside, mix, rgb_or, smooth,
};

const START: f32 = 145.0 * std::f32::consts::PI / 180.0;
const SWEEP: f32 = 245.0 * std::f32::consts::PI / 180.0;
const BLOCKS: f32 = 28.0;

const CYAN: Rgb = [0.08, 0.90, 1.00];
const MAGENTA: Rgb = [0.92, 0.22, 0.95];
const HOT_RED: Rgb = [1.00, 0.16, 0.28];
const UNLIT: Rgb = [0.12, 0.15, 0.22];
const BADGE_BG: Rgb = [0.06, 0.08, 0.13];

pub(super) fn face(
    c: &mut Canvas,
    centre: (f32, f32),
    unit: f32,
    dial: &Dial,
    layer: Layer,
    marks: &mut Marks,
) {
    let radius = RADIUS * unit;
    let band_r = radius * 0.85;
    let band_half = 6.8 * unit;
    let top = f32::from(dial.scale.top.max(1));
    let red = f32::from(dial.scale.red) / 1000.0;
    let needle_t = f32::from(dial.needle.min(1000)) / 1000.0;
    let at_red = needle_t >= red;
    let low_col = rgb_or(dial.colors.low, CYAN);
    let mid_col = rgb_or(dial.colors.mid, MAGENTA);
    let red_col = rgb_or(dial.colors.redline, HOT_RED);
    let gear_base = rgb_or(dial.colors.gear, low_col);
    let alert_col = rgb_or(dial.colors.redline, GEAR_ALERT);

    let block_col = |bt: f32| {
        if bt >= red {
            red_col
        } else if bt >= 0.55 {
            mix(
                low_col,
                mid_col,
                ((bt - 0.55) / (red - 0.55).max(0.05)).clamp(0.0, 1.0),
            )
        } else {
            low_col
        }
    };

    if layer == Layer::Back {
        // Deep tinted street-racer backing disc.
        c.disc(centre, radius, |c, x, y, _, _, r| {
            c.over(x, y, GLASS, inside(r, radius * 0.99) * 0.50);
        });
        // 28 segmented RPM blocks: where each lies (`at` block, `a` cover, `b` halo), drawn in front.
        let reach = (
            band_r - band_half - 4.0 * unit,
            (band_r + band_half + 4.0 * unit).min(radius + 1.5),
        );
        c.ring(centre, reach.0, reach.1, None, |_, x, y, dx, dy, r| {
            let t = along_sweep(dx, dy, START, SWEEP);
            if !(0.0..=1.0).contains(&t) {
                return;
            }
            let pos = t * BLOCKS;
            let idx = pos.floor().min(BLOCKS - 1.0);
            let frac = pos - idx;
            // Crisp gap between blocks (18% gap, 82% lit block).
            let block_edge = smooth(0.06, 0.12, frac) * (1.0 - smooth(0.88, 0.94, frac));
            if block_edge <= 0.0 {
                return;
            }
            // Blocks grow slightly taller toward redline for an aggressive NFS wedge look.
            let grow = 1.0 + 0.25 * (idx / BLOCKS);
            let half = band_half * grow;
            let radial = inside((r - band_r).abs(), half);
            let cov = radial * block_edge;
            if cov <= 0.0 {
                return;
            }
            // Neon outer halo behind lit blocks.
            let glow = inside((r - band_r).abs(), half + 2.4 * unit) * block_edge * 0.26;
            marks.band.push(Mark::new(x, y, idx, cov, glow));
        });

        // Crisp scale numbers inside the block arc.
        let label = 0.60 * unit;
        for n in (0..=dial.scale.top).step_by(usize::from(dial.scale.step.max(1))) {
            let f = f32::from(n) / top;
            let angle = START + SWEEP * f;
            let at = (
                centre.0 + angle.cos() * radius * 0.60,
                centre.1 + angle.sin() * radius * 0.60,
            );
            let col = if f >= red { red_col } else { LABEL };
            c.text(
                &[(&(n / dial.scale.per.max(1)).to_string(), col)],
                at.0,
                at.1 - 7.0 * label,
                label,
                SLANT,
            );
        }

        // MAN / AUTO tag.
        if let Some(manual) = dial.manual {
            let (text, col) = if manual {
                ("MAN", MANUAL)
            } else {
                ("AUTO", LABEL)
            };
            c.text(
                &[(text, col)],
                centre.0 - 29.0 * unit,
                centre.1 + 9.0 * unit,
                0.46 * unit,
                SLANT,
            );
        }
        return;
    }

    // Subtle neon/redline rim.
    let rim_col = if at_red || dial.alert {
        red_col
    } else {
        low_col
    };
    let rim = radius * 0.98;
    c.ring(
        centre,
        rim - 0.9 * unit - 1.0,
        (rim + 0.9 * unit + 1.0).min(radius + 1.5),
        None,
        |c, x, y, _, _, r| {
            c.over(
                x,
                y,
                rim_col,
                inside((r - rim).abs(), 0.9 * unit) * if at_red { 0.85 } else { 0.42 },
            );
        },
    );

    // 28 segmented RPM blocks with neon gradient and redline glow.
    for m in &marks.band {
        let idx = m.at;
        let bt = (idx + 0.5) / BLOCKS;
        let (x, y) = m.xy();
        if needle_t >= (idx + 0.25) / BLOCKS && needle_t > 0.005 {
            let col = block_col(bt);
            c.over(x, y, col, m.b);
            c.over(x, y, col, m.a * 0.98);
        } else {
            let dim = if bt >= red {
                mix(UNLIT, red_col, 0.32)
            } else {
                UNLIT
            };
            c.over(x, y, dim, m.a * 0.85);
        }
    }

    // Angled parallelogram gear badge (NFS street style) near centre.
    let gx = centre.0 - 1.0 * unit;
    let gy = centre.1 - 7.0 * unit;
    let bw = 16.0 * unit;
    let bh = 14.0 * unit;
    let skew = 4.5 * unit;
    let badge_pts = [
        (gx - bw + skew, gy - bh),
        (gx + bw + skew, gy - bh),
        (gx + bw - skew, gy + bh),
        (gx - bw - skew, gy + bh),
    ];
    let gear_col = if dial.alert || at_red {
        alert_col
    } else {
        gear_base
    };
    c.polygon_alpha(
        &badge_pts,
        if at_red { red_col } else { BADGE_BG },
        if at_red { 0.35 } else { 0.88 },
    );
    // Neon bottom accent bar under gear badge.
    c.rect(
        (gx - bw - skew, gy + bh - 2.2 * unit),
        (gx + bw - skew, gy + bh + 0.6 * unit),
        gear_col,
        0.95,
    );
    c.text(
        &[(&dial.gear, if at_red { WHITE } else { gear_col })],
        gx,
        gy - 8.2 * unit,
        1.20 * unit,
        SLANT,
    );

    // Shift-light pill above gear badge when near/at redline.
    if at_red {
        c.rrect(
            (gx - 12.0 * unit, gy - bh - 7.0 * unit),
            (gx + 12.0 * unit, gy - bh - 2.5 * unit),
            2.0 * unit,
            red_col,
            0.95,
            None,
        );
    }

    // Oversized slanted street-racer speed readout + unit.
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
        centre.1 + 19.0 * unit,
        1.55 * unit,
        SLANT * 1.15,
    );
    c.text(
        &[(dial.unit, low_col)],
        centre.0 + 2.0 * unit,
        centre.1 + 45.0 * unit,
        0.50 * unit,
        SLANT,
    );
    super::drums::on_dial(c, centre, unit, dial.odometer.as_ref(), 58.0);
}
