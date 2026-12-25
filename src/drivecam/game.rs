#![allow(dead_code)]
//! First-person driving camera dynamics by Stygia (fp-drivecam v0.6.3,
//! github.com/reqlay/fp-drivecam, MIT, Copyright (c) 2026 reqlay).
// Copyright (c) 2026 reqlay
// SPDX-License-Identifier: MIT

use super::physics::{Gearbox, Pose, Vec3};
unsafe fn read<T: Copy>(at: u64) -> Option<T> {
    crate::read_mem::<T>(at as usize)
}

// Build 1.0.2.1 RVAs and struct offsets
pub(crate) const EXPECTED_SIZE_OF_IMAGE: u32 = 0x0b06_d000;
pub const CAM_FINALIZE_CALL_SITE: usize = 0x0420_c5a1;
pub const CAM_FINALIZE_CALL_TARGET: usize = 0x00fb_cf70;
pub const CAM_FINALIZE_CALL_BYTES: [u8; 5] = [0xe8, 0xca, 0x09, 0xdb, 0xfc];

pub const VIEW_STATE_CYCLE_CHECK_SITE: usize = 0x0422_42f0;
pub const VIEW_STATE_CYCLE_CHECK_TARGET: usize = 0x0014_c9a0;
pub const VIEW_STATE_CYCLE_CHECK_BYTES: [u8; 5] = [0xe8, 0xab, 0x86, 0xf2, 0xfb];

pub const PROMPT_CAM_CYCLE_UPDATE_LABEL_SLOT: usize = 0x0649_0738;
pub const PROMPT_CAM_CYCLE_UPDATE_LABEL_ORIG: usize = 0x036c_a450;
pub const PROMPT_CAM_CYCLE_CAN_ACTIVATE_SLOT: usize = 0x0649_0750;
pub const PROMPT_CAM_CYCLE_CAN_ACTIVATE_ORIG: usize = 0x036c_a710;

pub const VIEW_STATE_PRESET_COUNT_AT: usize = 0x84;
pub const VIEW_STATE_PRESET_0_AT: usize = 0x88;
pub const VIEW_STATE_PRESET_1_AT: usize = 0x8c;
pub const VIEW_STATE_MODE_AT: usize = 0x98;
pub const VIEW_STATE_ACTIVE_IDX_AT: usize = 0xf0;
const FIRST_PERSON_MODE: u32 = 2;

const GET_VIEW_STATE_FN: usize = 0x0504_7900;
const PROMPT_MGR_GLOBAL: usize = 0x0a9b_3e18;
const PROMPT_FIRED_COUNT_AT: usize = 0xe94;
const PROMPT_FIRED_LIST_AT: usize = 0xe98;
const CAM_CYCLE_PROMPT_HASH: u32 = 0xbd4a_4d8d;
const CAM_CYCLE_ALT_PROMPT_HASH: u32 = 0xb363_75c2;

const TIMER_GAME_MS: usize = 0x0abb_ef40;
const TIMER_TIME_STEP: usize = 0x0abb_ef4c;

pub const CAM_RIGHT_AT: usize = 0x20;
pub const CAM_FWD_AT: usize = 0x30;
pub const CAM_UP_AT: usize = 0x40;
pub const CAM_POS_AT: usize = 0x50;
pub const CAM_ZOOM_X_AT: usize = 0x1b20;
const CAM_FP_VTABLE: usize = 0x065b_5f10;
const CAM_FP_ANCHOR_OFF: u64 = 0x920;
pub const CAM_FP_ANCHOR_UPDATE_SLOT: usize = 0x065b_88c8;
pub const CAM_FP_ANCHOR_UPDATE_ORIG: usize = 0x020b_7ac0;
pub const CAM_FP_ANCHOR_CUR_POS_OFF: usize = 0x10;
pub const CAM_FP_ANCHOR_TGT_POS_OFF: usize = 0x60;
const CAM_LOOK_HELPER_OFF: u64 = 0x1080;
const CAM_LOOK_HELPER_VTABLE: usize = 0x065b_8c00;
const CAM_LOOK_LAST_MS_AT: u64 = 0x1b80;
const CAM_LOOK_ACTIVE_AT: u64 = 0x1b84;

const UI_FRONTEND_ACTIVE: usize = 0x0984_8c01;
const UI_HUD_MGR: usize = 0x0999_abd8;
const HUD_CELLPHONE: u32 = 0xc44a_10d7;
const USER_PAUSE: usize = 0x0abb_e2e0;
const MENU_PAUSE: usize = 0x0abb_e2e1;
const SYS_PAUSE: usize = 0x0744_6278;
const LOCAL_PLAYER: usize = 0x0ab5_6e38;
pub const CAM_GAMEPLAY_DIRECTOR: usize = 0x099f_ece8;
const CAM_DOMINANT_DIRECTOR: usize = 0x098c_14e8;
const CAM_DIRECTOR_STACK_COUNT: usize = 0x098c_14f4;
const CAM_DIRECTOR_STACK: usize = 0x098c_14f8;

/// Holds the globals of one entity component store and the handle type it serves.
struct CompStore {
    stride: usize,
    map: usize,
    pools: usize,
    handle_type: u32,
}

const PED_COMPS: CompStore = CompStore {
    stride: 0x0abb_eecc,
    map: 0x0abb_eed8,
    pools: 0x0abb_eee8,
    handle_type: 0x0006_0000,
};
const VEH_COMPS: CompStore = CompStore {
    stride: 0x0abb_dfe4,
    map: 0x0abb_dff0,
    pools: 0x0abb_e000,
    handle_type: 0x0004_0000,
};
const VEH_COMP_BRAKE: usize = 0x0c;
const VEH_COMP_TRANSMISSION: usize = 0x10;
const VEH_COMP_POWERTRAIN: usize = 0x12;
const VEH_COMP_DRAW: usize = 0x1e;
const POWER_FLAGS_OFF: u64 = 0x10;
const POWER_ENGINE_RUNNING_BIT: u8 = 0x04;
const POWER_ENGINE_COUNT_OFF: u64 = 0xec;
const POWER_ENGINES_OFF: u64 = 0xf0;
// rad/s, written by the drivetrain solver
const ENGINE_SPEED_OFF: u64 = 0x34;
const TRANS_THROTTLE_OFF: u64 = 0x70;
const TRANS_GEAR_OFF: u64 = 0xd4;
const TRANS_NEXT_GEAR_OFF: u64 = 0xdc;
const TRANS_FIRST_GEAR_OFF: u64 = 0xf8;
/// Gearbox object inside the transmission component. The gearbox update hook sees the engaged,
/// wanted and first gear at +0xc4/+0xcc/+0xe8, exactly 0x10 below the component offsets above.
const TRANS_GEARBOX_OFF: u64 = 0x10;
const PED_COMP_EQUIPPED: usize = 0x19;
const PED_COMP_VEH_ALT: usize = 0x46;
const PED_COMP_VEHICLE: usize = 0x47;
const PED_EQUIPPED_HAND_SLOTS: [u64; 2] = [0x90, 0xb8];
const EQUIP_SLOT_ITEM_OFF: u64 = 0x20;
const EQUIP_ITEM_WEAPON_OFF: u64 = 0x28;
const WEAPON_INFO_OFF: u64 = 0x10;
const WEAPON_INFO_NON_WEAPON_BYTE_OFF: u64 = 0x34f;
const WEAPON_INFO_NON_WEAPON_BIT: u8 = 0x20;
const WEAPON_INFO_UNARMED_BYTE_OFF: u64 = 0x351;
const WEAPON_INFO_UNARMED_BIT: u8 = 0x80;
const PED_IN_VEHICLE_BIT: u32 = 0x20;
const INVALID_HANDLE_IDX: u32 = 0x0001_ffff;

