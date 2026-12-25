//! 4-camera gameplay FOV override for PengVIn (`villain_fpv.ini`).
//!
//! Chains whatever pointer is currently in the 3 gameplay camera finalize vtable slots
//! (so it coexists cleanly with PengVIn's built-in `gameplay_fov` Pause Menu hook).
//! When a camera row is `default` (0), nothing is written so PengVIn's Pause Menu FOV
//! or the title's stock FOV passes through untouched.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use pengvin_mod::{Install, RegsEx};

use crate::config::Config;

const VFOV_AT: usize = 0x70;
const FP_FOV_MULT_AT: usize = 0x4464;
const FP_ZOOM_X_AT: usize = 0x1B20;
const MIN_VFOV: f32 = 1.0;
const MAX_VFOV: f32 = 130.0;
const HIP_MIN: f32 = 35.0;
const HIP_MAX: f32 = 95.0;
/// Reference vertical FOV (`0x69c3f14`) used by the game's LOD/texture-streaming distance scaler
/// (`0x7fec80`). Capping the FOV seen by that call keeps distant textures & LODs crisp when FOV
/// is widened to 90°+ while leaving zoomed-in scopes (< 45°) untouched.
const LOD_STREAM_CAP_VFOV: f32 = 45.0;
const LOD_CALL_SITE: usize = 0x007f_e8e1;
const LOD_CALL_TARGET: usize = 0x007f_ec80;
pub const THIRD_FOOT_STOCK_VFOV: f32 = 49.55;
pub const MIN_DEG: f32 = 60.0;
pub const MAX_DEG: f32 = 130.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cam {
    ThirdFoot = 0,
    ThirdVehicle = 1,
    FirstFoot = 2,
    FirstVehicle = 3,
}

pub fn hfov_to_vfov(hfov: f32) -> f32 {
    ((hfov * 0.5).to_radians().tan() * (9.0 / 16.0))
        .atan()
        .to_degrees()
        * 2.0
}

fn tan_half(v: f32) -> f32 {
    (v * 0.5).to_radians().tan()
}

pub fn remap(vfov: f32, hip: f32, target_deg: f32) -> Option<f32> {
    if !target_deg.is_finite()
        || target_deg <= 0.0
        || !vfov.is_finite()
        || !(MIN_VFOV..=MAX_VFOV).contains(&vfov)
    {
        return None;
    }
    let hip = if hip.is_finite() && (MIN_VFOV..=MAX_VFOV).contains(&hip) {
        hip
    } else {
        vfov
    };
    let target = hfov_to_vfov(target_deg.clamp(MIN_DEG, MAX_DEG));
    let ratio = (tan_half(vfov) / tan_half(hip).max(1e-4)).clamp(1.0 / 16.0, 2.0);
    Some(((tan_half(target) * ratio).atan().to_degrees() * 2.0).clamp(MIN_VFOV, MAX_VFOV))
}

fn route(routine: usize, in_vehicle: bool) -> Cam {
    match (routine == 0, in_vehicle) {
        (true, false) => Cam::FirstFoot,
        (true, true) => Cam::FirstVehicle,
        (false, false) => Cam::ThirdFoot,
        (false, true) => Cam::ThirdVehicle,
    }
}

fn first_person_unzoomed(mult: f32, zoom: f32, vfov: f32) -> bool {
    mult.is_finite()
        && (mult - 1.0).abs() < 0.03
        && (!zoom.is_finite() || zoom >= 0.96)
        && vfov >= HIP_MIN
}

#[derive(Debug, Clone, Copy)]
struct Dwell {
    seed: Option<f32>,
    run_v: f32,
    run_since: f64,
    last: f64,
    seen: [(f32, f32); 4],
}

impl Dwell {
    const SETTLE: f64 = 1.0;
    const STILL: f32 = 0.05;
    const SAME: f32 = 0.25;
    const CAP: f32 = 120.0;

    const fn new(seed: Option<f32>) -> Self {
        Self {
            seed,
            run_v: f32::NAN,
            run_since: 0.0,
            last: 0.0,
            seen: [(0.0, 0.0); 4],
        }
    }

