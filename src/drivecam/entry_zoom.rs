//! The view glides between the third-person camera and the driver's seat when
//! `first_person_driving_only` changes it, instead of cutting there.
//!
//! The title's cameras run as they are. What is drawn is the new camera plus the distance and turn
//! that were left from the old one at the start, which fade to nothing. When the first-person
//! camera jumps while the player is still climbing in, what is left starts again from the view last
//! drawn, so the jump becomes a glide too.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use pengvin_mod::{Install, RegsEx};

use super::game;
use super::physics::Vec3;

const ZOOM_SECS: f32 = 0.7;
/// For a jump of the title's camera after the start.
const SETTLE_SECS: f32 = 0.45;
/// Such jumps are smoothed until this long after the player sits, but no longer than the second.
const WATCH_SEATED_SECS: f32 = 2.0;
const WATCH_MOST_SECS: f32 = 15.0;
/// A camera last seen longer ago than this is not where the player was looking from.
const STALE_SECS: f32 = 0.35;
/// Farther than this (a scripted camera, a loading screen) the view cuts.
const MAX_DIST_M: f64 = 40.0;
const JUMP_M: f32 = 0.2;
/// A turn is a jump past this much, plus what a fast look around gives in the frame's time.
const JUMP_RAD: f32 = 0.14;
const LOOK_RAD_PER_SEC: f32 = 6.3;

/// A camera in the world. `right`, `fwd` and `up` are its axes.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub axes: [Vec3; 3],
    pub pos: [f64; 3],
}

impl View {
    /// `None` unless the axes are a real camera's.
    fn checked(self) -> Option<Self> {
        let [r, f, u] = self.axes;
        let unit = |v: Vec3| (v.len() - 1.0).abs() < 0.02;
        (unit(r)
            && unit(f)
            && unit(u)
            && (r.cross(f).dot(u) - 1.0).abs() < 0.02
            && self.pos.iter().all(|p| p.is_finite()))
        .then_some(self)
    }
}

fn offset(to: [f64; 3], from: [f64; 3]) -> Vec3 {
    let d = |i: usize| (to[i] - from[i]) as f32;
    Vec3::new(d(0), d(1), d(2))
}

fn turned(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (s, c) = angle.sin_cos();
    v.scale(c)
        .add(axis.cross(v).scale(s))
        .add(axis.scale(axis.dot(v) * (1.0 - c)))
}

/// The shortest turn that takes the axes `from` to `to`: its axis and angle.
fn turn_between(from: [Vec3; 3], to: [Vec3; 3]) -> (Vec3, f32) {
    // m[row][col] of the rotation: the sum of to_i * from_i^T.
    let row = |pick: fn(Vec3) -> f32| {
        let mut out = Vec3::default();
        for i in 0..3 {
            out = out.add(from[i].scale(pick(to[i])));
        }
        out
    };
    let (x, y, z) = (row(|v| v.x), row(|v| v.y), row(|v| v.z));
    let trace = x.x + y.y + z.z;
    // The quaternion, from whichever of its parts is largest: near half a turn `w` is no help.
    let (w, v) = if trace > 0.0 {
        (1.0 + trace, Vec3::new(z.y - y.z, x.z - z.x, y.x - x.y))
    } else if x.x >= y.y && x.x >= z.z {
        (
            z.y - y.z,
            Vec3::new(1.0 + x.x - y.y - z.z, x.y + y.x, x.z + z.x),
        )
    } else if y.y >= z.z {
        (
            x.z - z.x,
            Vec3::new(x.y + y.x, 1.0 + y.y - x.x - z.z, y.z + z.y),
        )
    } else {
        (
            y.x - x.y,
            Vec3::new(x.z + z.x, y.z + z.y, 1.0 + z.z - x.x - y.y),
        )
    };
    let v = if w < 0.0 { v.scale(-1.0) } else { v };
    v.normalized()
        .map_or((Vec3::new(0.0, 0.0, 1.0), 0.0), |axis| {
            (axis, 2.0 * v.len().atan2(w.abs()))
        })
}

/// What is left between the camera and the view drawn.
#[derive(Clone, Copy, Debug)]
struct Left {
    move_by: Vec3,
    axis: Vec3,
    angle: f32,
    age: f32,
    secs: f32,
}

impl Left {
    fn new(drawn: View, camera: View, secs: f32) -> Self {
        let (axis, angle) = turn_between(camera.axes, drawn.axes);
        Self {
            move_by: offset(drawn.pos, camera.pos),
            axis,
            angle,
            age: 0.0,
            secs,
        }
    }

