//! Zero-dependency RGBA8 software 2D rasterizer implementing `pengvin_mod::hud::Overlay`
//! for the Windows DX12 speedometer overlay.
//!
//! Renders into a bottom-right sub-region canvas (`buf_w x buf_h`) to keep per-frame CPU
//! clear/rasterization and GPU upload minimal. Incoming full-screen coordinates are translated
//! by `(-origin_x, -origin_y)` and clipped to `[0..buf_w, 0..buf_h]`. If nothing is drawn in
//! a frame (e.g. player is on foot), `draw()` returns `None` so the GPU upload and draw are
//! skipped completely.

use std::collections::HashMap;
use std::mem::size_of;

use pengvin_mod::hud::{MeshVertex, Overlay, Utf8};

struct SubCanvas {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    /// Bumped on each update, so a draw of new content signs differently.
    version: u64,
}

/// FNV-1a 64 offset basis: the signature of a frame before anything is drawn.
const SIG_START: u64 = 0xcbf2_9ce4_8422_2325;

/// A drawn frame: `rgba` (`w x h`) goes at `(x, y)` on screen.
pub struct Frame<'a> {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: &'a [u8],
    /// False when the pixels equal the last frame returned.
    pub changed: bool,
}

/// Bottom-right sub-region RGBA8 canvas for `speedometer::draw`.
pub struct SpeedoCanvas {
    origin_x: u32,
    origin_y: u32,
    buf_w: u32,
    buf_h: u32,
    pixels: Vec<u8>,
    dirty: bool,
    was_dirty: bool,
    /// Bounding box `(x0, y0, x1, y1)` of every pixel written this frame; the only part of
    /// `pixels` the next frame has to clear.
    painted: Option<(u32, u32, u32, u32)>,
    next_canvas_id: u32,
    next_version: u64,
    canvases: HashMap<u32, SubCanvas>,
    /// Hash of this frame's draw calls; equal calls from a cleared canvas give equal pixels.
    sig: u64,
    /// `sig` of the last frame returned from `finish_frame`.
    last_sig: u64,
    /// Source column per destination column for `canvas_draw`, kept to reuse its allocation.
    cols: Vec<u32>,
}

impl Default for SpeedoCanvas {
    fn default() -> Self {
        Self::new()
    }
}

impl SpeedoCanvas {
    pub fn new() -> Self {
        Self {
            origin_x: 0,
            origin_y: 0,
            buf_w: 0,
            buf_h: 0,
            pixels: Vec::new(),
            dirty: false,
            was_dirty: false,
            painted: None,
            next_canvas_id: 1,
            next_version: 1,
            canvases: HashMap::new(),
            sig: SIG_START,
            last_sig: 0,
            cols: Vec::new(),
        }
    }

    /// Ensures the sub-region canvas is sized for `(screen_w, screen_h)` and clears it if needed.
    pub fn begin_frame(&mut self, screen_w: u32, screen_h: u32) {
        self.sig = SIG_START;
        if screen_w == 0 || screen_h == 0 {
            self.dirty = false;
            return;
        }
        let ui_hint = (screen_h as f32 / 1080.0).max(0.5);
        // Covers both the dial layout (incl. curved NOS/Fuel side arcs) and man6 box
        // up to large `speedometer_scale` values while staying compact.
        let want_w = ((480.0 * ui_hint).ceil() as u32)
            .clamp(256, 960)
            .min(screen_w);
        let want_h = ((440.0 * ui_hint).ceil() as u32)
            .clamp(256, 880)
            .min(screen_h);
        let (want_ox, want_oy) =
            crate::speedometer::canvas_origin(screen_w, screen_h, want_w, want_h);

        let resized = self.buf_w != want_w || self.buf_h != want_h;
        self.origin_x = want_ox;
        self.origin_y = want_oy;
        if resized {
            self.buf_w = want_w;
            self.buf_h = want_h;
            self.pixels.clear();
            self.pixels
                .resize((want_w as usize) * (want_h as usize) * 4, 0);
            self.was_dirty = false;
        } else if self.was_dirty {
            self.clear_painted();
            self.was_dirty = false;
        }
        self.painted = None;
        self.dirty = false;
        self.sign(&[self.origin_x, self.origin_y, self.buf_w, self.buf_h]);
    }

    /// Zeroes the area the last frame painted, so only that much of the canvas needs clearing.
    fn clear_painted(&mut self) {
        let Some((x0, y0, x1, y1)) = self.painted.take() else {
            return;
        };
        let stride = self.buf_w as usize * 4;
        let (from, to) = (x0 as usize * 4, x1 as usize * 4);
        for y in y0 as usize..y1 as usize {
            self.pixels[y * stride + from..y * stride + to].fill(0);
        }
    }

    /// Grows the area the next `clear_painted` has to zero to cover `(x0..x1, y0..y1)`.
    #[inline]
    fn touch(&mut self, x0: u32, y0: u32, x1: u32, y1: u32) {
        self.painted = Some(match self.painted {
            Some((px0, py0, px1, py1)) => (px0.min(x0), py0.min(y0), px1.max(x1), py1.max(y1)),
            None => (x0, y0, x1, y1),
        });
    }