    fn observe(&mut self, v: f32, now: f64) {
        let dt = (now - self.last).clamp(0.0, 0.25) as f32;
        self.last = now;
        if !v.is_finite() || (v - self.run_v).abs() > Self::STILL || self.run_v.is_nan() {
            self.run_v = v;
            self.run_since = now;
            return;
        }
        if now - self.run_since < Self::SETTLE || !(HIP_MIN..=HIP_MAX).contains(&v) {
            return;
        }
        if let Some(slot) = self
            .seen
            .iter_mut()
            .find(|s| s.1 > 0.0 && (s.0 - v).abs() < Self::SAME)
        {
            slot.0 = v;
            slot.1 = (slot.1 + dt).min(Self::CAP);
        } else if let Some(slot) = self
            .seen
            .iter_mut()
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        {
            *slot = (v, dt);
        }
    }

    fn hip(&self) -> Option<f32> {
        self.seen
            .iter()
            .filter(|s| s.1 >= Self::SETTLE as f32)
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|s| s.0)
            .or(self.seed)
    }
}

/// Eases the first-person FOV: down to the game's own while the phone is out, because a wide FOV
/// makes the phone too small to read, and between the on-foot and vehicle settings.
struct FirstPersonEase {
    /// 0 is the chosen FOV, 1 the game's own.
    phone: f32,
    row: Cam,
    /// The FOV when `row` last changed, and how far we are from there (0 to 1).
    from: f32,
    moved: f32,
    out: f32,
    last: f64,
}

impl FirstPersonEase {
    const SECS: f32 = 0.8;
    /// This long without a frame means another camera was in use, so there is nothing to ease from.
    const CUT_SECS: f64 = 1.0;
    /// Longest step for one frame, so a stutter does not turn into a jump.
    const MAX_STEP: f64 = 0.05;

    const fn new() -> Self {
        Self {
            phone: 0.0,
            row: Cam::FirstFoot,
            from: 0.0,
            moved: 1.0,
            out: 0.0,
            last: f64::NEG_INFINITY,
        }
    }

    /// `ours` is false when neither first-person FOV is set, so the game's own changes stay as is.
    fn apply(
        &mut self,
        row: Cam,
        chosen: f32,
        stock: f32,
        phone: bool,
        ours: bool,
        now: f64,
    ) -> f32 {
        let since = (now - self.last).max(0.0);
        self.last = now;
        let cut = since > Self::CUT_SECS;
        let step = since.min(Self::MAX_STEP) as f32 / Self::SECS;
        self.phone = match (cut, phone) {
            (true, _) => f32::from(u8::from(phone)),
            (false, true) => (self.phone + step).min(1.0),
            (false, false) => (self.phone - step).max(0.0),
        };
        if cut || !ours {
            self.moved = 1.0;
        } else if row != self.row {
            self.from = self.out;
            self.moved = 0.0;
        }
        self.row = row;
        self.moved = (self.moved + step).min(1.0);
        let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
        // Only ever narrower: a FOV below the game's own already shows the phone larger.
        let goal = chosen + (stock.min(chosen) - chosen) * smooth(self.phone);
        self.out = if self.moved >= 1.0 {
            goal
        } else {
            self.from + (goal - self.from) * smooth(self.moved)
        };
        self.out
    }
}

