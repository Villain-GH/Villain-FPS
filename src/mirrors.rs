//! Adjustable vehicle mirrors (`mirror_l`, `mirror_r`, `mirror`) and flip-down sunvisors
//! (`sunvisor_l`, `sunvisor_r`) for Villain-FPV (retail `1.0.2.1`, PengVIn + Windows).
//!
//! Uses the title's native `rage::crSkeleton` sparse `TransformV` buffer:
//! - `CEntity::GetSkeleton(entity)` at `+0x4e258a0`
//! - `crSkeleton::GetBoneIndexFromHash(skel, hash, &out_idx)` at `+0x746e0`
//! - `crSkeleton::GetBoneData(skel, bone_idx, &out_part)` at `+0x4da1090`
//! - `crSkeleton::UpdateBone(skel, bone_idx)` at `+0x4da4e20`
//!
//! Rotating a mirror bone in `Array 0` (local `TransformV`) and calling `UpdateBone` updates
//! both the rendered mirror geometry and its G-buffer normal, steering the RT reflection ray
//! directly. Per-vehicle settings persist in the `[mirrors]` section of `villain_fpv.ini`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use pengvin_mod::Install;

use crate::settings_file::{self, Part};

const RVA_GET_SKELETON: usize = 0x4e2_58a0;
const RVA_ECS_LOOKUP: usize = 0x4e2_5990;
const RVA_SEAT_COMP: usize = 0x4eb_3780;
const RVA_LOCAL_PLAYER: usize = 0x0ab5_6e38;
const RVA_SUBMIT_BONE_POSE: usize = 0x4e2_a370;
const RVA_GET_BONE_IDX: usize = 0x7_46e0;
const RVA_ROLL_ALL_WINDOWS: usize = 0x576_a6c0;
const RVA_VEHICLE_COMP: usize = 0x4eb_3780;
const RVA_HAS_WINDOW: usize = 0x92_e5c0;
const RVA_WINDOW_DEF: usize = 0xea_58b0;
const RVA_WINDOW_COMP: usize = 0x4f1_bf10;
const RVA_WINDOW_PART_ANIM_IDX: usize = 0x31_e9d0;
const RVA_WINDOW_ANIM_OBJ: usize = 0x117_56d0;
/// The vehicle's part animations: windows, folding mirrors and so on.
const RVA_PART_ANIMS: usize = 0x4fc_ff50;
/// `(anim, target, speed)`. A speed of zero goes straight to the target.
const RVA_SET_PART_ANIM: usize = 0x90_13e0;
const RVA_BONE_DATA: usize = 0x4da_1090;

const PROLOGUE_GET_SKELETON: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce];
const PROLOGUE_ECS_LOOKUP: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];
const PROLOGUE_SEAT_COMP: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];
const PROLOGUE_SUBMIT_BONE_POSE: [u8; 8] = [0x48, 0x83, 0xec, 0x58, 0x8a, 0x84, 0x24, 0x80];
const PROLOGUE_GET_BONE_IDX: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
const PROLOGUE_ROLL_ALL_WINDOWS: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57];
const PROLOGUE_VEHICLE_COMP: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];
const PROLOGUE_HAS_WINDOW: [u8; 8] = [0x48, 0x83, 0xe1, 0xf0, 0xe9, 0x07, 0x00, 0x00];
const PROLOGUE_WINDOW_DEF: [u8; 8] = [0x48, 0x83, 0xec, 0x28, 0xe8, 0xa7, 0x02, 0x03];
const PROLOGUE_WINDOW_COMP: [u8; 8] = [0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d];
const PROLOGUE_WINDOW_PART_ANIM_IDX: [u8; 8] = [0x83, 0xc1, 0xad, 0x31, 0xc0, 0x83, 0xf9, 0x03];
const PROLOGUE_WINDOW_ANIM_OBJ: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0xe8, 0x36, 0x00];
const PROLOGUE_PART_ANIMS: [u8; 8] = [0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d];
const PROLOGUE_SET_PART_ANIM: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0xc5, 0xfa, 0x10];
const PROLOGUE_BONE_DATA: [u8; 8] = [0x41, 0xc7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x45];

/// Folds both side mirrors: 0 is open, 1 is folded. The game folds them when the car is locked.
const MIRROR_FOLD_ANIM: u32 = 0xb668_e5d5;
/// The kind of part animation that has a target and a speed.
const PART_ANIM_KIND: u32 = 0x4e71_1233;
const MAX_PART_ANIMS: usize = 32;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct BonePoseEntry {
    quat: [f32; 4],
    pos: [f32; 3],
    packed: u32,
    scale: [f32; 4],
}

// JOAAT-32 hashes from the title's 312-bone vehicle skeleton switch (+0x242b800..+0x242df00).
const HASH_MIRROR_L: u32 = 0x5a32_3121;
const HASH_MIRROR_R: u32 = 0x70e8_de62;
const HASH_MIRROR_C: u32 = 0x5460_3423;
const HASH_SUNVISOR_L: u32 = 0x1044_cd57;
const HASH_SUNVISOR_R: u32 = 0xd939_df42;

const SKEL_OFF_BUF: usize = 0x00;
const SKEL_OFF_TOTAL_BONES: usize = 0x1d4;
const SKEL_OFF_ACTIVE_SLOTS: usize = 0x1d8;

const TRANSFORM_STRIDE: usize = 48; // QuatV (16) + Vec3V pos (16) + Vec3V scale (16)
const MAX_BONES: i32 = 2048;

pub const DEFAULT_VISOR_ANGLE_DEG: f32 = -105.0;
pub const MAX_VISOR_ANGLE_DEG: f32 = 180.0;
const VISOR_ANIM_SECS: f32 = 0.22;

const NO_TURN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Poses closer than this are the same one, in degrees.
const SAME_DEG: f32 = 0.5;
/// Open mirrors rest this close to zero on almost every vehicle.
const NEAR_DEG: f32 = 2.0;
/// How long a mirror must be still before its position counts: near its open position, and away
/// from it, where it may be folded and about to open.
const SETTLE_SECS: f32 = 0.3;
const UNFOLD_SECS: f32 = 3.0;
/// Hands off the mirrors after the engine starts or stops, so the game can move them.
const ENGINE_HOLD_SECS: f32 = 1.0;
/// Time to turn from wherever the game left the mirror to the saved angles.
const EASE_SECS: f32 = 0.5;
/// A mirror further than this from both its open position and the saved angles looks folded.
const FOLDED_DEG: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneKind {
    MirrorL = 0,
    MirrorR = 1,
    MirrorC = 2,
    VisorL = 3,
    VisorR = 4,
}