const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_PED: u8 = 3;
const MODEL_TYPE_MASK: u8 = 0x07;
const MODEL_TYPE_VEHICLE: u8 = 5;
const VEH_MODEL_TYPE_OFF: u64 = 0x1dc;
// CVehicle -> phInst (+0x38) -> phArchetype (+0x08) -> phBoundComposite (+0x20, type 6)
const VEH_PH_INST_OFF: u64 = 0x38;
const PH_INST_ARCH_OFF: u64 = 0x08;
const PH_ARCH_BOUND_OFF: u64 = 0x20;
const PH_BOUND_TYPE_OFF: u64 = 0x10;
const PH_BOUND_GEOMETRY_TYPE: u8 = 4;
const PH_BOUND_COMPOSITE_TYPE: u8 = 6;
const PH_BOUND_MAX_OFF: u64 = 0x20;
const PH_BOUND_MIN_OFF: u64 = 0x30;
const PH_COMP_BOUNDS_OFF: u64 = 0x70;
const PH_COMP_MAX_BOUNDS_OFF: u64 = 0x98;
const PH_COMP_NUM_BOUNDS_OFF: u64 = 0x9a;
// eVehicleType: 1 plane, 2 quadbike, 5 heli, 6 blimp, 7 bike, 8 bicycle, 9 boat/jetski, 10 kayak
const VEH_TYPE_PLANE: u32 = 1;
const VEH_TYPE_QUAD: u32 = 2;
const VEH_TYPE_HELI: u32 = 5;
const VEH_TYPE_BLIMP: u32 = 6;
const VEH_TYPE_BIKE: u32 = 7;
const VEH_TYPE_BICYCLE: u32 = 8;
const VEH_TYPE_BOAT: u32 = 9;
const VEH_TYPE_KAYAK: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleClass {
    Car,
    Motorbike,
    Bicycle,
    Quad,
    Watercraft,
    Plane,
    Helicopter,
}

impl VehicleClass {
    pub fn is_two_wheeler(self) -> bool {
        matches!(self, Self::Motorbike | Self::Bicycle)
    }

    pub fn is_open_bars(self) -> bool {
        matches!(self, Self::Motorbike | Self::Bicycle | Self::Quad)
    }

    pub fn is_watercraft(self) -> bool {
        matches!(self, Self::Watercraft)
    }

    pub fn is_aircraft(self) -> bool {
        matches!(self, Self::Plane | Self::Helicopter)
    }

    pub fn uses_horizontal_freelook(self) -> bool {
        !matches!(self, Self::Car | Self::Plane)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LookInput {
    pub last_ms: u32,
    pub active: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ActiveVehicle {
    pub ptr: u64,
    pub veh_type: u32,
    pub class: VehicleClass,
    pub armed: bool,
    pub bike_peek_scale: f32,
    pub director_weight: f32,
    pub pose: Pose,
    pub gearbox: Option<Gearbox>,
}

// fwEntity Mat34V (+0x40..+0x7F); 32 m sector (i16, i16) packed at +0x7C..+0x7F
const ENT_RIGHT_AT: u64 = 0x40;
const ENT_FWD_AT: u64 = 0x50;
const ENT_UP_AT: u64 = 0x60;
const ENT_POS_AT: u64 = 0x70;
pub const SECTOR_SIZE_M: f64 = 32.0;

pub fn ptr_ok(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
}

fn ptr_ok_u16(at: u64) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 1) == 0
}

pub unsafe fn game_time(base: usize) -> (u32, f32) {
    unsafe {
        let ms = ((base + TIMER_GAME_MS) as *const u32).read_unaligned();
        let step = ((base + TIMER_TIME_STEP) as *const f32).read_unaligned();
        (ms, step)
    }
}

pub unsafe fn fp_vehicle_toggle_view_state(base: usize, include_aircraft: bool) -> Option<*mut u8> {
    unsafe {
        if phone_active(base)
            || !gameplay_dominant(base)
            || player_vehicle(base, include_aircraft).is_none()
        {
            return None;
        }
        let get_vs =
            std::mem::transmute::<usize, extern "C" fn() -> *mut u8>(base + GET_VIEW_STATE_FN);
        let vs = get_vs();
        if !ptr_ok(vs as u64) {
            return None;
        }
        let mode = vs.add(VIEW_STATE_MODE_AT).cast::<u32>().read_unaligned();
        let count = vs
            .add(VIEW_STATE_PRESET_COUNT_AT)
            .cast::<u32>()
            .read_unaligned();
        (mode == FIRST_PERSON_MODE && count < 2).then_some(vs)
    }
}

pub unsafe fn cam_cycle_prompt_fired(base: usize) -> bool {
    unsafe {
        let mgr = ((base + PROMPT_MGR_GLOBAL) as *const u64).read_unaligned();
        if !ptr_ok(mgr) {
            return false;
        }
        let (Some(count), Some(list)) = (
            read::<u32>(mgr + PROMPT_FIRED_COUNT_AT as u64),
            read::<u64>(mgr + PROMPT_FIRED_LIST_AT as u64),
        ) else {
            return false;
        };
        if count == 0 || !ptr_ok(list) {
            return false;
        }
        let f = std::mem::transmute::<usize, extern "C" fn(u32, u64, u32) -> u8>(
            base + VIEW_STATE_CYCLE_CHECK_TARGET,
        );
        f(count, list, CAM_CYCLE_PROMPT_HASH) != 0 || f(count, list, CAM_CYCLE_ALT_PROMPT_HASH) != 0
    }
}

#[derive(Clone, Copy)]
pub struct VehicleSeat {
    pub ptr: u64,
    pub class: VehicleClass,
    pub model_hash: u32,
    pub pose: Pose,
    pub paused: bool,
}

/// Returns the active vehicle seat without reading weapon or gearbox state, preserving pause state so callers can hold offsets.
pub unsafe fn active_vehicle_seat(base: usize, include_aircraft: bool) -> Option<VehicleSeat> {
    unsafe {
        let director_weight = gameplay_director_weight(base);
        if director_weight <= 0.001 {
            return None;
        }
        let paused = !in_play(base);
        let (veh, _, _, class) = player_vehicle_raw(base, include_aircraft)?;
        let model_hash = vehicle_model_hash(veh).unwrap_or(0);
        let pose = read_entity_pose(veh)?;
        Some(VehicleSeat {
            ptr: veh,
            class,
            model_hash,
            pose,
            paused,
        })
    }
}

/// Reads the vehicle's current seat class + model hash even when the idle/cinematic camera is active.
pub unsafe fn player_vehicle_seat_identity(base: usize) -> Option<(VehicleClass, u32)> {
    unsafe {
        let (veh, _, _, class) = player_vehicle_raw(base, true)?;
        let model_hash = vehicle_model_hash(veh).unwrap_or(0);
        Some((class, model_hash))
    }
}

/// Returns true when `comp` is the embedded anchor component (`+0x920`) inside a `camFirstPerson` instance.
pub unsafe fn is_fp_anchor_component(base: usize, comp: *const u8) -> bool {
    unsafe {
        let comp_ptr = comp as u64;
        if !ptr_ok(comp_ptr) {
            return false;
        }
        let cam_ptr = comp_ptr - CAM_FP_ANCHOR_OFF;
        ptr_ok(cam_ptr) && read::<u64>(cam_ptr) == Some((base + CAM_FP_VTABLE) as u64)
    }
}

/// Adds a world-space delta to a packed 32 m sector position `(lx, ly, z, [sec_x, sec_y])`.
pub fn add_packed_pos_offset(pos: [f32; 3], sec: [i16; 2], delta: Vec3) -> ([f32; 3], [i16; 2]) {
    let x = pos[0] + delta.x;
    let y = pos[1] + delta.y;
    let z = pos[2] + delta.z;
    let qx = (x / SECTOR_SIZE_M as f32).trunc();
    let qy = (y / SECTOR_SIZE_M as f32).trunc();
    let rx = x - qx * SECTOR_SIZE_M as f32;
    let ry = y - qy * SECTOR_SIZE_M as f32;
    (
        [rx, ry, z],
        [
            sec[0].wrapping_add(qx as i16),
            sec[1].wrapping_add(qy as i16),
        ],
    )
}

/// Shifts a packed 32 m sector position in place by `delta`.
pub unsafe fn shift_packed_pos(addr: *mut u8, delta: Vec3) {
    unsafe {
        let p = addr as u64;
        if !ptr_ok(p) || !delta.is_finite() {
            return;
        }
        let Some(pos) = read::<[f32; 3]>(p) else {
            return;
        };
        if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
            return;
        }
        let Some(sec) = read::<[i16; 2]>(p + 12) else {
            return;
        };
        let (new_pos, new_sec) = add_packed_pos_offset(pos, sec, delta);
        addr.cast::<[f32; 3]>().write_unaligned(new_pos);
        addr.add(12).cast::<[i16; 2]>().write_unaligned(new_sec);
    }
}