    /// Folds `words` into this frame's signature.
    fn sign(&mut self, words: &[u32]) {
        for w in words {
            for b in w.to_le_bytes() {
                self.sig = (self.sig ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }

    /// Folds a draw call's float arguments into this frame's signature.
    fn sign_f(&mut self, tag: u32, args: &[f32]) {
        self.sign(&[tag]);
        for a in args {
            self.sign(&[a.to_bits()]);
        }
    }

    /// Builds a `pengvin_mod::hud::Overlay` backed by `self` for the current frame.
    ///
    /// # Safety
    /// The returned `Overlay` borrows `self` via raw pointer (`ctx`); it must not outlive
    /// `&mut self` or be invoked concurrently.
    pub unsafe fn as_overlay(&mut self, screen_w: u32, screen_h: u32) -> Overlay {
        Overlay {
            size: size_of::<Overlay>() as u32,
            ctx: (self as *mut SpeedoCanvas) as usize,
            width: screen_w as f32,
            height: screen_h as f32,
            rect: cb_rect,
            outline: cb_outline,
            line: cb_line,
            text: cb_text,
            measure: cb_measure,
            image: stub_image,
            push_clip: stub_push_clip,
            pop_clip: stub_pop_clip,
            canvas_create: cb_canvas_create,
            canvas_update: cb_canvas_update,
            canvas_draw: cb_canvas_draw,
            canvas_destroy: cb_canvas_destroy,
            image_add: stub_image,
            image_release: stub_image_release,
            image_load_memory: stub_image_load_memory,
            image_draw_memory: stub_image_draw_memory,
            image_release_memory: stub_image_release_memory,
            canvas_update_rect: stub_canvas_update_rect,
            canvas_draw_add: cb_canvas_draw,
            circle: cb_circle,
            triangle: stub_triangle,
            rect_gradient: stub_rect_gradient,
            draw_mesh: stub_draw_mesh,
        }
    }

    /// Renders `crate::speedometer::draw` into the sub-region canvas.
    /// Returns the frame if any pixels were drawn, or `None` otherwise.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn draw(&mut self, screen_w: u32, screen_h: u32, game_base: usize) -> Option<Frame<'_>> {
        if screen_w == 0 || screen_h == 0 {
            return None;
        }
        self.begin_frame(screen_w, screen_h);
        // SAFETY: `ov` is only used synchronously inside `speedometer::draw` and dropped before
        // we inspect `self.dirty` or return `&self.pixels`.
        let ov = unsafe { self.as_overlay(screen_w, screen_h) };
        crate::speedometer::draw(&ov, game_base);
        self.finish_frame()
    }

    /// Finalizes the frame after drawing via `as_overlay`, returning the RGBA8 buffer if dirty.
    pub fn finish_frame(&mut self) -> Option<Frame<'_>> {
        if !self.dirty || self.buf_w == 0 || self.buf_h == 0 {
            return None;
        }
        self.was_dirty = true;
        let changed = self.sig != self.last_sig;
        self.last_sig = self.sig;
        Some(Frame {
            x: self.origin_x,
            y: self.origin_y,
            w: self.buf_w,
            h: self.buf_h,
            rgba: &self.pixels,
            changed,
        })
    }

    /// Blends straight RGBA (`sr, sg, sb, sa` in `0..=1`) over pixel `(x, y)` in straight RGBA8.
    #[inline(always)]
    fn blend_pixel(&mut self, x: u32, y: u32, sr: f32, sg: f32, sb: f32, sa: f32) {
        if sa <= (0.5 / 255.0) {
            return;
        }
        let idx = ((y as usize) * (self.buf_w as usize) + (x as usize)) * 4;
        let sa = sa.min(1.0);
        let da_u8 = self.pixels[idx + 3];
        if da_u8 == 0 || sa >= (254.5 / 255.0) {
            self.pixels[idx] = to_u8(sr);
            self.pixels[idx + 1] = to_u8(sg);
            self.pixels[idx + 2] = to_u8(sb);
            self.pixels[idx + 3] = to_u8(sa);
            return;
        }
        let da = da_u8 as f32 * (1.0 / 255.0);
        let inv_sa = 1.0 - sa;
        let out_a = sa + da * inv_sa;
        if out_a <= 1e-6 {
            return;
        }
        let dr = self.pixels[idx] as f32 * (1.0 / 255.0);
        let dg = self.pixels[idx + 1] as f32 * (1.0 / 255.0);
        let db = self.pixels[idx + 2] as f32 * (1.0 / 255.0);
        let k = da * inv_sa;
        let inv_out_a = 1.0 / out_a;
        self.pixels[idx] = to_u8((sr * sa + dr * k) * inv_out_a);
        self.pixels[idx + 1] = to_u8((sg * sa + dg * k) * inv_out_a);
        self.pixels[idx + 2] = to_u8((sb * sa + db * k) * inv_out_a);
        self.pixels[idx + 3] = to_u8(out_a);
    }

    #[inline]
    fn clamp_bounds(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    ) -> Option<(u32, u32, u32, u32)> {
        if self.buf_w == 0 || self.buf_h == 0 {
            return None;
        }
        let x0 = (min_x.floor() as i32).max(0);
        let y0 = (min_y.floor() as i32).max(0);
        let x1 = (max_x.ceil() as i32).min(self.buf_w as i32);
        let y1 = (max_y.ceil() as i32).min(self.buf_h as i32);
        if x0 >= x1 || y0 >= y1 {
            return None;
        }
        Some((x0 as u32, y0 as u32, x1 as u32, y1 as u32))
    }

    #[allow(clippy::too_many_arguments)] // mirrors the host's draw callback
    fn draw_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        radius: f32,
        stroke: Option<f32>,
    ) {
        if w <= 0.0 || h <= 0.0 || a <= 0.0 {
            return;
        }
        let lx = x - self.origin_x as f32;
        let ly = y - self.origin_y as f32;
        let pad = stroke.map_or(1.0, |t| t * 0.5 + 1.0);
        let Some((x0, y0, x1, y1)) =
            self.clamp_bounds(lx - pad, ly - pad, lx + w + pad, ly + h + pad)
        else {
            return;
        };
        let hx = w * 0.5;
        let hy = h * 0.5;
        let cx = lx + hx;
        let cy = ly + hy;
        let rad = radius.clamp(0.0, hx.min(hy));
        let bx = hx - rad;
        let by = hy - rad;
        let sr = r.clamp(0.0, 1.0);
        let sg = g.clamp(0.0, 1.0);
        let sb = b.clamp(0.0, 1.0);
        let sa = a.clamp(0.0, 1.0);
        let half_t = stroke.map(|t| (t * 0.5).max(0.25));

        self.dirty = true;
        self.touch(x0, y0, x1, y1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - cy).abs() - by;
            let dy_pos = dy.max(0.0);
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - cx).abs() - bx;
                let dx_pos = dx.max(0.0);
                let dist = dx_pos.hypot(dy_pos) + dx.max(dy).min(0.0) - rad;
                let sdf = match half_t {
                    Some(ht) => dist.abs() - ht,
                    None => dist,
                };
                let cov = (0.5 - sdf).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, sr, sg, sb, sa * cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // mirrors the host's draw callback
    fn draw_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        thickness: f32,
    ) {
        if radius <= 0.0 || a <= 0.0 {
            return;
        }
        let lcx = cx - self.origin_x as f32;
        let lcy = cy - self.origin_y as f32;
        let half_t = if thickness > 0.0 {
            Some((thickness * 0.5).max(0.25))
        } else {
            None
        };
        let outer = radius + half_t.unwrap_or(0.0) + 1.0;
        let Some((x0, y0, x1, y1)) =
            self.clamp_bounds(lcx - outer, lcy - outer, lcx + outer, lcy + outer)
        else {
            return;
        };
        let sr = r.clamp(0.0, 1.0);
        let sg = g.clamp(0.0, 1.0);
        let sb = b.clamp(0.0, 1.0);
        let sa = a.clamp(0.0, 1.0);

        self.dirty = true;
        self.touch(x0, y0, x1, y1);
        for py in y0..y1 {
            let dy = py as f32 + 0.5 - lcy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - lcx;
                let dist = dx.hypot(dy);
                let sdf = match half_t {
                    Some(ht) => (dist - radius).abs() - ht,
                    None => dist - radius,
                };
                let cov = (0.5 - sdf).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, sr, sg, sb, sa * cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // mirrors the host's draw callback
    fn draw_line(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        thickness: f32,
    ) {
        if a <= 0.0 || thickness <= 0.0 {
            return;
        }
        let ax = x1 - self.origin_x as f32;
        let ay = y1 - self.origin_y as f32;
        let bx = x2 - self.origin_x as f32;
        let by = y2 - self.origin_y as f32;
        let half_t = (thickness * 0.5).max(0.25);
        let pad = half_t + 1.0;
        let Some((px0, py0, px1, py1)) = self.clamp_bounds(
            ax.min(bx) - pad,
            ay.min(by) - pad,
            ax.max(bx) + pad,
            ay.max(by) + pad,
        ) else {
            return;
        };
        let abx = bx - ax;
        let aby = by - ay;
        let len2 = abx * abx + aby * aby;
        let inv_len2 = if len2 > 1e-6 { 1.0 / len2 } else { 0.0 };
        let sr = r.clamp(0.0, 1.0);
        let sg = g.clamp(0.0, 1.0);
        let sb = b.clamp(0.0, 1.0);
        let sa = a.clamp(0.0, 1.0);

        self.dirty = true;
        self.touch(px0, py0, px1, py1);
        for py in py0..py1 {
            let qy = py as f32 + 0.5 - ay;
            for px in px0..px1 {
                let qx = px as f32 + 0.5 - ax;
                let t = if inv_len2 > 0.0 {
                    ((qx * abx + qy * aby) * inv_len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let dx = qx - abx * t;
                let dy = qy - aby * t;
                let sdf = dx.hypot(dy) - half_t;
                let cov = (0.5 - sdf).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend_pixel(px, py, sr, sg, sb, sa * cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)] // mirrors the host's draw callback
    fn draw_text(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        scale: f32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
        align: i32,
    ) {
        if text.is_empty() || a <= 0.0 || scale <= 0.0 {
            return;
        }
        let (total_w, _total_h, cell) = measure_text_px(text, scale);
        let start_x = match align {
            1 => x - total_w * 0.5,
            2 => x - total_w,
            _ => x,
        };
        let lx0 = start_x - self.origin_x as f32;
        let ly0 = y - self.origin_y as f32;
        let advance = cell * 6.0;
        let sr = r.clamp(0.0, 1.0);
        let sg = g.clamp(0.0, 1.0);
        let sb = b.clamp(0.0, 1.0);
        let sa = a.clamp(0.0, 1.0);

        for (ci, ch) in text.chars().enumerate() {
            let glyph = glyph_for(ch);
            let gx = lx0 + ci as f32 * advance;
            for (row, &bits) in glyph.iter().enumerate() {
                if bits == 0 {
                    continue;
                }
                let ry0 = ly0 + row as f32 * cell;
                let ry1 = ry0 + cell;
                for col in 0..5 {
                    if (bits & (1 << (4 - col))) == 0 {
                        continue;
                    }
                    let rx0 = gx + col as f32 * cell;
                    let rx1 = rx0 + cell;
                    let Some((px0, py0, px1, py1)) = self.clamp_bounds(rx0, ry0, rx1, ry1) else {
                        continue;
                    };
                    self.dirty = true;
                    self.touch(px0, py0, px1, py1);
                    for py in py0..py1 {
                        let cov_y =
                            ((py as f32 + 1.0).min(ry1) - (py as f32).max(ry0)).clamp(0.0, 1.0);
                        if cov_y <= 0.0 {
                            continue;
                        }
                        for px in px0..px1 {
                            let cov_x =
                                ((px as f32 + 1.0).min(rx1) - (px as f32).max(rx0)).clamp(0.0, 1.0);
                            let cov = cov_x * cov_y;
                            if cov > 0.0 {
                                self.blend_pixel(px, py, sr, sg, sb, sa * cov);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[inline(always)]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Returns `(width_px, height_px, pixel_cell_size)` for a string at `scale`.
/// Calibrated so `scale = 1.0` yields ~16px glyph height matching `speedometer.rs` layout spacing.
#[inline]
fn measure_text_px(text: &str, scale: f32) -> (f32, f32, f32) {
    let cell = (scale * 2.3).max(1.0);
    let count = text.chars().count();
    let w = if count == 0 {
        0.0
    } else {
        (count as f32 * 6.0 - 1.0) * cell
    };
    (w, 7.0 * cell, cell)
}

// ---- Overlay C callbacks ----

#[inline]
unsafe fn canvas_mut<'a>(ctx: usize) -> Option<&'a mut SpeedoCanvas> {
    if ctx == 0 {
        None
    } else {
        Some(unsafe { &mut *(ctx as *mut SpeedoCanvas) })
    }
}

unsafe extern "C" fn cb_rect(
    ctx: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    radius: f32,
) {
    if let Some(c) = unsafe { canvas_mut(ctx) } {
        c.sign_f(1, &[x, y, w, h, r, g, b, a, radius]);
        c.draw_rounded_rect(x, y, w, h, r, g, b, a, radius, None);
    }
}

unsafe extern "C" fn cb_outline(
    ctx: usize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    radius: f32,
    thickness: f32,
) {
    if let Some(c) = unsafe { canvas_mut(ctx) } {
        c.sign_f(2, &[x, y, w, h, r, g, b, a, radius, thickness]);
        c.draw_rounded_rect(x, y, w, h, r, g, b, a, radius, Some(thickness));
    }
}

unsafe extern "C" fn cb_line(
    ctx: usize,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    thickness: f32,
) {
    if let Some(c) = unsafe { canvas_mut(ctx) } {
        c.sign_f(3, &[x1, y1, x2, y2, r, g, b, a, thickness]);
        c.draw_line(x1, y1, x2, y2, r, g, b, a, thickness);
    }
}

unsafe extern "C" fn cb_circle(
    ctx: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    thickness: f32,
) {
    if let Some(c) = unsafe { canvas_mut(ctx) } {
        c.sign_f(4, &[cx, cy, radius, r, g, b, a, thickness]);
        c.draw_circle(cx, cy, radius, r, g, b, a, thickness);
    }
}

unsafe extern "C" fn cb_text(
    ctx: usize,
    x: f32,
    y: f32,
    text: Utf8,
    scale: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    align: i32,
) {
    let Some(c) = (unsafe { canvas_mut(ctx) }) else {
        return;
    };
    let Some(s) = (unsafe { text.text(256) }) else {
        return;
    };
    c.sign_f(5, &[x, y, scale, r, g, b, a]);
    c.sign(&[align as u32, s.len() as u32]);
    for ch in s.chars() {
        c.sign(&[ch as u32]);
    }
    c.draw_text(x, y, s, scale, r, g, b, a, align);
}

unsafe extern "C" fn cb_measure(
    _ctx: usize,
    text: Utf8,
    scale: f32,
    out_w: *mut f32,
    out_h: *mut f32,
) {
    let s = unsafe { text.text(256) }.unwrap_or("");
    let (w, h, _) = measure_text_px(s, scale.max(0.0));
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
}

// ---- Stub no-op callbacks for unused Overlay slots ----

unsafe extern "C" fn stub_image(
    _ctx: usize,
    _path: Utf8,
    _x: f32,
    _y: f32,
    _w: f32,
    _h: f32,
    _r: f32,
    _g: f32,
    _b: f32,
    _a: f32,
) -> i32 {
    0
}

unsafe extern "C" fn stub_push_clip(_ctx: usize, _x: f32, _y: f32, _w: f32, _h: f32) {}
unsafe extern "C" fn stub_pop_clip(_ctx: usize) {}
unsafe extern "C" fn cb_canvas_create(ctx: usize, w: u32, h: u32) -> u32 {
    if ctx == 0 || w == 0 || h == 0 || w > 2048 || h > 2048 {
        return 0;
    }
    let c = unsafe { &mut *(ctx as *mut SpeedoCanvas) };
    let id = c.next_canvas_id;
    c.next_canvas_id = c.next_canvas_id.wrapping_add(1).max(1);
    let version = c.next_version;
    c.next_version += 1;
    c.canvases.insert(
        id,
        SubCanvas {
            w,
            h,
            rgba: vec![0u8; (w as usize) * (h as usize) * 4],
            version,
        },
    );
    id
}

unsafe extern "C" fn cb_canvas_update(
    ctx: usize,
    id: u32,
    rgba: *const u8,
    len: usize,
    stride: u32,
) -> i32 {
    if ctx == 0 || id == 0 || rgba.is_null() {
        return 0;
    }
    let c = unsafe { &mut *(ctx as *mut SpeedoCanvas) };
    let version = c.next_version;
    c.next_version += 1;
    let Some(sub) = c.canvases.get_mut(&id) else {
        return 0;
    };
    sub.version = version;
    let row_bytes = (sub.w as usize) * 4;
    let s = if stride == 0 {
        row_bytes
    } else {
        stride as usize
    };
    if s < row_bytes || len < (sub.h as usize - 1) * s + row_bytes {
        return 0;
    }
    let src = unsafe { std::slice::from_raw_parts(rgba, len) };
    if s == row_bytes {
        sub.rgba.copy_from_slice(&src[..row_bytes * sub.h as usize]);
    } else {
        for y in 0..sub.h as usize {
            sub.rgba[y * row_bytes..(y + 1) * row_bytes]
                .copy_from_slice(&src[y * s..y * s + row_bytes]);
        }
    }
    1
}

unsafe extern "C" fn cb_canvas_draw(
    ctx: usize,
    id: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> i32 {
    if ctx == 0 || id == 0 || w <= 0.0 || h <= 0.0 || a <= 0.0 {
        return 0;
    }
    let c = unsafe { &mut *(ctx as *mut SpeedoCanvas) };
    let Some((sw, sh, version)) = c.canvases.get(&id).map(|s| (s.w, s.h, s.version)) else {
        return 0;
    };
    c.sign_f(6, &[x, y, w, h, r, g, b, a]);
    c.sign(&[id, version as u32, (version >> 32) as u32]);
    let ox = x - c.origin_x as f32;
    let oy = y - c.origin_y as f32;
    let x0 = ox.floor().max(0.0) as u32;
    let y0 = oy.floor().max(0.0) as u32;
    let x1 = (ox + w).ceil().min(c.buf_w as f32).max(0.0) as u32;
    let y1 = (oy + h).ceil().min(c.buf_h as f32).max(0.0) as u32;
    if x0 >= x1 || y0 >= y1 {
        return 1;
    }
    c.touch(x0, y0, x1, y1);
    // Tint and opacity as 0..=256 multipliers.
    let fixed = |v: f32| (v.clamp(0.0, 1.0) * 256.0 + 0.5) as u32;
    let (tr, tg, tb, ta) = (fixed(r), fixed(g), fixed(b), fixed(a));
    c.cols.clear();
    c.cols.extend((x0..x1).map(|px| {
        let sx = (((px as f32 + 0.5 - ox) / w) * sw as f32)
            .floor()
            .clamp(0.0, (sw - 1) as f32) as u32;
        sx * 4
    }));
    let src = &c.canvases[&id].rgba;
    let dst = &mut c.pixels;
    let dst_w = c.buf_w as usize;
    for py in y0..y1 {
        let sy = (((py as f32 + 0.5 - oy) / h) * sh as f32)
            .floor()
            .clamp(0.0, (sh - 1) as f32) as usize;
        let src_row = &src[sy * (sw as usize) * 4..(sy + 1) * (sw as usize) * 4];
        let dst_row = &mut dst
            [(py as usize * dst_w + x0 as usize) * 4..(py as usize * dst_w + x1 as usize) * 4];
        for (d, &sx) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(c.cols.iter()) {
            let s = &src_row[sx as usize..sx as usize + 4];
            let sa = (u32::from(s[3]) * ta) >> 8;
            if sa == 0 {
                continue;
            }
            let (sr, sg, sb) = (
                (u32::from(s[0]) * tr) >> 8,
                (u32::from(s[1]) * tg) >> 8,
                (u32::from(s[2]) * tb) >> 8,
            );
            blend_u8(d, sr, sg, sb, sa);
        }
    }
    c.dirty = true;
    1
}

/// Straight-alpha source-over of `(sr, sg, sb, sa)` (each `0..=255`) onto the RGBA8 pixel `d`.
#[inline(always)]
fn blend_u8(d: &mut [u8; 4], sr: u32, sg: u32, sb: u32, sa: u32) {
    let da = u32::from(d[3]);
    // Opaque paint, or paint over nothing: the paint as it is.
    if sa >= 255 || da == 0 {
        d[0] = sr as u8;
        d[1] = sg as u8;
        d[2] = sb as u8;
        d[3] = sa as u8;
        return;
    }
    // Weights scaled by 255: paint `sa * 255`, what shows through `da * (255 - sa)`.
    let (ws, wd) = (sa * 255, da * (255 - sa));
    let total = ws + wd;
    let mix = |s: u32, d: u8| ((s * ws + u32::from(d) * wd + total / 2) / total) as u8;
    d[0] = mix(sr, d[0]);
    d[1] = mix(sg, d[1]);
    d[2] = mix(sb, d[2]);
    d[3] = ((total + 127) / 255) as u8;
}

unsafe extern "C" fn cb_canvas_destroy(ctx: usize, id: u32) {
    if ctx == 0 || id == 0 {
        return;
    }
    let c = unsafe { &mut *(ctx as *mut SpeedoCanvas) };
    c.canvases.remove(&id);
}
unsafe extern "C" fn stub_image_release(_ctx: usize, _path: Utf8) -> i32 {
    0
}
unsafe extern "C" fn stub_image_load_memory(
    _ctx: usize,
    _key: u64,
    _data: *const u8,
    _len: usize,
    _w: *mut u32,
    _h: *mut u32,
) -> i32 {
    0
}
unsafe extern "C" fn stub_image_draw_memory(
    _ctx: usize,
    _key: u64,
    _x: f32,
    _y: f32,
    _w: f32,
    _h: f32,
    _r: f32,
    _g: f32,
    _b: f32,
    _a: f32,
    _additive: i32,
) -> i32 {
    0
}
unsafe extern "C" fn stub_image_release_memory(_ctx: usize, _key: u64) -> i32 {
    0
}
unsafe extern "C" fn stub_canvas_update_rect(
    _ctx: usize,
    _id: u32,
    _x: u32,
    _y: u32,
    _w: u32,
    _h: u32,
    _rgba: *const u8,
    _len: usize,
    _stride: u32,
) -> i32 {
    0
}
unsafe extern "C" fn stub_triangle(
    _ctx: usize,
    _x0: f32,
    _y0: f32,
    _x1: f32,
    _y1: f32,
    _x2: f32,
    _y2: f32,
    _r: f32,
    _g: f32,
    _b: f32,
    _a: f32,
) {
}
unsafe extern "C" fn stub_rect_gradient(
    _ctx: usize,
    _x: f32,
    _y: f32,
    _w: f32,
    _h: f32,
    _corners: *const [f32; 4],
) {
}
unsafe extern "C" fn stub_draw_mesh(
    _ctx: usize,
    _canvas_id: u32,
    _verts: *const MeshVertex,
    _vert_count: usize,
    _indices: *const u32,
    _index_count: usize,
) {
}

// ---- Built-in 5x7 ASCII bitmap font (0x20..=0x7E) ----

#[inline]
fn glyph_for(ch: char) -> [u8; 7] {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) {
        FONT_5X7[(code - 0x20) as usize]
    } else {
        // '?' fallback for non-ASCII
        FONT_5X7[(b'?' - 0x20) as usize]
    }
}

/// 95 printable ASCII glyphs (`0x20..=0x7E`), 5 columns x 7 rows, bit 4 = left column.
const FONT_5X7: [[u8; 7]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' '
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04], // '!'
    [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00], // '"'
    [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A], // '#'
    [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04], // '$'
    [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03], // '%'
    [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D], // '&'
    [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00], // '\''
    [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02], // '('
    [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08], // ')'
    [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00], // '*'
    [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00], // '+'
    [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08], // ','
    [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00], // '-'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C], // '.'
    [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10], // '/'
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E], // '0'
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E], // '1'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F], // '2'
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E], // '3'
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02], // '4'
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E], // '5'
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E], // '6'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08], // '7'
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E], // '8'
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C], // '9'
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00], // ':'
    [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08], // ';'
    [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02], // '<'
    [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00], // '='
    [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08], // '>'
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04], // '?'
    [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E], // '@'
    [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'A'
    [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E], // 'B'
    [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E], // 'C'
    [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C], // 'D'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F], // 'E'
    [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10], // 'F'
    [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F], // 'G'
    [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11], // 'H'
    [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'I'
    [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C], // 'J'
    [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11], // 'K'
    [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F], // 'L'
    [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11], // 'M'
    [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11], // 'N'
    [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'O'
    [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10], // 'P'
    [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D], // 'Q'
    [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11], // 'R'
    [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E], // 'S'
    [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // 'T'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E], // 'U'
    [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'V'
    [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11], // 'W'
    [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11], // 'X'
    [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04], // 'Y'
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F], // 'Z'
    [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E], // '['
    [0x10, 0x10, 0x08, 0x04, 0x02, 0x01, 0x01], // '\\'
    [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E], // ']'
    [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00], // '^'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F], // '_'
    [0x08, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00], // '`'
    [0x00, 0x00, 0x0E, 0x01, 0x0F, 0x11, 0x0F], // 'a'
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x1E], // 'b'
    [0x00, 0x00, 0x0E, 0x10, 0x10, 0x11, 0x0E], // 'c'
    [0x01, 0x01, 0x0D, 0x13, 0x11, 0x11, 0x0F], // 'd'
    [0x00, 0x00, 0x0E, 0x11, 0x1F, 0x10, 0x0E], // 'e'
    [0x06, 0x09, 0x08, 0x1C, 0x08, 0x08, 0x08], // 'f'
    [0x00, 0x00, 0x0F, 0x11, 0x0F, 0x01, 0x0E], // 'g'
    [0x10, 0x10, 0x16, 0x19, 0x11, 0x11, 0x11], // 'h'
    [0x04, 0x00, 0x0C, 0x04, 0x04, 0x04, 0x0E], // 'i'
    [0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0C], // 'j'
    [0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12], // 'k'
    [0x0C, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E], // 'l'
    [0x00, 0x00, 0x1A, 0x15, 0x15, 0x11, 0x11], // 'm'
    [0x00, 0x00, 0x16, 0x19, 0x11, 0x11, 0x11], // 'n'
    [0x00, 0x00, 0x0E, 0x11, 0x11, 0x11, 0x0E], // 'o'
    [0x00, 0x00, 0x1E, 0x11, 0x1E, 0x10, 0x10], // 'p'
    [0x00, 0x00, 0x0D, 0x13, 0x0F, 0x01, 0x01], // 'q'
    [0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10], // 'r'
    [0x00, 0x00, 0x0E, 0x10, 0x0E, 0x01, 0x1E], // 's'
    [0x08, 0x08, 0x1C, 0x08, 0x08, 0x09, 0x06], // 't'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0D], // 'u'
    [0x00, 0x00, 0x11, 0x11, 0x11, 0x0A, 0x04], // 'v'
    [0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0A], // 'w'
    [0x00, 0x00, 0x11, 0x0A, 0x04, 0x0A, 0x11], // 'x'
    [0x00, 0x00, 0x11, 0x11, 0x0F, 0x01, 0x0E], // 'y'
    [0x00, 0x00, 0x1F, 0x02, 0x04, 0x08, 0x1F], // 'z'
    [0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02], // '{'
    [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04], // '|'
    [0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08], // '}'
    [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00], // '~'
];

#[cfg(test)]
mod tests {
    use super::*;

    fn count_nonzero_alpha(rgba: &[u8]) -> usize {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count()
    }

    #[test]
    fn empty_frame_returns_none() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        assert!(c.finish_frame().is_none());
    }

    #[test]
    fn rect_and_outline_draw_nonzero_pixels() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let (ox, oy) = (c.origin_x as f32, c.origin_y as f32);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        unsafe {
            (ov.rect)(
                ov.ctx,
                ox + 120.0,
                oy + 120.0,
                180.0,
                90.0,
                0.05,
                0.06,
                0.08,
                0.82,
                8.0,
            );
            (ov.outline)(
                ov.ctx,
                ox + 120.0,
                oy + 120.0,
                180.0,
                90.0,
                0.35,
                0.40,
                0.48,
                0.65,
                8.0,
                2.0,
            );
        }
        let f = c.finish_frame().expect("rect frame should be dirty");
        assert!(f.x + f.w <= 1920);
        assert!(f.y + f.h <= 1080);
        assert!(count_nonzero_alpha(f.rgba) > 10_000);
    }

    #[test]
    fn circle_filled_and_stroked_draw_nonzero_pixels() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let (ox, oy) = (c.origin_x as f32, c.origin_y as f32);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        unsafe {
            (ov.circle)(
                ov.ctx,
                ox + 220.0,
                oy + 200.0,
                84.0,
                0.05,
                0.06,
                0.08,
                0.80,
                0.0,
            );
            (ov.circle)(
                ov.ctx,
                ox + 220.0,
                oy + 200.0,
                84.0,
                0.90,
                0.30,
                0.25,
                0.90,
                2.5,
            );
        }
        let f = c.finish_frame().expect("circle frame should be dirty");
        assert!(count_nonzero_alpha(f.rgba) > 15_000);
    }

    #[test]
    fn line_and_text_draw_nonzero_pixels() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        unsafe {
            (ov.line)(
                ov.ctx, 1720.0, 980.0, 1860.0, 920.0, 1.0, 0.56, 0.22, 1.0, 3.0,
            );
            (ov.text)(
                ov.ctx,
                1800.0,
                940.0,
                Utf8::new("128 MPH"),
                1.2,
                1.0,
                1.0,
                1.0,
                1.0,
                1,
            );
            (ov.text)(
                ov.ctx,
                1700.0,
                900.0,
                Utf8::new("MAN"),
                0.8,
                1.0,
                0.6,
                0.2,
                0.95,
                0,
            );
            (ov.text)(
                ov.ctx,
                1880.0,
                900.0,
                Utf8::new("64%"),
                0.8,
                0.5,
                0.8,
                1.0,
                0.95,
                2,
            );
        }
        let f = c.finish_frame().expect("line+text frame should be dirty");
        assert!(count_nonzero_alpha(f.rgba) > 500);
    }

    #[test]
    fn unchanged_frame_is_reported_unchanged() {
        let frame = |c: &mut SpeedoCanvas, text: &str, rgba: &[u8]| {
            c.begin_frame(1920, 1080);
            let ov = unsafe { c.as_overlay(1920, 1080) };
            let id = unsafe { (ov.canvas_create)(ov.ctx, 2, 2) };
            unsafe {
                (ov.canvas_update)(ov.ctx, id, rgba.as_ptr(), rgba.len(), 8);
                (ov.canvas_draw)(ov.ctx, id, 1800.0, 1000.0, 2.0, 2.0, 1.0, 1.0, 1.0, 0.8);
                (ov.text)(
                    ov.ctx,
                    1800.0,
                    940.0,
                    Utf8::new(text),
                    1.2,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    1,
                );
                (ov.canvas_destroy)(ov.ctx, id);
            }
            c.finish_frame().expect("frame should be dirty").changed
        };
        let px = [255u8; 16];
        let mut c = SpeedoCanvas::new();
        assert!(frame(&mut c, "88", &px));
        assert!(
            frame(&mut c, "88", &px),
            "canvas updated again: new content as far as it knows"
        );
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        let id = unsafe { (ov.canvas_create)(ov.ctx, 2, 2) };
        unsafe { (ov.canvas_update)(ov.ctx, id, px.as_ptr(), px.len(), 8) };
        let draw = |c: &mut SpeedoCanvas, text: &str| {
            c.begin_frame(1920, 1080);
            let ov = unsafe { c.as_overlay(1920, 1080) };
            unsafe {
                (ov.canvas_draw)(ov.ctx, id, 1800.0, 1000.0, 2.0, 2.0, 1.0, 1.0, 1.0, 0.8);
                (ov.text)(
                    ov.ctx,
                    1800.0,
                    940.0,
                    Utf8::new(text),
                    1.2,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    1,
                );
            }
            c.finish_frame().expect("frame should be dirty").changed
        };
        assert!(draw(&mut c, "88"));
        assert!(!draw(&mut c, "88"), "same calls, same canvas content");
        assert!(draw(&mut c, "89"));
        unsafe { (ov.canvas_update)(ov.ctx, id, px.as_ptr(), px.len(), 8) };
        assert!(draw(&mut c, "89"), "canvas content replaced");
    }

    #[test]
    fn canvas_draw_copies_over_empty_and_blends_over_paint() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let (ox, oy) = (c.origin_x as f32, c.origin_y as f32);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        let src = [200u8, 100, 50, 255, 10, 20, 30, 128];
        let id = unsafe { (ov.canvas_create)(ov.ctx, 2, 1) };
        unsafe {
            (ov.canvas_update)(ov.ctx, id, src.as_ptr(), src.len(), 8);
            (ov.canvas_draw)(ov.ctx, id, ox, oy, 2.0, 1.0, 1.0, 1.0, 1.0, 1.0);
        }
        assert_eq!(&c.pixels[..8], &src);
        unsafe { (ov.canvas_draw)(ov.ctx, id, ox + 1.0, oy, 2.0, 1.0, 1.0, 1.0, 1.0, 1.0) };
        // Opaque over half-covered: the paint.
        assert_eq!(&c.pixels[4..8], &src[..4]);
        // Half over empty: as it is.
        assert_eq!(&c.pixels[8..12], &src[4..]);
        // Half over half: alpha 128 + 128 * 127 / 255, colour a weighted mean.
        let mut d = [0u8, 0, 200, 128];
        blend_u8(&mut d, 200, 0, 0, 128);
        assert_eq!(d[3], 192);
        assert!(
            (d[0] as i32 - 134).abs() <= 1 && (d[2] as i32 - 66).abs() <= 1,
            "{d:?}"
        );
    }

    #[test]
    fn clearing_only_the_painted_area_leaves_a_clean_canvas() {
        // A reused canvas must hold exactly the pixels a fresh canvas would: each frame clears
        // only the box the previous frame painted, not the whole buffer.
        let sub: Vec<u8> = (0..(4 * 4 * 4)).map(|i| (i * 37 % 256) as u8).collect();
        let make = |c: &mut SpeedoCanvas| {
            c.begin_frame(1920, 1080);
            let ov = unsafe { c.as_overlay(1920, 1080) };
            let id = unsafe { (ov.canvas_create)(ov.ctx, 4, 4) };
            unsafe { (ov.canvas_update)(ov.ctx, id, sub.as_ptr(), sub.len(), 16) };
            id
        };
        let paint = |c: &mut SpeedoCanvas, id: u32, variant: u32| {
            c.begin_frame(1920, 1080);
            let (ox, oy) = (c.origin_x as f32, c.origin_y as f32);
            let ov = unsafe { c.as_overlay(1920, 1080) };
            unsafe {
                match variant {
                    0 => {
                        (ov.rect)(
                            ov.ctx,
                            ox + 100.0,
                            oy + 100.0,
                            180.0,
                            90.0,
                            0.2,
                            0.4,
                            0.6,
                            0.8,
                            8.0,
                        );
                        (ov.circle)(
                            ov.ctx,
                            ox + 220.0,
                            oy + 200.0,
                            60.0,
                            0.9,
                            0.3,
                            0.2,
                            0.9,
                            2.5,
                        );
                        (ov.canvas_draw)(
                            ov.ctx,
                            id,
                            ox + 40.0,
                            oy + 300.0,
                            30.0,
                            20.0,
                            1.0,
                            1.0,
                            0.5,
                            0.9,
                        );
                    }
                    1 => {
                        (ov.line)(
                            ov.ctx,
                            ox + 10.0,
                            oy + 10.0,
                            ox + 300.0,
                            oy + 120.0,
                            1.0,
                            0.5,
                            0.2,
                            1.0,
                            3.0,
                        );
                        (ov.text)(
                            ov.ctx,
                            ox + 60.0,
                            oy + 440.0,
                            Utf8::new("175"),
                            1.0,
                            1.0,
                            1.0,
                            1.0,
                            1.0,
                            0,
                        );
                    }
                    _ => {
                        (ov.circle)(ov.ctx, ox + 440.0, oy + 20.0, 12.0, 0.2, 0.9, 0.2, 0.9, 0.0);
                    }
                }
            }
            c.finish_frame().expect("frame should be dirty");
        };

        let mut reused = SpeedoCanvas::new();
        let reused_id = make(&mut reused);
        for (n, variant) in [0u32, 1, 2, 0, 1, 1, 2].into_iter().enumerate() {
            paint(&mut reused, reused_id, variant);

            let mut fresh = SpeedoCanvas::new();
            let fresh_id = make(&mut fresh);
            paint(&mut fresh, fresh_id, variant);
            assert_eq!(
                reused.pixels, fresh.pixels,
                "frame {n} (variant {variant}) differs from a freshly cleared canvas"
            );
        }
    }

    #[test]
    fn clipping_outside_canvas_does_not_panic() {
        let mut c = SpeedoCanvas::new();
        c.begin_frame(1920, 1080);
        let ov = unsafe { c.as_overlay(1920, 1080) };
        unsafe {
            // Completely off-canvas (top-left of screen)
            (ov.rect)(ov.ctx, 10.0, 10.0, 50.0, 50.0, 1.0, 0.0, 0.0, 1.0, 4.0);
            (ov.circle)(ov.ctx, -20.0, -20.0, 10.0, 1.0, 1.0, 1.0, 1.0, 0.0);
            (ov.line)(ov.ctx, 0.0, 0.0, 100.0, 100.0, 1.0, 1.0, 1.0, 1.0, 2.0);
            (ov.text)(
                ov.ctx,
                0.0,
                0.0,
                Utf8::new("OFF"),
                1.0,
                1.0,
                1.0,
                1.0,
                1.0,
                0,
            );
        }
        assert!(c.finish_frame().is_none());
    }
}