const ALL_BONES: [(BoneKind, &str, u32); 5] = [
    (BoneKind::MirrorL, "mirror_l", HASH_MIRROR_L),
    (BoneKind::MirrorR, "mirror_r", HASH_MIRROR_R),
    (BoneKind::MirrorC, "mirror", HASH_MIRROR_C),
    (BoneKind::VisorL, "sunvisor_l", HASH_SUNVISOR_L),
    (BoneKind::VisorR, "sunvisor_r", HASH_SUNVISOR_R),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MirrorAdjust {
    pub left_yaw_deg: f32,
    pub left_pitch_deg: f32,
    pub right_yaw_deg: f32,
    pub right_pitch_deg: f32,
    pub rear_yaw_deg: f32,
    pub rear_pitch_deg: f32,
    pub visor_angle_deg: f32,
}

impl Default for MirrorAdjust {
    fn default() -> Self {
        Self {
            left_yaw_deg: 0.0,
            left_pitch_deg: 0.0,
            right_yaw_deg: 0.0,
            right_pitch_deg: 0.0,
            rear_yaw_deg: 0.0,
            rear_pitch_deg: 0.0,
            visor_angle_deg: DEFAULT_VISOR_ANGLE_DEG,
        }
    }
}

impl MirrorAdjust {
    pub fn is_default_mirrors(&self) -> bool {
        self.left_yaw_deg.abs() < 1e-3
            && self.left_pitch_deg.abs() < 1e-3
            && self.right_yaw_deg.abs() < 1e-3
            && self.right_pitch_deg.abs() < 1e-3
            && self.rear_yaw_deg.abs() < 1e-3
            && self.rear_pitch_deg.abs() < 1e-3
    }

    pub fn is_default_all(&self) -> bool {
        self.is_default_mirrors() && (self.visor_angle_deg - DEFAULT_VISOR_ANGLE_DEG).abs() < 1e-3
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneStatus {
    Missing,
    Static,
    Active,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatRole {
    Driver,
    FrontPassenger,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct LiveStatus {
    pub model_hash: u32,
    pub seat_role: SeatRole,
    pub bones: [BoneStatus; 5],
    pub visor_l_down: bool,
    pub visor_r_down: bool,
    pub adjust: MirrorAdjust,
    pub has_saved: bool,
    /// Mirrors that are folded or being moved by the game.
    pub folded: [bool; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MirrorStep {
    /// Folded or moving: leave it to the game.
    Wait,
    /// Turn it from the known open position.
    Turn,
    /// It is open now: remember this position, then turn it from there.
    Learn,
}

/// Tells the game's own mirror movement from ours. Some vehicles fold their mirrors while the
/// engine is off, and saved angles only make sense from the open position.
#[derive(Clone, Copy, Debug)]
struct MirrorTrack {
    /// Our latest poses. A few frames pass before the skeleton shows them.
    sent: [Option<[f32; 4]>; 8],
    next: usize,
    seen: Option<[f32; 4]>,
    still_secs: f32,
    /// Somewhere other than its open position and not because of us.
    away: bool,
    away_secs: f32,
    /// Where the mirror was when we took it over, and how far it has turned from there (0 to 1).
    from: Option<[f32; 4]>,
    ease: f32,
}

impl MirrorTrack {
    fn sent(&mut self, q: [f32; 4]) {
        if !self.sent.contains(&Some(q)) {
            self.sent[self.next] = Some(q);
            self.next = (self.next + 1) % self.sent.len();
        }
    }

    /// The pose to send now on the way to `target`. It starts where the mirror is, so that taking
    /// it over never makes it jump.
    fn glide(&mut self, live: [f32; 4], target: [f32; 4], dt: f32) -> [f32; 4] {
        let from = *self.from.get_or_insert(live);
        self.ease = (self.ease + dt / EASE_SECS).min(1.0);
        if self.ease >= 1.0 {
            return target;
        }
        let t = smooth(self.ease);
        let dot: f32 = from.iter().zip(target).map(|(a, b)| a * b).sum();
        let sign = if dot < 0.0 { -1.0 } else { 1.0 };
        quat_normalize(std::array::from_fn(|i| {
            from[i] * (1.0 - t) + target[i] * sign * t
        }))
    }

    fn step(
        &mut self,
        live: [f32; 4],
        open: Option<[f32; 4]>,
        engine_on: bool,
        hold: bool,
        dt: f32,
    ) -> MirrorStep {
        let step = self.judge(live, open, engine_on, hold, dt);
        if step == MirrorStep::Wait {
            self.from = None;
            self.ease = 0.0;
        }
        step
    }

    fn judge(
        &mut self,
        live: [f32; 4],
        open: Option<[f32; 4]>,
        engine_on: bool,
        hold: bool,
        dt: f32,
    ) -> MirrorStep {
        let ours = self
            .sent
            .iter()
            .flatten()
            .any(|&q| angle_deg(q, live) < SAME_DEG);
        self.still_secs += dt;
        if self.seen.is_none_or(|q| angle_deg(q, live) > 0.1) {
            self.seen = Some(live);
            if !ours {
                self.still_secs = 0.0;
            }
        }
        let near = angle_deg(open.unwrap_or(NO_TURN), live) < NEAR_DEG;
        self.away = !ours && !near;
        self.away_secs = if self.away { self.away_secs + dt } else { 0.0 };
        if self.away_secs > SETTLE_SECS {
            // The game has it now. A mirror swinging past our old pose is still the game's.
            self.sent = [None; 8];
        }
        if hold {
            self.still_secs = 0.0;
            return MirrorStep::Wait;
        }
        if ours || open.is_some_and(|q| angle_deg(q, live) < SAME_DEG) {
            return MirrorStep::Turn;
        }
        let wait_secs = if near { SETTLE_SECS } else { UNFOLD_SECS };
        if (self.away && !engine_on) || self.still_secs < wait_secs {
            return MirrorStep::Wait;
        }
        self.away = false;
        // A position closer to zero than the known one means that one was still folded.
        let tilt = |q| angle_deg(NO_TURN, q);
        if open.is_none_or(|q| tilt(live) + NEAR_DEG < tilt(q)) {
            MirrorStep::Learn
        } else {
            MirrorStep::Turn
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BoneSlot {
    bone_idx: i32,
    slot: i16,
    base_q: [f32; 4],
    base_obj_q: [f32; 4],
    parent_obj_q: [f32; 4],
    base_pos: [f32; 3],
    base_scale: [f32; 4],
    reset_frames: u8,
    applied: bool,
    /// `base_q` is the open position, not just the first one seen.
    known: bool,
    track: MirrorTrack,
}

impl BoneSlot {
    const EMPTY: Self = Self {
        bone_idx: -1,
        slot: -1,
        base_q: NO_TURN,
        base_obj_q: NO_TURN,
        parent_obj_q: NO_TURN,
        base_pos: [0.0; 3],
        base_scale: [1.0; 4],
        reset_frames: 0,
        applied: false,
        known: false,
        track: MirrorTrack {
            sent: [None; 8],
            next: 0,
            seen: None,
            still_secs: 0.0,
            away: false,
            away_secs: 0.0,
            from: None,
            ease: 0.0,
        },
    };
}

type StockPose = ([f32; 4], [f32; 3], [f32; 4]);

struct MirrorState {
    ini_path: Option<PathBuf>,
    saved: BTreeMap<u32, MirrorAdjust>,
    /// Cached untouched stock `(base_q, base_pos, base_scale)` per `(model_hash, bone_idx)`:
    /// open mirrors, and sunvisors captured before any pose is submitted, so re-entering a previously modified vehicle never
    /// double-rotates or corrupts Reset.
    stock_bones: BTreeMap<(u32, i32), StockPose>,
    veh_ptr: u64,
    model_hash: u32,
    seat_role: SeatRole,
    engine_on: Option<bool>,
    engine_hold: f32,
    skel_ptr: usize,
    frag_inst: usize,
    bones: [BoneSlot; 5],
    visor_l_down: bool,
    visor_r_down: bool,
    visor_l_t: f32,
    visor_r_t: f32,
    last_tick: Option<Instant>,
    logged_first_apply: bool,
    /// The animation that folds this vehicle's mirrors, if it has one. We keep it open.
    fold: Option<usize>,
    logged_fold: bool,
}

impl MirrorState {
    const fn new() -> Self {
        Self {
            ini_path: None,
            saved: BTreeMap::new(),
            stock_bones: BTreeMap::new(),
            veh_ptr: 0,
            model_hash: 0,
            seat_role: SeatRole::Driver,
            engine_on: None,
            engine_hold: 0.0,
            skel_ptr: 0,
            frag_inst: 0,
            bones: [BoneSlot::EMPTY; 5],
            visor_l_down: false,
            visor_r_down: false,
            visor_l_t: 0.0,
            visor_r_t: 0.0,
            last_tick: None,
            logged_first_apply: false,
            fold: None,
            logged_fold: false,
        }
    }

    fn current_adjust(&self) -> MirrorAdjust {
        if self.model_hash == 0 {
            MirrorAdjust::default()
        } else {
            self.saved
                .get(&self.model_hash)
                .copied()
                .unwrap_or_default()
        }
    }

    fn save_ini(&self) {
        let Some(path) = self.ini_path.as_ref() else {
            return;
        };
        settings_file::update(path, Part::Mirrors, |old| mirrors_text(old, &self.saved));
    }

    fn load_ini(&mut self, path: PathBuf) {
        if let Ok(text) = settings_file::read_part(&path, Part::Mirrors) {
            self.saved = parse_ini(&text);
        }
        self.ini_path = Some(path);
    }
}

/// The `[mirrors]` section with every vehicle rewritten and all other lines kept.
fn mirrors_text(old: &str, saved: &BTreeMap<u32, MirrorAdjust>) -> String {
    let mut out = String::new();
    for line in old.lines() {
        if !line.trim().is_empty() && parse_ini(line).is_empty() {
            out.push_str(line);
            out.push('\n');
        }
    }
    for (&hash, adj) in saved {
        if adj.is_default_all() {
            continue;
        }
        let mut angles = vec![
            adj.left_yaw_deg,
            adj.left_pitch_deg,
            adj.right_yaw_deg,
            adj.right_pitch_deg,
            adj.rear_yaw_deg,
            adj.rear_pitch_deg,
        ];
        if adj.visor_angle_deg != DEFAULT_VISOR_ANGLE_DEG {
            angles.push(adj.visor_angle_deg);
        }
        let angles: Vec<String> = angles
            .into_iter()
            .map(|v| settings_file::num(v, 1))
            .collect();
        out.push_str(&format!("0x{hash:08X} = {}\n", angles.join(",")));
    }
    out
}

/// The shortest text with the same saved vehicles. Comments stay with `notes`.
pub fn condense(text: &str, notes: bool) -> String {
    mirrors_text(if notes { text } else { "" }, &parse_ini(text))
}

fn parse_ini(text: &str) -> BTreeMap<u32, MirrorAdjust> {
    let mut map = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let ks = k.trim();
        let hex = ks
            .strip_prefix("0x")
            .or_else(|| ks.strip_prefix("0X"))
            .unwrap_or(ks);
        let Ok(hash) = u32::from_str_radix(hex, 16) else {
            continue;
        };
        if hash == 0 {
            continue;
        }
        let nums: Vec<f32> = v
            .split(',')
            .filter_map(|p| p.trim().parse::<f32>().ok())
            .filter(|f| f.is_finite())
            .collect();
        if nums.len() >= 6 {
            let adj = MirrorAdjust {
                left_yaw_deg: nums[0].clamp(-35.0, 35.0),
                left_pitch_deg: nums[1].clamp(-25.0, 25.0),
                right_yaw_deg: nums[2].clamp(-35.0, 35.0),
                right_pitch_deg: nums[3].clamp(-25.0, 25.0),
                rear_yaw_deg: nums[4].clamp(-35.0, 35.0),
                rear_pitch_deg: nums[5].clamp(-25.0, 25.0),
                visor_angle_deg: nums
                    .get(6)
                    .copied()
                    .unwrap_or(DEFAULT_VISOR_ANGLE_DEG)
                    .clamp(-MAX_VISOR_ANGLE_DEG, MAX_VISOR_ANGLE_DEG),
            };
            map.insert(hash, adj);
        }
    }
    map
}

static READY: AtomicBool = AtomicBool::new(false);
static SEAT_COMP_OK: AtomicBool = AtomicBool::new(false);
static WINDOW_STATE_OK: AtomicBool = AtomicBool::new(false);
static FOLD_OK: AtomicBool = AtomicBool::new(false);
static REST_POSE_OK: AtomicBool = AtomicBool::new(false);
static IN_VEHICLE: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<MirrorState> = Mutex::new(MirrorState::new());

/// Lock-free check for whether the player is currently tracked inside a vehicle.
pub fn in_vehicle() -> bool {
    IN_VEHICLE.load(Ordering::Relaxed)
}

/// Validates the retail `1.0.2.1` `crSkeleton` / `SubmitBonePose` prologues and loads the saved mirrors.
pub fn install(base: usize, _inst: &mut Install, ini_path: PathBuf) -> bool {
    {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        st.load_ini(ini_path);
    }
    if base == 0 {
        return false;
    }
    let checks = [
        (RVA_GET_SKELETON, PROLOGUE_GET_SKELETON),
        (RVA_ECS_LOOKUP, PROLOGUE_ECS_LOOKUP),
        (RVA_SUBMIT_BONE_POSE, PROLOGUE_SUBMIT_BONE_POSE),
        (RVA_GET_BONE_IDX, PROLOGUE_GET_BONE_IDX),
    ];
    let ok = checks
        .iter()
        .all(|&(rva, expected)| crate::read_mem::<[u8; 8]>(base + rva) == Some(expected));
    if ok {
        BASE.store(base, Ordering::Release);
        let seat_ok = crate::read_mem::<[u8; 8]>(base + RVA_SEAT_COMP) == Some(PROLOGUE_SEAT_COMP);
        SEAT_COMP_OK.store(seat_ok, Ordering::Release);
        let win_state_ok = crate::read_mem::<[u8; 8]>(base + RVA_WINDOW_COMP)
            == Some(PROLOGUE_WINDOW_COMP)
            && crate::read_mem::<[u8; 8]>(base + RVA_WINDOW_PART_ANIM_IDX)
                == Some(PROLOGUE_WINDOW_PART_ANIM_IDX)
            && crate::read_mem::<[u8; 8]>(base + RVA_WINDOW_ANIM_OBJ)
                == Some(PROLOGUE_WINDOW_ANIM_OBJ);
        WINDOW_STATE_OK.store(win_state_ok, Ordering::Release);
        let fold_ok = [
            (RVA_PART_ANIMS, PROLOGUE_PART_ANIMS),
            (RVA_SET_PART_ANIM, PROLOGUE_SET_PART_ANIM),
        ]
        .iter()
        .all(|&(rva, expected)| crate::read_mem::<[u8; 8]>(base + rva) == Some(expected));
        FOLD_OK.store(fold_ok, Ordering::Release);
        let rest_ok = crate::read_mem::<[u8; 8]>(base + RVA_BONE_DATA) == Some(PROLOGUE_BONE_DATA);
        REST_POSE_OK.store(rest_ok, Ordering::Release);
        READY.store(true, Ordering::Release);
        crate::log(&format!(
            "mirrors: crSkeleton mirror/sunvisor control ready (seat_detect={seat_ok} window_state={win_state_ok} win_state={win_state_ok} fold={fold_ok} rest_pose={rest_ok})"
        ));
    } else {
        crate::log("mirrors: crSkeleton prologue mismatch (disabled)");
    }
    ok
}

/// Forces all active mirror/visor bones to flush on the next ticks (e.g. after vehicle repair).
pub fn mark_dirty() {
    if let Ok(mut st) = STATE.try_lock() {
        for bs in &mut st.bones {
            if bs.applied {
                bs.reset_frames = bs.reset_frames.max(4);
            }
        }
    }
}

pub fn toggle_driver_visor() -> bool {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if st.veh_ptr == 0 {
        return false;
    }
    st.visor_l_down = !st.visor_l_down;
    let down = st.visor_l_down;
    crate::log(&format!(
        "mirrors: driver sunvisor {}",
        if down { "DOWN" } else { "UP" }
    ));
    down
}

pub fn toggle_passenger_visor() -> bool {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if st.veh_ptr == 0 {
        return false;
    }
    st.visor_r_down = !st.visor_r_down;
    let down = st.visor_r_down;
    crate::log(&format!(
        "mirrors: passenger sunvisor {}",
        if down { "DOWN" } else { "UP" }
    ));
    down
}

/// Flips the sunvisor for the seat the player is currently sitting in:
/// front passenger -> `sunvisor_r`, driver (or fallback) -> `sunvisor_l`.
pub fn toggle_seat_visor() -> bool {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if st.veh_ptr == 0 {
        return false;
    }
    let use_passenger = st.seat_role == SeatRole::FrontPassenger
        && st.bones[BoneKind::VisorR as usize].bone_idx >= 0
        && st.bones[BoneKind::VisorR as usize].slot >= 0;
    if use_passenger {
        st.visor_r_down = !st.visor_r_down;
        let down = st.visor_r_down;
        crate::log(&format!(
            "mirrors: passenger sunvisor (seat) {}",
            if down { "DOWN" } else { "UP" }
        ));
        down
    } else {
        st.visor_l_down = !st.visor_l_down;
        let down = st.visor_l_down;
        crate::log(&format!(
            "mirrors: driver sunvisor (seat) {}",
            if down { "DOWN" } else { "UP" }
        ));
        down
    }
}

/// Continuously nudges a single mirror's yaw/pitch in memory (no disk write per frame).
pub fn nudge_mirror(kind: BoneKind, dyaw: f32, dpitch: f32) {
    if !dyaw.is_finite() || !dpitch.is_finite() {
        return;
    }
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let hash = st.model_hash;
    // Aiming a folded mirror would save angles that are wrong once it opens.
    if hash == 0 || st.bones[kind as usize].track.away {
        return;
    }
    let mut adj = st.current_adjust();
    match kind {
        BoneKind::MirrorL => {
            adj.left_yaw_deg = (adj.left_yaw_deg + dyaw).clamp(-35.0, 35.0);
            adj.left_pitch_deg = (adj.left_pitch_deg + dpitch).clamp(-25.0, 25.0);
        }
        BoneKind::MirrorR => {
            adj.right_yaw_deg = (adj.right_yaw_deg + dyaw).clamp(-35.0, 35.0);
            adj.right_pitch_deg = (adj.right_pitch_deg + dpitch).clamp(-25.0, 25.0);
        }
        BoneKind::MirrorC => {
            adj.rear_yaw_deg = (adj.rear_yaw_deg + dyaw).clamp(-35.0, 35.0);
            adj.rear_pitch_deg = (adj.rear_pitch_deg + dpitch).clamp(-25.0, 25.0);
        }
        BoneKind::VisorL | BoneKind::VisorR => return,
    }
    if adj.is_default_all() {
        st.saved.remove(&hash);
    } else {
        st.saved.insert(hash, adj);
    }
}

pub fn reset_single_mirror(kind: BoneKind) {
    update_current(|m| match kind {
        BoneKind::MirrorL => {
            m.left_yaw_deg = 0.0;
            m.left_pitch_deg = 0.0;
        }
        BoneKind::MirrorR => {
            m.right_yaw_deg = 0.0;
            m.right_pitch_deg = 0.0;
        }
        BoneKind::MirrorC => {
            m.rear_yaw_deg = 0.0;
            m.rear_pitch_deg = 0.0;
        }
        BoneKind::VisorL | BoneKind::VisorR => {}
    });
}

pub fn save_now() {
    let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    st.save_ini();
}

pub fn update_current(f: impl FnOnce(&mut MirrorAdjust)) {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let hash = st.model_hash;
    if hash == 0 {
        return;
    }
    let mut adj = st.current_adjust();
    f(&mut adj);
    if adj.is_default_all() {
        st.saved.remove(&hash);
    } else {
        st.saved.insert(hash, adj);
    }
    st.save_ini();
}

pub fn reset_current() {
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    let hash = st.model_hash;
    if hash == 0 {
        return;
    }
    st.saved.remove(&hash);
    st.visor_l_down = false;
    st.visor_r_down = false;
    st.save_ini();
}

pub fn live_status() -> Option<LiveStatus> {
    let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if st.veh_ptr == 0 || st.model_hash == 0 {
        return None;
    }
    let mut statuses = [BoneStatus::Missing; 5];
    for (i, b) in st.bones.iter().enumerate() {
        statuses[i] = if b.bone_idx < 0 {
            BoneStatus::Missing
        } else if b.slot < 0 {
            BoneStatus::Static
        } else {
            BoneStatus::Active
        };
    }
    Some(LiveStatus {
        model_hash: st.model_hash,
        seat_role: st.seat_role,
        bones: statuses,
        visor_l_down: st.visor_l_down,
        visor_r_down: st.visor_r_down,
        adjust: st.current_adjust(),
        has_saved: st.saved.contains_key(&st.model_hash),
        folded: std::array::from_fn(|i| st.bones[i].track.away),
    })
}

pub fn clear_vehicle() {
    IN_VEHICLE.store(false, Ordering::Release);
    let Ok(mut st) = STATE.try_lock() else { return };
    if st.veh_ptr != 0 {
        st.veh_ptr = 0;
        st.model_hash = 0;
        st.seat_role = SeatRole::Driver;
        st.skel_ptr = 0;
        st.frag_inst = 0;
        st.bones = [BoneSlot::EMPTY; 5];
        st.visor_l_down = false;
        st.visor_r_down = false;
        st.visor_l_t = 0.0;
        st.visor_r_t = 0.0;
        st.last_tick = None;
        st.logged_first_apply = false;
        st.fold = None;
        st.logged_fold = false;
    }
}

/// Applies current mirror angles and animated sunvisor flip to the player's vehicle skeleton.
/// Must be called on the main game thread while `veh_ptr` is a valid `CVehicle*`.
pub unsafe fn tick_vehicle(base: usize, veh_ptr: u64, model_hash: u32, engine_on: bool) {
    if !READY.load(Ordering::Acquire) || veh_ptr < 0x10000 || model_hash == 0 {
        return;
    }
    let title_base = if base != 0 {
        base
    } else {
        BASE.load(Ordering::Acquire)
    };
    if title_base == 0 {
        return;
    }

    let get_skel: extern "win64" fn(usize) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_GET_SKELETON) };
    let skel = get_skel(veh_ptr as usize);
    if skel < 0x10000 {
        return;
    }

    let Some(buf) = crate::read_mem::<usize>(skel + SKEL_OFF_BUF) else {
        return;
    };
    let Some(total_bones) = crate::read_mem::<i32>(skel + SKEL_OFF_TOTAL_BONES) else {
        return;
    };
    let Some(active_slots) = crate::read_mem::<i32>(skel + SKEL_OFF_ACTIVE_SLOTS) else {
        return;
    };
    if buf < 0x10000
        || total_bones <= 0
        || total_bones > MAX_BONES
        || active_slots <= 0
        || active_slots > MAX_BONES
    {
        return;
    }

    let frag_inst = unsafe { lookup_frag_inst(title_base, veh_ptr) };
    if frag_inst == 0 {
        return;
    }

    let Ok(mut st) = STATE.try_lock() else { return };
    let now = Instant::now();
    let dt = st
        .last_tick
        .map(|prev| {
            now.saturating_duration_since(prev)
                .as_secs_f32()
                .clamp(0.0, 0.1)
        })
        .unwrap_or(0.016);
    st.last_tick = Some(now);

    let remap_base = buf + (active_slots as usize) * (TRANSFORM_STRIDE * 2) + 0x30;

    if st.veh_ptr != veh_ptr {
        st.logged_fold = false;
    }
    st.fold = unsafe { find_fold_anim(title_base, veh_ptr) };

    // Refresh bone lookup whenever vehicle or skeleton pointer changes.
    if st.veh_ptr != veh_ptr || st.skel_ptr != skel {
        IN_VEHICLE.store(true, Ordering::Release);
        st.veh_ptr = veh_ptr;
        st.model_hash = model_hash;
        st.skel_ptr = skel;
        st.frag_inst = frag_inst;
        st.engine_on = None;
        st.engine_hold = 0.0;
        st.bones = [BoneSlot::EMPTY; 5];
        st.visor_l_down = false;
        st.visor_r_down = false;
        st.visor_l_t = 0.0;
        st.visor_r_t = 0.0;
        st.logged_first_apply = false;

        let get_bone_idx: extern "win64" fn(usize, u32, *mut i32) -> u8 =
            unsafe { std::mem::transmute(title_base + RVA_GET_BONE_IDX) };
        let mut summary = format!(
            "mirrors: veh=0x{model_hash:08X} skel={skel:#x} frag={frag_inst:#x} M={total_bones} N={active_slots}"
        );
        for (kind, name, hash) in ALL_BONES {
            let mut idx: i32 = -1;
            let found = get_bone_idx(skel, hash, &mut idx) != 0;
            if found && idx >= 0 && idx < total_bones {
                let slot = crate::read_mem::<i16>(remap_base + (idx as usize) * 2).unwrap_or(-1);
                let mut bs = BoneSlot {
                    bone_idx: idx,
                    slot,
                    base_q: [0.0, 0.0, 0.0, 1.0],
                    base_obj_q: [0.0, 0.0, 0.0, 1.0],
                    parent_obj_q: [0.0, 0.0, 0.0, 1.0],
                    base_pos: [0.0, 0.0, 0.0],
                    ..BoneSlot::EMPTY
                };
                if slot >= 0 && (slot as i32) < active_slots {
                    let local_ptr = buf + (slot as usize) * TRANSFORM_STRIDE;
                    let live_q = crate::read_mem::<[f32; 4]>(local_ptr);
                    let live_pos = crate::read_mem::<[f32; 3]>(local_ptr + 0x10);
                    let live_scale = crate::read_mem::<[f32; 4]>(local_ptr + 0x20);
                    if let (Some(q), Some(p), Some(sc)) = (live_q, live_pos, live_scale) {
                        let (base_q, base_pos, base_scale) = if (kind as usize) < 3 {
                            let open =
                                st.stock_bones.get(&(model_hash, idx)).copied().or_else(|| {
                                    let rest = unsafe { rest_pose(title_base, skel, idx, sc[3]) }?;
                                    // A tuning part may sit elsewhere than the stock one. Only a
                                    // mirror that may be folded now needs the model's place too.
                                    Some(if st.fold.is_some() {
                                        rest
                                    } else {
                                        (rest.0, p, sc)
                                    })
                                });
                            bs.known = open.is_some();
                            open.unwrap_or((quat_normalize(q), p, sc))
                        } else {
                            resolve_stock_pose(&mut st.stock_bones, model_hash, idx, q, p, sc)
                        };
                        bs.base_q = base_q;
                        bs.base_pos = base_pos;
                        bs.base_scale = base_scale;
                    } else {
                        if let Some(q) = live_q {
                            bs.base_q = quat_normalize(q);
                        }
                        if let Some(p) = live_pos {
                            bs.base_pos = p;
                        }
                        if let Some(sc) = live_scale {
                            bs.base_scale = sc;
                        }
                    }
                    // Array 1 (vehicle object-space TransformV[N+1], root at +0x00, slot 0 at +0x30).
                    let obj_ptr = buf
                        + (active_slots as usize) * TRANSFORM_STRIDE
                        + 0x30
                        + (slot as usize) * TRANSFORM_STRIDE;
                    if let (Some(cur_lq), Some(oq)) = (live_q, crate::read_mem::<[f32; 4]>(obj_ptr))
                    {
                        let (parent_q, base_obj_q) =
                            live_parent_and_base_obj(cur_lq, oq, bs.base_q);
                        bs.parent_obj_q = parent_q;
                        bs.base_obj_q = base_obj_q;
                    } else {
                        bs.base_obj_q = bs.base_q;
                        bs.parent_obj_q = [0.0, 0.0, 0.0, 1.0];
                    }
                }
                st.bones[kind as usize] = bs;
                summary.push_str(&format!(" {name}={idx}/{slot}"));
            } else {
                summary.push_str(&format!(" {name}=-"));
            }
        }
        crate::log(&summary);
    } else if st.frag_inst != frag_inst {
        st.frag_inst = frag_inst;
    }

    let seat_role = unsafe { detect_seat_role(title_base, veh_ptr) };
    st.seat_role = seat_role;

    if st
        .engine_on
        .replace(engine_on)
        .is_some_and(|was| was != engine_on)
    {
        st.engine_hold = ENGINE_HOLD_SECS;
    }
    st.engine_hold = (st.engine_hold - dt).max(0.0);

    // Advance smooth sunvisor flip animation.
    let step = dt / VISOR_ANIM_SECS;
    st.visor_l_t = if st.visor_l_down {
        (st.visor_l_t + step).min(1.0)
    } else {
        (st.visor_l_t - step).max(0.0)
    };
    st.visor_r_t = if st.visor_r_down {
        (st.visor_r_t + step).min(1.0)
    } else {
        (st.visor_r_t - step).max(0.0)
    };

    unsafe { apply_bones(&mut st, skel, frag_inst, title_base, dt) };
}

static HAZARDS_REQ: AtomicBool = AtomicBool::new(false);
static WINDOWS_REQ: AtomicBool = AtomicBool::new(false);
/// `-1` = this vehicle has none (or no vehicle), else 0 / 1. Refreshed while the menu is open.
static HAZARDS_ON: AtomicI8 = AtomicI8::new(-1);
static WINDOWS_DOWN: AtomicI8 = AtomicI8::new(-1);

pub fn request_hazards() {
    HAZARDS_REQ.store(true, Ordering::Relaxed);
}

pub fn request_windows() {
    WINDOWS_REQ.store(true, Ordering::Relaxed);
}

fn known(v: &AtomicI8) -> Option<bool> {
    match v.load(Ordering::Relaxed) {
        -1 => None,
        on => Some(on != 0),
    }
}

pub fn hazards_on() -> Option<bool> {
    known(&HAZARDS_ON)
}

pub fn windows_down() -> Option<bool> {
    known(&WINDOWS_DOWN)
}

/// Runs hazard and window presses on the game thread. `veh` is the player's `(ptr, handle)`.
pub unsafe fn tick_controls(base: usize, veh: Option<(u64, u32)>) {
    let hazards = HAZARDS_REQ.swap(false, Ordering::Relaxed);
    let windows = WINDOWS_REQ.swap(false, Ordering::Relaxed);
    let Some((ptr, handle)) = veh else {
        HAZARDS_ON.store(-1, Ordering::Relaxed);
        WINDOWS_DOWN.store(-1, Ordering::Relaxed);
        return;
    };
    let menu = crate::overlay_menu::is_open();
    if hazards || menu {
        let mut on = unsafe { crate::drivecam::veh_controls::hazards_on(base, handle) };
        if hazards && let Some(was) = on {
            unsafe { crate::drivecam::veh_controls::set_hazards(base, handle, !was) };
            crate::log(&format!("hazards: {}", if was { "OFF" } else { "ON" }));
            on = Some(!was);
        }
        HAZARDS_ON.store(on.map_or(-1, i8::from), Ordering::Relaxed);
    }
    if windows || menu {
        let rolling = unsafe { rolling_windows(base, ptr, handle) };
        let mut down = all_down(rolling, |idx| unsafe {
            is_window_already_down(base, ptr, idx)
        });
        if windows && let Some(was) = down {
            let roll_all: extern "win64" fn(usize, u8, u8) =
                unsafe { std::mem::transmute(base + RVA_ROLL_ALL_WINDOWS) };
            roll_all(ptr as usize, u8::from(was), 0);
            crate::log(&format!("windows: {}", if was { "UP" } else { "DOWN" }));
            down = Some(!was);
        }
        WINDOWS_DOWN.store(down.map_or(-1, i8::from), Ordering::Relaxed);
    }
}

/// `None` without roll-down windows. One closed window is enough for `false`, so the next press
/// opens the rest instead of closing the open ones.
fn all_down(rolling: [bool; 4], is_down: impl Fn(i32) -> bool) -> Option<bool> {
    rolling.contains(&true).then(|| {
        (0..4)
            .zip(rolling)
            .all(|(idx, rolls)| !rolls || is_down(idx))
    })
}

/// Which side windows (FL, FR, RL, RR) the game's roll-all call moves on this vehicle. Walks the
/// same list it does, since rear glass on many cars does not open.
unsafe fn rolling_windows(base: usize, veh_ptr: u64, veh_handle: u32) -> [bool; 4] {
    let mut rolling = [false; 4];
    let ok = |rva: usize, pro: [u8; 8]| crate::read_mem::<[u8; 8]>(base + rva) == Some(pro);
    if !WINDOW_STATE_OK.load(Ordering::Relaxed)
        || !ok(RVA_ROLL_ALL_WINDOWS, PROLOGUE_ROLL_ALL_WINDOWS)
        || !ok(RVA_VEHICLE_COMP, PROLOGUE_VEHICLE_COMP)
        || !ok(RVA_HAS_WINDOW, PROLOGUE_HAS_WINDOW)
        || !ok(RVA_WINDOW_DEF, PROLOGUE_WINDOW_DEF)
    {
        return rolling;
    }
    let find: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(base + RVA_WINDOW_COMP) };
    let vehicle_comp: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(base + RVA_VEHICLE_COMP) };
    let has_window: extern "win64" fn(usize, i32) -> u8 =
        unsafe { std::mem::transmute(base + RVA_HAS_WINDOW) };
    let window_def: extern "win64" fn(usize, u32, i32) -> usize =
        unsafe { std::mem::transmute(base + RVA_WINDOW_DEF) };

    let count = crate::read_mem::<usize>(veh_ptr as usize + 0x20)
        .and_then(|p| crate::read_mem::<usize>(p + 0xf8))
        .and_then(|p| crate::read_mem::<u8>(p + 0x844))
        .unwrap_or(0);
    if count == 0 || find(veh_handle) < 0x10000 {
        return rolling;
    }
    let comp = vehicle_comp(veh_handle);
    if comp < 0x10000 {
        return rolling;
    }
    let (Some(list), Some(layout)) = (
        crate::read_mem::<usize>(comp + 0x8),
        crate::read_mem::<u32>(comp + 0xf40),
    ) else {
        return rolling;
    };
    if list < 0x10000 {
        return rolling;
    }
    for i in 0..i32::from(count) {
        if has_window(list, i) == 0 {
            continue;
        }
        let def = window_def(list, layout, i);
        if def >= 0x10000
            && let Some(side) = crate::read_mem::<u32>(def + 0x20)
            && let Some(slot) = rolling.get_mut(side as usize)
        {
            *slot = true;
        }
    }
    rolling
}

/// Returns `true` if side window `window_idx` (FL, FR, RL, RR) is rolled down or opening, or the
/// vehicle has no window component (a motorcycle or boat).
unsafe fn is_window_already_down(title_base: usize, veh_ptr: u64, window_idx: i32) -> bool {
    if !WINDOW_STATE_OK.load(Ordering::Relaxed) || !(0..=3).contains(&window_idx) {
        return false;
    }
    let Some(veh_handle) = crate::read_mem::<u32>((veh_ptr as usize) + 0x9c) else {
        return true;
    };
    let lookup_win: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_WINDOW_COMP) };
    let win_comp = lookup_win(veh_handle);
    if win_comp < 0x10000 {
        return true;
    }
    let part_id = 83 + window_idx; // 0x53..=0x56 = FL, FR, RL, RR
    let uses_anim = crate::read_mem::<u8>(win_comp + 0x52a - (part_id as usize)).unwrap_or(0) != 0;
    if uses_anim {
        let part_to_anim: extern "win64" fn(i32) -> i32 =
            unsafe { std::mem::transmute(title_base + RVA_WINDOW_PART_ANIM_IDX) };
        let anim_idx = part_to_anim(part_id);
        let get_anim_obj: extern "win64" fn(u32, i32) -> usize =
            unsafe { std::mem::transmute(title_base + RVA_WINDOW_ANIM_OBJ) };
        let anim_obj = get_anim_obj(veh_handle, anim_idx);
        if anim_obj < 0x10000 {
            return true;
        }
        let target = crate::read_mem::<f32>(anim_obj + 0xf4).unwrap_or(0.0);
        let current = crate::read_mem::<f32>(anim_obj + 0xfc).unwrap_or(0.0);
        target > 0.05 || current > 0.05
    } else {
        let down_flag =
            crate::read_mem::<u8>(win_comp + 0x4c0 + (0x5e - (part_id as usize))).unwrap_or(0);
        down_flag != 0
    }
}

unsafe fn detect_seat_role(title_base: usize, veh_ptr: u64) -> SeatRole {
    if !SEAT_COMP_OK.load(Ordering::Relaxed) || title_base == 0 || veh_ptr < 0x10000 {
        return SeatRole::Driver;
    }
    let Some(player) = crate::read_mem::<u64>(title_base + RVA_LOCAL_PLAYER) else {
        return SeatRole::Driver;
    };
    if player < 0x10000 {
        return SeatRole::Driver;
    }
    let Some(player_handle) = crate::read_mem::<u32>((player as usize) + 0x9c) else {
        return SeatRole::Driver;
    };
    let Some(veh_handle) = crate::read_mem::<u32>((veh_ptr as usize) + 0x9c) else {
        return SeatRole::Driver;
    };
    let lookup_seat: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_SEAT_COMP) };
    let seat_comp = lookup_seat(veh_handle);
    if seat_comp < 0x10000 {
        return SeatRole::Driver;
    }
    let p_idx = player_handle & 0x1ffff;
    let seat0 = crate::read_mem::<u32>(seat_comp + 0x84).unwrap_or(0x1ffff);
    if (seat0 & 0x1ffff) == p_idx {
        return SeatRole::Driver;
    }
    let seat1 = crate::read_mem::<u32>(seat_comp + 0x88).unwrap_or(0x1ffff);
    if (seat1 & 0x1ffff) == p_idx {
        return SeatRole::FrontPassenger;
    }
    SeatRole::Other
}

unsafe fn lookup_frag_inst(title_base: usize, veh_ptr: u64) -> usize {
    let Some(ecs_id) = crate::read_mem::<u32>((veh_ptr as usize) + 0x9c) else {
        return 0;
    };
    let ecs_lookup: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_ECS_LOOKUP) };
    let comp = ecs_lookup(ecs_id);
    if comp < 0x10000 {
        return 0;
    }
    let frag = crate::read_mem::<usize>(comp + 0x18).unwrap_or(0);
    if frag >= 0x10000 { frag } else { 0 }
}