pub unsafe fn active_vehicle(base: usize, include_aircraft: bool) -> Option<ActiveVehicle> {
    unsafe {
        let director_weight = gameplay_director_weight(base);
        if director_weight <= 0.001 {
            return None;
        }
        let (veh, handle, veh_type, class) = player_vehicle(base, include_aircraft)?;
        let pose = read_entity_pose(veh)?;
        let armed = ped_is_armed(base, handle);
        let bike_peek_scale = if class == VehicleClass::Motorbike {
            bike_peek_scale(veh)
        } else {
            1.0
        };
        let geared = matches!(
            class,
            VehicleClass::Car | VehicleClass::Motorbike | VehicleClass::Quad
        );
        Some(ActiveVehicle {
            ptr: veh,
            veh_type,
            class,
            armed,
            bike_peek_scale,
            director_weight,
            pose,
            gearbox: if geared { gearbox(base, veh) } else { None },
        })
    }
}

/// Returns the player's vehicle, ped handle, vehicle type and class while in gameplay in an eligible vehicle.
unsafe fn player_vehicle(
    base: usize,
    include_aircraft: bool,
) -> Option<(u64, u32, u32, VehicleClass)> {
    unsafe {
        if !in_play(base) {
            return None;
        }
        player_vehicle_raw(base, include_aircraft)
    }
}

unsafe fn player_vehicle_raw(
    base: usize,
    include_aircraft: bool,
) -> Option<(u64, u32, u32, VehicleClass)> {
    unsafe {
        let player = global::<u64>(base, LOCAL_PLAYER)?;
        if !ptr_ok(player) || read::<u8>(player + 0x30)? != ENTITY_TYPE_PED {
            return None;
        }
        let handle = read::<u32>(player + 0x9c)?;
        let veh = vehicle_ped_is_in(base, handle)?;
        let veh_type = vehicle_type(veh).unwrap_or(0);
        let class = match veh_type {
            VEH_TYPE_PLANE if include_aircraft => VehicleClass::Plane,
            VEH_TYPE_HELI if include_aircraft => VehicleClass::Helicopter,
            VEH_TYPE_PLANE | VEH_TYPE_HELI | VEH_TYPE_BLIMP => return None,
            VEH_TYPE_QUAD => VehicleClass::Quad,
            VEH_TYPE_BIKE => VehicleClass::Motorbike,
            VEH_TYPE_BICYCLE => VehicleClass::Bicycle,
            VEH_TYPE_BOAT | VEH_TYPE_KAYAK => VehicleClass::Watercraft,
            _ => VehicleClass::Car,
        };
        Some((veh, handle, veh_type, class))
    }
}

/// Reads a title global through the host's checked read. The overlay calls these from the present
/// thread, where an unreadable page has to mean "no data" and not an access violation.
fn global<T: Copy>(base: usize, rva: usize) -> Option<T> {
    crate::read_mem::<T>(base.checked_add(rva)?)
}

unsafe fn in_play(base: usize) -> bool {
    [UI_FRONTEND_ACTIVE, USER_PAUSE, MENU_PAUSE, SYS_PAUSE]
        .into_iter()
        .all(|flag| global::<u8>(base, flag) == Some(0))
        && global::<u64>(base, LOCAL_PLAYER).is_some_and(|player| player != 0)
}

unsafe fn gameplay_dominant(base: usize) -> bool {
    let dom = global::<u64>(base, CAM_DOMINANT_DIRECTOR);
    let gp = global::<u64>(base, CAM_GAMEPLAY_DIRECTOR);
    gp.is_some_and(ptr_ok) && dom == gp
}

/// Returns the gameplay director's composite render weight in `0..=1` from the finalized director stack.
unsafe fn gameplay_director_weight(base: usize) -> f32 {
    unsafe {
        let gp = global::<u64>(base, CAM_GAMEPLAY_DIRECTOR).unwrap_or(0);
        if !ptr_ok(gp) {
            return 0.0;
        }
        let count = global::<u32>(base, CAM_DIRECTOR_STACK_COUNT).unwrap_or(0);
        if count > 8 {
            return if gameplay_dominant(base) { 1.0 } else { 0.0 };
        }
        let mut total = 0.0f32;
        for i in 0..usize::try_from(count).unwrap_or(0) {
            let entry = (base + CAM_DIRECTOR_STACK + i * 16) as u64;
            if let (Some(ptr), Some(w)) = (read::<u64>(entry), read::<f32>(entry + 8))
                && ptr == gp
                && w.is_finite()
            {
                total += w.clamp(0.0, 1.0);
            }
        }
        total.clamp(0.0, 1.0)
    }
}

/// True while the player is looking through the gameplay camera with the game unpaused: false
/// in the pause menu and map, and while a cutscene or Photo Studio camera director has the view.
/// Also returns the two inputs for logging.
pub unsafe fn gameplay_view(base: usize) -> (bool, bool, f32) {
    unsafe {
        let play = in_play(base);
        let weight = gameplay_director_weight(base);
        (play && weight >= 0.5, play, weight)
    }
}

/// Reads `LookInputBlock` from `camFirstPerson`'s embedded look helper after verifying its vtable.
pub unsafe fn look_input(base: usize, cam: *const u8) -> Option<LookInput> {
    unsafe {
        let cam_ptr = cam as u64;
        if !ptr_ok(cam_ptr) {
            return None;
        }
        let vtbl = read::<u64>(cam_ptr + CAM_LOOK_HELPER_OFF)?;
        if vtbl != (base + CAM_LOOK_HELPER_VTABLE) as u64 {
            return None;
        }
        let last_ms = read::<u32>(cam_ptr + CAM_LOOK_LAST_MS_AT)?;
        let active = read::<u8>(cam_ptr + CAM_LOOK_ACTIVE_AT)? != 0;
        Some(LookInput { last_ms, active })
    }
}

pub unsafe fn phone_active(base: usize) -> bool {
    unsafe {
        let mgr = global::<u64>(base, UI_HUD_MGR).unwrap_or(0);
        ptr_ok(mgr) && hud_phone_visible(mgr).unwrap_or(false)
    }
}

unsafe fn hud_phone_visible(mgr: u64) -> Option<bool> {
    unsafe {
        let entries = read::<u64>(mgr + 0x20)?;
        let count = read::<u16>(mgr + 0x28)? as usize;
        if !(1..=4096).contains(&count) || !ptr_ok(entries) {
            return Some(false);
        }
        let (mut lo, mut hi) = (0usize, count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let entry = entries + (mid * 16) as u64;
            let hash = read::<u32>(entry)?;
            match hash.cmp(&HUD_CELLPHONE) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let comp = read::<u64>(entry + 8)?;
                    if !ptr_ok(comp) {
                        return Some(false);
                    }
                    if read::<u8>(comp + 0x3a)? != 2 || read::<u16>(comp + 0x38)? != 0 {
                        return Some(false);
                    }
                    let vis = read::<u32>(comp + 0x34)?;
                    return Some((vis & 2) != 0 || (vis & 1) == 0);
                }
            }
        }
        Some(false)
    }
}

unsafe fn comp_with_size(
    base: usize,
    store: &CompStore,
    handle: u32,
    comp_id: usize,
) -> Option<(u64, u64)> {
    if (handle & 0x003e_0000) != store.handle_type {
        return None;
    }
    let ent_idx = (handle & INVALID_HANDLE_IDX) as usize;
    if ent_idx == INVALID_HANDLE_IDX as usize {
        return None;
    }
    unsafe {
        let stride = read::<u32>((base + store.stride) as u64)? as usize;
        let map = read::<u64>((base + store.map) as u64)?;
        let pools = read::<u64>((base + store.pools) as u64)?;
        if !(1..=512).contains(&stride) || comp_id >= stride || !ptr_ok_u16(map) || !ptr_ok(pools) {
            return None;
        }
        let slot = read::<u16>(map + ((ent_idx * stride + comp_id) * 2) as u64)?;
        if slot == 0xffff {
            return None;
        }
        let pool_base = read::<u64>(pools + (comp_id * 16) as u64)?;
        let elem_size = read::<u64>(pools + (comp_id * 16 + 8) as u64)?;
        if !ptr_ok(pool_base) || !(1..=0x4_0000).contains(&elem_size) {
            return None;
        }
        let comp = pool_base.checked_add(u64::from(slot).checked_mul(elem_size)?)?;
        ptr_ok(comp).then_some((comp, elem_size))
    }
}

unsafe fn ped_comp(base: usize, ped_handle: u32, comp_id: usize) -> Option<u64> {
    unsafe { comp_with_size(base, &PED_COMPS, ped_handle, comp_id).map(|(c, _)| c) }
}

