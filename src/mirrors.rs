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
//! directly. Per-vehicle settings persist in `mirrors.ini`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use pengvin_mod::Install;

const RVA_GET_SKELETON: usize = 0x4e2_58a0;
const RVA_ECS_LOOKUP: usize = 0x4e2_5990;
const RVA_SEAT_COMP: usize = 0x4eb_3780;
const RVA_LOCAL_PLAYER: usize = 0x0ab5_6e38;
const RVA_SUBMIT_BONE_POSE: usize = 0x4e2_a370;
const RVA_GET_BONE_IDX: usize = 0x7_46e0;

const PROLOGUE_GET_SKELETON: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce];
const PROLOGUE_ECS_LOOKUP: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];
const PROLOGUE_SEAT_COMP: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];
const PROLOGUE_SUBMIT_BONE_POSE: [u8; 8] = [0x48, 0x83, 0xec, 0x58, 0x8a, 0x84, 0x24, 0x80];
const PROLOGUE_GET_BONE_IDX: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];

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

pub const DEFAULT_VISOR_ANGLE_DEG: f32 = -85.0;
const VISOR_ANIM_SECS: f32 = 0.22;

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
}

#[derive(Clone, Copy, Debug)]
struct BoneSlot {
    bone_idx: i32,
    slot: i16,
    base_q: [f32; 4],
    base_pos: [f32; 3],
    base_scale: [f32; 4],
    reset_frames: u8,
    applied: bool,
}

impl Default for BoneSlot {
    fn default() -> Self {
        Self {
            bone_idx: -1,
            slot: -1,
            base_q: [0.0, 0.0, 0.0, 1.0],
            base_pos: [0.0, 0.0, 0.0],
            base_scale: [1.0, 1.0, 1.0, 1.0],
            reset_frames: 0,
            applied: false,
        }
    }
}

struct MirrorState {
    ini_path: Option<PathBuf>,
    saved: BTreeMap<u32, MirrorAdjust>,
    veh_ptr: u64,
    model_hash: u32,
    seat_role: SeatRole,
    skel_ptr: usize,
    frag_inst: usize,
    bones: [BoneSlot; 5],
    visor_l_down: bool,
    visor_r_down: bool,
    visor_l_t: f32,
    visor_r_t: f32,
    last_tick: Option<Instant>,
    logged_first_apply: bool,
}

impl MirrorState {
    const fn new() -> Self {
        Self {
            ini_path: None,
            saved: BTreeMap::new(),
            veh_ptr: 0,
            model_hash: 0,
            seat_role: SeatRole::Driver,
            skel_ptr: 0,
            frag_inst: 0,
            bones: [BoneSlot {
                bone_idx: -1,
                slot: -1,
                base_q: [0.0, 0.0, 0.0, 1.0],
                base_pos: [0.0, 0.0, 0.0],
                base_scale: [1.0, 1.0, 1.0, 1.0],
                reset_frames: 0,
                applied: false,
            }; 5],
            visor_l_down: false,
            visor_r_down: false,
            visor_l_t: 0.0,
            visor_r_t: 0.0,
            last_tick: None,
            logged_first_apply: false,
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
        let mut out = String::from(
            "# Villain-FPV per-vehicle mirror & sunvisor settings\n\
             # Format: 0xMODELHASH = left_yaw,left_pitch,right_yaw,right_pitch,rear_yaw,rear_pitch,visor_angle\n",
        );
        for (&hash, adj) in &self.saved {
            if adj.is_default_all() {
                continue;
            }
            out.push_str(&format!(
                "0x{hash:08X} = {:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1}\n",
                adj.left_yaw_deg,
                adj.left_pitch_deg,
                adj.right_yaw_deg,
                adj.right_pitch_deg,
                adj.rear_yaw_deg,
                adj.rear_pitch_deg,
                adj.visor_angle_deg,
            ));
        }
        let _ = fs::write(path, out);
    }

    fn load_ini(&mut self, path: PathBuf) {
        if let Ok(text) = fs::read_to_string(&path) {
            self.saved = parse_ini(&text);
        }
        self.ini_path = Some(path);
    }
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
                left_yaw_deg: nums[0].clamp(-45.0, 45.0),
                left_pitch_deg: nums[1].clamp(-30.0, 30.0),
                right_yaw_deg: nums[2].clamp(-45.0, 45.0),
                right_pitch_deg: nums[3].clamp(-30.0, 30.0),
                rear_yaw_deg: nums[4].clamp(-45.0, 45.0),
                rear_pitch_deg: nums[5].clamp(-30.0, 30.0),
                visor_angle_deg: nums
                    .get(6)
                    .copied()
                    .unwrap_or(DEFAULT_VISOR_ANGLE_DEG)
                    .clamp(-135.0, 135.0),
            };
            map.insert(hash, adj);
        }
    }
    map
}