/// The folding mirror animation in a vehicle's list of part animations.
fn fold_anim(list: usize, read: impl Fn(usize) -> Option<usize>) -> Option<usize> {
    let count = read(list + 0x170)? as u32 as usize;
    (0..count.min(MAX_PART_ANIMS))
        .filter_map(|i| read(list + 0x70 + i * 8))
        .find(|&anim| {
            anim >= 0x10000 && read(anim + 0xc).map(|v| v as u32) == Some(MIRROR_FOLD_ANIM)
        })
}

unsafe fn find_fold_anim(title_base: usize, veh_ptr: u64) -> Option<usize> {
    if !FOLD_OK.load(Ordering::Relaxed) {
        return None;
    }
    let ecs_id = crate::read_mem::<u32>((veh_ptr as usize) + 0x9c)?;
    let part_anims: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_PART_ANIMS) };
    let list = part_anims(ecs_id);
    if list < 0x10000 {
        return None;
    }
    let anim = fold_anim(list, crate::read_mem::<usize>)?;
    let is_kind = crate::read_mem::<usize>(crate::read_mem::<usize>(anim)? + 0x40)?;
    if is_kind < 0x10000 {
        return None;
    }
    let is_kind: extern "win64" fn(usize, u32) -> u8 = unsafe { std::mem::transmute(is_kind) };
    (is_kind(anim, PART_ANIM_KIND) != 0).then_some(anim)
}