static FIRST_PERSON_EASE: Mutex<FirstPersonEase> = Mutex::new(FirstPersonEase::new());
static ENABLED: AtomicBool = AtomicBool::new(true);
static LOD_FIX_ENABLED: AtomicBool = AtomicBool::new(true);
static TRAFFIC_DENSITY_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static PARKED_DENSITY_BITS: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static REPAIR_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_REPAIR_OK_MS: AtomicU64 = AtomicU64::new(0);
static TARGET_DEG: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
static IN_VEHICLE: AtomicBool = AtomicBool::new(false);
static ORIG: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
static FP_HIP: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static TP_HIP: Mutex<[Dwell; 4]> = Mutex::new([
    Dwell::new(Some(THIRD_FOOT_STOCK_VFOV)),
    Dwell::new(None),
    Dwell::new(Some(THIRD_FOOT_STOCK_VFOV)),
    Dwell::new(None),
]);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn apply_config(cfg: &Config) {
    ENABLED.store(cfg.fov_enabled, Ordering::Release);
    LOD_FIX_ENABLED.store(cfg.fov_lod_fix, Ordering::Release);
    TRAFFIC_DENSITY_BITS.store(
        cfg.traffic_density.clamp(0.0, 3.0).to_bits(),
        Ordering::Release,
    );
    PARKED_DENSITY_BITS.store(
        cfg.parked_density.clamp(0.0, 3.0).to_bits(),
        Ordering::Release,
    );
    TARGET_DEG[Cam::ThirdFoot as usize].store(cfg.third_person_foot.to_bits(), Ordering::Release);
    TARGET_DEG[Cam::ThirdVehicle as usize]
        .store(cfg.third_person_vehicle.to_bits(), Ordering::Release);
    TARGET_DEG[Cam::FirstFoot as usize].store(cfg.first_person_foot.to_bits(), Ordering::Release);
    TARGET_DEG[Cam::FirstVehicle as usize]
        .store(cfg.first_person_vehicle.to_bits(), Ordering::Release);
}

/// Queues a full repair and refill of the player's current vehicle for execution on the main game thread.
pub fn queue_repair_vehicle() {
    REPAIR_PENDING.store(true, Ordering::Release);
}

/// True for 1.5 s after a queued vehicle repair succeeds (for UI button feedback).
pub fn repaired_recently() -> bool {
    let t = LAST_REPAIR_OK_MS.load(Ordering::Relaxed);
    t != 0 && (START.elapsed().as_millis() as u64 + 1).saturating_sub(t) < 1500
}

unsafe extern "win64" fn before_lod_fov(regs: *mut RegsEx) {
    if !LOD_FIX_ENABLED.load(Ordering::Relaxed) || !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let regs = unsafe { &mut *regs };
    let p = regs.xmm[0].as_mut_ptr().cast::<f32>();
    let vfov = unsafe { p.read_unaligned() };
    if vfov.is_finite() && vfov > LOD_STREAM_CAP_VFOV {
        unsafe { p.write_unaligned(LOD_STREAM_CAP_VFOV) };
    }
}

/// Hooks `call 0x7fec80` (`CStreaming` / LOD & texture mip distance scaler) so widening FOV
/// past stock never makes distant buildings, roads, or vehicles drop to blurry low-res mips.
pub fn install_lod_fix(base: usize, inst: &mut Install) -> bool {
    let site = base + LOD_CALL_SITE;
    let target = base + LOD_CALL_TARGET;
    let ok = unsafe { inst.call_ex(site, target, Some(before_lod_fov), None, None, false) };
    crate::log(&if ok {
        format!("fov: hooked LOD/mip distance scaler at {site:#x} (high-FOV distant blur fix)")
    } else {
        format!("fov: LOD/mip scaler hook failed at {site:#x} (different build?)")
    });
    ok
}

fn current_target(cam: Cam) -> f32 {
    if !ENABLED.load(Ordering::Acquire) {
        return 0.0;
    }
    f32::from_bits(TARGET_DEG[cam as usize].load(Ordering::Acquire))
}

struct Routine {
    name: &'static str,
    vtable_rva: usize,
    slot: usize,
    rva: usize,
    prologue: [u8; 9],
}

const ROUTINES: [Routine; 3] = [
    Routine {
        name: "first-person",
        vtable_rva: 0x65b5f10,
        slot: 25,
        rva: 0x420c260,
        prologue: [0x56, 0x53, 0x48, 0x81, 0xec, 0x98, 0x00, 0x00, 0x00],
    },
    Routine {
        name: "third-person",
        vtable_rva: 0x65b60b0,
        slot: 32,
        rva: 0x0fbcc20,
        prologue: [0x56, 0x48, 0x81, 0xec, 0x90, 0x00, 0x00, 0x00, 0xc5],
    },
    Routine {
        name: "third-person (derived)",
        vtable_rva: 0x63d96d0,
        slot: 32,
        rva: 0x3222d50,
        prologue: [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55],
    },
];

static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);

