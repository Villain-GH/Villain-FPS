//! Mirror & surround LOD / anti-pop protection for Villain-FPV (retail `1.0.2.1`, PengVIn).
//!
//! Keeps vehicles crisp in car mirrors and stops NPCs / nearby entities from popping out of
//! existence behind the camera inside two configurable zones:
//! - A 360° globe around the player (default `100 m`, active on foot and in vehicles).
//! - A rear cone behind the player's vehicle (default `300 m` long, `120°` wide, active in vehicles).
//!
//! Three retail `1.0.2.1` hooks (all gated by an atomic word and completely outside PengVIn's
//! digested `0x3D4_3BD0..0x3D4_4C75` vehicle detail body):
//! 1. `+0x51E_CDE0` (`veh_detail_dist`): boosts `xmm2` (`lod_scale`) inside the globe/cone so
//!    both `*out_dist` and the pushed distance array see a close LOD distance (feeding full
//!    L0/HD geometry to `+0x4E6_F7B0` and `+0x51E_CC00`).
//! 2. `+0x4F2_B550` (`ped_far_drop`): marks peds inside the globe/cone as in-view (`dl = 1`) so
//!    `Far::drops` (both retail and PengVIn's native `visible/emit.rs`) does not drop them from
//!    render/RT BVH behind the camera at 15 m / 64 m.
//! 3. `+0x4F2_B390` (`hold_near`): forces `true` for live streamed vehicles, peds, and props
//!    inside the globe/cone so off-screen `hold()` keeps their models/drawables alive instead of
//!    popping them out behind the vehicle.

// Nothing calls this on Windows yet.
#![cfg_attr(not(unix), allow(dead_code))]

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[cfg(unix)]
use pengvin_mod::{Install, RegsEx};

use crate::config::Config;

const LOCAL_PLAYER_RVA: usize = 0x0ab5_6e38;
const ENT_TYPE_OFF: usize = 0x30;
const ENT_STREAM_FLAGS_OFF: usize = 0x35;
const ENT_FWD_OFF: usize = 0x50;
const ENT_POS_OFF: usize = 0x70;
const ENT_SECTOR_OFF: usize = 0x7c;
const ENT_LOD_DIST_OFF: usize = 0xc6;
const SECTOR_SIZE_M: f32 = 32.0;

const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_PED: u8 = 3;
const ENTITY_TYPE_OBJECT: u8 = 4;

/// Target effective LOD distance (meters) inside the 100 m globe and 300 m rear cone.
const GLOBE_TARGET_DIST_M: f32 = 8.0;
const CONE_TARGET_DIST_M: f32 = 12.0;
const MAX_LOD_SCALE: f32 = 36.0;

// Retail 1.0.2.1 hook sites & exact whole-instruction prologues (5..=19 bytes, no RIP-rel/branches).
#[cfg(unix)]
const DIST_RVA: usize = 0x051e_cde0;
#[cfg(unix)]
const DIST_PROLOGUE: [u8; 13] = [
    0x41, 0x56, // push r14
    0x56, // push rsi
    0x57, // push rdi
    0x55, // push rbp
    0x53, // push rbx
    0x48, 0x81, 0xec, 0x80, 0x00, 0x00, 0x00, // sub rsp, 0x80
];

#[cfg(unix)]
const PED_FAR_RVA: usize = 0x04f2_b550;
#[cfg(unix)]
const PED_FAR_PROLOGUE: [u8; 12] = [
    0x41, 0x57, // push r15
    0x41, 0x56, // push r14
    0x41, 0x55, // push r13
    0x41, 0x54, // push r12
    0x56, // push rsi
    0x57, // push rdi
    0x55, // push rbp
    0x53, // push rbx
];

#[cfg(unix)]
const HOLD_NEAR_RVA: usize = 0x04f2_b390;
#[cfg(unix)]
const HOLD_NEAR_PROLOGUE: [u8; 13] = [
    0x56, // push rsi
    0x57, // push rdi
    0x53, // push rbx
    0x48, 0x83, 0xec, 0x50, // sub rsp, 0x50
    0xc5, 0xf8, 0x29, 0x74, 0x24, 0x40, // vmovaps [rsp+0x40], xmm6
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    Globe(f32),
    RearCone(f32),
}