    /// 1 at the start, 0 at the end, slow at both.
    fn share(&self) -> f32 {
        let t = (self.age / self.secs).clamp(0.0, 1.0);
        1.0 - t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    fn over(&self, camera: View) -> View {
        let share = self.share();
        let by = self.move_by.scale(share);
        View {
            axes: camera
                .axes
                .map(|a| turned(a, self.axis, self.angle * share)),
            pos: [
                camera.pos[0] + f64::from(by.x),
                camera.pos[1] + f64::from(by.y),
                camera.pos[2] + f64::from(by.z),
            ],
        }
    }
}

struct Zoom {
    left: Option<Left>,
    /// Seconds left of watching for jumps, once seated and in all.
    watch: f32,
    watch_most: f32,
    /// The camera and the view drawn for it, last frame.
    last: Option<(View, View)>,
    /// The camera's speed last frame, in meters a second.
    vel: Vec3,
}

impl Zoom {
    const fn new() -> Self {
        Self {
            left: None,
            watch: 0.0,
            watch_most: 0.0,
            last: None,
            vel: Vec3::new(0.0, 0.0, 0.0),
        }
    }

    fn start(&mut self, third: View, camera: View) -> View {
        *self = Self::new();
        if offset(third.pos, camera.pos).len() > MAX_DIST_M as f32 {
            return camera;
        }
        self.watch = WATCH_SEATED_SECS;
        self.watch_most = WATCH_MOST_SECS;
        self.left = Some(Left::new(third, camera, ZOOM_SECS));
        self.last = Some((camera, third));
        third
    }

    /// The view to draw for this frame's camera; `None` when it is the camera's own.
    fn step(&mut self, camera: View, seated: bool, dt: f32) -> Option<View> {
        let (was, drawn) = self.last?;
        let watching = self.watch > 0.0 && self.watch_most > 0.0;
        if !watching && self.left.is_none() || dt > STALE_SECS {
            *self = Self::new();
            return None;
        }
        self.watch_most -= dt;
        if seated {
            self.watch -= dt;
        }
        if let Some(left) = &mut self.left {
            left.age += dt;
        }
        let expected = self.vel.scale(dt);
        let moved = offset(camera.pos, was.pos);
        let (_, angle) = turn_between(was.axes, camera.axes);
        let jumped = moved.sub(expected).len() > JUMP_M || angle > JUMP_RAD + LOOK_RAD_PER_SEC * dt;
        if jumped && watching {
            // Go on from the view last drawn, carried along with a moving vehicle.
            let mut from = drawn;
            from.pos[0] += f64::from(expected.x);
            from.pos[1] += f64::from(expected.y);
            from.pos[2] += f64::from(expected.z);
            let secs = self
                .left
                .map_or(SETTLE_SECS, |l| (l.secs - l.age).max(SETTLE_SECS));
            self.left = (offset(from.pos, camera.pos).len() <= MAX_DIST_M as f32)
                .then(|| Left::new(from, camera, secs));
        } else if dt > 1e-4 {
            self.vel = moved.scale(1.0 / dt);
        }
        if self.left.is_some_and(|l| l.age >= l.secs) {
            self.left = None;
        }
        let out = self.left.map(|l| l.over(camera));
        self.last = Some((camera, out.unwrap_or(camera)));
        out
    }
}

/// The way out: every third-person camera glides from the same view, since the title may blend the
/// vehicle's with the one on foot meanwhile.
struct Out {
    started: Instant,
    /// The view last drawn.
    drawn: View,
    cams: Vec<(usize, Left)>,
}

impl Out {
    fn step(&mut self, cam: usize, camera: View, now: Instant) -> Option<View> {
        let age = now.saturating_duration_since(self.started).as_secs_f32();
        if age >= ZOOM_SECS {
            return None;
        }
        let i = self.cams.iter().position(|(at, _)| *at == cam);
        let i = i.unwrap_or_else(|| {
            let far = offset(self.drawn.pos, camera.pos).len() > MAX_DIST_M as f32;
            let from = if far { camera } else { self.drawn };
            self.cams
                .push((cam, Left::new(from, camera, ZOOM_SECS - age)));
            self.cams.len() - 1
        });
        let left = &mut self.cams[i].1;
        left.age = age - (ZOOM_SECS - left.secs);
        self.drawn = left.over(camera);
        Some(self.drawn)
    }
}

/// A third-person camera that was moved: its pose as the title had it and as it was written.
struct Moved {
    cam: usize,
    own: Raw,
    written: Raw,
}

struct State {
    /// The view last drawn in third person, and in first person.
    third: Option<(View, Instant)>,
    first: Option<(View, Instant)>,
    out: Option<Out>,
    moved: Vec<Moved>,
    zoom: Zoom,
    at: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    third: None,
    first: None,
    out: None,
    moved: Vec::new(),
    zoom: Zoom::new(),
    at: None,
});