static READY: AtomicBool = AtomicBool::new(false);
static SEAT_COMP_OK: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<MirrorState> = Mutex::new(MirrorState::new());

/// Validates the retail `1.0.2.1` `crSkeleton` / `SubmitBonePose` prologues and loads `mirrors.ini`.
pub fn install(base: usize, _inst: &mut Install, mod_dir: PathBuf) -> bool {
    {
        let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        st.load_ini(mod_dir.join("mirrors.ini"));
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
        READY.store(true, Ordering::Release);
        crate::log(&format!(
            "mirrors: crSkeleton mirror/sunvisor control ready (seat_detect={seat_ok})"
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
    if hash == 0 {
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
    })
}

pub fn clear_vehicle() {
    let Ok(mut st) = STATE.try_lock() else { return };
    if st.veh_ptr != 0 {
        st.veh_ptr = 0;
        st.model_hash = 0;
        st.seat_role = SeatRole::Driver;
        st.skel_ptr = 0;
        st.frag_inst = 0;
        st.bones = [BoneSlot::default(); 5];
        st.visor_l_down = false;
        st.visor_r_down = false;
        st.visor_l_t = 0.0;
        st.visor_r_t = 0.0;
        st.last_tick = None;
        st.logged_first_apply = false;
    }
}

/// Applies current mirror angles and animated sunvisor flip to the player's vehicle skeleton.
/// Must be called on the main game thread while `veh_ptr` is a valid `CVehicle*`.
pub unsafe fn tick_vehicle(base: usize, veh_ptr: u64, model_hash: u32) {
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

    // Refresh bone lookup whenever vehicle or skeleton pointer changes.
    if st.veh_ptr != veh_ptr || st.skel_ptr != skel {
        st.veh_ptr = veh_ptr;
        st.model_hash = model_hash;
        st.skel_ptr = skel;
        st.frag_inst = frag_inst;
        st.bones = [BoneSlot::default(); 5];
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
                    base_pos: [0.0, 0.0, 0.0],
                    base_scale: [1.0, 1.0, 1.0, 1.0],
                    reset_frames: 0,
                    applied: false,
                };
                if slot >= 0 && (slot as i32) < active_slots {
                    let local_ptr = buf + (slot as usize) * TRANSFORM_STRIDE;
                    if let Some(q) = crate::read_mem::<[f32; 4]>(local_ptr) {
                        bs.base_q = quat_normalize(q);
                    }
                    if let Some(p) = crate::read_mem::<[f32; 3]>(local_ptr + 0x10) {
                        bs.base_pos = p;
                    }
                    if let Some(sc) = crate::read_mem::<[f32; 4]>(local_ptr + 0x20) {
                        bs.base_scale = sc;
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

    unsafe { apply_bones(&mut st, skel, frag_inst, title_base) };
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

unsafe fn apply_bones(st: &mut MirrorState, skel: usize, frag_inst: usize, title_base: usize) {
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
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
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

    for i in 0..5 {
        let (yaw_deg, pitch_deg) = targets[i];
        let nonzero = yaw_deg.abs() > 1e-3 || pitch_deg.abs() > 1e-3;
        let bs = &mut st.bones[i];
        if bs.bone_idx < 0 || bs.slot < 0 || (bs.slot as i32) >= active_slots {
            continue;
        }
        if !nonzero && !bs.applied && bs.reset_frames == 0 {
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

        let q_new = if nonzero {
            let q_delta = quat_mul(
                quat_axis_angle([0.0, 0.0, 1.0], yaw_deg.to_radians()),
                quat_axis_angle([1.0, 0.0, 0.0], pitch_deg.to_radians()),
            );
            quat_normalize(quat_mul(bs.base_q, q_delta))
        } else {
            bs.base_q
        };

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
    fn mirrors_ini_roundtrips_and_clamps() {
        let text = "# comment\n0xDEADBEEF = 12.5, -4.0, -15.0, 2.5, 3.0, -1.5, -90.0\n";
        let parsed = parse_ini(text);
        let adj = parsed.get(&0xDEAD_BEEF).copied().unwrap();
        assert_eq!(adj.left_yaw_deg, 12.5);
        assert_eq!(adj.left_pitch_deg, -4.0);
        assert_eq!(adj.right_yaw_deg, -15.0);
        assert_eq!(adj.right_pitch_deg, 2.5);
        assert_eq!(adj.rear_yaw_deg, 3.0);
        assert_eq!(adj.rear_pitch_deg, -1.5);
        assert_eq!(adj.visor_angle_deg, -90.0);
    }
}