/// Reads the gearbox and the first engine's speed.
unsafe fn gearbox(base: usize, veh: u64) -> Option<Gearbox> {
    unsafe {
        let handle = read::<u32>(veh + 0x9c)?;
        let (power, _) = comp_with_size(base, &VEH_COMPS, handle, VEH_COMP_POWERTRAIN)?;
        let (trans, _) = comp_with_size(base, &VEH_COMPS, handle, VEH_COMP_TRANSMISSION)?;
        if read::<u32>(power + POWER_ENGINE_COUNT_OFF)? == 0 {
            return None;
        }
        let engine = read::<u64>(power + POWER_ENGINES_OFF).filter(|&p| ptr_ok(p))?;
        let gb = Gearbox {
            gear: read(trans + TRANS_GEAR_OFF)?,
            next: read(trans + TRANS_NEXT_GEAR_OFF)?,
            first: read(trans + TRANS_FIRST_GEAR_OFF)?,
            throttle: read(trans + TRANS_THROTTLE_OFF)?,
            engine_speed: read(engine + ENGINE_SPEED_OFF)?,
        };
        (gb.throttle.is_finite() && gb.engine_speed.is_finite()).then_some(gb)
    }
}

unsafe fn hand_slot_is_armed(slot: u64) -> bool {
    unsafe {
        if !ptr_ok(slot) {
            return false;
        }
        let Some(item) = read::<u64>(slot + EQUIP_SLOT_ITEM_OFF).filter(|&p| ptr_ok(p)) else {
            return false;
        };
        let Some(weapon) = read::<u64>(item + EQUIP_ITEM_WEAPON_OFF).filter(|&p| ptr_ok(p)) else {
            return false;
        };
        let Some(info) = read::<u64>(weapon + WEAPON_INFO_OFF).filter(|&p| ptr_ok(p)) else {
            return false;
        };
        let Some(unarmed) = read::<u8>(info + WEAPON_INFO_UNARMED_BYTE_OFF) else {
            return false;
        };
        let Some(non_weapon) = read::<u8>(info + WEAPON_INFO_NON_WEAPON_BYTE_OFF) else {
            return false;
        };
        (unarmed & WEAPON_INFO_UNARMED_BIT) == 0 && (non_weapon & WEAPON_INFO_NON_WEAPON_BIT) == 0
    }
}

unsafe fn ped_is_armed(base: usize, ped_handle: u32) -> bool {
    unsafe {
        let Some((comp, elem_size)) =
            comp_with_size(base, &PED_COMPS, ped_handle, PED_COMP_EQUIPPED)
        else {
            return false;
        };
        PED_EQUIPPED_HAND_SLOTS.iter().any(|&off| {
            elem_size >= off + 8
                && read::<u64>(comp + off).is_some_and(|slot| hand_slot_is_armed(slot))
        })
    }
}

/// The title's own checks on a ped (handle, whether to count the walk to the door too): the
/// vehicle they are climbing into, and the one they are climbing out of.
const CLIMBING_INTO: usize = 0x04fd_7720;
const CLIMBING_INTO_HEAD: [u8; 16] = [
    0x56, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd3, 0xe8, 0x13, 0xfe, 0xdf, 0xff, 0x48, 0x85, 0xc0,
];
const CLIMBING_OUT: usize = 0x003a_7840;
const CLIMBING_OUT_HEAD: [u8; 16] = [
    0x56, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd3, 0xe8, 0xf3, 0xfc, 0xa2, 0x04, 0x48, 0x85, 0xc0,
];

/// Where the player is between on foot and in a seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    OnFoot,
    ClimbingIn,
    Seated,
    ClimbingOut,
}

pub fn phase_known(base: usize) -> bool {
    crate::read_mem(base + CLIMBING_INTO) == Some(CLIMBING_INTO_HEAD)
        && crate::read_mem(base + CLIMBING_OUT) == Some(CLIMBING_OUT_HEAD)
}

/// The hash of the player's step in getting in or out (opening the door, pulling a driver out and
/// so on; the checks above go by a list of these).
const PED_VEHICLE_STEP: u64 = 0x4e4;

/// The phase and the title's step in it. `None` without a player.
///
/// # Safety
/// On the title's thread, once [`phase_known`] was true for `base`.
pub unsafe fn vehicle_phase(base: usize) -> Option<(Phase, u32)> {
    type Check = unsafe extern "win64" fn(u32, u32) -> u64;
    unsafe {
        let player = global::<u64>(base, LOCAL_PLAYER)?;
        if !ptr_ok(player) || read::<u8>(player + 0x30)? != ENTITY_TYPE_PED {
            return None;
        }
        let handle = read::<u32>(player + 0x9c)?;
        let is = |at: usize| std::mem::transmute::<usize, Check>(base + at)(handle, 0) != 0;
        let phase = if is(CLIMBING_OUT) {
            Phase::ClimbingOut
        } else if vehicle_ped_is_in(base, handle).is_some() {
            Phase::Seated
        } else if is(CLIMBING_INTO) {
            Phase::ClimbingIn
        } else {
            Phase::OnFoot
        };
        let step = ped_comp(base, handle, PED_COMP_VEHICLE)
            .and_then(|c| read::<u32>(c + PED_VEHICLE_STEP))
            .unwrap_or(0);
        Some((phase, step))
    }
}

unsafe fn vehicle_ped_is_in(base: usize, ped_handle: u32) -> Option<u64> {
    unsafe {
        if let Some(comp) = ped_comp(base, ped_handle, PED_COMP_VEHICLE)
            && let (Some(flags), Some(veh)) = (read::<u32>(comp + 0x10), read::<u64>(comp + 0x898))
        {
            let veh = veh & !0x0f;
            if flags & PED_IN_VEHICLE_BIT != 0
                && ptr_ok(veh)
                && read::<u8>(veh + 0x30) == Some(ENTITY_TYPE_VEHICLE)
            {
                return Some(veh);
            }
        }
        if let Some(comp) = ped_comp(base, ped_handle, PED_COMP_VEH_ALT)
            && read::<u8>(comp + 0xdb2).is_some_and(|f| f & 1 != 0)
            && let Some(veh) = read::<u64>(comp + 0xda0)
        {
            let veh = veh & !0x0f;
            if ptr_ok(veh) && read::<u8>(veh + 0x30) == Some(ENTITY_TYPE_VEHICLE) {
                return Some(veh);
            }
        }
        None
    }
}

unsafe fn vehicle_type(veh: u64) -> Option<u32> {
    unsafe {
        let model_info = read::<u64>(veh + 0x20)?;
        if !ptr_ok(model_info)
            || read::<u8>(model_info + 0x99)? & MODEL_TYPE_MASK != MODEL_TYPE_VEHICLE
        {
            return None;
        }
        read::<u32>(model_info + VEH_MODEL_TYPE_OFF)
    }
}

/// Reads the 32-bit model hash from `veh -> model_info (+0x20) -> +0x60` (verified from `GET_ENTITY_MODEL`).
pub unsafe fn vehicle_model_hash(veh: u64) -> Option<u32> {
    unsafe {
        let model_info = read::<u64>(veh + 0x20)?;
        if !ptr_ok(model_info) {
            return None;
        }
        let hash = read::<u32>(model_info + 0x60)?;
        (hash != 0).then_some(hash)
    }
}

unsafe fn read_vec3(ptr: u64) -> Option<Vec3> {
    unsafe { read::<[f32; 3]>(ptr).map(|[x, y, z]| Vec3::new(x, y, z)) }
}

pub unsafe fn read_entity_pose(entity: u64) -> Option<Pose> {
    unsafe {
        let right = read_vec3(entity + ENT_RIGHT_AT)?.normalized()?;
        let fwd = read_vec3(entity + ENT_FWD_AT)?.normalized()?;
        let up = read_vec3(entity + ENT_UP_AT)?.normalized()?;
        let [x, y, z] = read::<[f32; 3]>(entity + ENT_POS_AT)?;
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return None;
        }
        let [sec_x, sec_y] = read::<[i16; 2]>(entity + ENT_POS_AT + 12)?;
        Some(Pose {
            right,
            fwd,
            up,
            pos: [
                x as f64 + (sec_x as f64) * SECTOR_SIZE_M,
                y as f64 + (sec_y as f64) * SECTOR_SIZE_M,
                z as f64,
            ],
            sector: [sec_x, sec_y],
        })
    }
}

