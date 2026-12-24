//! The odometer: digits on number wheels that roll up as the distance grows, as on a real one.

use super::{CELL_W, Canvas, LABEL, Rgb, font};

/// The first wheel shows only once the total needs it.
const WHEELS: usize = 8;
/// Steps between two digits of a wheel.
pub(crate) const STEPS: u32 = 64;
/// Total at which every wheel is back at 0.
pub(crate) const ROLLOVER: u64 = 10u64.pow(WHEELS as u32) * STEPS as u64;

/// One wheel's window, in font pixels: 14 rows of digit and a margin above and below.
const WINDOW: f32 = 20.0;
const MARGIN: f32 = 3.0;
const GAP: f32 = 1.0;

const DRUM: Rgb = [0.09, 0.10, 0.12];
const DIGIT: Rgb = [0.93, 0.94, 0.96];
/// The tenths wheel has its colours the other way round.
const TENTHS_DRUM: Rgb = [0.88, 0.89, 0.91];
const TENTHS_DIGIT: Rgb = [0.08, 0.09, 0.11];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Odometer {
    /// Distance in `STEPS`ths of a tenth of `unit`, below `ROLLOVER`.
    pub steps: u64,
    pub unit: &'static str,
}

/// Where each wheel stands, in steps past its 0, the leftmost first. The last wheel turns all the
/// time. Every other wheel turns only while the one to its right goes from 9 to 0.
fn wheels(steps: u64) -> [u32; WHEELS] {
    let turn = u64::from(STEPS) * 10;
    let mut out = [0; WHEELS];
    let mut lower = (steps % turn) as u32;
    let mut rest = steps / turn;
    out[WHEELS - 1] = lower;
    for wheel in out[..WHEELS - 1].iter_mut().rev() {
        lower = (rest % 10) as u32 * STEPS + lower.saturating_sub(9 * STEPS);
        *wheel = lower;
        rest /= 10;
    }
    out
}

/// Where the wheels that show stand: seven, or all eight from a million up.
fn shown_wheels(steps: u64) -> Vec<u32> {
    let all = wheels(steps);
    all[usize::from(all[0] == 0)..].to_vec()
}

fn width(odo: &Odometer, size: f32) -> f32 {
    let cell = CELL_W as f32 * size;
    cell * (shown_wheels(odo.steps).len() as f32 + 0.5 + odo.unit.len() as f32)
}

impl Canvas<'_> {
    /// The odometer with its digits' top left at `(left, top)`.
    fn drums(&mut self, odo: &Odometer, left: f32, top: f32, size: f32) {
        let cell = CELL_W as f32 * size;
        let (y0, y1) = (top - MARGIN * size, top + (WINDOW - MARGIN) * size);
        let rows = (y0.round() as i32, y1.round() as i32);
        let stands = shown_wheels(odo.steps);
        let count = stands.len();
        for (n, stand) in stands.into_iter().enumerate() {
            let (drum, digit) = if n == count - 1 {
                (TENTHS_DRUM, TENTHS_DIGIT)
            } else {
                (DRUM, DIGIT)
            };
            let x = left + cell * n as f32;
            self.rows = rows;
            self.rect(
                (x, rows.0 as f32),
                (x + cell - GAP * size, rows.1 as f32),
                drum,
                1.0,
            );
            let rolled = (stand % STEPS) as f32 / STEPS as f32;
            for ahead in 0..2 {
                let shown = (stand / STEPS + ahead) % 10;
                let y = top + (ahead as f32 - rolled) * WINDOW * size;
                let glyph = font::glyph(char::from(b'0' + shown as u8));
                self.glyph(glyph, x + 0.5 * size, y, size, 0.0, digit);
            }
            // The wheel curves away at the top and bottom of its window.
            for y in rows.0..rows.1 {
                let v = (y as f32 + 0.5 - y0) / (y1 - y0) * 2.0 - 1.0;
                self.rect(
                    (x, y as f32),
                    (x + cell - GAP * size, y as f32 + 1.0),
                    [0.0; 3],
                    0.6 * v.abs().powi(3),
                );
            }
            self.rows = (0, self.height);
        }
        let label = left + cell * (count as f32 + 0.5);
        let centre = label + cell * odo.unit.len() as f32 / 2.0;
        self.text(&[(odo.unit, LABEL)], centre, top, size, 0.0);
    }
}

/// The odometer centred `below` units under the dial's centre.
pub(super) fn on_dial(
    c: &mut Canvas,
    centre: (f32, f32),
    unit: f32,
    odometer: Option<&Odometer>,
    below: f32,
) {
    if let Some(odo) = odometer {
        let size = 0.42 * unit;
        let left = centre.0 - width(odo, size) / 2.0;
        c.drums(odo, left, centre.1 + below * unit, size);
    }
}

/// The odometer alone, `height` pixels high, as straight RGBA8 with its width.
pub fn strip(odo: &Odometer, height: u32) -> (Vec<u8>, u32) {
    let size = height as f32 / WINDOW;
    let wide = width(odo, size).ceil() as u32;
    let mut rgba = vec![0; (wide * height * 4) as usize];
    Canvas::new(&mut rgba, wide as i32, height as i32).drums(odo, 0.0, MARGIN * size, size);
    (rgba, wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u32 = STEPS;

    fn at(tenths: u64, steps: u64) -> [u32; WHEELS] {
        wheels(tenths * u64::from(STEPS) + steps)
    }

    #[test]
    fn a_wheel_turns_only_while_the_one_beside_it_goes_from_9_to_0() {
        assert_eq!(at(12_345, 0), [0, 0, 0, S, 2 * S, 3 * S, 4 * S, 5 * S]);
        assert_eq!(
            at(12_345, 32),
            [0, 0, 0, S, 2 * S, 3 * S, 4 * S, 5 * S + 32]
        );
        assert_eq!(
            at(12_349, 16),
            [0, 0, 0, S, 2 * S, 3 * S, 4 * S + 16, 9 * S + 16]
        );
        let n = 9 * S + 48;
        assert_eq!(at(12_999, 48), [0, 0, 0, S, 2 * S + 48, n, n, n]);
        assert_eq!(at(13_000, 0), [0, 0, 0, S, 3 * S, 0, 0, 0]);
        assert_eq!(at(99_999_999, 48), [n; WHEELS]);
    }

    #[test]
    fn strip_paints_and_changes_with_each_step() {
        let odo = |steps| Odometer { steps, unit: "MI" };
        let (still, w) = strip(&odo(64 * 5), 20);
        assert_eq!(still.len(), (w * 20 * 4) as usize);
        assert!(still.iter().any(|&b| b != 0));
        assert_ne!(still, strip(&odo(64 * 5 + 8), 20).0);
    }

    #[test]
    fn the_eighth_wheel_shows_from_a_million_up() {
        let count = |tenths: u64| shown_wheels(tenths * u64::from(STEPS)).len();
        assert_eq!((count(0), count(9_999_999), count(10_000_000)), (7, 7, 8));
    }
}