/// Opens folding mirrors in `EASE_SECS`, along with our own turn to the saved angles. If they do
/// not look folded, the game's animation is skipped, because it would start by folding them.
unsafe fn open_mirrors(title_base: usize, anim: usize, look_folded: bool, logged: &mut bool) {
    const SPEED: f32 = 1.0 / EASE_SECS;
    let (Some(target), Some(now), Some(speed)) = (
        crate::read_mem::<f32>(anim + 0xf4),
        crate::read_mem::<f32>(anim + 0xfc),
        crate::read_mem::<f32>(anim + 0x100),
    ) else {
        return;
    };
    // Already open, or on the way there because we asked.
    if target == 0.0 && (now == 0.0 || speed == 0.0 || speed == SPEED) {
        return;
    }
    if !std::mem::replace(logged, true) {
        crate::log(&format!(
            "mirrors: opening folding mirrors (were at {now:.2}, going to {target:.2}, look folded={look_folded})"
        ));
    }
    let set: extern "win64" fn(usize, f32, f32) =
        unsafe { std::mem::transmute(title_base + RVA_SET_PART_ANIM) };
    set(anim, 0.0, if look_folded { SPEED } else { 0.0 });
}

/// The pose a bone has in the model itself, which is a mirror's open position.
unsafe fn rest_pose(
    title_base: usize,
    skel: usize,
    bone_idx: i32,
    scale_w: f32,
) -> Option<StockPose> {
    if !REST_POSE_OK.load(Ordering::Relaxed) {
        return None;
    }
    let bone_data: extern "win64" fn(usize, i32, *mut i32) -> usize =
        unsafe { std::mem::transmute(title_base + RVA_BONE_DATA) };
    let mut next = 0;
    let bone = bone_data(skel, bone_idx, &mut next);
    if bone < 0x10000 {
        return None;
    }
    let [x, y, z] = crate::read_mem::<[f32; 3]>(bone + 0x20)?;
    checked_pose(
        crate::read_mem::<[f32; 4]>(bone)?,
        crate::read_mem::<[f32; 3]>(bone + 0x10)?,
        [x, y, z, scale_w],
    )
}