unsafe fn bike_chassis_half_width(bound: u64) -> Option<f32> {
    unsafe {
        let max_bounds = read::<u16>(bound + PH_COMP_MAX_BOUNDS_OFF)?;
        let num_bounds = read::<u16>(bound + PH_COMP_NUM_BOUNDS_OFF)?;
        if num_bounds == 0 || num_bounds > max_bounds || num_bounds > 128 {
            return None;
        }
        let arr = read::<u64>(bound + PH_COMP_BOUNDS_OFF)?;
        if !ptr_ok(arr) {
            return None;
        }
        let mut best_len = 0.0f32;
        let mut best_half_w = None;
        for i in 0..u64::from(num_bounds) {
            let Some(child) = read::<u64>(arr + i * 8).filter(|&c| ptr_ok(c)) else {
                continue;
            };
            if read::<u8>(child + PH_BOUND_TYPE_OFF) != Some(PH_BOUND_GEOMETRY_TYPE) {
                continue;
            }
            let (Some(hi), Some(lo)) = (
                read_vec3(child + PH_BOUND_MAX_OFF),
                read_vec3(child + PH_BOUND_MIN_OFF),
            ) else {
                continue;
            };
            if !hi.is_finite() || !lo.is_finite() {
                continue;
            }
            let half_w = (hi.x - lo.x) * 0.5;
            let len = hi.y - lo.y;
            let height = hi.z - lo.z;
            // Static main chassis child spans across the bike's origin and excludes the steerable fork/bars
            if lo.y < -0.15
                && hi.y > 0.30
                && height >= 0.35
                && (lo.x + hi.x).abs() < 0.15
                && (0.12..=0.65).contains(&half_w)
                && len > best_len
            {
                best_len = len;
                best_half_w = Some(half_w);
            }
        }
        best_half_w
    }
}

unsafe fn composite_bound(veh: u64) -> Option<u64> {
    unsafe {
        let inst = read::<u64>(veh + VEH_PH_INST_OFF).filter(|&p| ptr_ok(p))?;
        let arch = read::<u64>(inst + PH_INST_ARCH_OFF).filter(|&p| ptr_ok(p))?;
        let bound = read::<u64>(arch + PH_ARCH_BOUND_OFF).filter(|&p| ptr_ok(p))?;
        (read::<u8>(bound + PH_BOUND_TYPE_OFF)? == PH_BOUND_COMPOSITE_TYPE).then_some(bound)
    }
}

/// Reads the motorbike's main chassis collision child (excluding handlebars and
/// visual mirrors) and returns a wheelie side-peek scale.
unsafe fn bike_peek_scale(veh: u64) -> f32 {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
    static CACHED_BOUND: AtomicU64 = AtomicU64::new(0);
    static CACHED_SCALE: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

    unsafe {
        let Some(bound) = composite_bound(veh) else {
            return 1.0;
        };
        // Key the cache on the composite bound pointer rather than veh so vehicle pool-slot reuse does not serve a stale scale
        if CACHED_BOUND.load(Ordering::Acquire) == bound {
            return f32::from_bits(CACHED_SCALE.load(Ordering::Relaxed));
        }
        let scale = bike_chassis_half_width(bound)
            .map_or(1.0, super::physics::bike_peek_scale_from_chassis_width);
        CACHED_SCALE.store(scale.to_bits(), Ordering::Relaxed);
        CACHED_BOUND.store(bound, Ordering::Release);
        scale
    }
}

/// Snapshot of the player's current vehicle for transmission logic (pure ECS memory reads).
#[derive(Clone, Copy, Debug)]
pub struct PlayerVehInfo {
    pub ptr: u64,
    pub handle: u32,
    pub is_land_geared: bool,
    pub armed: bool,
    pub engine_running: bool,
    /// Address the gearbox update should receive for this vehicle, `0` when it has none.
    pub gearbox: u64,
}

/// Reads the player's current vehicle directly from ECS memory (works in both 1st and 3rd person,
/// including when the engine is off). Returns `None` when on foot or no local player exists.
pub unsafe fn player_veh_info(base: usize) -> Option<PlayerVehInfo> {
    unsafe {
        let player = global::<u64>(base, LOCAL_PLAYER)?;
        if !ptr_ok(player) || read::<u8>(player + 0x30)? != ENTITY_TYPE_PED {
            return None;
        }
        let ped_handle = read::<u32>(player + 0x9c)?;
        let veh = vehicle_ped_is_in(base, ped_handle)?;
        let veh_handle = read::<u32>(veh + 0x9c)?;
        let vt = vehicle_type(veh).unwrap_or(0);
        let is_land_geared = !matches!(
            vt,
            VEH_TYPE_PLANE
                | VEH_TYPE_HELI
                | VEH_TYPE_BLIMP
                | VEH_TYPE_BICYCLE
                | VEH_TYPE_BOAT
                | VEH_TYPE_KAYAK
        );
        let armed = ped_is_armed(base, ped_handle);
        let engine_running = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_POWERTRAIN)
            .and_then(|(power, _)| read::<u8>(power + POWER_FLAGS_OFF))
            .is_none_or(|flags| flags & POWER_ENGINE_RUNNING_BIT != 0);
        let gearbox = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_TRANSMISSION)
            .map_or(0, |(trans, _)| trans + TRANS_GEARBOX_OFF);
        Some(PlayerVehInfo {
            ptr: veh,
            handle: veh_handle,
            is_land_geared,
            armed,
            engine_running,
            gearbox,
        })
    }
}

/// Verified build 1.0.2.1 direct `CVehicle*` / ECS component control helpers (called only on the
/// main simulation/camera thread). Every RVA is verified against its exact 8-byte prologue before
/// any call is ever attempted, so a different build safely no-ops.
pub mod veh_controls {
    use std::ffi::c_void;
    use std::ptr::null;
    use std::sync::OnceLock;

    use super::{
        VEH_COMP_BRAKE, VEH_COMP_DRAW, VEH_COMP_POWERTRAIN, VEH_COMPS, comp_with_size, ptr_ok, read,
    };

    const ENGINE_PART_HASH: u32 = 0xc647_b0e0;
    const DMG_MGR_GLOBAL: usize = 0x0ab5_6e30;