#[inline(always)]
unsafe fn after(i: usize, cam: usize) {
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base != 0 {
        crate::manual_gearbox::main_thread_tick(base);
        unsafe { crate::mirror_lod::tick(base) };
        unsafe {
            crate::drivecam::veh_controls::apply_traffic_density(
                base,
                f32::from_bits(TRAFFIC_DENSITY_BITS.load(Ordering::Relaxed)),
                f32::from_bits(PARKED_DENSITY_BITS.load(Ordering::Relaxed)),
            );
        }
        if REPAIR_PENDING.swap(false, Ordering::AcqRel)
            && let Some(veh) = crate::drivecam::player_veh_info(base)
            && unsafe { crate::drivecam::veh_controls::repair_vehicle(base, veh.ptr) }
        {
            unsafe {
                crate::drivecam::veh_controls::set_engine_on(base, veh.ptr, true, true, false);
            }
            crate::fuel::request_fill();
            crate::manual_gearbox::clear_stall_after_repair();
            crate::mirrors::mark_dirty();
            LAST_REPAIR_OK_MS.store(START.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
            crate::log("vehicle: repaired current vehicle");
        }
    }
    if cam < 0x10000 {
        return;
    }
    if i != 0 {
        unsafe { crate::drivecam::entry_zoom::third_person(cam as *mut u8) };
    }
    let veh = IN_VEHICLE.load(Ordering::Relaxed);
    let row = route(i, veh);
    let target = current_target(row);
    // Still observe hipfire even when target == 0 so enabling FOV live via INI is instant.
    let p = (cam + VFOV_AT) as *mut f32;
    let v = unsafe { p.read_volatile() };
    if !v.is_finite() || !(MIN_VFOV..=MAX_VFOV).contains(&v) {
        return;
    }
    let hip = if i == 0 {
        let (mult, zoom) = unsafe {
            (
                ((cam + FP_FOV_MULT_AT) as *const f32).read_volatile(),
                ((cam + FP_ZOOM_X_AT) as *const f32).read_volatile(),
            )
        };
        let slot = &FP_HIP[usize::from(veh)];
        let dynamic_active = veh && crate::drivecam::fov_scale_active();
        if !dynamic_active && first_person_unzoomed(mult, zoom, v) {
            slot.store(v.clamp(HIP_MIN, HIP_MAX).to_bits(), Ordering::Relaxed);
        }
        Some(f32::from_bits(slot.load(Ordering::Relaxed))).filter(|h| *h >= HIP_MIN)
    } else {
        let now = START.elapsed().as_secs_f64();
        TP_HIP.try_lock().ok().and_then(|mut d| {
            let dwell = &mut d[(i - 1) * 2 + usize::from(veh)];
            dwell.observe(v, now);
            dwell.hip()
        })
    };
    let mut nv = remap(v, hip.unwrap_or(v), target).unwrap_or(v);
    if i == 0 {
        let phone = crate::manual_gearbox::phone_open();
        let ours = current_target(Cam::FirstFoot) > 0.0 || current_target(Cam::FirstVehicle) > 0.0;
        let now = START.elapsed().as_secs_f64();
        let mut ease = FIRST_PERSON_EASE
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        nv = ease.apply(row, nv, v, phone, ours, now);
    }
    if nv != v {
        unsafe { p.write_volatile(nv) };
    }
}

type FinalizeFn = unsafe extern "win64" fn(usize, usize, usize, usize) -> u64;

macro_rules! wrapper {
    ($name:ident, $i:expr) => {
        unsafe extern "win64" fn $name(cam: usize, a: usize, b: usize, c: usize) -> u64 {
            let orig: FinalizeFn = unsafe { std::mem::transmute(ORIG[$i].load(Ordering::Acquire)) };
            let r = unsafe { orig(cam, a, b, c) };
            unsafe { after($i, cam) };
            r
        }
    };
}

wrapper!(hk_fin0, 0);
wrapper!(hk_fin1, 1);
wrapper!(hk_fin2, 2);

pub(crate) unsafe fn patch_vtable_slot_chain(
    name: &str,
    vt_addr: usize,
    slot: usize,
    new_fn: usize,
    orig_store: &AtomicUsize,
) -> bool {
    let slot_addr = vt_addr + slot * size_of::<usize>();
    let Some(cur) = crate::read_mem::<usize>(slot_addr) else {
        crate::log(&format!(
            "fov: {name}: unreadable vtable slot {slot_addr:#x}"
        ));
        return false;
    };
    if cur < 0x10000 {
        crate::log(&format!("fov: {name}: invalid vtable target {cur:#x}"));
        return false;
    }
    orig_store.store(cur, Ordering::SeqCst);
    #[cfg(unix)]
    {
        let page = slot_addr & !0xfff;
        let orig_prot = page_prot(page);
        let ok = unsafe {
            sys::mprotect(
                page as *mut core::ffi::c_void,
                0x1000,
                sys::PROT_READ | sys::PROT_WRITE,
            )
        };
        if ok != 0 {
            orig_store.store(0, Ordering::Release);
            crate::log(&format!(
                "fov: {name}: mprotect RW failed at {slot_addr:#x}"
            ));
            return false;
        }
        unsafe { std::ptr::write_volatile(slot_addr as *mut usize, new_fn) };
        let _ = unsafe { sys::mprotect(page as *mut core::ffi::c_void, 0x1000, orig_prot) };
    }
    #[cfg(windows)]
    {
        let Some(_writable) = (unsafe { crate::win::ffi::make_rw(slot_addr, size_of::<usize>()) })
        else {
            orig_store.store(0, Ordering::Release);
            crate::log(&format!(
                "fov: {name}: VirtualProtect RW failed at {slot_addr:#x}"
            ));
            return false;
        };
        unsafe { std::ptr::write_volatile(slot_addr as *mut usize, new_fn) };
    }
    true
}

mod context {
    use super::*;

    const LOCAL_PLAYER: usize = 0x0ab5_6e38;
    const PED_COMP_STRIDE: usize = 0x0abb_eecc;
    const PED_COMP_MAP: usize = 0x0abb_eed8;
    const PED_COMP_POOLS: usize = 0x0abb_eee8;
    const PED_COMP_VEH_ALT: usize = 0x46;
    const PED_COMP_VEHICLE: usize = 0x47;
    const PED_IN_VEHICLE_BIT: u32 = 0x20;
    const ENTITY_TYPE_VEHICLE: u8 = 2;
    const ENTITY_TYPE_PED: u8 = 3;
    const INVALID_HANDLE_IDX: u32 = 0x0001_ffff;
    const POLL: Duration = Duration::from_millis(50);

    static STARTED: AtomicBool = AtomicBool::new(false);

    fn ptr_ok(at: u64) -> bool {
        at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
    }

    fn ped_comp(base: u64, handle: u32, comp_id: usize) -> Option<u64> {
        if handle & 0x003e_0000 != 0x0006_0000 {
            return None;
        }
        let idx = (handle & INVALID_HANDLE_IDX) as u64;
        if idx == u64::from(INVALID_HANDLE_IDX) {
            return None;
        }
        let stride = crate::read_mem::<u32>((base + PED_COMP_STRIDE as u64) as usize)? as u64;
        let map = crate::read_mem::<u64>((base + PED_COMP_MAP as u64) as usize)?;
        let pools = crate::read_mem::<u64>((base + PED_COMP_POOLS as u64) as usize)?;
        if !(1..=512).contains(&stride)
            || comp_id as u64 >= stride
            || map < 0x1_0000
            || map & 1 != 0
            || !ptr_ok(pools)
        {
            return None;
        }
        let slot = crate::read_mem::<u16>((map + 2 * (idx * stride + comp_id as u64)) as usize)?;
        if slot == 0xffff {
            return None;
        }
        let pool = crate::read_mem::<u64>((pools + comp_id as u64 * 16) as usize)?;
        let size = crate::read_mem::<u64>((pools + comp_id as u64 * 16 + 8) as usize)?;
        if !ptr_ok(pool) || !(1..=0x4_0000).contains(&size) {
            return None;
        }
        let comp = pool.checked_add(u64::from(slot).checked_mul(size)?)?;
        ptr_ok(comp).then_some(comp)
    }

    fn is_vehicle(raw: u64) -> bool {
        let veh = raw & !0x0f;
        ptr_ok(veh) && crate::read_mem::<u8>((veh + 0x30) as usize) == Some(ENTITY_TYPE_VEHICLE)
    }

    fn in_vehicle_now(base: usize) -> Option<bool> {
        let base = base as u64;
        let player = crate::read_mem::<u64>((base + LOCAL_PLAYER as u64) as usize)?;
        if !ptr_ok(player) || crate::read_mem::<u8>((player + 0x30) as usize)? != ENTITY_TYPE_PED {
            return None;
        }
        let handle = crate::read_mem::<u32>((player + 0x9c) as usize)?;
        if let Some(comp) = ped_comp(base, handle, PED_COMP_VEHICLE)
            && crate::read_mem::<u32>((comp + 0x10) as usize)
                .is_some_and(|flags| flags & PED_IN_VEHICLE_BIT != 0)
            && crate::read_mem::<u64>((comp + 0x898) as usize).is_some_and(is_vehicle)
        {
            return Some(true);
        }
        if let Some(comp) = ped_comp(base, handle, PED_COMP_VEH_ALT)
            && crate::read_mem::<u8>((comp + 0xdb2) as usize).is_some_and(|b| b & 1 != 0)
            && crate::read_mem::<u64>((comp + 0xda0) as usize).is_some_and(is_vehicle)
        {
            return Some(true);
        }
        Some(false)
    }

    pub fn start(base: usize) {
        if STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("villain-fpv-fov".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(POLL);
                    let veh = in_vehicle_now(base).unwrap_or(false);
                    IN_VEHICLE.store(veh, Ordering::Relaxed);
                }
            });
    }
}