/// Until when (ms since `CLOCK`) the black flash of the switch is left out.
static NO_FLASH_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
const NO_FLASH_MS: u64 = 1_000;

fn recent(seen: Option<(View, Instant)>, now: Instant) -> Option<View> {
    seen.filter(|(_, at)| now.saturating_duration_since(*at).as_secs_f32() <= STALE_SECS)
        .map(|(v, _)| v)
}

/// The view is about to change: no black frames over the glide.
pub fn leave_out_flash() {
    NO_FLASH_UNTIL_MS.store(super::clock_ms() + NO_FLASH_MS, Ordering::Relaxed);
}

/// # Safety
/// `cam` is a live gameplay camera of the title.
unsafe fn read_view(cam: *const u8) -> Option<View> {
    let axis = |at: usize| unsafe {
        let [x, y, z] = cam.add(at).cast::<[f32; 3]>().read_unaligned();
        Vec3::new(x, y, z)
    };
    let sector = unsafe {
        cam.add(game::CAM_POS_AT + 12)
            .cast::<[i16; 2]>()
            .read_unaligned()
    };
    let local = axis(game::CAM_POS_AT);
    View {
        axes: [
            axis(game::CAM_RIGHT_AT),
            axis(game::CAM_FWD_AT),
            axis(game::CAM_UP_AT),
        ],
        pos: [
            f64::from(local.x) + f64::from(sector[0]) * game::SECTOR_SIZE_M,
            f64::from(local.y) + f64::from(sector[1]) * game::SECTOR_SIZE_M,
            f64::from(local.z),
        ],
    }
    .checked()
}

/// Writes `to` over the camera that read as `from`; the packed sector stays as it is.
///
/// # Safety
/// As [`read_view`].
unsafe fn write_view(cam: *mut u8, from: View, to: View) {
    let put = |at: usize, v: Vec3| unsafe {
        cam.add(at)
            .cast::<[f32; 3]>()
            .write_unaligned([v.x, v.y, v.z]);
    };
    let [x, y, z] = unsafe {
        cam.add(game::CAM_POS_AT)
            .cast::<[f32; 3]>()
            .read_unaligned()
    };
    put(game::CAM_RIGHT_AT, to.axes[0]);
    put(game::CAM_FWD_AT, to.axes[1]);
    put(game::CAM_UP_AT, to.axes[2]);
    put(
        game::CAM_POS_AT,
        Vec3::new(x, y, z).add(offset(to.pos, from.pos)),
    );
}

/// The bytes of a camera's axes and position.
type Raw = [u8; 0x40];

/// The view just went to third person because the player climbs out: glide there.
pub fn leave() {
    leave_out_flash();
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    st.zoom = Zoom::new();
    st.out = recent(st.first, now).map(|drawn| Out {
        started: now,
        drawn,
        cams: Vec::new(),
    });
}

/// Moves a finished third-person camera to where the glide out is, and notes the view drawn.
///
/// # Safety
/// As [`read_view`].
pub unsafe fn third_person(cam: *mut u8) {
    let Some(camera) = (unsafe { read_view(cam) }) else {
        return;
    };
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let to = st
        .out
        .as_mut()
        .and_then(|out| out.step(cam as usize, camera, now))
        .and_then(View::checked);
    if let Some(to) = to {
        let raw = || unsafe { cam.add(game::CAM_RIGHT_AT).cast::<Raw>().read_unaligned() };
        let own = raw();
        unsafe { write_view(cam, camera, to) };
        let written = raw();
        st.moved.retain(|m| m.cam != cam as usize);
        st.moved.push(Moved {
            cam: cam as usize,
            own,
            written,
        });
    } else {
        st.out = None;
    }
    st.third = Some((to.unwrap_or(camera), now));
}

/// Gives the third-person cameras their own pose back before the title updates them again: it
/// starts from the last one. A camera that no longer holds what was written is left alone.
///
/// # Safety
/// On the title's thread, before its cameras update.
pub unsafe fn put_back() {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    for m in st.moved.drain(..) {
        let at = m.cam + game::CAM_RIGHT_AT;
        if crate::read_mem::<Raw>(at) == Some(m.written) {
            unsafe { (at as *mut Raw).write_unaligned(m.own) };
        }
    }
}

