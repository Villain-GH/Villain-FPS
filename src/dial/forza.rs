//! Forza Horizon / Motorsport-inspired speedometer face:
//! Clean 240° sweeping tachometer arc with thick glowing white-to-redline fill,
//! crisp radial ticks, rounded gear badge, and bold digital speed readout.

use super::{
    Canvas, Dial, GEAR_ALERT, GLASS, LABEL, Layer, MANUAL, Mark, Marks, RADIUS, Rgb, SLANT, WHITE,
    ZEROS, along_sweep, inside, mix, rgb_or, smooth,
};

const START: f32 = 150.0 * std::f32::consts::PI / 180.0;
const SWEEP: f32 = 240.0 * std::f32::consts::PI / 180.0;

const TRACK: Rgb = [0.16, 0.18, 0.22];
const FILL: Rgb = [0.97, 0.98, 1.00];
const AMBER: Rgb = [1.00, 0.68, 0.14];
const REDLINE: Rgb = [0.96, 0.20, 0.24];
const BADGE_BG: Rgb = [0.09, 0.11, 0.14];

pub(super) fn face(
    c: &mut Canvas,
    centre: (f32, f32),
    unit: f32,
    dial: &Dial,
    layer: Layer,
    marks: &mut Marks,
) {
    let radius = RADIUS * unit;
    let band_r = radius * 0.87;
    let band_half = 5.6 * unit;
    let top = f32::from(dial.scale.top.max(1));
    let steps = (top / f32::from(dial.scale.step.max(1))).max(1.0);
    let red = f32::from(dial.scale.red) / 1000.0;
    let needle_t = f32::from(dial.needle.min(1000)) / 1000.0;
    let at_red = needle_t >= red;
    let low_col = rgb_or(dial.colors.low, FILL);
    let mid_col = rgb_or(dial.colors.mid, AMBER);
    let red_col = rgb_or(dial.colors.redline, REDLINE);
    let needle_base = rgb_or(dial.colors.needle, WHITE);
    let gear_base = rgb_or(dial.colors.gear, WHITE);
    let border_base = rgb_or(dial.colors.gear, [0.85, 0.90, 0.98]);
    let alert_col = rgb_or(dial.colors.redline, GEAR_ALERT);
    let (band_in, band_out) = (
        band_r - band_half - 11.0 * unit,
        band_r + band_half + 4.0 * unit,
    );
    let end_fade = |t: f32| smooth(-0.008, 0.004, t) * (1.0 - smooth(0.996, 1.008, t));
    let gx = centre.0 - 2.0 * unit;
    let gy = centre.1 - 6.0 * unit;
    let gbox = 15.0 * unit;
    // Halo of the fill reaches this far in from the band's middle.
    let halo = band_half + 2.8 * unit + 1.0;
    let split = band_r - halo;
    // Major tick notches just inside the band: `(redline, alpha)`.
    let tick = |t: f32, r: f32| {
        let seg = t * steps;
        let near = seg.round();
        if near >= 0.0 && near <= steps {
            let across = (seg - near).abs() * SWEEP / steps * r;
            let tick_in = smooth(
                band_r - band_half - 5.5 * unit,
                band_r - band_half - 4.2 * unit,
                r,
            ) * (1.0
                - smooth(
                    band_r - band_half - 0.5 * unit,
                    band_r - band_half + 0.8 * unit,
                    r,
                ));
            if tick_in > 0.0 {
                return Some((
                    near / steps >= red,
                    inside(across, 0.9 * unit) * tick_in * 0.9,
                ));
            }
        }
        None
    };
    let tick_col = |redline: bool| if redline { red_col } else { WHITE };

    if layer == Layer::Back {
        // Clean translucent backing disc with subtle outer hairline.
        c.disc(centre, radius, |c, x, y, _, _, r| {
            c.over(x, y, GLASS, inside(r, radius * 0.99) * 0.42);
            c.over(
                x,
                y,
                [0.45, 0.50, 0.58],
                inside((r - radius * 0.985).abs(), 0.7 * unit) * 0.35,
            );
        });

        // Sweeping tach band: dim track + redline zone + crisp ticks.
        c.ring(
            centre,
            band_in,
            band_out.min(radius + 1.5),
            None,
            |c, x, y, dx, dy, r| {
                let t = along_sweep(dx, dy, START, SWEEP);
                if !(-0.01..=1.01).contains(&t) {
                    return;
                }
                let fade = end_fade(t);
                let in_band = inside((r - band_r).abs(), band_half) * fade;

                if in_band > 0.0 {
                    let track_col = if t >= red {
                        mix(TRACK, red_col, 0.45)
                    } else {
                        TRACK
                    };
                    c.over(x, y, track_col, in_band * 0.80);

                    // Redline outer edge accent even before needle reaches it.
                    if t >= red {
                        let outer =
                            inside((r - (band_r + band_half - 1.2 * unit)).abs(), 1.3 * unit);
                        c.over(x, y, red_col, outer * fade * 0.95);
                    }
                }

                // Where the fill and its halo can reach, the band (`at` t, `a` band cover, `b` halo) and
                // the ticks over it are drawn in front.
                if r >= split && r <= band_r + halo {
                    let glow = inside((r - band_r).abs(), band_half + 2.8 * unit) * fade * 0.16;
                    marks.band.push(Mark::new(x, y, t, in_band, glow));
                }
                if let Some((redline, alpha)) = tick(t, r) {
                    if r < split {
                        c.over(x, y, tick_col(redline), alpha);
                    } else if alpha > 0.0 {
                        marks
                            .ticks
                            .push(Mark::new(x, y, f32::from(u8::from(redline)), alpha, 0.0));
                    }
                }
            },
        );

        // Scale numbers inside the ticks.
        let label = 0.62 * unit;
        for n in (0..=dial.scale.top).step_by(usize::from(dial.scale.step.max(1))) {
            let f = f32::from(n) / top;
            let angle = START + SWEEP * f;
            let at = (
                centre.0 + angle.cos() * radius * 0.63,
                centre.1 + angle.sin() * radius * 0.63,
            );
            let col = if f >= red { red_col } else { LABEL };
            c.text(
                &[(&(n / dial.scale.per.max(1)).to_string(), col)],
                at.0,
                at.1 - 7.0 * label,
                label,
                0.0,
            );
        }

        // Rounded square gear badge in the lower-left / center-left.
        c.rrect(
            (gx - gbox, gy - gbox),
            (gx + gbox, gy + gbox),
            5.0 * unit,
            BADGE_BG,
            0.85,
            None,
        );

        // MAN / AUTO badge under gear box left.
        if let Some(manual) = dial.manual {
            let (text, col) = if manual {
                ("MAN", MANUAL)
            } else {
                ("AUTO", LABEL)
            };
            c.text(
                &[(text, col)],
                centre.0 - 29.0 * unit,
                centre.1 + 10.0 * unit,
                0.46 * unit,
                0.0,
            );
        }
        return;
    }

    // Live sweeping fill up to the needle, with a soft outer halo.
    if needle_t > 0.003 {
        for m in &marks.band {
            let (x, y, t) = (m.x.into(), m.y.into(), m.at);
            if m.a > 0.0 && t <= needle_t + 0.012 {
                let tip = 1.0 - smooth(needle_t - 0.006, needle_t + 0.006, t);
                let fill_col = if t >= red {
                    red_col
                } else if t >= red - 0.14 {
                    mix(
                        low_col,
                        mid_col,
                        ((t - (red - 0.14)) / 0.14).clamp(0.0, 1.0),
                    )
                } else {
                    low_col
                };
                c.over(x, y, fill_col, m.a * tip * 0.96);
            }
            if needle_t > 0.01 && t >= 0.0 && t <= needle_t {
                c.over(x, y, if at_red { red_col } else { low_col }, m.b);
            }
        }
    }
    for m in &marks.ticks {
        let (x, y) = m.xy();
        c.over(x, y, tick_col(m.at > 0.5), m.a);
    }

    // Sharp racing needle over the band.
    let angle = START + SWEEP * needle_t;
    let (from, to) = (
        band_r - band_half - 3.5 * unit,
        band_r + band_half + 1.5 * unit,
    );
    let needle_col = if at_red { red_col } else { needle_base };
    c.strip(
        centre,
        (angle.cos(), angle.sin()),
        (from, to),
        3.0 * unit,
        |c, x, y, along, across| {
            let ends = smooth(from - 0.75, from + 0.75, along)
                * (1.0 - smooth(to - 0.75, to + 0.75, along));
            c.over(x, y, needle_col, inside(across, 1.2 * unit) * ends);
        },
    );

    let gear_col = if dial.alert || at_red {
        alert_col
    } else {
        gear_base
    };
    let border_col = if dial.alert || at_red {
        red_col
    } else {
        border_base
    };
    c.rrect(
        (gx - gbox, gy - gbox),
        (gx + gbox, gy + gbox),
        5.0 * unit,
        border_col,
        0.95,
        Some(1.8 * unit),
    );
    c.text(
        &[(&dial.gear, gear_col)],
        gx,
        gy - 8.2 * unit,
        1.15 * unit,
        SLANT,
    );

    // Bold digital speed in the open lower section, unit under it.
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
        centre.1 + 20.0 * unit,
        1.55 * unit,
        SLANT,
    );
    c.text(
        &[(dial.unit, LABEL)],
        centre.0 + 2.0 * unit,
        centre.1 + 46.0 * unit,
        0.50 * unit,
        SLANT,
    );
    super::drums::on_dial(c, centre, unit, dial.odometer.as_ref(), 58.0);
}