#[derive(Clone, Copy, Debug)]
struct ZoneConfig {
    globe_m: f32,
    cone_m: f32,
    cone_cos: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Anchor {
    active: bool,
    in_vehicle: bool,
    origin: [f32; 3],
    rear_xy: [f32; 2],
}

/// Process-lifetime atomic gate: 0 bypasses all three hooks with minimal overhead.
static GATE: AtomicU64 = AtomicU64::new(1);
static GLOBE_M_BITS: AtomicU32 = AtomicU32::new(100.0f32.to_bits());
static CONE_M_BITS: AtomicU32 = AtomicU32::new(300.0f32.to_bits());
static CONE_COS_BITS: AtomicU32 = AtomicU32::new(0.5f32.to_bits()); // cos(60 deg) = 120 deg cone

// Seqlock-protected per-frame player/vehicle anchor for lock-free worker-thread reads.
static ANCHOR_SEQ: AtomicU64 = AtomicU64::new(0);
static ANCHOR_FLAGS: AtomicU32 = AtomicU32::new(0);
static ANCHOR_ORIGIN: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
static ANCHOR_REAR_XY: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

thread_local! {
    static FORCE_HOLD: Cell<bool> = const { Cell::new(false) };
}

pub fn apply_config(cfg: &Config) {
    let globe = cfg.mirror_globe_m.clamp(0.0, 400.0);
    let cone = cfg.mirror_cone_m.clamp(0.0, 600.0);
    let half_angle_rad = (cfg.mirror_cone_angle_deg.clamp(10.0, 180.0) * 0.5).to_radians();
    let active = cfg.mirror_lod_enabled && (globe > 0.0 || cone > 0.0);

    GLOBE_M_BITS.store(globe.to_bits(), Ordering::Relaxed);
    CONE_M_BITS.store(cone.to_bits(), Ordering::Relaxed);
    CONE_COS_BITS.store(half_angle_rad.cos().to_bits(), Ordering::Relaxed);
    GATE.store(u64::from(active), Ordering::Release);
}

#[inline(always)]
fn read_zone_config() -> ZoneConfig {
    ZoneConfig {
        globe_m: f32::from_bits(GLOBE_M_BITS.load(Ordering::Relaxed)),
        cone_m: f32::from_bits(CONE_M_BITS.load(Ordering::Relaxed)),
        cone_cos: f32::from_bits(CONE_COS_BITS.load(Ordering::Relaxed)),
    }
}

#[inline(always)]
fn store_anchor(a: Anchor) {
    let seq = ANCHOR_SEQ.load(Ordering::Relaxed);
    ANCHOR_SEQ.store(seq.wrapping_add(1), Ordering::Release);
    let flags = u32::from(a.active) | (u32::from(a.in_vehicle) << 1);
    ANCHOR_FLAGS.store(flags, Ordering::Relaxed);
    for (slot, v) in ANCHOR_ORIGIN.iter().zip(a.origin) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
    for (slot, v) in ANCHOR_REAR_XY.iter().zip(a.rear_xy) {
        slot.store(v.to_bits(), Ordering::Relaxed);
    }
    ANCHOR_SEQ.store(seq.wrapping_add(2), Ordering::Release);
}

#[inline(always)]
fn load_anchor() -> Option<Anchor> {
    for _ in 0..4 {
        let s1 = ANCHOR_SEQ.load(Ordering::Acquire);
        if s1 & 1 != 0 {
            std::hint::spin_loop();
            continue;
        }
        let flags = ANCHOR_FLAGS.load(Ordering::Relaxed);
        let origin = [
            f32::from_bits(ANCHOR_ORIGIN[0].load(Ordering::Relaxed)),
            f32::from_bits(ANCHOR_ORIGIN[1].load(Ordering::Relaxed)),
            f32::from_bits(ANCHOR_ORIGIN[2].load(Ordering::Relaxed)),
        ];
        let rear_xy = [
            f32::from_bits(ANCHOR_REAR_XY[0].load(Ordering::Relaxed)),
            f32::from_bits(ANCHOR_REAR_XY[1].load(Ordering::Relaxed)),
        ];
        let s2 = ANCHOR_SEQ.load(Ordering::Acquire);
        if s1 == s2 {
            let active = (flags & 1) != 0;
            return active.then_some(Anchor {
                active,
                in_vehicle: (flags & 2) != 0,
                origin,
                rear_xy,
            });
        }
    }
    None
}

#[inline(always)]
fn ptr_ok(addr: u64) -> bool {
    addr >= 0x1_0000 && (addr >> 47) == 0 && (addr & 3) == 0
}

#[inline(always)]
fn read_entity_world_pos_safe(entity: u64) -> Option<[f32; 3]> {
    if !ptr_ok(entity) {
        return None;
    }
    let local = crate::read_mem::<[f32; 3]>(entity as usize + ENT_POS_OFF)?;
    let sector = crate::read_mem::<[i16; 2]>(entity as usize + ENT_SECTOR_OFF)?;
    let pos = [
        local[0] + f32::from(sector[0]) * SECTOR_SIZE_M,
        local[1] + f32::from(sector[1]) * SECTOR_SIZE_M,
        local[2],
    ];
    pos.iter().all(|v| v.is_finite()).then_some(pos)
}

#[cfg(unix)]
#[inline(always)]
unsafe fn read_entity_world_pos_fast(entity: u64) -> Option<[f32; 3]> {
    if !ptr_ok(entity) {
        return None;
    }
    let base = entity as usize;
    let l = unsafe { ((base + ENT_POS_OFF) as *const [f32; 3]).read_unaligned() };
    let s = unsafe { ((base + ENT_SECTOR_OFF) as *const [i16; 2]).read_unaligned() };
    let pos = [
        l[0] + f32::from(s[0]) * SECTOR_SIZE_M,
        l[1] + f32::from(s[1]) * SECTOR_SIZE_M,
        l[2],
    ];
    pos.iter().all(|v| v.is_finite()).then_some(pos)
}

/// Refreshes the player/vehicle anchor once per frame on the main game thread.
pub unsafe fn tick(base: usize) {
    if base == 0 || GATE.load(Ordering::Relaxed) == 0 {
        return;
    }
    let Some(player) = crate::read_mem::<u64>(base + LOCAL_PLAYER_RVA) else {
        store_anchor(Anchor::default());
        return;
    };
    if !ptr_ok(player) {
        store_anchor(Anchor::default());
        return;
    }
    if let Some(veh) = crate::drivecam::player_veh_info(base)
        && let Some(origin) = read_entity_world_pos_safe(veh.ptr)
    {
        let rear_xy = crate::read_mem::<[f32; 2]>(veh.ptr as usize + ENT_FWD_OFF)
            .and_then(|[fx, fy]| {
                let len = (fx * fx + fy * fy).sqrt();
                (len.is_finite() && len > 1e-4).then_some([-fx / len, -fy / len])
            })
            .unwrap_or([0.0, 0.0]);
        let has_dir = rear_xy[0] != 0.0 || rear_xy[1] != 0.0;
        store_anchor(Anchor {
            active: true,
            in_vehicle: has_dir,
            origin,
            rear_xy,
        });
        return;
    }
    if let Some(origin) = read_entity_world_pos_safe(player) {
        store_anchor(Anchor {
            active: true,
            in_vehicle: false,
            origin,
            rear_xy: [0.0, 0.0],
        });
    } else {
        store_anchor(Anchor::default());
    }
}

#[inline(always)]
fn zone_for(pos: [f32; 3], anchor: &Anchor, cfg: &ZoneConfig) -> Option<Zone> {
    if !anchor.active || !pos.iter().all(|v| v.is_finite()) {
        return None;
    }
    let dx = pos[0] - anchor.origin[0];
    let dy = pos[1] - anchor.origin[1];
    let dz = pos[2] - anchor.origin[2];
    let d2 = dx * dx + dy * dy + dz * dz;
    if !d2.is_finite() {
        return None;
    }
    if cfg.globe_m > 0.0 && d2 <= cfg.globe_m * cfg.globe_m {
        return Some(Zone::Globe(d2.sqrt()));
    }
    if anchor.in_vehicle && cfg.cone_m > 0.0 && d2 <= cfg.cone_m * cfg.cone_m {
        let h2 = dx * dx + dy * dy;
        if h2 > 1e-4 {
            let dot = (dx * anchor.rear_xy[0] + dy * anchor.rear_xy[1]) / h2.sqrt();
            if dot >= cfg.cone_cos {
                return Some(Zone::RearCone(d2.sqrt()));
            }
        }
    }
    None
}

#[inline(always)]
fn boosted_lod_scale(zone: Zone, current_scale: f32) -> Option<f32> {
    if !current_scale.is_finite() || current_scale <= 0.0 {
        return None;
    }
    let target = match zone {
        Zone::Globe(d) => d / GLOBE_TARGET_DIST_M,
        Zone::RearCone(d) => d / CONE_TARGET_DIST_M,
    };
    let wanted = target.clamp(1.0, MAX_LOD_SCALE);
    (wanted > current_scale).then_some(wanted)
}

#[cfg(unix)]
unsafe extern "win64" fn before_veh_dist(regs: *mut RegsEx) {
    let Some(anchor) = load_anchor() else {
        return;
    };
    let regs = unsafe { &mut *regs };
    let world_ptr = regs.rdx;
    if !ptr_ok(world_ptr) {
        return;
    }
    let pos = unsafe { (world_ptr as *const [f32; 3]).read_unaligned() };
    let cfg = read_zone_config();
    let Some(zone) = zone_for(pos, &anchor, &cfg) else {
        return;
    };
    let xmm2_ptr = regs.xmm[2].as_mut_ptr().cast::<f32>();
    let cur_scale = unsafe { xmm2_ptr.read_unaligned() };
    if let Some(new_scale) = boosted_lod_scale(zone, cur_scale) {
        unsafe { xmm2_ptr.write_unaligned(new_scale) };
    }
}

#[cfg(unix)]
unsafe extern "win64" fn before_ped_far(regs: *mut RegsEx) {
    let regs = unsafe { &mut *regs };
    if (regs.rdx & 0xff) != 0 {
        return;
    }
    let Some(anchor) = load_anchor() else {
        return;
    };
    let Some(pos) = (unsafe { read_entity_world_pos_fast(regs.rcx) }) else {
        return;
    };
    let cfg = read_zone_config();
    if zone_for(pos, &anchor, &cfg).is_some() {
        regs.rdx = 1;
    }
}

#[cfg(unix)]
unsafe extern "win64" fn before_hold_near(regs: *mut RegsEx) {
    FORCE_HOLD.set(false);
    let regs = unsafe { &*regs };
    if (regs.r8 & 1) == 0 || !ptr_ok(regs.rdx) {
        return;
    }
    let Some(anchor) = load_anchor() else {
        return;
    };
    let ent = regs.rdx as usize;
    let ent_type = unsafe { ((ent + ENT_TYPE_OFF) as *const u8).read_unaligned() };
    if !matches!(
        ent_type,
        ENTITY_TYPE_VEHICLE | ENTITY_TYPE_PED | ENTITY_TYPE_OBJECT
    ) {
        return;
    }
    let stream_flags = unsafe { ((ent + ENT_STREAM_FLAGS_OFF) as *const u8).read_unaligned() };
    let lod_dist = unsafe { ((ent + ENT_LOD_DIST_OFF) as *const u16).read_unaligned() };
    if (stream_flags & 1) == 0 || lod_dist == 0 {
        return;
    }
    let Some(pos) = (unsafe { read_entity_world_pos_fast(regs.rdx) }) else {
        return;
    };
    let cfg = read_zone_config();
    if zone_for(pos, &anchor, &cfg).is_some() {
        FORCE_HOLD.set(true);
    }
}

#[cfg(unix)]
unsafe extern "win64" fn after_hold_near(regs: *mut RegsEx) {
    if FORCE_HOLD.replace(false) {
        unsafe { (*regs).rax = 1 };
    }
}

/// Installs the 3 mirror-LOD / anti-pop hooks (returns count of hooks installed, 0..=3).
#[cfg(unix)]
pub fn install(base: usize, inst: &mut Install) -> usize {
    let mut installed = 0usize;
    let ok_dist = unsafe {
        inst.entry_ex(
            base + DIST_RVA,
            &DIST_PROLOGUE,
            Some(before_veh_dist),
            None,
            Some(&GATE),
        )
    };
    if ok_dist {
        installed += 1;
    }
    let ok_ped = unsafe {
        inst.entry_ex(
            base + PED_FAR_RVA,
            &PED_FAR_PROLOGUE,
            Some(before_ped_far),
            None,
            Some(&GATE),
        )
    };
    if ok_ped {
        installed += 1;
    }
    let ok_hold = unsafe {
        inst.entry_ex(
            base + HOLD_NEAR_RVA,
            &HOLD_NEAR_PROLOGUE,
            Some(before_hold_near),
            Some(after_hold_near),
            Some(&GATE),
        )
    };
    if ok_hold {
        installed += 1;
    }
    crate::log(&format!(
        "mirror_lod: installed {installed}/3 hooks (veh_dist={ok_dist}, ped_far={ok_ped}, hold_near={ok_hold})"
    ));
    installed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_anchor(in_vehicle: bool) -> Anchor {
        Anchor {
            active: true,
            in_vehicle,
            origin: [100.0, 200.0, 10.0],
            // Vehicle facing +Y, so rear is -Y.
            rear_xy: [0.0, -1.0],
        }
    }

    fn default_cfg() -> ZoneConfig {
        ZoneConfig {
            globe_m: 50.0,
            cone_m: 250.0,
            cone_cos: 45.0f32.to_radians().cos(),
        }
    }

    #[test]
    fn globe_matches_all_directions_within_50m() {
        let a = test_anchor(false);
        let c = default_cfg();
        assert!(matches!(
            zone_for([100.0, 249.0, 10.0], &a, &c),
            Some(Zone::Globe(_))
        ));
        assert!(matches!(
            zone_for([149.0, 200.0, 10.0], &a, &c),
            Some(Zone::Globe(_))
        ));
        assert!(matches!(
            zone_for([100.0, 151.0, 10.0], &a, &c),
            Some(Zone::Globe(_))
        ));
        assert_eq!(zone_for([100.0, 260.0, 10.0], &a, &c), None);
        // On foot: rear cone does not activate beyond the 50m globe.
        assert_eq!(zone_for([100.0, 100.0, 10.0], &a, &c), None);
    }

    #[test]
    fn rear_cone_matches_behind_vehicle_up_to_250m() {
        let a = test_anchor(true);
        let c = default_cfg();
        // Directly behind at 120m and 245m: inside rear cone.
        assert!(matches!(
            zone_for([100.0, 80.0, 10.0], &a, &c),
            Some(Zone::RearCone(_))
        ));
        assert!(matches!(
            zone_for([100.0, -45.0, 10.0], &a, &c),
            Some(Zone::RearCone(_))
        ));
        // Beyond 250m behind: outside.
        assert_eq!(zone_for([100.0, -60.0, 10.0], &a, &c), None);
        // Directly ahead at 100m: outside rear cone.
        assert_eq!(zone_for([100.0, 300.0, 10.0], &a, &c), None);
        // 30 deg off rear axis at 100m (within 45 deg half-angle): inside.
        assert!(matches!(
            zone_for([150.0, 113.4, 10.0], &a, &c),
            Some(Zone::RearCone(_))
        ));
        // 60 deg off rear axis at 100m (outside 45 deg half-angle): outside.
        assert_eq!(zone_for([186.6, 150.0, 10.0], &a, &c), None);
    }

    #[test]
    fn lod_scale_boosts_distant_targets_without_lowering_existing_scale() {
        // 120m behind -> scale 10.0 so effective distance is 12m.
        assert_eq!(boosted_lod_scale(Zone::RearCone(120.0), 1.0), Some(10.0));
        // Already closer than target (5m) -> no change.
        assert_eq!(boosted_lod_scale(Zone::Globe(5.0), 1.0), None);
        // Already higher scale -> keep existing.
        assert_eq!(boosted_lod_scale(Zone::Globe(40.0), 6.0), None);
        // 40m in globe -> scale 5.0 so effective distance is 8m.
        assert_eq!(boosted_lod_scale(Zone::Globe(40.0), 1.0), Some(5.0));
    }
}