/// Moves the finished first-person camera to where the glide in is. `start` on the first frame
/// after the switch.
///
/// # Safety
/// As [`read_view`].
pub unsafe fn first_person(cam: *mut u8, start: bool) {
    let Some(camera) = (unsafe { read_view(cam) }) else {
        return;
    };
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let dt = st.at.replace(now).map_or(f32::MAX, |prev| {
        now.saturating_duration_since(prev).as_secs_f32()
    });
    let view = if start {
        st.out = None;
        let third = recent(st.third, now);
        crate::log(&match &third {
            Some(v) => format!(
                "driving view: gliding into the seat from {:.1} m",
                offset(v.pos, camera.pos).len()
            ),
            None => "driving view: no third-person camera to glide from".to_owned(),
        });
        third.map(|third| st.zoom.start(third, camera))
    } else {
        let seated = !crate::driving_view::climbing_in();
        st.zoom.step(camera, seated, dt)
    }
    .and_then(View::checked);
    if let Some(view) = view {
        unsafe { write_view(cam, camera, view) };
    }
    st.first = Some((view.unwrap_or(camera), now));
}

/// In the title's "play an effect" (`+0xb2cb00`), its lookup of the effect by name. An unknown name
/// plays nothing.
const LOOKUP_SITE: usize = 0x00b2_cb21;
const LOOKUP_TARGET: usize = 0x002b_5650;
/// The camera manager's settings, and in them the effect of a switch between third and first
/// person: black for a few frames, which would hide the glide.
const SETTINGS_AT: usize = 0x270;
const SWITCH_EFFECT_AT: usize = 0x190;

unsafe extern "win64" fn before_effect_lookup(regs: *mut RegsEx) {
    let until = NO_FLASH_UNTIL_MS.load(Ordering::Relaxed);
    if until == 0 || super::clock_ms() > until {
        return;
    }
    let base = super::TITLE_BASE.load(Ordering::Acquire);
    let effect = crate::read_mem::<usize>(base + game::CAM_GAMEPLAY_DIRECTOR)
        .filter(|&m| m != 0)
        .and_then(|m| crate::read_mem::<usize>(m + SETTINGS_AT))
        .filter(|&s| s != 0)
        .and_then(|s| crate::read_mem::<u32>(s + SWITCH_EFFECT_AT));
    let regs = unsafe { &mut *regs };
    if effect == Some(regs.rcx as u32) {
        regs.rcx = 0;
    }
}