pub fn install(base: usize) -> usize {
    let hooks: [usize; 3] = [
        hk_fin0 as *const () as usize,
        hk_fin1 as *const () as usize,
        hk_fin2 as *const () as usize,
    ];
    let mut done = 0usize;
    for (i, r) in ROUTINES.iter().enumerate() {
        let target = base + r.rva;
        let Some(cur) = crate::read_mem::<[u8; 9]>(target) else {
            continue;
        };
        if cur != r.prologue {
            crate::log(&format!(
                "fov: {} +{:#x} prologue mismatch; skipped",
                r.name, r.rva
            ));
            continue;
        }
        if unsafe {
            patch_vtable_slot_chain(r.name, base + r.vtable_rva, r.slot, hooks[i], &ORIG[i])
        } {
            done += 1;
        }
    }
    if done > 0 {
        TITLE_BASE.store(base, Ordering::Release);
        context::start(base);
        crate::log(&format!(
            "fov: hooked {done}/3 gameplay camera vtable slots (chains any built-in FOV when set to default)"
        ));
    }
    done
}

/// Parses `/proc/self/maps` to recover the existing page protection bits for `addr`.
#[cfg(unix)]
fn parse_proc_maps_prot(maps: &str, addr: usize) -> Option<core::ffi::c_int> {
    for line in maps.lines() {
        let mut parts = line.split_whitespace();
        let range = parts.next()?;
        let perms = parts.next()?;
        let (start_s, end_s) = range.split_once('-')?;
        let start = usize::from_str_radix(start_s, 16).ok()?;
        let end = usize::from_str_radix(end_s, 16).ok()?;
        if addr >= start && addr < end {
            let b = perms.as_bytes();
            let mut prot = 0;
            if b.first() == Some(&b'r') {
                prot |= sys::PROT_READ;
            }
            if b.get(1) == Some(&b'w') {
                prot |= sys::PROT_WRITE;
            }
            if b.get(2) == Some(&b'x') {
                prot |= sys::PROT_EXEC;
            }
            return Some(prot);
        }
    }
    None
}