    /// Sets every tank to a fraction of its own capacity. `_SET_PETROL_LEVEL_FRACTION` ends here.
    const FILL_TANKS_RVA: usize = 0x0592_9ce0;
    const FILL_TANKS_PRO: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x38, 0xc5, 0xf8];
    const TANK_COUNT_OFF: u64 = 0xc4;
    const TANKS_OFF: u64 = 0xc8;
    /// Each starts with its capacity and level.
    const TANK_SIZE: u64 = 0x14;

    const SET_BRAKE_RVA: usize = 0x0529_9b70;
    const SET_BRAKE_PRO: [u8; 8] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83];

    const SET_HANDBRAKE_RVA: usize = 0x0529_9b00;
    const SET_HANDBRAKE_PRO: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x40, 0x89];

    const LIGHT_COMP_RVA: usize = 0x04e9_dbe0;
    const LIGHT_COMP_PRO: [u8; 8] = [0x89, 0xc8, 0x25, 0x00, 0x00, 0x3e, 0x00, 0x3d];
    const GET_LIGHT_RVA: usize = 0x0006_bd00;
    const GET_LIGHT_PRO: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce];
    const SET_LIGHT_RVA: usize = 0x019b_8e40;
    const SET_LIGHT_PRO: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];
    const HAZARD_LIGHT_KEY_RVA: usize = 0x0670_0b80;
    const HAZARD_LIGHT: u32 = 0x4549_7c0d;

    const SET_BRAKE_LIGHTS_RVA: usize = 0x05a1_7c00;
    const SET_BRAKE_LIGHTS_PRO: [u8; 8] = [0x53, 0x48, 0x81, 0xec, 0x10, 0x01, 0x00, 0x00];

    const SET_ENGINE_ON_RVA: usize = 0x01b8_a940;
    const SET_ENGINE_ON_PRO: [u8; 8] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83];

    const GET_DMG_COMP_RO_RVA: usize = 0x04db_7b80;
    const GET_DMG_COMP_RO_PRO: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];

    const GET_DMG_COMP_RW_RVA: usize = 0x0504_9640;
    const GET_DMG_COMP_RW_PRO: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0x48, 0x8d, 0x15];

    const HAS_DMG_COMP_RVA: usize = 0x051e_64e0;
    const HAS_DMG_COMP_PRO: [u8; 8] = [0xb8, 0x11, 0x05, 0x00, 0x00, 0xc4, 0xe2, 0x78];

    const ENSURE_DMG_COMP_RVA: usize = 0x01a6_1c00;
    const ENSURE_DMG_COMP_PRO: [u8; 8] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x48, 0x48, 0x89];

    const GET_MODEL_DMG_RVA: usize = 0x0038_9ab0;
    const GET_MODEL_DMG_PRO: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x60, 0x8b];

    const FIND_DMG_IDX_RVA: usize = 0x0038_9a50;
    const FIND_DMG_IDX_PRO: [u8; 8] = [0x31, 0xc0, 0x85, 0xc9, 0x74, 0x1c, 0x89, 0xc9];

    const READ_DMG_PART_RVA: usize = 0x04f7_c510;
    const READ_DMG_PART_PRO: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53];

    const APPLY_DMG_PART_RVA: usize = 0x01d6_4c00;
    const APPLY_DMG_PART_PRO: [u8; 8] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54];

    const VEH_FIX_RVA: usize = 0x01d1_b1c0;
    const VEH_FIX_PRO: [u8; 8] = [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce];

    const FP_SET_HEADING_PITCH_RVA: usize = 0x05df_3830;
    const FP_SET_HEADING_PITCH_PRO: [u8; 8] = [0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xe0, 0x00];
    const FP_HEADING_CACHE_OFF: usize = 0x4890;

    // Traffic & parked vehicle per-frame multipliers and caps (verified via 0x95c700 reset fn).
    const DENSITY_RESET_RVA: usize = 0x0095_c700;
    const DENSITY_RESET_PRO: [u8; 8] = [0xc4, 0xe2, 0x79, 0x18, 0x05, 0xcf, 0xa7, 0x66];
    const DENSITY_RANDOM_RVA: usize = 0x0a4a_7d14;
    const DENSITY_ROADS_RVA: usize = 0x0a4a_7d18;
    const DENSITY_VEH_CAP_RVA: usize = 0x0a4a_7d1c;
    const DENSITY_PARKED_RVA: usize = 0x0a4a_7d20;
    const DENSITY_PARKED_CAP_RVA: usize = 0x0a4a_7d24;

    struct Verified {
        brake: bool,
        handbrake: bool,
        brake_lights: bool,
        hazards: bool,
        engine_on: bool,
        engine_health: bool,
        veh_fix: bool,
        fp_heading: bool,
        density: bool,
        detail: bool,
        fuel: bool,
    }

    /// Forces a vehicle's draw component to one detail level (`0` is the highest,
    /// `DETAIL_AUTO` gives the choice back to the title). The title's own code calls it the same way.
    const SET_DETAIL_RVA: usize = 0x03d4_57e0;
    const SET_DETAIL_PRO: [u8; 8] = [0x89, 0x91, 0xa8, 0x04, 0x00, 0x00, 0x45, 0x00];
    const DRAW_ENTITY_OFF: u64 = 0x08;
    const DRAW_FORCED_DETAIL_OFF: u64 = 0x4a8;
    /// The title's own ASCII copy of the plate text, the one it keeps with a stored vehicle.
    const DRAW_PLATE_OFF: u64 = 0x508;
    const DRAW_CURRENT_DETAIL_OFF: u64 = 0x4ac;
    const DETAIL_AUTO: i32 = -1;

    static VERIFIED: OnceLock<Verified> = OnceLock::new();
    static ORIG_VEH_CAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static ORIG_PARKED_CAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static VEH_CAP_RAISED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static PARKED_CAP_RAISED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    fn check(base: usize, rva: usize, pro: [u8; 8]) -> bool {
        crate::read_mem::<[u8; 8]>(base + rva) == Some(pro)
    }

    fn verified(base: usize) -> &'static Verified {
        VERIFIED.get_or_init(|| {
            let v = Verified {
                brake: check(base, SET_BRAKE_RVA, SET_BRAKE_PRO),
                handbrake: check(base, SET_HANDBRAKE_RVA, SET_HANDBRAKE_PRO),
                brake_lights: check(base, SET_BRAKE_LIGHTS_RVA, SET_BRAKE_LIGHTS_PRO),
                engine_on: check(base, SET_ENGINE_ON_RVA, SET_ENGINE_ON_PRO),
                engine_health: check(base, GET_DMG_COMP_RO_RVA, GET_DMG_COMP_RO_PRO)
                    && check(base, GET_DMG_COMP_RW_RVA, GET_DMG_COMP_RW_PRO)
                    && check(base, HAS_DMG_COMP_RVA, HAS_DMG_COMP_PRO)
                    && check(base, ENSURE_DMG_COMP_RVA, ENSURE_DMG_COMP_PRO)
                    && check(base, GET_MODEL_DMG_RVA, GET_MODEL_DMG_PRO)
                    && check(base, FIND_DMG_IDX_RVA, FIND_DMG_IDX_PRO)
                    && check(base, READ_DMG_PART_RVA, READ_DMG_PART_PRO)
                    && check(base, APPLY_DMG_PART_RVA, APPLY_DMG_PART_PRO),
                veh_fix: check(base, VEH_FIX_RVA, VEH_FIX_PRO),
                fp_heading: check(base, FP_SET_HEADING_PITCH_RVA, FP_SET_HEADING_PITCH_PRO),
                density: check(base, DENSITY_RESET_RVA, DENSITY_RESET_PRO),
                detail: check(base, SET_DETAIL_RVA, SET_DETAIL_PRO),
                fuel: check(base, FILL_TANKS_RVA, FILL_TANKS_PRO),
                hazards: check(base, LIGHT_COMP_RVA, LIGHT_COMP_PRO)
                    && check(base, GET_LIGHT_RVA, GET_LIGHT_PRO)
                    && check(base, SET_LIGHT_RVA, SET_LIGHT_PRO)
                    && crate::read_mem::<u32>(base + HAZARD_LIGHT_KEY_RVA)
                        == Some(HAZARD_LIGHT),
            };
            crate::log(&format!(
                "transmission: ECS vehicle controls verified (brake={}, handbrake={}, lights={}, engine_on={}, engine_health={}, repair={}, fp_heading={}, density={}, detail={}, fuel={}, hazards={})",
                v.brake,
                v.handbrake,
                v.brake_lights,
                v.engine_on,
                v.engine_health,
                v.veh_fix,
                v.fp_heading,
                v.density,
                v.detail,
                v.fuel,
                v.hazards
            ));
            v
        })
    }

    pub unsafe fn set_brake(base: usize, veh_handle: u32, amount: f32) {
        if base == 0 || !verified(base).brake {
            return;
        }
        unsafe {
            let Some((comp, _)) = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_BRAKE)
            else {
                return;
            };
            let f: unsafe extern "win64" fn(*mut c_void, f32, u32) =
                std::mem::transmute(base + SET_BRAKE_RVA);
            f(comp as *mut c_void, amount, 0);
        }
    }

    pub unsafe fn set_handbrake(base: usize, veh_handle: u32, on: bool) {
        if base == 0 || !verified(base).handbrake {
            return;
        }
        unsafe {
            let Some((comp, _)) = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_BRAKE)
            else {
                return;
            };
            let f: unsafe extern "win64" fn(*mut c_void, u8) =
                std::mem::transmute(base + SET_HANDBRAKE_RVA);
            f(comp as *mut c_void, u8::from(on));
        }
    }

    /// The vehicle's draw component, once it is confirmed to belong to `veh_ptr`.
    unsafe fn draw_comp(base: usize, veh_ptr: u64, veh_handle: u32) -> Option<u64> {
        unsafe {
            let (comp, _) = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_DRAW)?;
            let owner = read::<u64>(comp + DRAW_ENTITY_OFF)? & !0xf;
            (owner == veh_ptr).then_some(comp)
        }
    }

    /// The vehicle's plate text, all zero when it has no plate.
    pub unsafe fn plate_text(base: usize, veh_ptr: u64, veh_handle: u32) -> Option<[u8; 8]> {
        if base == 0 || !ptr_ok(veh_ptr) {
            return None;
        }
        unsafe {
            let comp = draw_comp(base, veh_ptr, veh_handle)?;
            read::<u64>(comp + DRAW_PLATE_OFF).map(u64::to_le_bytes)
        }
    }

    unsafe fn set_detail(base: usize, comp: u64, level: i32) {
        unsafe {
            let f: unsafe extern "win64" fn(*mut c_void, i32, u8) =
                std::mem::transmute(base + SET_DETAIL_RVA);
            f(comp as *mut c_void, level, 0);
        }
    }

    /// Locks the vehicle to its highest detail level, so its dashboard never drops to a simpler
    /// model. Returns the level the title had picked when this call took the lock, `None` when
    /// there was nothing to do (already locked, or the title is forcing a level itself).
    pub unsafe fn lock_highest_detail(base: usize, veh_ptr: u64, veh_handle: u32) -> Option<i32> {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).detail {
            return None;
        }
        unsafe {
            let comp = draw_comp(base, veh_ptr, veh_handle)?;
            if read::<i32>(comp + DRAW_FORCED_DETAIL_OFF)? != DETAIL_AUTO {
                return None;
            }
            let current = read::<i32>(comp + DRAW_CURRENT_DETAIL_OFF)?;
            set_detail(base, comp, 0);
            Some(current)
        }
    }

    /// Undoes `lock_highest_detail` if the vehicle still exists and is still locked.
    pub unsafe fn release_detail(base: usize, veh_ptr: u64, veh_handle: u32) {
        unsafe {
            if !is_live_vehicle(base, veh_ptr, veh_handle) || !verified(base).detail {
                return;
            }
            if let Some(comp) = draw_comp(base, veh_ptr, veh_handle)
                && read::<i32>(comp + DRAW_FORCED_DETAIL_OFF) == Some(0)
            {
                set_detail(base, comp, DETAIL_AUTO);
            }
        }
    }

    /// Verifies that `veh_ptr` still points to a live `CVehicle` (`entity_type == 2`),
    /// matches `veh_handle` at `+0x9c`, and resolves its brake component in `VEH_COMPS`.
    pub unsafe fn is_live_vehicle(base: usize, veh_ptr: u64, veh_handle: u32) -> bool {
        if base == 0 || !ptr_ok(veh_ptr) || veh_handle == 0 {
            return false;
        }
        unsafe {
            read::<u8>(veh_ptr + 0x30) == Some(super::ENTITY_TYPE_VEHICLE)
                && read::<u32>(veh_ptr + 0x9c) == Some(veh_handle)
                && comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_BRAKE).is_some()
        }
    }

    fn light_comp(base: usize, veh_handle: u32) -> Option<usize> {
        if base == 0 || !verified(base).hazards {
            return None;
        }
        let find: unsafe extern "win64" fn(u32) -> usize =
            unsafe { std::mem::transmute(base + LIGHT_COMP_RVA) };
        let comp = unsafe { find(veh_handle) };
        ptr_ok(comp as u64).then_some(comp)
    }

    /// `None` when the vehicle has no hazard lights.
    pub unsafe fn hazards_on(base: usize, veh_handle: u32) -> Option<bool> {
        let comp = light_comp(base, veh_handle)?;
        let get: unsafe extern "win64" fn(usize, u32) -> u8 =
            unsafe { std::mem::transmute(base + GET_LIGHT_RVA) };
        Some(unsafe { get(comp, HAZARD_LIGHT) } != 0)
    }

    /// Same call the game makes for the player's own signal buttons.
    pub unsafe fn set_hazards(base: usize, veh_handle: u32, on: bool) {
        const PLAYER_SOURCE: u8 = 3;
        #[repr(C, align(16))]
        struct Callback([u64; 14]);
        let Some(comp) = light_comp(base, veh_handle) else {
            return;
        };
        let mut callback = Callback([0; 14]);
        let set: unsafe extern "win64" fn(usize, usize, u8, u8, i32, i32, *mut Callback) =
            unsafe { std::mem::transmute(base + SET_LIGHT_RVA) };
        unsafe {
            set(
                comp,
                base + HAZARD_LIGHT_KEY_RVA,
                PLAYER_SOURCE,
                u8::from(on),
                0,
                0,
                &mut callback,
            );
        }
    }

    pub unsafe fn set_brake_lights(base: usize, veh_ptr: u64, on: bool) {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).brake_lights {
            return;
        }
        unsafe {
            let f: unsafe extern "win64" fn(*mut c_void, u8) =
                std::mem::transmute(base + SET_BRAKE_LIGHTS_RVA);
            f(veh_ptr as *mut c_void, u8::from(on));
        }
    }

    pub unsafe fn set_engine_on(
        base: usize,
        veh_ptr: u64,
        on: bool,
        instantly: bool,
        no_auto_start: bool,
    ) {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).engine_on {
            return;
        }
        unsafe {
            let f: unsafe extern "win64" fn(*mut c_void, u8, u8, f32, u8) =
                std::mem::transmute(base + SET_ENGINE_ON_RVA);
            f(
                veh_ptr as *mut c_void,
                u8::from(on),
                u8::from(instantly),
                -1.0,
                u8::from(no_auto_start),
            );
        }
    }

    pub unsafe fn get_engine_health(base: usize, veh_ptr: u64, veh_handle: u32) -> Option<f32> {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).engine_health {
            return None;
        }
        unsafe {
            let get_comp: unsafe extern "win64" fn(u32) -> *mut c_void =
                std::mem::transmute(base + GET_DMG_COMP_RO_RVA);
            let dmg_comp = get_comp(veh_handle);
            if dmg_comp.is_null() {
                // Pristine vehicles do not allocate a damage component until first damaged.
                return Some(1.0);
            }
            let get_model_dmg: unsafe extern "win64" fn(*mut c_void) -> *const c_void =
                std::mem::transmute(base + GET_MODEL_DMG_RVA);
            let model_dmg = get_model_dmg(veh_ptr as *mut c_void) as u64;
            if !ptr_ok(model_dmg) {
                return None;
            }
            let count = read::<u32>(model_dmg + 0x2c)?;
            let arr = read::<u64>(model_dmg + 0x30)?;
            if count == 0 || !ptr_ok(arr) {
                return None;
            }
            let find_idx: unsafe extern "win64" fn(u32, u64, u32) -> u32 =
                std::mem::transmute(base + FIND_DMG_IDX_RVA);
            let idx = find_idx(count, arr, ENGINE_PART_HASH);
            if idx >= count {
                return None;
            }
            let entry = arr + u64::from(idx) * 24;
            if read::<u32>(entry) != Some(ENGINE_PART_HASH) {
                return None;
            }
            let read_part: unsafe extern "win64" fn(*mut c_void, u64, u32) -> f32 =
                std::mem::transmute(base + READ_DMG_PART_RVA);
            let dmg = read_part(dmg_comp, entry, 1000);
            if !dmg.is_finite() {
                return None;
            }
            let hp = (1.0 - dmg).clamp(0.0, 1.5);
            (hp <= 1.5).then_some(hp)
        }
    }

    pub unsafe fn set_engine_health(base: usize, veh_ptr: u64, veh_handle: u32, target_hp: f32) {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).engine_health {
            return;
        }
        // Build 1.0.2.1 scales (1.0 - arg) by 5x internally; compensate so wear applies linearly.
        let clamped = target_hp.clamp(0.0, 1.0);
        let dmg_arg = (1.0 - clamped) / 5.0;
        unsafe {
            let has_comp: unsafe extern "win64" fn(u32) -> u8 =
                std::mem::transmute(base + HAS_DMG_COMP_RVA);
            if has_comp(veh_handle) == 0 {
                let Some(mgr) = read::<u64>((base + DMG_MGR_GLOBAL) as u64).filter(|&p| ptr_ok(p))
                else {
                    return;
                };
                let ensure_comp: unsafe extern "win64" fn(*mut c_void, *mut c_void) =
                    std::mem::transmute(base + ENSURE_DMG_COMP_RVA);
                ensure_comp(mgr as *mut c_void, veh_ptr as *mut c_void);
            }
            let get_comp: unsafe extern "win64" fn(u32) -> *mut c_void =
                std::mem::transmute(base + GET_DMG_COMP_RW_RVA);
            let dmg_comp = get_comp(veh_handle);
            if dmg_comp.is_null() {
                return;
            }
            let zero_ctx = [0u64; 3];
            let apply_part: unsafe extern "win64" fn(
                *mut c_void,
                u32,
                f32,
                u8,
                u8,
                *const c_void,
                *const [u64; 3],
                u8,
            ) = std::mem::transmute(base + APPLY_DMG_PART_RVA);
            apply_part(
                dmg_comp,
                ENGINE_PART_HASH,
                dmg_arg,
                1,
                0,
                null(),
                &zero_ctx,
                1,
            );
        }
    }

    /// Calls native `CVehicle::Fix` (`VEHICLE::SET_VEHICLE_FIXED` target) on the main game thread.
    pub unsafe fn repair_vehicle(base: usize, veh_ptr: u64) -> bool {
        if base == 0 || !ptr_ok(veh_ptr) || !verified(base).veh_fix {
            return false;
        }
        unsafe {
            let f: unsafe extern "win64" fn(*mut c_void) = std::mem::transmute(base + VEH_FIX_RVA);
            f(veh_ptr as *mut c_void);
        }
        true
    }

    /// How many tanks a vehicle has and where they are. Batteries are stored as tanks too.
    unsafe fn tanks(base: usize, veh_handle: u32) -> Option<(u32, u64)> {
        unsafe {
            let (power, _) = comp_with_size(base, &VEH_COMPS, veh_handle, VEH_COMP_POWERTRAIN)?;
            let count = read::<u32>(power + TANK_COUNT_OFF)?;
            let at = read::<u64>(power + TANKS_OFF)?;
            ((1..=16).contains(&count) && ptr_ok(at)).then_some((count, at))
        }
    }

    /// Fuel or charge left over all tanks, `0.0..=1.0`. `None` when the vehicle has none.
    pub unsafe fn fuel_level(base: usize, veh_handle: u32) -> Option<f32> {
        let (count, at) = unsafe { tanks(base, veh_handle)? };
        let (mut capacity, mut level) = (0.0, 0.0);
        for i in 0..u64::from(count) {
            let [c, l] = unsafe { read::<[f32; 2]>(at + i * TANK_SIZE)? };
            capacity += c;
            level += l;
        }
        (capacity.is_finite() && capacity > 0.0 && level.is_finite())
            .then(|| (level / capacity).clamp(0.0, 1.0))
    }

    /// Fills every tank, or charges the battery.
    pub unsafe fn fill_fuel(base: usize, veh_handle: u32) -> bool {
        if base == 0 || !verified(base).fuel {
            return false;
        }
        let Some((count, at)) = (unsafe { tanks(base, veh_handle) }) else {
            return false;
        };
        unsafe {
            let f: unsafe extern "win64" fn(u32, u64, f32) =
                std::mem::transmute(base + FILL_TANKS_RVA);
            f(count, at, 1.0);
        }
        true
    }

    /// Re-orients `camFirstPerson`'s embedded `camLookHelper` (`+0x1080`) to the given world
    /// heading and pitch (radians). Safe to call on the main thread from `camFirstPerson::Finalize`.
    pub unsafe fn set_fp_look_heading_pitch(
        base: usize,
        cam: *mut u8,
        heading: f32,
        pitch: f32,
    ) -> bool {
        if base == 0
            || cam.is_null()
            || !ptr_ok(cam as u64)
            || !heading.is_finite()
            || !pitch.is_finite()
            || !verified(base).fp_heading
        {
            return false;
        }
        let helper = (cam as u64) + super::CAM_LOOK_HELPER_OFF;
        if unsafe { read::<u64>(helper) } != Some((base + super::CAM_LOOK_HELPER_VTABLE) as u64) {
            return false;
        }
        unsafe {
            let f: unsafe extern "win64" fn(*mut c_void, f32, f32) =
                std::mem::transmute(base + FP_SET_HEADING_PITCH_RVA);
            f(helper as *mut c_void, heading, pitch);
            cam.add(FP_HEADING_CACHE_OFF)
                .cast::<f32>()
                .write_unaligned(heading);
        }
        true
    }

    /// Applies per-frame driving traffic and parked vehicle density multipliers (0.0..=3.0).
    /// When set to 1.0, leaves the title's own multipliers untouched and restores any raised cap.
    pub unsafe fn apply_traffic_density(base: usize, traffic: f32, parked: f32) {
        use std::sync::atomic::Ordering::Relaxed;
        if base == 0 || !verified(base).density {
            return;
        }
        let t = traffic.clamp(0.0, 3.0);
        let p = parked.clamp(0.0, 3.0);
        unsafe {
            if (t - 1.0).abs() > 0.005 {
                ((base + DENSITY_RANDOM_RVA) as *mut f32).write_volatile(t);
                ((base + DENSITY_ROADS_RVA) as *mut f32).write_volatile(t);
                if t > 1.0 {
                    let cap_ptr = (base + DENSITY_VEH_CAP_RVA) as *mut f32;
                    let cur = cap_ptr.read_volatile();
                    if !VEH_CAP_RAISED.swap(true, Relaxed) && cur.is_finite() {
                        ORIG_VEH_CAP.store(cur.to_bits(), Relaxed);
                    }
                    if !cur.is_finite() || cur < t {
                        cap_ptr.write_volatile(t);
                    }
                } else if VEH_CAP_RAISED.swap(false, Relaxed) {
                    let orig = f32::from_bits(ORIG_VEH_CAP.load(Relaxed));
                    if orig.is_finite() && orig > 0.0 {
                        ((base + DENSITY_VEH_CAP_RVA) as *mut f32).write_volatile(orig);
                    }
                }
            } else if VEH_CAP_RAISED.swap(false, Relaxed) {
                let orig = f32::from_bits(ORIG_VEH_CAP.load(Relaxed));
                if orig.is_finite() && orig > 0.0 {
                    ((base + DENSITY_VEH_CAP_RVA) as *mut f32).write_volatile(orig);
                }
            }

            if (p - 1.0).abs() > 0.005 {
                ((base + DENSITY_PARKED_RVA) as *mut f32).write_volatile(p);
                if p > 1.0 {
                    let cap_ptr = (base + DENSITY_PARKED_CAP_RVA) as *mut f32;
                    let cur = cap_ptr.read_volatile();
                    if !PARKED_CAP_RAISED.swap(true, Relaxed) && cur.is_finite() {
                        ORIG_PARKED_CAP.store(cur.to_bits(), Relaxed);
                    }
                    if !cur.is_finite() || cur < p {
                        cap_ptr.write_volatile(p);
                    }
                } else if PARKED_CAP_RAISED.swap(false, Relaxed) {
                    let orig = f32::from_bits(ORIG_PARKED_CAP.load(Relaxed));
                    if orig.is_finite() && orig > 0.0 {
                        ((base + DENSITY_PARKED_CAP_RVA) as *mut f32).write_volatile(orig);
                    }
                }
            } else if PARKED_CAP_RAISED.swap(false, Relaxed) {
                let orig = f32::from_bits(ORIG_PARKED_CAP.load(Relaxed));
                if orig.is_finite() && orig > 0.0 {
                    ((base + DENSITY_PARKED_CAP_RVA) as *mut f32).write_volatile(orig);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_title_image_reads_as_not_in_play() {
        // Nothing is mapped here; a raw read of any title global would fault.
        let base = 0x10000;
        unsafe {
            assert_eq!(gameplay_view(base), (false, false, 0.0));
            assert!(player_veh_info(base).is_none());
            assert!(!phone_active(base));
        }
    }

    #[test]
    fn packed_pos_offset_wraps_and_conserves_world_position() {
        let unpack = |p: [f32; 3], s: [i16; 2]| {
            [
                p[0] as f64 + (s[0] as f64) * SECTOR_SIZE_M,
                p[1] as f64 + (s[1] as f64) * SECTOR_SIZE_M,
                p[2] as f64,
            ]
        };

        let cases = [
            (
                [31.9, -31.9, 10.0],
                [5, -3],
                Vec3::new(0.2, -0.2, 0.1),
                [6, -4],
            ),
            (
                [0.05, 0.05, 4.0],
                [10, -2],
                Vec3::new(-0.1, -0.1, 0.08),
                [10, -2],
            ),
            ([1.0, 2.0, 3.0], [0, 0], Vec3::new(0.0, 0.03, 0.08), [0, 0]),
        ];
        for (pos, sec, delta, want_sec) in cases {
            let before = unpack(pos, sec);
            let (new_pos, new_sec) = add_packed_pos_offset(pos, sec, delta);
            let after = unpack(new_pos, new_sec);
            assert_eq!(new_sec, want_sec);
            assert!((after[0] - (before[0] + delta.x as f64)).abs() < 1e-4);
            assert!((after[1] - (before[1] + delta.y as f64)).abs() < 1e-4);
            assert!((after[2] - (before[2] + delta.z as f64)).abs() < 1e-4);
            assert!(
                new_pos[0].abs() < SECTOR_SIZE_M as f32 && new_pos[1].abs() < SECTOR_SIZE_M as f32
            );
        }
    }
}