pub fn install(base: usize, inst: &mut Install) -> bool {
    let ok = unsafe {
        inst.call_ex(
            base + LOOKUP_SITE,
            base + LOOKUP_TARGET,
            Some(before_effect_lookup),
            None,
            None,
            false,
        )
    };
    if !ok {
        crate::log("driving view: effect hook failed; the switch keeps its black flash");
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn view(yaw: f32, pitch: f32, pos: [f64; 3]) -> View {
        let z = Vec3::new(0.0, 0.0, 1.0);
        let right = turned(Vec3::new(1.0, 0.0, 0.0), z, yaw);
        let level = turned(Vec3::new(0.0, 1.0, 0.0), z, yaw);
        View {
            axes: [right, turned(level, right, pitch), turned(z, right, pitch)],
            pos,
        }
    }

    fn apart(a: View, b: View) -> (f32, f32) {
        (offset(a.pos, b.pos).len(), turn_between(a.axes, b.axes).1)
    }

    #[test]
    fn a_turn_takes_one_view_to_the_other() {
        use std::f32::consts::PI;
        for (yaw, pitch) in [(0.0, 0.0), (0.7, -0.4), (3.0, 0.2), (PI, 0.0), (-2.0, 1.2)] {
            let (a, b) = (view(0.3, 0.1, [0.0; 3]), view(0.3 + yaw, pitch, [0.0; 3]));
            let (axis, angle) = turn_between(a.axes, b.axes);
            for (from, to) in a.axes.into_iter().zip(b.axes) {
                assert!(
                    turned(from, axis, angle).sub(to).len() < 2e-3,
                    "{yaw} {pitch}"
                );
            }
            assert!((0.0..=PI + 1e-3).contains(&angle));
        }
    }

    #[test]
    fn glides_from_third_person_into_the_seat_and_stops() {
        let third = view(0.5, -0.3, [1000.0, -5000.0, 32.0]);
        let seat = view(0.0, 0.0, [1002.0, -4995.0, 31.0]);
        let mut z = Zoom::new();
        let mut prev = z.start(third, seat);
        assert!(apart(prev, third).0 < 1e-3);
        let mut frames = 0;
        while let Some(v) = z.step(seat, true, DT) {
            assert!(v.checked().is_some());
            let (step, turn) = apart(v, prev);
            assert!(step < 0.35 && turn < 0.05, "{step} m, {turn} rad");
            assert!(apart(v, seat).0 <= apart(prev, seat).0 + 1e-3);
            prev = v;
            frames += 1;
        }
        assert!((38..=44).contains(&frames), "{frames} frames");
        assert!(apart(prev, seat).0 < 0.01);
    }

    #[test]
    fn a_later_jump_of_the_camera_is_smoothed_too() {
        let third = view(0.5, -0.3, [0.0, -5.0, 2.0]);
        let door = view(0.4, 0.0, [-1.5, 0.0, 1.6]);
        let seat = view(-0.8, 0.0, [-0.4, 0.2, 1.1]);
        // During the glide, and after it.
        for jump_at in [20, 100] {
            let mut z = Zoom::new();
            let mut prev = z.start(third, door);
            for i in 1..300 {
                let camera = if i < jump_at { door } else { seat };
                let v = z.step(camera, true, DT).unwrap_or(camera);
                let (step, turn) = apart(v, prev);
                assert!(step < 0.4 && turn < 0.12, "frame {i}: {step} m, {turn} rad");
                prev = v;
            }
            assert!(apart(prev, seat).0 < 1e-3);
        }
    }

    #[test]
    fn a_long_climb_in_is_watched_to_its_end() {
        let seat = view(-0.8, 0.0, [-0.4, 0.2, 1.1]);
        let door = view(0.4, 0.0, [-1.5, 0.0, 1.6]);
        let mut z = Zoom::new();
        z.start(view(0.5, -0.3, [0.0, -5.0, 2.0]), door);
        for _ in 0..600 {
            z.step(door, false, DT);
        }
        let v = z.step(seat, true, DT).expect("still watched");
        assert!(apart(v, door).0 < 0.05);
    }

    #[test]
    fn glides_out_with_two_cameras_and_stops() {
        let start = Instant::now();
        let seat = view(0.0, 0.0, [0.0; 3]);
        let (car, foot) = (
            view(0.6, -0.2, [2.0, -5.0, 2.0]),
            view(0.3, -0.1, [1.0, -3.0, 1.8]),
        );
        let mut out = Out {
            started: start,
            drawn: seat,
            cams: Vec::new(),
        };
        let at = |i: u32| start + std::time::Duration::from_secs_f32(DT) * i;
        let (mut prev_car, mut prev_foot) = (seat, None);
        for i in 0..41 {
            let v = out.step(1, car, at(i)).expect("gliding");
            assert!(apart(v, prev_car).0 < 0.35, "frame {i}");
            prev_car = v;
            if i >= 20 {
                let v = out.step(2, foot, at(i)).expect("gliding");
                assert!(
                    apart(v, prev_foot.unwrap_or(prev_car)).0 < 0.35,
                    "frame {i}"
                );
                prev_foot = Some(v);
            }
        }
        assert!(apart(prev_car, car).0 < 0.02 && apart(prev_foot.unwrap(), foot).0 < 0.02);
        assert!(out.step(1, car, at(43)).is_none());
    }

    #[test]
    fn driving_off_and_looking_around_are_not_jumps() {
        let third = view(0.0, 0.0, [0.0, -5.0, 2.0]);
        let mut z = Zoom::new();
        z.start(third, view(0.0, 0.0, [0.0; 3]));
        let (mut y, mut speed, mut yaw) = (0.0f64, 0.0f64, 0.0f32);
        for i in 1..115 {
            speed += 10.0 * f64::from(DT);
            y += speed * f64::from(DT);
            yaw += 4.0 * DT;
            let v = z.step(view(yaw, 0.0, [0.0, y, 0.0]), true, DT);
            assert_eq!(v.is_some(), i < 42, "frame {i}");
        }
    }

    #[test]
    fn a_far_camera_or_a_gap_cuts() {
        let seat = view(0.0, 0.0, [0.0; 3]);
        let mut z = Zoom::new();
        assert!(apart(z.start(view(0.0, 0.0, [0.0, 90.0, 0.0]), seat), seat).0 < 1e-6);
        assert!(z.step(seat, true, DT).is_none());
        z.start(view(0.0, 0.0, [0.0, 5.0, 0.0]), seat);
        assert!(z.step(seat, true, 0.5).is_none());
        assert!(z.step(seat, true, DT).is_none());
    }

    #[test]
    fn a_camera_that_is_no_camera_is_refused() {
        let zero = View {
            axes: [Vec3::default(); 3],
            pos: [0.0; 3],
        };
        assert!(zero.checked().is_none());
        assert!(view(1.0, 0.5, [f64::NAN, 0.0, 0.0]).checked().is_none());
    }
}