#[cfg(unix)]
fn page_prot(page: usize) -> core::ffi::c_int {
    std::fs::read_to_string("/proc/self/maps")
        .ok()
        .and_then(|maps| parse_proc_maps_prot(&maps, page))
        .unwrap_or(sys::PROT_READ)
}

/// The two libc calls this module needs, declared here instead of pulling in the `libc` crate.
#[cfg(unix)]
mod sys {
    use core::ffi::{c_int, c_void};

    pub const PROT_READ: c_int = 1;
    pub const PROT_WRITE: c_int = 2;
    pub const PROT_EXEC: c_int = 4;

    unsafe extern "C" {
        pub fn mprotect(addr: *mut c_void, len: usize, prot: c_int) -> c_int;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Runs one second and returns the last FOV. Fails on a jump or a rush.
    fn ease_for_a_second(
        ease: &mut FirstPersonEase,
        now: &mut f64,
        (row, chosen, stock, phone): (Cam, f32, f32, bool),
        end: f32,
    ) {
        let start = ease.out;
        let mut prev = start;
        for i in 0..60 {
            *now += 1.0 / 60.0;
            let v = ease.apply(row, chosen, stock, phone, true, *now);
            assert!((v - prev).abs() < 1.0, "jumped from {prev} to {v}");
            assert!(i != 20 || (v - end).abs() > 0.3 * (start - end).abs());
            prev = v;
        }
        assert!((prev - end).abs() < 1e-3, "ended at {prev}, not {end}");
    }

    #[test]
    fn phone_eases_the_fov_to_stock_and_back() {
        let (chosen, stock) = (79.0, 50.0);
        for row in [Cam::FirstVehicle, Cam::FirstFoot] {
            let mut ease = FirstPersonEase::new();
            let mut now = 100.0;
            assert_eq!(ease.apply(row, chosen, stock, false, true, now), chosen);
            ease_for_a_second(&mut ease, &mut now, (row, chosen, stock, true), stock);
            ease_for_a_second(&mut ease, &mut now, (row, chosen, stock, false), chosen);
            // A half-second stutter must not finish it in one frame.
            now += 0.5;
            assert!(chosen - ease.apply(row, chosen, stock, true, true, now) < 1.0);
            // Coming from another camera with the phone already out.
            now += 5.0;
            let v = ease.apply(row, chosen, stock, true, true, now);
            assert!((v - stock).abs() < 1e-3);
            // A chosen FOV narrower than the game's own is left alone.
            assert_eq!(ease.apply(row, 45.0, stock, true, true, now + 0.01), 45.0);
        }
    }

    #[test]
    fn getting_in_and_out_eases_between_the_two_fovs() {
        let (foot, car) = (55.0, 79.0);
        let mut ease = FirstPersonEase::new();
        let mut now = 100.0;
        assert_eq!(
            ease.apply(Cam::FirstFoot, foot, 50.0, false, true, now),
            foot
        );
        ease_for_a_second(
            &mut ease,
            &mut now,
            (Cam::FirstVehicle, car, 50.0, false),
            car,
        );
        ease_for_a_second(
            &mut ease,
            &mut now,
            (Cam::FirstFoot, foot, 50.0, false),
            foot,
        );
        // With no FOV set, the game's own change goes through untouched.
        now += 0.01;
        let v = ease.apply(Cam::FirstVehicle, 60.0, 60.0, false, false, now);
        assert_eq!(v, 60.0);
    }

    #[test]
    fn parse_proc_maps_restores_exact_page_permissions() {
        let maps = "\
00400000-00410000 r--p 00000000 08:01 123 /app\n\
00410000-00420000 r-xp 00010000 08:01 123 /app\n\
00420000-00430000 rw-p 00020000 08:01 123 /app\n\
7f0000000000-7f0000004000 rwxp 00000000 00:00 0 [anon]\n";
        assert_eq!(
            parse_proc_maps_prot(maps, 0x0040_1000),
            Some(sys::PROT_READ)
        );
        assert_eq!(
            parse_proc_maps_prot(maps, 0x0041_2000),
            Some(sys::PROT_READ | sys::PROT_EXEC)
        );
        assert_eq!(
            parse_proc_maps_prot(maps, 0x0042_0000),
            Some(sys::PROT_READ | sys::PROT_WRITE)
        );
        assert_eq!(
            parse_proc_maps_prot(maps, 0x7f00_0000_1000),
            Some(sys::PROT_READ | sys::PROT_WRITE | sys::PROT_EXEC)
        );
        assert_eq!(parse_proc_maps_prot(maps, 0x0050_0000), None);
    }
}