/// `None` for anything that cannot be a bone's pose.
fn checked_pose(q: [f32; 4], pos: [f32; 3], scale: [f32; 4]) -> Option<StockPose> {
    let len_sq: f32 = q.iter().map(|v| v * v).sum();
    let ok = (len_sq - 1.0).abs() < 0.01
        && pos.iter().all(|v| v.abs() < 100.0)
        && scale[..3].iter().all(|v| (0.01..100.0).contains(v));
    ok.then(|| (quat_normalize(q), pos, scale))
}

unsafe fn apply_bones(
    st: &mut MirrorState,
    skel: usize,
    frag_inst: usize,
    title_base: usize,
    dt: f32,
) {
    let Some(buf) = crate::read_mem::<usize>(skel + SKEL_OFF_BUF) else {
        return;
    };
    let Some(total_bones) = crate::read_mem::<i32>(skel + SKEL_OFF_TOTAL_BONES) else {
        return;
    };
    let Some(active_slots) = crate::read_mem::<i32>(skel + SKEL_OFF_ACTIVE_SLOTS) else {
        return;
    };
    if buf < 0x10000
        || total_bones <= 0
        || total_bones > MAX_BONES
        || active_slots <= 0
        || active_slots > MAX_BONES
    {
        return;
    }

    let remap_base = buf + (active_slots as usize) * (TRANSFORM_STRIDE * 2) + 0x30;
    let adj = st.current_adjust();
    let targets: [(f32, f32); 5] = [
        (adj.left_yaw_deg, adj.left_pitch_deg),
        (adj.right_yaw_deg, adj.right_pitch_deg),
        (adj.rear_yaw_deg, adj.rear_pitch_deg),
        (0.0, smooth(st.visor_l_t) * adj.visor_angle_deg),
        (0.0, smooth(st.visor_r_t) * adj.visor_angle_deg),
    ];

    let mut log_first: Option<String> = None;
    let mut pose_batch = [BonePoseEntry {
        quat: [0.0, 0.0, 0.0, 1.0],
        pos: [0.0; 3],
        packed: 0,
        scale: [1.0; 4],
    }; 5];
    let mut batch_len: usize = 0;
    // How far each side mirror is from where it should be.
    let mut off_deg = [0.0f32; 2];

    for i in 0..5 {
        let bs = &mut st.bones[i];
        if bs.bone_idx < 0 || bs.slot < 0 || (bs.slot as i32) >= active_slots {
            continue;
        }
        let cur_slot =
            crate::read_mem::<i16>(remap_base + (bs.bone_idx as usize) * 2).unwrap_or(-1);
        if cur_slot != bs.slot {
            bs.slot = cur_slot;
            bs.reset_frames = 0;
            bs.applied = false;
            continue;
        }
        let mut live_mirror = NO_TURN;
        if i < 3 {
            let local_ptr = buf + (bs.slot as usize) * TRANSFORM_STRIDE;
            let (Some(q), Some(pos), Some(scale)) = (
                crate::read_mem::<[f32; 4]>(local_ptr),
                crate::read_mem::<[f32; 3]>(local_ptr + 0x10),
                crate::read_mem::<[f32; 4]>(local_ptr + 0x20),
            ) else {
                continue;
            };
            let live = quat_normalize(q);
            let engine_on = st.engine_on == Some(true);
            let was_away = bs.track.away;
            let open = bs.known.then_some(bs.base_q);
            let step = if st.fold.is_some() && bs.known {
                MirrorStep::Turn
            } else {
                bs.track
                    .step(live, open, engine_on, st.engine_hold > 0.0, dt)
            };
            let name = ALL_BONES[i].1;
            if bs.track.away && !was_away {
                crate::log(&format!(
                    "mirrors: {name} folded or moved by the game ({:.1} deg from zero, engine on={engine_on})",
                    angle_deg(NO_TURN, live)
                ));
            }
            match step {
                MirrorStep::Wait => continue,
                MirrorStep::Turn => {}
                MirrorStep::Learn => {
                    (bs.base_q, bs.base_pos, bs.base_scale) = (live, pos, scale);
                    bs.known = true;
                    st.stock_bones
                        .insert((st.model_hash, bs.bone_idx), (live, pos, scale));
                    crate::log(&format!(
                        "mirrors: {name} open position is {:.1} deg from zero (engine on={engine_on})",
                        angle_deg(NO_TURN, live)
                    ));
                }
            }
            live_mirror = live;
            if let Some(off) = off_deg.get_mut(i) {
                *off = angle_deg(bs.base_q, live);
            }
        }
        let (yaw_deg, pitch_deg) = targets[i];
        let nonzero = yaw_deg.abs() > 1e-3 || pitch_deg.abs() > 1e-3;
        if !nonzero && !bs.applied && bs.reset_frames == 0 {
            continue;
        }

        let q_new = if nonzero {
            if i < 3 {
                // Mirrors: derive the parent bone's live object-space orientation each tick from
                // Array 0 (current local quat) and Array 1 (current object-space quat) so opening
                // and closing `door_dside_f` never corrupts pitch into roll.
                let local_ptr = buf + (bs.slot as usize) * TRANSFORM_STRIDE;
                let obj_ptr = buf
                    + (active_slots as usize) * TRANSFORM_STRIDE
                    + 0x30
                    + (bs.slot as usize) * TRANSFORM_STRIDE;
                let (cur_parent_obj_q, cur_base_obj_q) = if let (Some(cur_lq), Some(cur_oq)) = (
                    crate::read_mem::<[f32; 4]>(local_ptr),
                    crate::read_mem::<[f32; 4]>(obj_ptr),
                ) {
                    live_parent_and_base_obj(cur_lq, cur_oq, bs.base_q)
                } else {
                    (bs.parent_obj_q, bs.base_obj_q)
                };
                let target = mirror_local_quat(
                    cur_parent_obj_q,
                    cur_base_obj_q,
                    yaw_deg.to_radians(),
                    pitch_deg.to_radians(),
                );
                if let Some(off) = off_deg.get_mut(i) {
                    *off = off.min(angle_deg(target, live_mirror));
                }
                bs.track.glide(live_mirror, target, dt)
            } else {
                // Sunvisors: hinge around their bone-local X axis along the roof header.
                let q_delta = quat_axis_angle([1.0, 0.0, 0.0], pitch_deg.to_radians());
                quat_normalize(quat_mul(bs.base_q, q_delta))
            }
        } else {
            bs.base_q
        };

        if i < 3 {
            bs.track.sent(q_new);
        }

        // Submit every tick while non-default (and for 4 ticks when resetting back to default)
        // so all buffered skinning frames stay in sync and rearview never bounces or freezes.
        pose_batch[batch_len] = BonePoseEntry {
            quat: q_new,
            pos: bs.base_pos,
            packed: ((bs.bone_idx as u32) << 16) | 0x200,
            scale: bs.base_scale,
        };
        batch_len += 1;

        if nonzero && !st.logged_first_apply && log_first.is_none() {
            let name = ALL_BONES[i].1;
            log_first = Some(format!(
                "mirrors: first apply {name} idx={} slot={} frag={frag_inst:#x} base_q={:?} -> q_new={:?}",
                bs.bone_idx, bs.slot, bs.base_q, q_new
            ));
        }
        if nonzero {
            bs.applied = true;
            bs.reset_frames = 0;
        } else {
            if bs.applied {
                bs.reset_frames = 4;
                bs.applied = false;
            }
            bs.reset_frames = bs.reset_frames.saturating_sub(1);
        }
    }

    if batch_len > 0 {
        let submit: extern "win64" fn(usize, u32, *const BonePoseEntry, u32, u8) =
            unsafe { std::mem::transmute(title_base + RVA_SUBMIT_BONE_POSE) };
        submit(frag_inst, 1, pose_batch.as_ptr(), batch_len as u32, 0);
    }

    if let Some(anim) = st.fold {
        let look_folded = off_deg.iter().any(|&d| d > FOLDED_DEG);
        unsafe { open_mirrors(title_base, anim, look_folded, &mut st.logged_fold) };
    }

    if let Some(msg) = log_first {
        st.logged_first_apply = true;
        crate::log(&msg);
    }
}

fn quat_axis_angle(axis: [f32; 3], rad: f32) -> [f32; 4] {
    let half = 0.5 * rad;
    let (s, c) = half.sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn angle_deg(a: [f32; 4], b: [f32; 4]) -> f32 {
    let [x, y, z, w] = quat_mul(quat_conj(a), b);
    2.0 * (x * x + y * y + z * z).sqrt().atan2(w.abs()).to_degrees()
}

fn resolve_stock_pose(
    cache: &mut BTreeMap<(u32, i32), StockPose>,
    model_hash: u32,
    bone_idx: i32,
    live_q: [f32; 4],
    live_pos: [f32; 3],
    live_scale: [f32; 4],
) -> StockPose {
    *cache
        .entry((model_hash, bone_idx))
        .or_insert_with(|| (quat_normalize(live_q), live_pos, live_scale))
}

fn live_parent_and_base_obj(
    cur_local_q: [f32; 4],
    cur_obj_q: [f32; 4],
    stock_base_q: [f32; 4],
) -> ([f32; 4], [f32; 4]) {
    let lq = quat_normalize(cur_local_q);
    let oq = quat_normalize(cur_obj_q);
    let parent_obj_q = quat_normalize(quat_mul(oq, quat_conj(lq)));
    let base_obj_q = quat_normalize(quat_mul(parent_obj_q, stock_base_q));
    (parent_obj_q, base_obj_q)
}

fn mirror_local_quat(
    parent_obj_q: [f32; 4],
    base_obj_q: [f32; 4],
    yaw_rad: f32,
    pitch_rad: f32,
) -> [f32; 4] {
    let q_veh_delta = quat_mul(
        quat_axis_angle([0.0, 0.0, 1.0], yaw_rad),
        quat_axis_angle([1.0, 0.0, 0.0], pitch_rad),
    );
    let q_obj_new = quat_mul(q_veh_delta, base_obj_q);
    quat_normalize(quat_mul(quat_conj(parent_obj_q), q_obj_new))
}

fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-6 && len.is_finite() {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_mirrors_rewrites_vehicles_and_keeps_other_lines() {
        let entry = "0x0000ABCD = 1,2,3,4,5,6,7\n";
        let saved = parse_ini(entry);
        let first = mirrors_text("", &saved);
        assert_eq!(first, entry);
        assert_eq!(mirrors_text(&first, &saved), first);
        let old = "menu_key = F7\n0x0000ABCD = 9,9,9,9,9,9,9\n0x00000001 = 1,1,1,1,1,1,1\n\n";
        assert_eq!(mirrors_text(old, &saved), format!("menu_key = F7\n{entry}"));
    }

    #[test]
    fn all_windows_open_first_unless_every_one_is_open() {
        let four = [true; 4];
        let coupe = [true, true, false, false];
        assert_eq!(all_down([false; 4], |_| true), None);
        assert_eq!(all_down(four, |_| false), Some(false));
        for one in 0..4 {
            assert_eq!(all_down(four, |i| i == one), Some(false));
            assert_eq!(all_down(four, |i| i != one), Some(false));
        }
        assert_eq!(all_down(four, |_| true), Some(true));
        assert_eq!(all_down(coupe, |i| i == 0), Some(false));
        assert_eq!(all_down(coupe, |i| i < 2), Some(true));
    }

    #[test]
    fn quat_identity_and_inverse_compose_cleanly() {
        let q0 = quat_axis_angle([0.0, 0.0, 1.0], 0.35);
        let q_rot = quat_axis_angle([1.0, 0.0, 0.0], (-85.0f32).to_radians());
        let q_inv = quat_axis_angle([1.0, 0.0, 0.0], 85.0f32.to_radians());
        let round = quat_normalize(quat_mul(quat_mul(q0, q_rot), q_inv));
        for i in 0..4 {
            assert!((round[i] - q0[i]).abs() < 1e-5, "lane {i}");
        }
    }

    #[test]
    fn vehicle_space_mirror_eliminates_bone_pivot_roll() {
        // Simulate a mirror bone mounted on a 35-deg tilted A-pillar/door with a rolled local pivot.
        let parent_obj = quat_normalize(quat_mul(
            quat_axis_angle([0.0, 1.0, 0.0], 35.0f32.to_radians()),
            quat_axis_angle([1.0, 0.0, 0.0], -15.0f32.to_radians()),
        ));
        let base_local = quat_axis_angle([0.0, 0.0, 1.0], 22.0f32.to_radians());
        let base_obj = quat_normalize(quat_mul(parent_obj, base_local));

        let yaw = 18.0f32.to_radians();
        let pitch = -9.0f32.to_radians();
        let local_new = mirror_local_quat(parent_obj, base_obj, yaw, pitch);
        let obj_new = quat_normalize(quat_mul(parent_obj, local_new));

        let expected_delta = quat_mul(
            quat_axis_angle([0.0, 0.0, 1.0], yaw),
            quat_axis_angle([1.0, 0.0, 0.0], pitch),
        );
        let expected_obj = quat_normalize(quat_mul(expected_delta, base_obj));
        let dot = (0..4)
            .map(|k| obj_new[k] * expected_obj[k])
            .sum::<f32>()
            .abs();
        assert!(
            dot > 0.999_99,
            "expected exact vehicle-space yaw+pitch, dot={dot}"
        );

        // Zero angles return exact original local quaternion.
        let zero_local = mirror_local_quat(parent_obj, base_obj, 0.0, 0.0);
        let dot0 = (0..4)
            .map(|k| zero_local[k] * base_local[k])
            .sum::<f32>()
            .abs();
        assert!(
            dot0 > 0.999_99,
            "zero angles should recover base_local, dot={dot0}"
        );
    }

    #[test]
    fn mirrors_ini_roundtrips_and_clamps() {
        let text = "# comment\n0xDEADBEEF = 12.5, -4.0, -55.0, 42.5, 3.0, -1.5, -90.0\n";
        let parsed = parse_ini(text);
        let adj = parsed.get(&0xDEAD_BEEF).copied().unwrap();
        assert_eq!(adj.left_yaw_deg, 12.5);
        assert_eq!(adj.left_pitch_deg, -4.0);
        assert_eq!(adj.right_yaw_deg, -35.0);
        assert_eq!(adj.right_pitch_deg, 25.0);
        assert_eq!(adj.rear_yaw_deg, 3.0);
        assert_eq!(adj.rear_pitch_deg, -1.5);
        assert_eq!(adj.visor_angle_deg, -90.0);
    }

    #[test]
    fn reentry_reuses_cached_stock_pose_instead_of_doubling() {
        let mut stock_cache = BTreeMap::new();
        let stock_q = quat_axis_angle([0.0, 0.0, 1.0], 10.0f32.to_radians());
        let stock_pos = [0.5, 0.2, 0.8];
        let stock_scale = [1.0, 1.0, 1.0, 1.0];

        // First entry: captures untouched stock pose.
        let (base1, _, _) = resolve_stock_pose(
            &mut stock_cache,
            0x1234_5678,
            42,
            stock_q,
            stock_pos,
            stock_scale,
        );
        let parent_q = [0.0, 0.0, 0.0, 1.0];
        let base_obj = quat_normalize(quat_mul(parent_q, base1));
        let rotated_q = mirror_local_quat(parent_q, base_obj, 15.0f32.to_radians(), 0.0);

        // Exit and re-enter same vehicle while Array 0 still holds rotated_q.
        let (base2, _, _) = resolve_stock_pose(
            &mut stock_cache,
            0x1234_5678,
            42,
            rotated_q,
            [9.0, 9.0, 9.0],
            [2.0; 4],
        );
        let dot = (0..4).map(|k| base1[k] * base2[k]).sum::<f32>().abs();
        assert!(dot > 0.999_99, "re-entry must keep stock base_q, dot={dot}");

        // Applying +15 deg again yields identical rotated_q, NOT +30 deg.
        let (live_parent, live_base_obj) = live_parent_and_base_obj(rotated_q, rotated_q, base2);
        let reapplied = mirror_local_quat(live_parent, live_base_obj, 15.0f32.to_radians(), 0.0);
        let dot_rot = (0..4)
            .map(|k| rotated_q[k] * reapplied[k])
            .sum::<f32>()
            .abs();
        assert!(
            dot_rot > 0.999_99,
            "re-entry must not double mirror angle, dot={dot_rot}"
        );
    }

    const TICK: f32 = 1.0 / 60.0;

    fn yaw(deg: f32) -> [f32; 4] {
        quat_axis_angle([0.0, 0.0, 1.0], deg.to_radians())
    }

    /// A mirror whose skeleton shows our pose unless the game moves it.
    struct Sim {
        track: MirrorTrack,
        open: Option<[f32; 4]>,
        live: [f32; 4],
        saved_deg: f32,
        hold: f32,
        /// The most we turned it in one frame.
        jump: f32,
    }

    impl Sim {
        fn new(live_deg: f32, open: Option<f32>) -> Self {
            Self {
                track: BoneSlot::EMPTY.track,
                open: open.map(yaw),
                live: yaw(live_deg),
                saved_deg: 15.0,
                hold: 0.0,
                jump: 0.0,
            }
        }

        /// Runs `secs`, with the game moving the mirror to `game(t)` where that is `Some`.
        fn run(&mut self, secs: f32, engine_on: bool, game: impl Fn(f32) -> Option<f32>) {
            for i in 0..(secs / TICK) as usize {
                if let Some(deg) = game(i as f32 * TICK) {
                    self.live = yaw(deg);
                }
                self.hold = (self.hold - TICK).max(0.0);
                let hold = self.hold > 0.0;
                let step = self.track.step(self.live, self.open, engine_on, hold, TICK);
                if step == MirrorStep::Learn {
                    self.open = Some(self.live);
                }
                if step != MirrorStep::Wait {
                    let target = quat_mul(yaw(self.saved_deg), self.open.unwrap());
                    let q = self.track.glide(self.live, target, TICK);
                    self.jump = self.jump.max(angle_deg(self.live, q));
                    self.live = q;
                    self.track.sent(q);
                }
            }
        }

        fn is_at(&self, deg: f32) -> bool {
            angle_deg(self.live, yaw(deg)) < 0.1
        }
    }

    #[test]
    fn folding_mirrors_only_turn_from_their_open_position() {
        // Getting in while they are folded, then starting the engine.
        let mut m = Sim::new(94.0, None);
        m.run(10.0, false, |_| None);
        assert!(m.is_at(94.0) && m.open.is_none() && m.track.away);
        for _ in 0..3 {
            m.hold = ENGINE_HOLD_SECS;
            m.run(4.0, true, |t| {
                (0.5..=2.0)
                    .contains(&t)
                    .then_some(94.0 * (1.0 - (t - 0.5) / 1.5))
            });
            assert!(m.is_at(15.0) && !m.track.away, "{:?}", m.live);
            // Folding again with the engine off must not teach a wrong position.
            m.hold = ENGINE_HOLD_SECS;
            m.run(6.0, false, |t| {
                (0.2..=1.7).contains(&t).then_some(94.0 * (t - 0.2) / 1.5)
            });
            assert!(m.track.away && angle_deg(m.live, yaw(94.0)) < 2.0);
            assert!(angle_deg(m.open.unwrap(), NO_TURN) < NEAR_DEG);
        }

        // Getting in while they are halfway open.
        let mut m = Sim::new(55.0, None);
        m.run(5.0, true, |t| (t <= 1.0).then_some(55.0 * (1.0 - t)));
        assert!(angle_deg(m.live, yaw(15.0)) < 1.5);

        // They open later than we waited for: the real position replaces the folded one.
        let mut m = Sim::new(65.0, None);
        m.run(4.0, true, |_| None);
        assert!(m.is_at(80.0));
        m.run(5.0, true, |t| (t <= 1.0).then_some(65.0 * (1.0 - t)));
        assert!(angle_deg(m.live, yaw(15.0)) < 1.5);
    }

    #[test]
    fn taking_a_mirror_over_never_makes_it_jump() {
        // Getting back in while it still shows our pose.
        let mut m = Sim::new(15.0, Some(0.0));
        m.run(5.0, true, |_| None);
        assert!(m.is_at(15.0) && m.jump < 0.1, "{}", m.jump);

        // The game puts it back to its open position when the engine starts.
        m.hold = ENGINE_HOLD_SECS;
        m.run(3.0, true, |t| (t < 0.5).then_some(0.0));
        assert!(m.is_at(15.0) && m.jump < 1.5, "{}", m.jump);

        // It folds, then opens slowly past the saved angle. We must not grab it on the way.
        m.hold = ENGINE_HOLD_SECS;
        m.run(6.0, false, |t| {
            (0.2..=1.7).contains(&t).then_some(94.0 * (t - 0.2) / 1.5)
        });
        m.hold = ENGINE_HOLD_SECS;
        m.run(4.0, true, |t| (t <= 3.0).then_some(94.0 * (1.0 - t / 3.0)));
        assert!(m.is_at(15.0) && m.jump < 1.5, "{}", m.jump);
    }

    #[test]
    fn ordinary_mirrors_turn_at_once_and_never_drift() {
        let mut m = Sim::new(0.0, None);
        m.run(1.0, false, |_| None);
        assert!(m.is_at(15.0));
        for engine_on in [true, false, true] {
            m.hold = ENGINE_HOLD_SECS;
            m.run(5.0, engine_on, |_| None);
            assert!(m.is_at(15.0) && !m.track.away);
        }
        // The player aims it: every new pose is ours.
        for deg in 0..100 {
            m.saved_deg = deg as f32 * 0.3;
            m.run(0.05, true, |_| None);
            assert!(m.is_at(m.saved_deg) && !m.track.away);
        }

        // Getting back in finds our old pose, which must not become the open position.
        let mut m = Sim::new(15.0, Some(0.0));
        m.run(5.0, true, |_| None);
        assert!(m.is_at(15.0) && m.open == Some(yaw(0.0)));

        // A model whose open mirrors are tilted by design.
        let mut m = Sim::new(20.0, None);
        m.run(5.0, true, |_| None);
        assert!(m.is_at(35.0));
    }

    #[test]
    fn a_folded_mirror_swings_open_quickly_and_smoothly() {
        let (mut track, mut live, mut jump) = (BoneSlot::EMPTY.track, yaw(94.0), 0.0f32);
        for _ in 0..=(EASE_SECS / TICK) as usize {
            let q = track.glide(live, yaw(15.0), TICK);
            jump = jump.max(angle_deg(live, q));
            live = q;
        }
        assert!(angle_deg(live, yaw(15.0)) < 0.1 && jump < 6.0, "{jump}");
    }

    #[test]
    fn finds_the_fold_animation_among_the_part_animations() {
        const LIST: usize = 0x10_0000;
        const WINDOW: usize = 0x20_0000;
        const FOLD: usize = 0x30_0000;
        let find = |count: usize| {
            let mem = BTreeMap::from([
                // The upper half belongs to the next field.
                (LIST + 0x170, count | 7 << 32),
                (LIST + 0x70, WINDOW),
                (LIST + 0x78, FOLD),
                (WINDOW + 0xc, 0xff52_3403),
                (FOLD + 0xc, MIRROR_FOLD_ANIM as usize | 9 << 32),
            ]);
            fold_anim(LIST, |at| mem.get(&at).copied())
        };
        assert_eq!(find(0), None);
        assert_eq!(find(1), None);
        assert_eq!(find(2), Some(FOLD));
        assert_eq!(find(500), Some(FOLD));
    }

    #[test]
    fn only_a_real_pose_counts_as_the_open_position() {
        let (pos, scale) = ([0.9, 0.4, 0.6], [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(
            checked_pose(NO_TURN, pos, scale),
            Some((NO_TURN, pos, scale))
        );
        assert!(checked_pose([0.0; 4], pos, scale).is_none());
        assert!(checked_pose([f32::NAN, 0.0, 0.0, 1.0], pos, scale).is_none());
        assert!(checked_pose(NO_TURN, [f32::INFINITY, 0.0, 0.0], scale).is_none());
        assert!(checked_pose(NO_TURN, pos, [0.0; 4]).is_none());
    }

    #[test]
    fn live_parent_tracks_closing_door_without_roll_tilt() {
        let stock_local = quat_axis_angle([0.0, 0.0, 1.0], 12.0f32.to_radians());
        let door_open = quat_axis_angle([0.0, 0.0, 1.0], 60.0f32.to_radians());
        let door_closed = quat_axis_angle([0.0, 1.0, 0.0], 10.0f32.to_radians());

        let yaw = 14.0f32.to_radians();
        let pitch = -12.0f32.to_radians();

        // Tick 1: entered while door is swung 60 deg open.
        let obj_open = quat_normalize(quat_mul(door_open, stock_local));
        let (p_open, b_open) = live_parent_and_base_obj(stock_local, obj_open, stock_local);
        let local_while_open = mirror_local_quat(p_open, b_open, yaw, pitch);

        // Tick 2: door finishes closing; Array 0 holds local_while_open, Array 1 reflects door_closed * local_while_open.
        let cur_obj_closed = quat_normalize(quat_mul(door_closed, local_while_open));
        let (p_closed, b_closed) =
            live_parent_and_base_obj(local_while_open, cur_obj_closed, stock_local);
        let local_after_close = mirror_local_quat(p_closed, b_closed, yaw, pitch);

        // Compare against fresh closed-door computation: must match exactly (zero roll corruption).
        let expected_base_obj = quat_normalize(quat_mul(door_closed, stock_local));
        let expected_local = mirror_local_quat(door_closed, expected_base_obj, yaw, pitch);
        let dot = (0..4)
            .map(|k| local_after_close[k] * expected_local[k])
            .sum::<f32>()
            .abs();
        assert!(
            dot > 0.999_99,
            "closing door must restore true vehicle-space yaw+pitch, dot={dot}"
        );
    }
}
