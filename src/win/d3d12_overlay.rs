//! Minimal, rock-solid D3D12/DXGI `Present` / `Present1` / `ResizeBuffers` hook and
//! straight-alpha textured quad compositor for the Windows speedometer overlay.
//!
//! Zero external crate dependencies: uses raw COM vtable calls, `crate::win::ffi`, and
//! `crate::win::iat::hook_iat`. Every Present callback is wrapped in `catch_unwind`, uses
//! a non-blocking `try_lock`, and has a 3-strikes circuit breaker so any D3D12 error
//! disables the overlay gracefully without crashing the game.

#![allow(dead_code, clippy::too_many_arguments)]

use std::cell::{Cell, UnsafeCell};
use std::ffi::{CStr, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::time::{Duration, Instant};

use crate::win::ffi::{
    CloseHandle, GetModuleHandleW, GetProcAddress, LoadLibraryW, Sleep, make_rw, restore_protect,
};
use crate::win::fg_overlay::{
    FrameRing, PresentTarget, RING_LEN, StillDrawingGuard, SwapChainRegistry,
};
use crate::win::iat::hook_iat;
use crate::win::raster::{Frame, SpeedoCanvas};

// ---- Additional kernel32 bindings not in crate::win::ffi ----

const GET_MODULE_HANDLE_EX_FLAG_PIN: u32 = 0x0000_0001;
const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        lp_event_attributes: *const c_void,
        b_manual_reset: i32,
        b_initial_state: i32,
        lp_name: *const u16,
    ) -> *mut c_void;
    fn WaitForSingleObject(h_handle: *mut c_void, dw_milliseconds: u32) -> u32;
    fn GetModuleHandleExW(
        dw_flags: u32,
        lp_module_name: *const u16,
        ph_module: *mut *mut c_void,
    ) -> i32;
    fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
    fn SwitchToThread() -> i32;
}

// ---- Common COM / HRESULT / GUID definitions ----

#[allow(clippy::upper_case_acronyms)] // Windows' own name
type HRESULT = i32;

const E_FAIL: HRESULT = 0x8000_4005u32 as i32;
const DXGI_ERROR_INVALID_CALL: HRESULT = 0x887A_0001u32 as i32;
const DXGI_ERROR_WAS_STILL_DRAWING: HRESULT = 0x887A_000Au32 as i32;
const DXGI_PRESENT_TEST: u32 = 0x1;
const DXGI_PRESENT_DO_NOT_SEQUENCE: u32 = 0x2;

const HRESULT_DEVICE_REMOVED: u32 = 0x887A_0005;
const HRESULT_DEVICE_HUNG: u32 = 0x887A_0006;
const HRESULT_DEVICE_RESET: u32 = 0x887A_0007;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    Guid { d1, d2, d3, d4 }
}

// DXGI GUIDs
static IID_FACTORY: Guid = guid(
    0x7b7166ec,
    0x21c7,
    0x44ae,
    [0xb2, 0x1a, 0xc9, 0xae, 0x32, 0x1a, 0xe3, 0x69],
);
static IID_FACTORY1: Guid = guid(
    0x770aae78,
    0xf26f,
    0x4dba,
    [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
);
static IID_FACTORY2: Guid = guid(
    0x50c83a1c,
    0xe072,
    0x4c48,
    [0x87, 0xb0, 0x36, 0x30, 0xfa, 0x36, 0xa6, 0xd0],
);
static IID_SWAPCHAIN1: Guid = guid(
    0x790a45f7,
    0x0d42,
    0x4876,
    [0x98, 0x3a, 0x0a, 0x55, 0xcf, 0xe6, 0xf4, 0xaa],
);
static IID_SWAPCHAIN3: Guid = guid(
    0x94d99bdb,
    0xf1f8,
    0x4ab0,
    [0xb2, 0x36, 0x7d, 0xa0, 0x17, 0x0e, 0xda, 0xb1],
);

// D3D12 GUIDs
static IID_D3D12_COMMAND_QUEUE: Guid = guid(
    0x0ec870a6,
    0x5d7e,
    0x4c22,
    [0x8c, 0xfc, 0x5b, 0xaa, 0xe0, 0x76, 0x16, 0xed],
);
static IID_DEVICE: Guid = guid(
    0x189819f1,
    0x1db6,
    0x4b57,
    [0xbe, 0x54, 0x18, 0x21, 0x33, 0x9b, 0x85, 0xf7],
);
static IID_RESOURCE: Guid = guid(
    0x696442be,
    0xa72e,
    0x4059,
    [0xbc, 0x79, 0x5b, 0x5c, 0x98, 0x04, 0x0f, 0xad],
);
static IID_ALLOCATOR: Guid = guid(
    0x6102dee4,
    0xaf59,
    0x4b09,
    [0xb9, 0x99, 0xb4, 0x4d, 0x73, 0xf0, 0x9b, 0x24],
);
static IID_LIST: Guid = guid(
    0x5b160d0f,
    0xac1b,
    0x4185,
    [0x8b, 0xa8, 0xb3, 0xae, 0x42, 0xa5, 0xa4, 0x55],
);
static IID_FENCE: Guid = guid(
    0x0a753dcf,
    0xc4d8,
    0x4b91,
    [0xad, 0xf6, 0xbe, 0x5a, 0x60, 0xd9, 0x5a, 0x76],
);
static IID_HEAP: Guid = guid(
    0x8efb471d,
    0x616c,
    0x4f49,
    [0x90, 0xf7, 0x12, 0x7b, 0xb7, 0x63, 0xfa, 0x51],
);
static IID_ROOTSIG: Guid = guid(
    0xc54a6b66,
    0x72df,
    0x4ee8,
    [0x8b, 0xe5, 0xa9, 0x46, 0xa1, 0x42, 0x92, 0x14],
);
static IID_PSO: Guid = guid(
    0x765a30f3,
    0xf624,
    0x4c6f,
    [0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45],
);

// ---- COM vtable slot indices ----

const QI: usize = 0;
const RELEASE: usize = 2;

// IDXGIFactory / IDXGIFactory2
const SLOT_FACTORY_CREATE_SWAPCHAIN: usize = 10;
const SLOT_FACTORY2_CREATE_FOR_HWND: usize = 15;
const SLOT_FACTORY2_CREATE_FOR_CORE_WINDOW: usize = 16;
const SLOT_FACTORY2_CREATE_FOR_COMPOSITION: usize = 24;

// IDXGISwapChain / 1 / 3
const SLOT_SC_GETDEVICE: usize = 7;
const SLOT_SC_PRESENT: usize = 8;
const SLOT_SC_GETBUFFER: usize = 9;
const SLOT_SC_GETDESC: usize = 12;
const SLOT_SC_RESIZE_BUFFERS: usize = 13;
const SLOT_SC1_PRESENT1: usize = 22;
const SLOT_SC3_GETCURRENTBACKBUFFERINDEX: usize = 36;
const SLOT_SC3_RESIZE_BUFFERS1: usize = 39;

// ID3D12Device
const DEV_CREATE_ALLOCATOR: usize = 9;
const DEV_CREATE_PSO: usize = 10;
const DEV_CREATE_LIST: usize = 12;
const DEV_CREATE_HEAP: usize = 14;
const DEV_HANDLE_INCREMENT: usize = 15;
const DEV_CREATE_ROOTSIG: usize = 16;
const DEV_CREATE_SRV: usize = 18;
const DEV_CREATE_RTV: usize = 20;
const DEV_CREATE_COMMITTED: usize = 27;
const DEV_CREATE_FENCE: usize = 36;

// ID3D12CommandQueue
const Q_EXECUTE: usize = 10;
const Q_SIGNAL: usize = 14;

// ID3D12CommandAllocator
const ALLOC_RESET: usize = 8;

// ID3D12Fence
const FENCE_GETCOMPLETED: usize = 8;
const FENCE_SETEVENT: usize = 9;

// ID3D12Resource
const RES_MAP: usize = 8;
const RES_UNMAP: usize = 9;
const RES_GETDESC: usize = 10;

// ID3D12DescriptorHeap
const HEAP_CPU_START: usize = 9;
const HEAP_GPU_START: usize = 10;

// ID3D12GraphicsCommandList
const L_CLOSE: usize = 9;
const L_RESET: usize = 10;
const L_DRAW: usize = 12;
const L_COPYTEX: usize = 16;
const L_TOPOLOGY: usize = 20;
const L_VIEWPORTS: usize = 21;
const L_SCISSOR: usize = 22;
const L_SETPSO: usize = 25;
const L_BARRIER: usize = 26;
const L_SETHEAPS: usize = 28;
const L_SETROOTSIG: usize = 30;
const L_SETROOTTABLE: usize = 32;
const L_SETROOTCONSTANTS: usize = 36;
const L_SETRT: usize = 46;

// ID3DBlob
const BLOB_PTR: usize = 3;
const BLOB_SIZE: usize = 4;

// ---- DXGI / D3D12 constants ----

const FMT_R16G16B16A16_TYPELESS: u32 = 9;
const FMT_R16G16B16A16_FLOAT: u32 = 10;
const FMT_R10G10B10A2_TYPELESS: u32 = 23;
const FMT_R10G10B10A2_UNORM: u32 = 24;
const FMT_R8G8B8A8_TYPELESS: u32 = 27;
const FMT_R8G8B8A8_UNORM: u32 = 28;
const FMT_B8G8R8A8_UNORM: u32 = 87;
const FMT_B8G8R8A8_TYPELESS: u32 = 90;

const STATE_PRESENT: u32 = 0;
const STATE_RENDER_TARGET: u32 = 4;
const STATE_PIXEL_SHADER_RESOURCE: u32 = 0x80;
const STATE_COPY_DEST: u32 = 0x400;
const STATE_GENERIC_READ: u32 = 0xAC3;

const HEAP_DEFAULT: u32 = 1;
const HEAP_UPLOAD: u32 = 2;
const DIM_BUFFER: u32 = 1;
const DIM_TEXTURE2D: u32 = 3;
const LAYOUT_ROW_MAJOR: u32 = 1;
const ALL_SUBRESOURCES: u32 = 0xFFFF_FFFF;
const COPY_SUBRESOURCE_INDEX: u32 = 0;
const COPY_PLACED_FOOTPRINT: u32 = 1;

const PITCH_ALIGN: u64 = 256;
const PLACEMENT_ALIGN: u64 = 512;

const MAX_STRIKES: u32 = 3;

static HDR_PAPER_WHITE_BITS: AtomicU32 = AtomicU32::new(250.0f32.to_bits());

pub fn set_hdr_paper_white_nits(nits: f32) {
    let clamped = if nits.is_finite() {
        nits.clamp(80.0, 1000.0)
    } else {
        250.0
    };
    HDR_PAPER_WHITE_BITS.store(clamped.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn rtv_format_for(backbuffer_format: u32) -> Option<u32> {
    match backbuffer_format {
        FMT_R8G8B8A8_UNORM | FMT_R8G8B8A8_TYPELESS => Some(FMT_R8G8B8A8_UNORM),
        FMT_B8G8R8A8_UNORM | FMT_B8G8R8A8_TYPELESS => Some(FMT_B8G8R8A8_UNORM),
        FMT_R10G10B10A2_UNORM | FMT_R10G10B10A2_TYPELESS => Some(FMT_R10G10B10A2_UNORM),
        FMT_R16G16B16A16_FLOAT | FMT_R16G16B16A16_TYPELESS => Some(FMT_R16G16B16A16_FLOAT),
        _ => None,
    }
}

fn hdr_mode_for(rtv_fmt: u32) -> u32 {
    match rtv_fmt {
        FMT_R10G10B10A2_UNORM => 1,  // HDR10 (BT.2020 + ST.2084 PQ)
        FMT_R16G16B16A16_FLOAT => 2, // scRGB linear (1.0 = 80 nits)
        _ => 0,                      // SDR sRGB
    }
}

const fn align_up(v: u64, a: u64) -> u64 {
    (v + a - 1) & !(a - 1)
}

fn row_pitch(w: u32) -> u32 {
    align_up(w as u64 * 4, PITCH_ALIGN) as u32
}

fn upload_buffer_size(w: u32, h: u32) -> u64 {
    align_up(row_pitch(w) as u64 * h as u64, PLACEMENT_ALIGN)
}

// ---- D3D12 C structs ----

#[repr(C)]
struct HeapProps {
    ty: u32,
    cpu_page: u32,
    pool: u32,
    creation_node: u32,
    visible_node: u32,
}

#[repr(C)]
struct ResDesc {
    dimension: u32,
    alignment: u64,
    width: u64,
    height: u32,
    depth_or_array: u16,
    mips: u16,
    format: u32,
    sample_count: u32,
    sample_quality: u32,
    layout: u32,
    flags: u32,
}

#[repr(C)]
struct Range {
    begin: usize,
    end: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Barrier {
    ty: u32,
    flags: u32,
    resource: *mut c_void,
    subresource: u32,
    before: u32,
    after: u32,
}

#[repr(C)]
struct CopyLoc {
    resource: *mut c_void,
    ty: u32,
    offset: u64,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    row_pitch: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Box3 {
    left: u32,
    top: u32,
    front: u32,
    right: u32,
    bottom: u32,
    back: u32,
}

#[repr(C)]
struct RtvDesc {
    format: u32,
    view_dimension: u32,
    mip_slice: u32,
    plane_slice: u32,
    _union_pad: [u32; 2],
}

#[repr(C)]
struct HeapDesc {
    ty: u32,
    num: u32,
    flags: u32,
    node_mask: u32,
}

#[repr(C)]
struct Viewport {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    min_depth: f32,
    max_depth: f32,
}

#[repr(C)]
struct RectI {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct DescRange {
    ty: u32,
    num: u32,
    base_register: u32,
    space: u32,
    offset: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TableParam {
    num_ranges: u32,
    ranges: *const DescRange,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RootConstants {
    shader_register: u32,
    space: u32,
    num_32bit_values: u32,
}

#[repr(C)]
union RootParamData {
    table: TableParam,
    constants: RootConstants,
}

#[repr(C)]
struct RootParam {
    ty: u32,
    data: RootParamData,
    visibility: u32,
}

const _: () = assert!(std::mem::size_of::<RootParam>() == 32);

#[repr(C)]
struct StaticSampler {
    filter: u32,
    address_u: u32,
    address_v: u32,
    address_w: u32,
    mip_lod_bias: f32,
    max_anisotropy: u32,
    comparison: u32,
    border: u32,
    min_lod: f32,
    max_lod: f32,
    shader_register: u32,
    space: u32,
    visibility: u32,
}

#[repr(C)]
struct RootSigDesc {
    num_params: u32,
    params: *const RootParam,
    num_samplers: u32,
    samplers: *const StaticSampler,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Bytecode {
    ptr: *const c_void,
    len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct StreamOutput {
    decl: *const c_void,
    num_entries: u32,
    strides: *const u32,
    num_strides: u32,
    rasterized: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RtBlend {
    enable: i32,
    logic_enable: i32,
    src: u32,
    dst: u32,
    op: u32,
    src_alpha: u32,
    dst_alpha: u32,
    op_alpha: u32,
    logic_op: u32,
    write_mask: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct BlendDesc {
    alpha_to_coverage: i32,
    independent: i32,
    rt: [RtBlend; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterDesc {
    fill: u32,
    cull: u32,
    front_ccw: i32,
    depth_bias: i32,
    depth_bias_clamp: f32,
    slope_bias: f32,
    depth_clip: i32,
    multisample: i32,
    aa_line: i32,
    forced_samples: u32,
    conservative: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct StencilOp {
    fail: u32,
    depth_fail: u32,
    pass: u32,
    func: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DepthDesc {
    depth_enable: i32,
    write_mask: u32,
    func: u32,
    stencil_enable: i32,
    stencil_read: u8,
    stencil_write: u8,
    front: StencilOp,
    back: StencilOp,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InputLayout {
    elements: *const c_void,
    num: u32,
}

#[repr(C)]
struct PsoDesc {
    root_sig: *mut c_void,
    vs: Bytecode,
    ps: Bytecode,
    ds: Bytecode,
    hs: Bytecode,
    gs: Bytecode,
    stream_output: StreamOutput,
    blend: BlendDesc,
    sample_mask: u32,
    raster: RasterDesc,
    depth: DepthDesc,
    input_layout: InputLayout,
    strip_cut: u32,
    topology_type: u32,
    num_rt: u32,
    rtv_formats: [u32; 8],
    dsv_format: u32,
    sample_count: u32,
    sample_quality: u32,
    node_mask: u32,
    cached: Bytecode,
    flags: u32,
}

// ---- Function pointer types ----

type CreateFactory1Fn = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> HRESULT;
type CreateFactory2Fn = unsafe extern "system" fn(u32, *const Guid, *mut *mut c_void) -> HRESULT;
type CreateSwapChainFn =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
type CreateForHwndFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut c_void,
    *const c_void,
    *const c_void,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type CreateForCoreWindowFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *mut c_void,
    *const c_void,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type CreateForCompositionFn = unsafe extern "system" fn(
    *mut c_void,
    *mut c_void,
    *const c_void,
    *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type PresentFn = unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT;
type Present1Fn = unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void) -> HRESULT;
type ResizeFn = unsafe extern "system" fn(*mut c_void, u32, u32, u32, u32, u32) -> HRESULT;
type Resize1Fn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    u32,
    u32,
    u32,
    u32,
    *const u32,
    *const *mut c_void,
) -> HRESULT;
type D3DCompileFn = unsafe extern "system" fn(
    *const c_void,
    usize,
    *const u8,
    *const c_void,
    *mut c_void,
    *const u8,
    *const u8,
    u32,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HRESULT;
type SerializeRootSigFn = unsafe extern "system" fn(
    *const RootSigDesc,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> HRESULT;

// ---- COM vtable call helpers ----

#[inline(always)]
unsafe fn vtable_of(obj: *mut c_void) -> usize {
    unsafe { *(obj as *const usize) }
}

#[inline(always)]
unsafe fn vslot(obj: *mut c_void, idx: usize) -> *const c_void {
    unsafe { *(*(obj as *const *const *const c_void)).add(idx) }
}

macro_rules! vcall {
    ($obj:expr, $idx:expr, ($($t:ty),*) $(-> $r:ty)?; $($a:expr),*) => {{
        let o: *mut c_void = $obj;
        let f: unsafe extern "system" fn(*mut c_void $(, $t)*) $(-> $r)? =
            std::mem::transmute(vslot(o, $idx));
        f(o $(, $a)*)
    }};
}

struct Com(*mut c_void);

impl Com {
    const fn null() -> Self {
        Self(null_mut())
    }
    fn ptr(&self) -> *mut c_void {
        self.0
    }
    fn is_null(&self) -> bool {
        self.0.is_null()
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = vcall!(self.0, RELEASE, () -> u32;);
            }
            self.0 = null_mut();
        }
    }
}

unsafe fn qi(obj: *mut c_void, iid: &Guid) -> *mut c_void {
    if obj.is_null() {
        return null_mut();
    }
    let mut out: *mut c_void = null_mut();
    let hr = unsafe { vcall!(obj, QI, (*const Guid, *mut *mut c_void) -> HRESULT; iid, &mut out) };
    if hr < 0 { null_mut() } else { out }
}

unsafe fn release_raw(obj: *mut c_void) {
    if !obj.is_null() {
        unsafe {
            let _ = vcall!(obj, RELEASE, () -> u32;);
        }
    }
}

// ---- Render error & shader compilation ----

#[derive(Debug)]
enum RenderError {
    Call { what: &'static str, hr: HRESULT },
    DeviceLost { what: &'static str, hr: HRESULT },
    UnsupportedFormat(u32),
    Shader(String),
    Unavailable(&'static str),
}

impl RenderError {
    fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::DeviceLost { .. } | Self::UnsupportedFormat(_) | Self::Shader(_)
        )
    }
}

fn check(hr: HRESULT, what: &'static str) -> Result<(), RenderError> {
    if hr >= 0 {
        return Ok(());
    }
    match hr as u32 {
        HRESULT_DEVICE_REMOVED | HRESULT_DEVICE_HUNG | HRESULT_DEVICE_RESET => {
            Err(RenderError::DeviceLost { what, hr })
        }
        _ => Err(RenderError::Call { what, hr }),
    }
}

unsafe fn create_com(
    what: &'static str,
    f: impl FnOnce(*mut *mut c_void) -> HRESULT,
) -> Result<Com, RenderError> {
    let mut p: *mut c_void = null_mut();
    let hr = f(&mut p);
    let c = Com(p);
    check(hr, what)?;
    if c.is_null() {
        return Err(RenderError::Call { what, hr: 0 });
    }
    Ok(c)
}

const HLSL: &str = "\
struct VSOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VSOut vs_main(uint id : SV_VertexID) {
    VSOut o;
    float2 p = float2((id << 1) & 2, id & 2);
    o.pos = float4(p * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.uv = p;
    return o;
}
cbuffer HdrParams : register(b0) {
    float paper_white_nits;
    uint hdr_mode;
};
Texture2D tex : register(t0);
SamplerState smp : register(s0);
float3 srgb_to_linear(float3 c) {
    float3 lo = c / 12.92;
    float3 hi = pow(max((c + 0.055) / 1.055, 0.0), 2.4);
    return lerp(lo, hi, step(0.04045, c));
}
float3 rec709_to_rec2020(float3 c) {
    return float3(
        dot(c, float3(0.6274040, 0.3292820, 0.0433136)),
        dot(c, float3(0.0690970, 0.9195400, 0.0113612)),
        dot(c, float3(0.0163916, 0.0880132, 0.8955950))
    );
}
float3 linear_to_pq(float3 nits) {
    float3 y = saturate(nits / 10000.0);
    float3 ym1 = pow(y, 0.1593017578125);
    float3 num = 0.8359375 + 18.8515625 * ym1;
    float3 den = 1.0 + 18.6875 * ym1;
    return pow(num / den, 78.84375);
}
float4 ps_main(VSOut i) : SV_Target {
    float4 c = tex.Sample(smp, i.uv);
    if (hdr_mode == 1u) {
        float3 lin2020 = max(rec709_to_rec2020(srgb_to_linear(c.rgb)), 0.0);
        return float4(linear_to_pq(lin2020 * paper_white_nits), c.a);
    }
    if (hdr_mode == 2u) {
        return float4(srgb_to_linear(c.rgb) * (paper_white_nits / 80.0), c.a);
    }
    return c;
}
";

struct ShaderSet {
    vs: Com,
    ps: Com,
    serialize: SerializeRootSigFn,
}

enum Shaders {
    NotTried,
    Ready(ShaderSet),
    Failed,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn blob_text(blob: &Com) -> String {
    if blob.is_null() {
        return String::new();
    }
    let p = unsafe { vcall!(blob.ptr(), BLOB_PTR, () -> *const u8;) };
    let n = unsafe { vcall!(blob.ptr(), BLOB_SIZE, () -> usize;) };
    if p.is_null() || n == 0 {
        return String::new();
    }
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p, n) })
        .trim()
        .to_string()
}

unsafe fn compile_shaders() -> Result<ShaderSet, RenderError> {
    let d3dc = unsafe { LoadLibraryW(wide("d3dcompiler_47.dll").as_ptr()) };
    if d3dc.is_null() {
        return Err(RenderError::Shader(
            "d3dcompiler_47.dll could not be loaded".into(),
        ));
    }
    let compile_ptr = unsafe { GetProcAddress(d3dc, c"D3DCompile".as_ptr()) };
    if compile_ptr.is_null() {
        return Err(RenderError::Shader("D3DCompile not exported".into()));
    }
    let compile: D3DCompileFn = unsafe { std::mem::transmute(compile_ptr) };

    let d3d12 = unsafe { LoadLibraryW(wide("d3d12.dll").as_ptr()) };
    if d3d12.is_null() {
        return Err(RenderError::Shader("d3d12.dll could not be loaded".into()));
    }
    let ser_ptr = unsafe { GetProcAddress(d3d12, c"D3D12SerializeRootSignature".as_ptr()) };
    if ser_ptr.is_null() {
        return Err(RenderError::Shader(
            "D3D12SerializeRootSignature not exported".into(),
        ));
    }
    let serialize: SerializeRootSigFn = unsafe { std::mem::transmute(ser_ptr) };

    let compile_one = |entry: &CStr, target: &CStr| -> Result<Com, RenderError> {
        let mut code: *mut c_void = null_mut();
        let mut err: *mut c_void = null_mut();
        let hr = unsafe {
            compile(
                HLSL.as_ptr().cast(),
                HLSL.len(),
                c"villain-fpv.hlsl".as_ptr().cast(),
                null(),
                null_mut(),
                entry.as_ptr().cast(),
                target.as_ptr().cast(),
                0,
                0,
                &mut code,
                &mut err,
            )
        };
        let code = Com(code);
        let err = Com(err);
        if hr < 0 || code.is_null() {
            let msg = unsafe { blob_text(&err) };
            return Err(RenderError::Shader(format!(
                "D3DCompile failed (hr={:#010x}): {msg}",
                hr as u32
            )));
        }
        Ok(code)
    };

    let vs = compile_one(c"vs_main", c"vs_5_0")?;
    let ps = compile_one(c"ps_main", c"ps_5_0")?;
    Ok(ShaderSet { vs, ps, serialize })
}

// ---- D3D12 GPU state ----

struct Tex {
    res: Com,
    upload: Com,
    mapped: *mut u8,
    upload_len: usize,
    w: u32,
    h: u32,
    pitch: u32,
    valid: bool,
}

impl Drop for Tex {
    fn drop(&mut self) {
        if !self.mapped.is_null() {
            unsafe {
                vcall!(self.upload.ptr(), RES_UNMAP, (u32, *const Range); 0, null());
            }
            self.mapped = null_mut();
        }
    }
}

struct Pipe {
    root: Com,
    pso: Com,
    fmt: u32,
}

struct Srv {
    heap: Com,
    cpu: usize,
    gpu: u64,
}

struct Gpu {
    device: Com,
    queue_addr: usize,
    fence: Com,
    list: Com,
    allocs: [Com; RING_LEN],
    event: *mut c_void,
    _rtv_heap: Com,
    rtv_base: usize,
    rtv_inc: usize,
    fence_value: u64,
    ring: FrameRing,
    upload_fence: u64,
    srv: Option<Srv>,
    pipe: Option<Pipe>,
    tex: Option<Tex>,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if !self.event.is_null() {
            unsafe {
                CloseHandle(self.event);
            }
            self.event = null_mut();
        }
    }
}

impl Gpu {
    unsafe fn new(device: Com, queue_addr: usize) -> Result<Self, RenderError> {
        let dev = device.ptr();
        let fence = unsafe {
            create_com(
                "CreateFence",
                |o| vcall!(dev, DEV_CREATE_FENCE, (u64, u32, *const Guid, *mut *mut c_void) -> HRESULT; 0, 0, &IID_FENCE, o),
            )?
        };
        let mut allocs = [const { Com::null() }; RING_LEN];
        for a in &mut allocs {
            *a = unsafe {
                create_com(
                    "CreateCommandAllocator",
                    |o| vcall!(dev, DEV_CREATE_ALLOCATOR, (u32, *const Guid, *mut *mut c_void) -> HRESULT; 0, &IID_ALLOCATOR, o),
                )?
            };
        }
        let a0 = allocs[0].ptr();
        let list = unsafe {
            create_com(
                "CreateCommandList",
                |o| vcall!(dev, DEV_CREATE_LIST, (u32, u32, *mut c_void, *mut c_void, *const Guid, *mut *mut c_void) -> HRESULT; 0, 0, a0, null_mut(), &IID_LIST, o),
            )?
        };
        check(
            unsafe { vcall!(list.ptr(), L_CLOSE, () -> HRESULT;) },
            "list Close",
        )?;

        let event = unsafe { CreateEventW(null(), 0, 0, null()) };
        if event.is_null() {
            return Err(RenderError::Unavailable("CreateEventW"));
        }

        let hd = HeapDesc {
            ty: 2, // D3D12_DESCRIPTOR_HEAP_TYPE_RTV
            num: RING_LEN as u32,
            flags: 0,
            node_mask: 0,
        };
        let rtv_heap = match unsafe {
            create_com(
                "CreateDescriptorHeap(rtv)",
                |o| vcall!(dev, DEV_CREATE_HEAP, (*const HeapDesc, *const Guid, *mut *mut c_void) -> HRESULT; &hd, &IID_HEAP, o),
            )
        } {
            Ok(h) => h,
            Err(e) => {
                unsafe { CloseHandle(event) };
                return Err(e);
            }
        };
        let mut rtv_base: usize = 0;
        unsafe {
            vcall!(rtv_heap.ptr(), HEAP_CPU_START, (*mut usize) -> *mut usize; &mut rtv_base);
        }
        let rtv_inc = unsafe { vcall!(dev, DEV_HANDLE_INCREMENT, (u32) -> u32; 2) } as usize;

        Ok(Self {
            device,
            queue_addr,
            fence,
            list,
            allocs,
            event,
            _rtv_heap: rtv_heap,
            rtv_base,
            rtv_inc,
            fence_value: 0,
            ring: FrameRing::new(),
            upload_fence: 0,
            srv: None,
            pipe: None,
            tex: None,
        })
    }

    unsafe fn completed(&self) -> u64 {
        unsafe { vcall!(self.fence.ptr(), FENCE_GETCOMPLETED, () -> u64;) }
    }

    /// Waits until `self.fence` reaches `target` (bounded by `timeout_ms`). Loops on auto-reset
    /// event wakeups so a leftover signal from an earlier timed-out wait never returns early.
    unsafe fn wait_for(&self, target: u64, timeout_ms: u32) -> bool {
        if unsafe { self.completed() } >= target {
            return true;
        }
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let hr = unsafe {
            vcall!(self.fence.ptr(), FENCE_SETEVENT, (u64, *mut c_void) -> HRESULT; target, self.event)
        };
        if hr < 0 {
            return false;
        }
        loop {
            if unsafe { self.completed() } >= target {
                return true;
            }
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return unsafe { self.completed() } >= target;
            };
            let ms = rem.as_millis().clamp(1, u128::from(u32::MAX)) as u32;
            let w = unsafe { WaitForSingleObject(self.event, ms) };
            if unsafe { self.completed() } >= target {
                return true;
            }
            if w != 0 {
                return false;
            }
        }
    }

    unsafe fn wait_idle(&self, timeout_ms: u32) -> bool {
        unsafe { self.wait_for(self.fence_value, timeout_ms) }
    }

    /// Acquires a free allocator/RTV slot; if all `RING_LEN` slots are still in GPU flight under
    /// extreme frame-gen queueing, waits briefly on the oldest fence instead of dropping the HUD.
    unsafe fn acquire_slot(&mut self, timeout_ms: u32) -> Option<(usize, u64)> {
        let completed = unsafe { self.completed() };
        match self.ring.acquire(completed) {
            Ok(slot) => Some((slot, completed)),
            Err((slot, target)) => {
                if unsafe { self.wait_for(target, timeout_ms) } {
                    let now = unsafe { self.completed() };
                    (now >= target).then_some((slot, now))
                } else {
                    None
                }
            }
        }
    }

    fn drop_surface_deps(&mut self) {
        self.tex = None;
        self.pipe = None;
    }

    unsafe fn ensure_srv(&mut self) -> Result<(), RenderError> {
        if self.srv.is_some() {
            return Ok(());
        }
        let dev = self.device.ptr();
        let hd = HeapDesc {
            ty: 0, // CBV_SRV_UAV
            num: 1,
            flags: 1, // SHADER_VISIBLE
            node_mask: 0,
        };
        let heap = unsafe {
            create_com(
                "CreateDescriptorHeap(srv)",
                |o| vcall!(dev, DEV_CREATE_HEAP, (*const HeapDesc, *const Guid, *mut *mut c_void) -> HRESULT; &hd, &IID_HEAP, o),
            )?
        };
        let mut cpu: usize = 0;
        let mut gpu: u64 = 0;
        unsafe {
            vcall!(heap.ptr(), HEAP_CPU_START, (*mut usize) -> *mut usize; &mut cpu);
            vcall!(heap.ptr(), HEAP_GPU_START, (*mut u64) -> *mut u64; &mut gpu);
        }
        self.srv = Some(Srv { heap, cpu, gpu });
        Ok(())
    }

    unsafe fn ensure_pipe(&mut self, sh: &ShaderSet, fmt: u32) -> Result<(), RenderError> {
        if self.pipe.as_ref().is_some_and(|p| p.fmt == fmt) {
            return Ok(());
        }
        let dev = self.device.ptr();
        let range = DescRange {
            ty: 0, // SRV
            num: 1,
            base_register: 0,
            space: 0,
            offset: 0xFFFF_FFFF,
        };
        let params = [
            RootParam {
                ty: 0, // DESCRIPTOR_TABLE
                data: RootParamData {
                    table: TableParam {
                        num_ranges: 1,
                        ranges: &range,
                    },
                },
                visibility: 5, // PIXEL
            },
            RootParam {
                ty: 1, // 32BIT_CONSTANTS
                data: RootParamData {
                    constants: RootConstants {
                        shader_register: 0,
                        space: 0,
                        num_32bit_values: 2,
                    },
                },
                visibility: 5, // PIXEL
            },
        ];
        let samp = StaticSampler {
            filter: 0, // MIN_MAG_MIP_POINT (1:1 pixel overlay)
            address_u: 3,
            address_v: 3,
            address_w: 3, // CLAMP
            mip_lod_bias: 0.0,
            max_anisotropy: 1,
            comparison: 8, // ALWAYS
            border: 0,
            min_lod: 0.0,
            max_lod: f32::MAX,
            shader_register: 0,
            space: 0,
            visibility: 5, // PIXEL
        };
        let rs = RootSigDesc {
            num_params: params.len() as u32,
            params: params.as_ptr(),
            num_samplers: 1,
            samplers: &samp,
            flags: 0,
        };
        let mut blob: *mut c_void = null_mut();
        let mut err: *mut c_void = null_mut();
        let hr = unsafe { (sh.serialize)(&rs, 1, &mut blob, &mut err) };
        let blob = Com(blob);
        let err = Com(err);
        if hr < 0 || blob.is_null() {
            let msg = unsafe { blob_text(&err) };
            return Err(RenderError::Shader(format!(
                "D3D12SerializeRootSignature failed (hr={:#010x}): {msg}",
                hr as u32
            )));
        }
        let bp = unsafe { vcall!(blob.ptr(), BLOB_PTR, () -> *const c_void;) };
        let bn = unsafe { vcall!(blob.ptr(), BLOB_SIZE, () -> usize;) };
        let root = unsafe {
            create_com(
                "CreateRootSignature",
                |o| vcall!(dev, DEV_CREATE_ROOTSIG, (u32, *const c_void, usize, *const Guid, *mut *mut c_void) -> HRESULT; 0, bp, bn, &IID_ROOTSIG, o),
            )?
        };

        let zero_bc = Bytecode {
            ptr: null(),
            len: 0,
        };
        // Straight-alpha blend: dst_rgb = src_rgb * src_a + dst_rgb * (1 - src_a)
        // D3D12_BLEND_SRC_ALPHA = 5, D3D12_BLEND_INV_SRC_ALPHA = 6, D3D12_BLEND_ONE = 2, ADD = 1
        let rt = RtBlend {
            enable: 1,
            logic_enable: 0,
            src: 5,
            dst: 6,
            op: 1,
            src_alpha: 2,
            dst_alpha: 6,
            op_alpha: 1,
            logic_op: 4,
            write_mask: 0xF,
        };
        let rt_off = RtBlend { enable: 0, ..rt };
        let mut blend = BlendDesc {
            alpha_to_coverage: 0,
            independent: 0,
            rt: [rt_off; 8],
        };
        blend.rt[0] = rt;
        let keep = StencilOp {
            fail: 1,
            depth_fail: 1,
            pass: 1,
            func: 8,
        };
        let mut rtv_formats = [0u32; 8];
        rtv_formats[0] = fmt;

        let desc = PsoDesc {
            root_sig: root.ptr(),
            vs: Bytecode {
                ptr: unsafe { vcall!(sh.vs.ptr(), BLOB_PTR, () -> *const c_void;) },
                len: unsafe { vcall!(sh.vs.ptr(), BLOB_SIZE, () -> usize;) },
            },
            ps: Bytecode {
                ptr: unsafe { vcall!(sh.ps.ptr(), BLOB_PTR, () -> *const c_void;) },
                len: unsafe { vcall!(sh.ps.ptr(), BLOB_SIZE, () -> usize;) },
            },
            ds: zero_bc,
            hs: zero_bc,
            gs: zero_bc,
            stream_output: StreamOutput {
                decl: null(),
                num_entries: 0,
                strides: null(),
                num_strides: 0,
                rasterized: 0,
            },
            blend,
            sample_mask: 0xFFFF_FFFF,
            raster: RasterDesc {
                fill: 3, // SOLID
                cull: 1, // NONE
                front_ccw: 0,
                depth_bias: 0,
                depth_bias_clamp: 0.0,
                slope_bias: 0.0,
                depth_clip: 1,
                multisample: 0,
                aa_line: 0,
                forced_samples: 0,
                conservative: 0,
            },
            depth: DepthDesc {
                depth_enable: 0,
                write_mask: 0,
                func: 8,
                stencil_enable: 0,
                stencil_read: 0xFF,
                stencil_write: 0xFF,
                front: keep,
                back: keep,
            },
            input_layout: InputLayout {
                elements: null(),
                num: 0,
            },
            strip_cut: 0,
            topology_type: 3, // TRIANGLE
            num_rt: 1,
            rtv_formats,
            dsv_format: 0,
            sample_count: 1,
            sample_quality: 0,
            node_mask: 0,
            cached: zero_bc,
            flags: 0,
        };
        let pso = unsafe {
            create_com(
                "CreateGraphicsPipelineState",
                |o| vcall!(dev, DEV_CREATE_PSO, (*const PsoDesc, *const Guid, *mut *mut c_void) -> HRESULT; &desc, &IID_PSO, o),
            )?
        };
        self.pipe = Some(Pipe { root, pso, fmt });
        Ok(())
    }

    unsafe fn create_tex(&mut self, w: u32, h: u32) -> Result<(), RenderError> {
        let dev = self.device.ptr();
        let srv_cpu = self
            .srv
            .as_ref()
            .map(|s| s.cpu)
            .ok_or(RenderError::Unavailable("srv heap"))?;
        let hp_default = HeapProps {
            ty: HEAP_DEFAULT,
            cpu_page: 0,
            pool: 0,
            creation_node: 1,
            visible_node: 1,
        };
        let td = ResDesc {
            dimension: DIM_TEXTURE2D,
            alignment: 0,
            width: w as u64,
            height: h,
            depth_or_array: 1,
            mips: 1,
            format: FMT_R8G8B8A8_UNORM,
            sample_count: 1,
            sample_quality: 0,
            layout: 0,
            flags: 0,
        };
        let res = unsafe {
            create_com("CreateCommittedResource(texture)", |o| {
                vcall!(dev, DEV_CREATE_COMMITTED, (*const HeapProps, u32, *const ResDesc, u32, *const c_void, *const Guid, *mut *mut c_void) -> HRESULT;
                    &hp_default, 0, &td, STATE_PIXEL_SHADER_RESOURCE, null(), &IID_RESOURCE, o)
            })?
        };

        let pitch = row_pitch(w);
        let len = upload_buffer_size(w, h);
        let hp_upload = HeapProps {
            ty: HEAP_UPLOAD,
            cpu_page: 0,
            pool: 0,
            creation_node: 1,
            visible_node: 1,
        };
        let bd = ResDesc {
            dimension: DIM_BUFFER,
            alignment: 0,
            width: len,
            height: 1,
            depth_or_array: 1,
            mips: 1,
            format: 0,
            sample_count: 1,
            sample_quality: 0,
            layout: LAYOUT_ROW_MAJOR,
            flags: 0,
        };
        let upload = unsafe {
            create_com("CreateCommittedResource(upload)", |o| {
                vcall!(dev, DEV_CREATE_COMMITTED, (*const HeapProps, u32, *const ResDesc, u32, *const c_void, *const Guid, *mut *mut c_void) -> HRESULT;
                    &hp_upload, 0, &bd, STATE_GENERIC_READ, null(), &IID_RESOURCE, o)
            })?
        };

        let mut mapped: *mut c_void = null_mut();
        let no_read = Range { begin: 0, end: 0 };
        check(
            unsafe {
                vcall!(upload.ptr(), RES_MAP, (u32, *const Range, *mut *mut c_void) -> HRESULT; 0, &no_read, &mut mapped)
            },
            "Map(upload)",
        )?;
        if mapped.is_null() {
            return Err(RenderError::Call {
                what: "Map(upload)",
                hr: 0,
            });
        }
        unsafe {
            vcall!(dev, DEV_CREATE_SRV, (*mut c_void, *const c_void, usize); res.ptr(), null(), srv_cpu);
        }
        self.tex = Some(Tex {
            res,
            upload,
            mapped: mapped as *mut u8,
            upload_len: len as usize,
            w,
            h,
            pitch,
            valid: false,
        });
        Ok(())
    }

    unsafe fn submit_quad(
        &mut self,
        queue: *mut c_void,
        backbuffer: *mut c_void,
        rtv_fmt: u32,
        slot: usize,
        dst_x: u32,
        dst_y: u32,
        upload_now: bool,
    ) -> Result<(), RenderError> {
        let alloc = self.allocs[slot].ptr();
        let list = self.list.ptr();
        let dev = self.device.ptr();

        check(
            unsafe { vcall!(alloc, ALLOC_RESET, () -> HRESULT;) },
            "alloc Reset",
        )?;
        check(
            unsafe {
                vcall!(list, L_RESET, (*mut c_void, *mut c_void) -> HRESULT; alloc, null_mut())
            },
            "list Reset",
        )?;

        let rtv = self.rtv_base + slot * self.rtv_inc;
        let rd = RtvDesc {
            format: rtv_fmt,
            view_dimension: 4, // TEXTURE2D
            mip_slice: 0,
            plane_slice: 0,
            _union_pad: [0; 2],
        };
        unsafe {
            vcall!(dev, DEV_CREATE_RTV, (*mut c_void, *const RtvDesc, usize); backbuffer, &rd, rtv);
        }

        let tr = |res: *mut c_void, before: u32, after: u32| Barrier {
            ty: 0,
            flags: 0,
            resource: res,
            subresource: ALL_SUBRESOURCES,
            before,
            after,
        };

        let tex = self.tex.as_ref().ok_or(RenderError::Unavailable("tex"))?;
        let tex_ptr = tex.res.ptr();
        let tex_w = tex.w;
        let tex_h = tex.h;

        if upload_now {
            let b = [tr(tex_ptr, STATE_PIXEL_SHADER_RESOURCE, STATE_COPY_DEST)];
            unsafe {
                vcall!(list, L_BARRIER, (u32, *const Barrier); 1, b.as_ptr());
            }
            let dst = CopyLoc {
                resource: tex_ptr,
                ty: COPY_SUBRESOURCE_INDEX,
                offset: 0,
                format: 0,
                width: 0,
                height: 0,
                depth: 0,
                row_pitch: 0,
            };
            let src = CopyLoc {
                resource: tex.upload.ptr(),
                ty: COPY_PLACED_FOOTPRINT,
                offset: 0,
                format: FMT_R8G8B8A8_UNORM,
                width: tex_w,
                height: tex_h,
                depth: 1,
                row_pitch: tex.pitch,
            };
            let bx = Box3 {
                left: 0,
                top: 0,
                front: 0,
                right: tex_w,
                bottom: tex_h,
                back: 1,
            };
            unsafe {
                vcall!(list, L_COPYTEX, (*const CopyLoc, u32, u32, u32, *const CopyLoc, *const Box3);
                    &dst, 0, 0, 0, &src, &bx);
            }
        }

        // Transition texture back to SRV (if uploaded) and backbuffer PRESENT -> RENDER_TARGET.
        let mut bars = [tr(backbuffer, STATE_PRESENT, STATE_RENDER_TARGET); 2];
        let mut nb = 1u32;
        if upload_now {
            bars[0] = tr(tex_ptr, STATE_COPY_DEST, STATE_PIXEL_SHADER_RESOURCE);
            bars[1] = tr(backbuffer, STATE_PRESENT, STATE_RENDER_TARGET);
            nb = 2;
        }
        unsafe {
            vcall!(list, L_BARRIER, (u32, *const Barrier); nb, bars.as_ptr());
        }

        let pipe = self.pipe.as_ref().ok_or(RenderError::Unavailable("pipe"))?;
        let srv = self.srv.as_ref().ok_or(RenderError::Unavailable("srv"))?;
        let vp = Viewport {
            x: dst_x as f32,
            y: dst_y as f32,
            w: tex_w as f32,
            h: tex_h as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        };
        let sc = RectI {
            left: dst_x as i32,
            top: dst_y as i32,
            right: (dst_x + tex_w) as i32,
            bottom: (dst_y + tex_h) as i32,
        };
        let heaps = [srv.heap.ptr()];
        let hdr_consts: [u32; 2] = [
            HDR_PAPER_WHITE_BITS.load(std::sync::atomic::Ordering::Relaxed),
            hdr_mode_for(pipe.fmt),
        ];
        unsafe {
            vcall!(list, L_SETROOTSIG, (*mut c_void); pipe.root.ptr());
            vcall!(list, L_SETPSO, (*mut c_void); pipe.pso.ptr());
            vcall!(list, L_SETHEAPS, (u32, *const *mut c_void); 1, heaps.as_ptr());
            vcall!(list, L_SETROOTTABLE, (u32, u64); 0, srv.gpu);
            vcall!(list, L_SETROOTCONSTANTS, (u32, u32, *const c_void, u32); 1, 2, hdr_consts.as_ptr().cast::<c_void>(), 0);
            vcall!(list, L_SETRT, (u32, *const usize, i32, *const usize); 1, &rtv, 0, null());
            vcall!(list, L_VIEWPORTS, (u32, *const Viewport); 1, &vp);
            vcall!(list, L_SCISSOR, (u32, *const RectI); 1, &sc);
            vcall!(list, L_TOPOLOGY, (u32); 4); // TRIANGLELIST
            vcall!(list, L_DRAW, (u32, u32, u32, u32); 3, 1, 0, 0);
        }

        let back = [tr(backbuffer, STATE_RENDER_TARGET, STATE_PRESENT)];
        unsafe {
            vcall!(list, L_BARRIER, (u32, *const Barrier); 1, back.as_ptr());
        }
        check(
            unsafe { vcall!(list, L_CLOSE, () -> HRESULT;) },
            "list Close",
        )?;

        let lists = [list];
        unsafe {
            vcall!(queue, Q_EXECUTE, (u32, *const *mut c_void); 1, lists.as_ptr());
        }
        let value = self.fence_value + 1;
        let hr = unsafe {
            vcall!(queue, Q_SIGNAL, (*mut c_void, u64) -> HRESULT; self.fence.ptr(), value)
        };
        if hr < 0 {
            return Err(RenderError::DeviceLost { what: "Signal", hr });
        }
        self.fence_value = value;
        self.ring.commit(slot, value);
        if upload_now {
            self.upload_fence = value;
            if let Some(t) = self.tex.as_mut() {
                t.valid = true;
            }
        }
        Ok(())
    }
}

// ---- Overlay state ----

struct OverlayState {
    gpu: Option<Box<Gpu>>,
    shaders: Shaders,
    canvas: SpeedoCanvas,
    /// The canvas changed since the texture was last uploaded.
    upload_pending: bool,
    no_sc3: bool,
    present_count: u64,
    still_drawing: StillDrawingGuard,
}

unsafe impl Send for OverlayState {}

impl Shaders {
    unsafe fn ensure(&mut self) -> Result<&ShaderSet, RenderError> {
        if matches!(self, Shaders::NotTried) {
            match unsafe { compile_shaders() } {
                Ok(s) => *self = Shaders::Ready(s),
                Err(e) => {
                    *self = Shaders::Failed;
                    return Err(e);
                }
            }
        }
        match self {
            Shaders::Ready(s) => Ok(s),
            _ => Err(RenderError::Shader("shader compile failed earlier".into())),
        }
    }
}

impl OverlayState {
    fn new() -> Self {
        Self {
            gpu: None,
            shaders: Shaders::NotTried,
            canvas: SpeedoCanvas::new(),
            upload_pending: false,
            no_sc3: false,
            present_count: 0,
            still_drawing: StillDrawingGuard::new(),
        }
    }

    unsafe fn back_index(&mut self, sc: *mut c_void) -> u32 {
        if !self.no_sc3 {
            let s3 = unsafe { qi(sc, &IID_SWAPCHAIN3) };
            if !s3.is_null() {
                let idx = unsafe { vcall!(s3, SLOT_SC3_GETCURRENTBACKBUFFERINDEX, () -> u32;) };
                unsafe { release_raw(s3) };
                return idx;
            }
            self.no_sc3 = true;
        }
        let mut desc = [0u8; 72];
        let count =
            if unsafe { vcall!(sc, SLOT_SC_GETDESC, (*mut u8) -> HRESULT; desc.as_mut_ptr()) } >= 0
            {
                u32::from_le_bytes([desc[40], desc[41], desc[42], desc[43]]).max(1)
            } else {
                2
            };
        (self.present_count.wrapping_sub(1) % count as u64) as u32
    }

    unsafe fn before_resize(&mut self) {
        self.still_drawing.clear();
        STILL_DRAWING_ARMED.store(false, Relaxed);
        if let Some(g) = self.gpu.as_mut() {
            if unsafe { g.wait_idle(300) } {
                g.drop_surface_deps();
            } else {
                std::mem::forget(self.gpu.take());
            }
        }
    }

    unsafe fn release_gpu(&mut self) {
        self.still_drawing.clear();
        STILL_DRAWING_ARMED.store(false, Relaxed);
        if let Some(g) = self.gpu.take() {
            if unsafe { g.wait_idle(300) } {
                drop(g);
            } else {
                std::mem::forget(g);
            }
        }
    }

    unsafe fn present(
        &mut self,
        sc: *mut c_void,
        queue: *mut c_void,
        game_base: usize,
    ) -> Result<Option<(usize, usize)>, RenderError> {
        if sc.is_null() || queue.is_null() {
            return Ok(None);
        }
        self.present_count = self.present_count.wrapping_add(1);

        let idx = unsafe { self.back_index(sc) };
        let mut bb_ptr: *mut c_void = null_mut();
        let hr = unsafe {
            vcall!(sc, SLOT_SC_GETBUFFER, (u32, *const Guid, *mut *mut c_void) -> HRESULT; idx, &IID_RESOURCE, &mut bb_ptr)
        };
        let bb = Com(bb_ptr);
        check(hr, "GetBuffer")?;
        if bb.is_null() {
            return Err(RenderError::Unavailable("backbuffer"));
        }
        let target = (sc as usize, bb.ptr() as usize);
        if self.still_drawing.already_painted(target.0, target.1) {
            return Ok(None);
        }

        let mut rd: ResDesc = unsafe { std::mem::zeroed() };
        unsafe {
            vcall!(bb.ptr(), RES_GETDESC, (*mut ResDesc) -> *mut ResDesc; &mut rd);
        }
        let bb_w = rd.width as u32;
        let bb_h = rd.height;
        let bb_fmt = rd.format;

        // Rasterize speedometer; if nothing drawn (e.g. on foot), skip GPU work completely.
        let Self {
            gpu: gpu_slot,
            shaders,
            canvas,
            upload_pending,
            ..
        } = self;
        let Some(Frame {
            x: dst_x,
            y: dst_y,
            w: tex_w,
            h: tex_h,
            rgba,
            changed,
        }) = canvas.draw(bb_w, bb_h, game_base)
        else {
            return Ok(None);
        };
        *upload_pending |= changed;
        if tex_w == 0 || tex_h == 0 || rgba.len() < (tex_w as usize) * (tex_h as usize) * 4 {
            return Ok(None);
        }

        let rtv_fmt = rtv_format_for(bb_fmt).ok_or(RenderError::UnsupportedFormat(bb_fmt))?;
        let sh = unsafe { shaders.ensure()? };

        let device = unsafe {
            create_com(
                "GetDevice",
                |o| vcall!(sc, SLOT_SC_GETDEVICE, (*const Guid, *mut *mut c_void) -> HRESULT; &IID_DEVICE, o),
            )?
        };
        let queue_addr = queue as usize;
        if gpu_slot
            .as_ref()
            .is_some_and(|g| g.device.ptr() != device.ptr() || g.queue_addr != queue_addr)
            && let Some(old) = gpu_slot.take()
        {
            if unsafe { old.wait_idle(300) } {
                drop(old);
            } else {
                std::mem::forget(old);
            }
        }
        if gpu_slot.is_none() {
            *gpu_slot = Some(Box::new(unsafe { Gpu::new(device, queue_addr)? }));
        } else {
            drop(device);
        }

        let gpu = gpu_slot.as_mut().unwrap();
        let stale = gpu
            .tex
            .as_ref()
            .is_some_and(|t| (t.w, t.h) != (tex_w, tex_h))
            || gpu.pipe.as_ref().is_some_and(|p| p.fmt != rtv_fmt);
        if stale {
            if unsafe { gpu.wait_idle(300) } {
                gpu.drop_surface_deps();
            } else {
                std::mem::forget(gpu_slot.take());
                return Ok(None);
            }
        }
        let gpu = gpu_slot.as_mut().unwrap();

        let Some((slot, completed)) = (unsafe { gpu.acquire_slot(50) }) else {
            return Ok(None);
        };

        unsafe {
            gpu.ensure_pipe(sh, rtv_fmt)?;
            gpu.ensure_srv()?;
            if gpu.tex.is_none() {
                gpu.create_tex(tex_w, tex_h)?;
            }
        }

        let upload_ready = completed >= gpu.upload_fence;
        let tex = gpu.tex.as_ref().unwrap();
        if !upload_ready && !tex.valid {
            return Ok(None);
        }
        // Same pixels as the texture holds: draw it again without copying.
        let upload_now = upload_ready && (*upload_pending || !tex.valid);
        if upload_now {
            let dst_slice = unsafe { std::slice::from_raw_parts_mut(tex.mapped, tex.upload_len) };
            let row_bytes = (tex_w as usize) * 4;
            let pitch = tex.pitch as usize;
            for row in 0..(tex_h as usize) {
                let s = row * row_bytes;
                let d = row * pitch;
                if let (Some(sr), Some(dr)) = (
                    rgba.get(s..s + row_bytes),
                    dst_slice.get_mut(d..d + row_bytes),
                ) {
                    dr.copy_from_slice(sr);
                }
            }
        }

        unsafe { gpu.submit_quad(queue, bb.ptr(), rtv_fmt, slot, dst_x, dst_y, upload_now)? };
        if upload_now {
            *upload_pending = false;
        }
        Ok(Some(target))
    }
}

// ---- Global hook tables & synchronization ----

const TABLE_LEN: usize = 8;

struct VtEntry {
    vtable: AtomicUsize,
    /// Current chain target per slot (updated when another mod replaces our slot and we re-hook).
    orig: [AtomicUsize; 4],
    /// Target captured at first hook; used when a re-entrant call shows the chain loops back to us.
    first: [AtomicUsize; 4],
    rehooks: [AtomicU32; 4],
    /// Calls observed through this specific vtable (per-vtable so proxy activity cannot hide a
    /// hijacked native swapchain vtable in `maintain()`).
    hits: AtomicU64,
    last_hits: AtomicU64,
}

impl VtEntry {
    const fn new() -> Self {
        Self {
            vtable: AtomicUsize::new(0),
            orig: [const { AtomicUsize::new(0) }; 4],
            first: [const { AtomicUsize::new(0) }; 4],
            rehooks: [const { AtomicU32::new(0) }; 4],
            hits: AtomicU64::new(0),
            last_hits: AtomicU64::new(0),
        }
    }
}

type Table = [VtEntry; TABLE_LEN];

static FACTORIES: Table = [const { VtEntry::new() }; TABLE_LEN];
static SWAPCHAINS: Table = [const { VtEntry::new() }; TABLE_LEN];

const F_CREATE: usize = 0;
const F_HWND: usize = 1;
const F_CORE: usize = 2;
const F_COMP: usize = 3;
const FACTORY_SLOTS: [usize; 4] = [
    SLOT_FACTORY_CREATE_SWAPCHAIN,
    SLOT_FACTORY2_CREATE_FOR_HWND,
    SLOT_FACTORY2_CREATE_FOR_CORE_WINDOW,
    SLOT_FACTORY2_CREATE_FOR_COMPOSITION,
];

const S_PRESENT: usize = 0;
const S_PRESENT1: usize = 1;
const S_RESIZE: usize = 2;
const S_RESIZE1: usize = 3;
const SWAPCHAIN_SLOTS: [usize; 4] = [
    SLOT_SC_PRESENT,
    SLOT_SC1_PRESENT1,
    SLOT_SC_RESIZE_BUFFERS,
    SLOT_SC3_RESIZE_BUFFERS1,
];

static REGISTRY: SwapChainRegistry = SwapChainRegistry::new();
static SYS_DXGI_MOD: AtomicUsize = AtomicUsize::new(0);
static SYS_DXGI_PROBED: AtomicBool = AtomicBool::new(false);
static MAINTAIN_TICKS: AtomicU32 = AtomicU32::new(0);
const MAX_REHOOKS: u32 = 3;
static LOGGED_UNREGISTERED: AtomicBool = AtomicBool::new(false);
static LOGGED_FIRST_DRAW: AtomicBool = AtomicBool::new(false);
static LOGGED_NO_SWAPCHAIN: AtomicBool = AtomicBool::new(false);
static LOGGED_CHAINED: AtomicBool = AtomicBool::new(false);
static LOGGED_PROXY: AtomicBool = AtomicBool::new(false);
static STILL_DRAWING_ARMED: AtomicBool = AtomicBool::new(false);

fn record_vtable_hit(table: &'static Table, vt: usize) {
    for e in table.iter() {
        if e.vtable.load(Acquire) == vt {
            e.hits.fetch_add(1, Relaxed);
            return;
        }
    }
}

pub(super) unsafe fn module_from_addr(addr: usize) -> usize {
    if addr == 0 {
        return 0;
    }
    let mut hmod: *mut c_void = null_mut();
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            addr as *const u16,
            &mut hmod,
        )
    };
    if ok != 0 { hmod as usize } else { 0 }
}

unsafe fn is_native_dxgi_vtable(vt: usize) -> bool {
    let sys = SYS_DXGI_MOD.load(Acquire);
    sys != 0 && unsafe { module_from_addr(vt) } == sys
}

/// Resolves and hooks `C:\Windows\System32\dxgi.dll`'s factory vtable directly so proxy `dxgi.dll`
/// wrappers (OptiScaler, DLSSG-to-FSR3, ReShade, Special K, Streamline) cannot hide the real
/// post-frame-gen DXGI swapchain from us.
unsafe fn ensure_system_dxgi_hooked() -> bool {
    if SYS_DXGI_PROBED.load(Acquire) {
        return true;
    }
    let mut dir_buf = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(dir_buf.as_mut_ptr(), dir_buf.len() as u32) } as usize;
    if n == 0 || n >= dir_buf.len() - 12 {
        return false;
    }
    let mut full = Vec::with_capacity(n + 10);
    full.extend_from_slice(&dir_buf[..n]);
    if full.last().copied() != Some(b'\\' as u16) {
        full.push(b'\\' as u16);
    }
    full.extend("dxgi.dll\0".encode_utf16());

    let mut sys_mod = unsafe { GetModuleHandleW(full.as_ptr()) };
    if sys_mod.is_null() {
        sys_mod = unsafe { LoadLibraryW(full.as_ptr()) };
    }
    if sys_mod.is_null() {
        return false;
    }
    SYS_DXGI_MOD.store(sys_mod as usize, Release);

    let mut hooked = false;
    let p1 = unsafe { GetProcAddress(sys_mod, c"CreateDXGIFactory1".as_ptr()) };
    if !p1.is_null() {
        let f: CreateFactory1Fn = unsafe { std::mem::transmute(p1) };
        let mut obj: *mut c_void = null_mut();
        if unsafe { f(&IID_FACTORY1, &mut obj) } >= 0 && !obj.is_null() {
            unsafe {
                hook_factory(obj);
                release_raw(obj);
            }
            hooked = true;
        }
    }
    let p2 = unsafe { GetProcAddress(sys_mod, c"CreateDXGIFactory2".as_ptr()) };
    if !p2.is_null() {
        let f: CreateFactory2Fn = unsafe { std::mem::transmute(p2) };
        let mut obj: *mut c_void = null_mut();
        if unsafe { f(0, &IID_FACTORY2, &mut obj) } >= 0 && !obj.is_null() {
            unsafe {
                hook_factory(obj);
                release_raw(obj);
            }
            hooked = true;
        }
    }
    if hooked {
        SYS_DXGI_PROBED.store(true, Release);
    }
    hooked
}

static INSTALLED: AtomicBool = AtomicBool::new(false);
static DISABLED: AtomicBool = AtomicBool::new(false);
static STRIKES: AtomicU32 = AtomicU32::new(0);
static HOOK_LOCK: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

static ORIG_CF1: AtomicUsize = AtomicUsize::new(0);
static ORIG_CF2: AtomicUsize = AtomicUsize::new(0);
static GAME_BASE: AtomicUsize = AtomicUsize::new(0);

struct StateCell(UnsafeCell<Option<OverlayState>>);
unsafe impl Sync for StateCell {}

static STATE: StateCell = StateCell(UnsafeCell::new(None));

struct BusyGuard(&'static AtomicBool);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Release);
    }
}

fn try_lock(flag: &'static AtomicBool) -> Option<BusyGuard> {
    flag.compare_exchange(false, true, Acquire, Relaxed)
        .ok()
        .map(|_| BusyGuard(flag))
}

fn spin_lock(flag: &'static AtomicBool, max_ms: u32) -> Option<BusyGuard> {
    for _ in 0..64 {
        if let Some(g) = try_lock(flag) {
            return Some(g);
        }
        std::hint::spin_loop();
    }
    for _ in 0..16 {
        if let Some(g) = try_lock(flag) {
            return Some(g);
        }
        unsafe { SwitchToThread() };
    }
    for _ in 0..max_ms {
        if let Some(g) = try_lock(flag) {
            return Some(g);
        }
        unsafe { Sleep(1) };
    }
    try_lock(flag)
}

thread_local! {
    // Object (`this`) of the outer hooked call on this thread, 0 when none. A re-entrant call on
    // the SAME object is a hook loop (another mod saved our hook as its original); on a different
    // object it is a legitimate nested call (frame generation / proxy swapchains) where the inner
    // swapchain should draw if the outer proxy did not.
    static IN_PRESENT: Cell<usize> = const { Cell::new(0) };
    static DREW_PRESENT: Cell<bool> = const { Cell::new(false) };
    static IN_RESIZE: Cell<usize> = const { Cell::new(0) };
    static IN_CREATE: Cell<usize> = const { Cell::new(0) };
}

struct PresentScope {
    prev_obj: usize,
    prev_drew: bool,
}

impl PresentScope {
    fn enter(obj: usize) -> Self {
        Self {
            prev_obj: IN_PRESENT.replace(obj),
            prev_drew: DREW_PRESENT.get(),
        }
    }
}

impl Drop for PresentScope {
    fn drop(&mut self) {
        IN_PRESENT.set(self.prev_obj);
        DREW_PRESENT.set(self.prev_drew);
    }
}

// ---- Vtable patching helpers ----

fn entry_for(table: &'static Table, vt: usize) -> Option<&'static VtEntry> {
    for e in table.iter() {
        if e.vtable.load(Acquire) == vt {
            return Some(e);
        }
    }
    for e in table.iter() {
        if e.vtable.load(Relaxed) == 0 {
            e.vtable.store(vt, Release);
            return Some(e);
        }
    }
    None
}

/// Chain target for a call that re-entered our hook on the same thread for the same object:
/// another mod's hook sits between us and saved *our* hook as its original. Skip to what we first
/// captured so the chain ends instead of looping, and make that our chain target from now on:
/// the mod above us already calls us, so chaining to it again would run it twice per call.
fn first_for(table: &'static Table, vt: usize, kind: usize) -> usize {
    for e in table.iter() {
        if e.vtable.load(Acquire) == vt {
            let o = e.first[kind].load(Acquire);
            if o != 0 {
                // Only when that mod holds the slot. If we hold it (after a repair), the loop
                // ours -> it -> ours is how it gets called at all; dropping it would hide it.
                let (slots, ours) = if std::ptr::eq(table, &FACTORIES) {
                    (&FACTORY_SLOTS, factory_hook(kind))
                } else {
                    (&SWAPCHAIN_SLOTS, swapchain_hook(kind))
                };
                let held = unsafe { *((vt + slots[kind] * size_of::<usize>()) as *const usize) };
                if held == ours {
                    return o;
                }
                let was = e.orig[kind].swap(o, AcqRel);
                if was != o {
                    crate::log(&format!(
                        "villain-fpv: overlay: slot {kind} (vtable {vt:#x}): {was:#x} calls back into us; chaining past it to {o:#x}"
                    ));
                }
                return o;
            }
        }
    }
    orig_for(table, vt, kind)
}

fn orig_for(table: &'static Table, vt: usize, kind: usize) -> usize {
    for e in table.iter() {
        if e.vtable.load(Acquire) == vt {
            let o = e.orig[kind].load(Acquire);
            if o != 0 {
                return o;
            }
        }
    }
    0
}

unsafe fn write_word(addr: usize, value: usize) -> bool {
    let Some(old) = (unsafe { make_rw(addr, size_of::<usize>()) }) else {
        return false;
    };
    unsafe {
        (*(addr as *const AtomicUsize)).store(value, Release);
        restore_protect(addr, size_of::<usize>(), old);
    }
    true
}

unsafe fn hook_vtable_slot(
    table: &'static Table,
    vt: usize,
    kind: usize,
    slot_no: usize,
    ours: usize,
) -> bool {
    let Some(entry) = entry_for(table, vt) else {
        return false;
    };
    if entry.orig[kind].load(Relaxed) != 0 {
        return false;
    }
    let addr = vt + slot_no * size_of::<usize>();
    let cur = unsafe { *(addr as *const usize) };
    if cur == 0 || cur == ours {
        return false;
    }
    entry.first[kind].store(cur, Release);
    entry.orig[kind].store(cur, Release);
    if !unsafe { write_word(addr, ours) } {
        entry.orig[kind].store(0, Release);
        entry.first[kind].store(0, Release);
        return false;
    }
    true
}

// ---- Factory & swapchain hooks ----

unsafe fn hook_factory(obj: *mut c_void) {
    if obj.is_null() {
        return;
    }
    let Some(_lock) = spin_lock(&HOOK_LOCK, 1000) else {
        return;
    };
    let f1 = unsafe { qi(obj, &IID_FACTORY) };
    if !f1.is_null() {
        let vt = unsafe { vtable_of(f1) };
        unsafe {
            hook_vtable_slot(
                &FACTORIES,
                vt,
                F_CREATE,
                FACTORY_SLOTS[F_CREATE],
                hk_create_swapchain as *const () as usize,
            );
            release_raw(f1);
        }
    }
    let f2 = unsafe { qi(obj, &IID_FACTORY2) };
    if !f2.is_null() {
        let vt = unsafe { vtable_of(f2) };
        unsafe {
            hook_vtable_slot(
                &FACTORIES,
                vt,
                F_HWND,
                FACTORY_SLOTS[F_HWND],
                hk_create_for_hwnd as *const () as usize,
            );
            hook_vtable_slot(
                &FACTORIES,
                vt,
                F_CORE,
                FACTORY_SLOTS[F_CORE],
                hk_create_for_core_window as *const () as usize,
            );
            hook_vtable_slot(
                &FACTORIES,
                vt,
                F_COMP,
                FACTORY_SLOTS[F_COMP],
                hk_create_for_composition as *const () as usize,
            );
            release_raw(f2);
        }
    }
}

unsafe fn hook_swapchain(sc: *mut c_void) {
    let Some(_lock) = spin_lock(&HOOK_LOCK, 1000) else {
        return;
    };
    let vt = unsafe { vtable_of(sc) };
    unsafe {
        hook_vtable_slot(
            &SWAPCHAINS,
            vt,
            S_PRESENT,
            SWAPCHAIN_SLOTS[S_PRESENT],
            hk_present as *const () as usize,
        );
        hook_vtable_slot(
            &SWAPCHAINS,
            vt,
            S_RESIZE,
            SWAPCHAIN_SLOTS[S_RESIZE],
            hk_resize as *const () as usize,
        );
    }
    let s1 = unsafe { qi(sc, &IID_SWAPCHAIN1) };
    if !s1.is_null() {
        unsafe {
            hook_vtable_slot(
                &SWAPCHAINS,
                vtable_of(s1),
                S_PRESENT1,
                SWAPCHAIN_SLOTS[S_PRESENT1],
                hk_present1 as *const () as usize,
            );
            release_raw(s1);
        }
    }
    let s3 = unsafe { qi(sc, &IID_SWAPCHAIN3) };
    if !s3.is_null() {
        unsafe {
            hook_vtable_slot(
                &SWAPCHAINS,
                vtable_of(s3),
                S_RESIZE1,
                SWAPCHAIN_SLOTS[S_RESIZE1],
                hk_resize1 as *const () as usize,
            );
            release_raw(s3);
        }
    }
}

unsafe fn after_create(hr: HRESULT, device: *mut c_void, pp: *mut *mut c_void) {
    if hr < 0 || pp.is_null() {
        return;
    }
    let sc = unsafe { *pp };
    if sc.is_null() || device.is_null() {
        return;
    }
    let q = unsafe { qi(device, &IID_D3D12_COMMAND_QUEUE) };
    if q.is_null() {
        return;
    }
    let q_addr = q as usize;
    let native = unsafe { is_native_dxgi_vtable(vtable_of(sc)) };
    unsafe {
        release_raw(q);
        hook_swapchain(sc);
    }
    let became_primary = REGISTRY.register(sc as usize, q_addr, native);
    crate::log(&format!(
        "villain-fpv: overlay: swapchain {:#x} created on queue {:#x} (native_dxgi={native}, primary={became_primary})",
        sc as usize, q_addr
    ));
}

unsafe extern "system" fn hk_create_factory1(riid: *const Guid, pp: *mut *mut c_void) -> HRESULT {
    let orig = ORIG_CF1.load(Acquire);
    if orig == 0 {
        return E_FAIL;
    }
    let f: CreateFactory1Fn = unsafe { std::mem::transmute(orig) };
    let hr = unsafe { f(riid, pp) };
    if hr >= 0 && !pp.is_null() {
        let obj = unsafe { *pp };
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { hook_factory(obj) }));
    }
    hr
}

unsafe extern "system" fn hk_create_factory2(
    flags: u32,
    riid: *const Guid,
    pp: *mut *mut c_void,
) -> HRESULT {
    let orig = ORIG_CF2.load(Acquire);
    if orig == 0 {
        return E_FAIL;
    }
    let f: CreateFactory2Fn = unsafe { std::mem::transmute(orig) };
    let hr = unsafe { f(flags, riid, pp) };
    if hr >= 0 && !pp.is_null() {
        let obj = unsafe { *pp };
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { hook_factory(obj) }));
    }
    hr
}

unsafe extern "system" fn hk_create_swapchain(
    this: *mut c_void,
    device: *mut c_void,
    desc: *mut c_void,
    pp: *mut *mut c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    if IN_CREATE.get() == this as usize {
        let first = first_for(&FACTORIES, vt, F_CREATE);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: CreateSwapChainFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, device, desc, pp) };
    }
    let orig = orig_for(&FACTORIES, vt, F_CREATE);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: CreateSwapChainFn = unsafe { std::mem::transmute(orig) };
    let outer = IN_CREATE.replace(this as usize);
    let hr = unsafe { f(this, device, desc, pp) };
    IN_CREATE.set(outer);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after_create(hr, device, pp) }));
    hr
}

unsafe extern "system" fn hk_create_for_hwnd(
    this: *mut c_void,
    device: *mut c_void,
    hwnd: *mut c_void,
    desc: *const c_void,
    fullscreen: *const c_void,
    output: *mut c_void,
    pp: *mut *mut c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    if IN_CREATE.get() == this as usize {
        let first = first_for(&FACTORIES, vt, F_HWND);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: CreateForHwndFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, device, hwnd, desc, fullscreen, output, pp) };
    }
    let orig = orig_for(&FACTORIES, vt, F_HWND);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: CreateForHwndFn = unsafe { std::mem::transmute(orig) };
    let outer = IN_CREATE.replace(this as usize);
    let hr = unsafe { f(this, device, hwnd, desc, fullscreen, output, pp) };
    IN_CREATE.set(outer);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after_create(hr, device, pp) }));
    hr
}

unsafe extern "system" fn hk_create_for_core_window(
    this: *mut c_void,
    device: *mut c_void,
    window: *mut c_void,
    desc: *const c_void,
    output: *mut c_void,
    pp: *mut *mut c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    if IN_CREATE.get() == this as usize {
        let first = first_for(&FACTORIES, vt, F_CORE);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: CreateForCoreWindowFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, device, window, desc, output, pp) };
    }
    let orig = orig_for(&FACTORIES, vt, F_CORE);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: CreateForCoreWindowFn = unsafe { std::mem::transmute(orig) };
    let outer = IN_CREATE.replace(this as usize);
    let hr = unsafe { f(this, device, window, desc, output, pp) };
    IN_CREATE.set(outer);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after_create(hr, device, pp) }));
    hr
}

unsafe extern "system" fn hk_create_for_composition(
    this: *mut c_void,
    device: *mut c_void,
    desc: *const c_void,
    output: *mut c_void,
    pp: *mut *mut c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    if IN_CREATE.get() == this as usize {
        let first = first_for(&FACTORIES, vt, F_COMP);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: CreateForCompositionFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, device, desc, output, pp) };
    }
    let orig = orig_for(&FACTORIES, vt, F_COMP);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: CreateForCompositionFn = unsafe { std::mem::transmute(orig) };
    let outer = IN_CREATE.replace(this as usize);
    let hr = unsafe { f(this, device, desc, output, pp) };
    IN_CREATE.set(outer);
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after_create(hr, device, pp) }));
    hr
}

// ---- Present / ResizeBuffers hooks ----

unsafe fn on_present(sc: *mut c_void) -> Option<(usize, usize)> {
    if DISABLED.load(Relaxed) {
        return None;
    }
    let sc_addr = sc as usize;
    let queue_addr = match REGISTRY.select_for_present(sc_addr) {
        PresentTarget::Unregistered => {
            if !LOGGED_UNREGISTERED.swap(true, Relaxed) {
                crate::log(&format!(
                    "villain-fpv: overlay: present on swapchain {sc_addr:#x} that was not created through our hooks; no queue known, nothing drawn on it"
                ));
            }
            return None;
        }
        PresentTarget::Skip => return None,
        PresentTarget::Draw {
            queue,
            switched_from,
        } => {
            if let Some(old) = switched_from {
                crate::log(&format!(
                    "villain-fpv: overlay: primary swapchain switched {old:#x} -> {sc_addr:#x}"
                ));
            }
            queue
        }
    };
    let game_base = GAME_BASE.load(Acquire);
    if game_base == 0 {
        return None;
    }
    let _guard = spin_lock(&BUSY, 50)?;
    let st = (unsafe { (*STATE.0.get()).as_mut() })?;

    match unsafe { st.present(sc, queue_addr as *mut c_void, game_base) } {
        Ok(painted) => {
            STRIKES.store(0, Relaxed);
            if painted.is_some() {
                REGISTRY.note_drawn(sc_addr);
                if !LOGGED_FIRST_DRAW.swap(true, Relaxed) {
                    crate::log(&format!(
                        "villain-fpv: overlay: rendering on swapchain {sc_addr:#x}"
                    ));
                }
            }
            painted
        }
        Err(e) => {
            let n = STRIKES.fetch_add(1, Relaxed) + 1;
            crate::log(&format!(
                "villain-fpv: d3d12 overlay error ({n}/{MAX_STRIKES}): {e:?}"
            ));
            if e.is_fatal() || n >= MAX_STRIKES {
                DISABLED.store(true, Release);
                unsafe { st.release_gpu() };
                crate::log("villain-fpv: d3d12 overlay disabled after errors");
            }
            None
        }
    }
}

unsafe fn after_present(hr: HRESULT, painted: Option<(usize, usize)>) {
    let still_drawing = hr == DXGI_ERROR_WAS_STILL_DRAWING;
    if let Some(_guard) = spin_lock(&BUSY, 5)
        && let Some(st) = (unsafe { (*STATE.0.get()).as_mut() })
    {
        st.still_drawing.finish(still_drawing, painted);
        STILL_DRAWING_ARMED.store(st.still_drawing.is_armed(), Relaxed);
    }
}

unsafe fn run_present_hook(
    this: *mut c_void,
    flags: u32,
    outer: usize,
    call_orig: impl FnOnce() -> HRESULT,
) -> HRESULT {
    if (flags & (DXGI_PRESENT_TEST | DXGI_PRESENT_DO_NOT_SEQUENCE)) != 0 || DISABLED.load(Relaxed) {
        return call_orig();
    }
    let this_addr = this as usize;
    if outer != 0 {
        // Nested Present on a different swapchain: outer is a frame-gen/overlay proxy wrapping
        // `this`. Demote `outer` so future frames bypass it and draw post-FG on `this`.
        if REGISTRY.mark_proxy_wrapping(outer, this_addr) && !LOGGED_PROXY.swap(true, Relaxed) {
            crate::log(&format!(
                "villain-fpv: overlay: detected proxy swapchain {outer:#x} wrapping {this_addr:#x}; deferring draw to inner swapchain"
            ));
        }
        if DREW_PRESENT.get() {
            // Outer already painted on this single transition frame; avoid double-blending.
            return call_orig();
        }
    } else if REGISTRY.is_shadowed_proxy(this_addr) {
        // Known pre-FG proxy: pass straight through without drawing so the inner native swapchain
        // draws cleanly onto every real and generated frame.
        let _scope = PresentScope::enter(this_addr);
        return call_orig();
    }

    let _scope = PresentScope::enter(this_addr);
    let painted = catch_unwind(AssertUnwindSafe(|| unsafe { on_present(this) }))
        .ok()
        .flatten();
    if painted.is_some() {
        DREW_PRESENT.set(true);
    }
    let hr = call_orig();
    if hr == DXGI_ERROR_WAS_STILL_DRAWING || STILL_DRAWING_ARMED.load(Relaxed) {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { after_present(hr, painted) }));
    }
    hr
}

unsafe extern "system" fn hk_present(this: *mut c_void, sync: u32, flags: u32) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    let outer = IN_PRESENT.get();
    if outer == this as usize {
        let first = first_for(&SWAPCHAINS, vt, S_PRESENT);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: PresentFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, sync, flags) };
    }
    let orig = orig_for(&SWAPCHAINS, vt, S_PRESENT);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    record_vtable_hit(&SWAPCHAINS, vt);
    let f: PresentFn = unsafe { std::mem::transmute(orig) };
    unsafe { run_present_hook(this, flags, outer, || f(this, sync, flags)) }
}

unsafe extern "system" fn hk_present1(
    this: *mut c_void,
    sync: u32,
    flags: u32,
    params: *const c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    let outer = IN_PRESENT.get();
    if outer == this as usize {
        let first = first_for(&SWAPCHAINS, vt, S_PRESENT1);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: Present1Fn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, sync, flags, params) };
    }
    let orig = orig_for(&SWAPCHAINS, vt, S_PRESENT1);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    record_vtable_hit(&SWAPCHAINS, vt);
    let f: Present1Fn = unsafe { std::mem::transmute(orig) };
    unsafe { run_present_hook(this, flags, outer, || f(this, sync, flags, params)) }
}

unsafe fn resize_enter(sc: *mut c_void) -> Option<BusyGuard> {
    if !REGISTRY.needs_resize_drain(sc as usize) {
        return None;
    }
    let guard = spin_lock(&BUSY, 500)?;
    if let Some(st) = unsafe { (*STATE.0.get()).as_mut() } {
        unsafe { st.before_resize() };
    }
    Some(guard)
}

unsafe extern "system" fn hk_resize(
    this: *mut c_void,
    count: u32,
    w: u32,
    h: u32,
    fmt: u32,
    flags: u32,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    let outer = IN_RESIZE.get();
    if outer == this as usize {
        let first = first_for(&SWAPCHAINS, vt, S_RESIZE);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: ResizeFn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, count, w, h, fmt, flags) };
    }
    let orig = orig_for(&SWAPCHAINS, vt, S_RESIZE);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: ResizeFn = unsafe { std::mem::transmute(orig) };
    if outer != 0 {
        return unsafe { f(this, count, w, h, fmt, flags) };
    }
    IN_RESIZE.set(this as usize);
    let _held = catch_unwind(AssertUnwindSafe(|| unsafe { resize_enter(this) })).unwrap_or(None);
    let hr = unsafe { f(this, count, w, h, fmt, flags) };
    IN_RESIZE.set(0);
    hr
}

unsafe extern "system" fn hk_resize1(
    this: *mut c_void,
    count: u32,
    w: u32,
    h: u32,
    fmt: u32,
    flags: u32,
    node_mask: *const u32,
    queues: *const *mut c_void,
) -> HRESULT {
    let vt = unsafe { vtable_of(this) };
    let outer = IN_RESIZE.get();
    if outer == this as usize {
        let first = first_for(&SWAPCHAINS, vt, S_RESIZE1);
        if first == 0 {
            return DXGI_ERROR_INVALID_CALL;
        }
        let f: Resize1Fn = unsafe { std::mem::transmute(first) };
        return unsafe { f(this, count, w, h, fmt, flags, node_mask, queues) };
    }
    let orig = orig_for(&SWAPCHAINS, vt, S_RESIZE1);
    if orig == 0 {
        return DXGI_ERROR_INVALID_CALL;
    }
    let f: Resize1Fn = unsafe { std::mem::transmute(orig) };
    if outer != 0 {
        return unsafe { f(this, count, w, h, fmt, flags, node_mask, queues) };
    }
    IN_RESIZE.set(this as usize);
    let _held = catch_unwind(AssertUnwindSafe(|| unsafe { resize_enter(this) })).unwrap_or(None);
    let hr = unsafe { f(this, count, w, h, fmt, flags, node_mask, queues) };
    if hr >= 0 && !queues.is_null() && count > 0 {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
            let q0 = *queues;
            if !q0.is_null() {
                let q = qi(q0, &IID_D3D12_COMMAND_QUEUE);
                if !q.is_null() {
                    let q_addr = q as usize;
                    release_raw(q);
                    if REGISTRY.update_queue(this as usize, q_addr) {
                        crate::log(&format!(
                            "villain-fpv: overlay: ResizeBuffers1 updated queue for swapchain {:#x} -> {q_addr:#x}",
                            this as usize
                        ));
                    }
                }
            }
        }));
    }
    IN_RESIZE.set(0);
    hr
}

// ---- Hook maintenance (other overlays sharing the DXGI vtables) ----

fn factory_hook(kind: usize) -> usize {
    match kind {
        F_CREATE => hk_create_swapchain as *const () as usize,
        F_HWND => hk_create_for_hwnd as *const () as usize,
        F_CORE => hk_create_for_core_window as *const () as usize,
        _ => hk_create_for_composition as *const () as usize,
    }
}

fn swapchain_hook(kind: usize) -> usize {
    match kind {
        S_PRESENT => hk_present as *const () as usize,
        S_PRESENT1 => hk_present1 as *const () as usize,
        S_RESIZE => hk_resize as *const () as usize,
        _ => hk_resize1 as *const () as usize,
    }
}

/// Puts our hook back in any factory / swapchain slot another mod replaced without chaining to
/// us, and chains to that mod's hook so both run. Swapchain slots are left alone while presents
/// still reach us (the other mod chains through us already).
unsafe fn repair_table(
    table: &'static Table,
    what: &str,
    slots: &[usize; 4],
    ours: fn(usize) -> usize,
    check_hits: bool,
) {
    for e in table.iter() {
        let vt = e.vtable.load(Acquire);
        if vt == 0 {
            continue;
        }
        let chained = if check_hits {
            let hits = e.hits.load(Relaxed);
            hits != e.last_hits.swap(hits, Relaxed)
        } else {
            false
        };
        for kind in 0..4 {
            let orig = e.orig[kind].load(Acquire);
            if orig == 0 {
                continue;
            }
            let addr = vt + slots[kind] * size_of::<usize>();
            let cur = unsafe { *(addr as *const usize) };
            let our = ours(kind);
            if cur == our || cur == 0 {
                continue;
            }
            if chained {
                if !LOGGED_CHAINED.swap(true, Relaxed) {
                    crate::log(&format!(
                        "villain-fpv: overlay: {what} slot {kind} now {cur:#x}, but calls still reach our hooks (chained); left as is"
                    ));
                }
                continue;
            }
            let n = e.rehooks[kind].load(Relaxed);
            if n >= MAX_REHOOKS {
                continue;
            }
            e.rehooks[kind].store(n + 1, Relaxed);
            if cur != orig {
                e.orig[kind].store(cur, Release);
            }
            let ok = unsafe { write_word(addr, our) };
            crate::log(&format!(
                "villain-fpv: overlay: {what} slot {kind} (vtable {vt:#x}) was replaced by {cur:#x}; re-hooked={ok}, chaining to it ({}/{MAX_REHOOKS})",
                n + 1
            ));
        }
    }
}

/// Called about once a second from the worker loop.
pub unsafe fn maintain() {
    if !INSTALLED.load(Acquire) || DISABLED.load(Relaxed) {
        return;
    }
    let ticks = MAINTAIN_TICKS.fetch_add(1, Relaxed) + 1;
    if ticks == 20 && REGISTRY.primary() == 0 && !LOGGED_NO_SWAPCHAIN.swap(true, Relaxed) {
        crate::log(
            "villain-fpv: overlay: no swapchain seen 20 s after install (game or another mod created it outside our factory hooks)",
        );
    }
    if !SYS_DXGI_PROBED.load(Acquire) {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { ensure_system_dxgi_hooked() }));
    }
    let Some(_lock) = try_lock(&HOOK_LOCK) else {
        return;
    };
    unsafe {
        repair_table(&FACTORIES, "factory", &FACTORY_SLOTS, factory_hook, false);
        repair_table(
            &SWAPCHAINS,
            "swapchain",
            &SWAPCHAIN_SLOTS,
            swapchain_hook,
            true,
        );
    }
}

// ---- Public installer ----

/// Update the game image base once located (safe to call after `install(host_base, 0)`).
pub fn set_game_base(base: usize) {
    GAME_BASE.store(base, Release);
}

/// Hooks `dxgi.dll!CreateDXGIFactory1` and `CreateDXGIFactory2` via IAT on `host_base`
/// (plus a probe factory to cover factories created before our DLL loaded) and renders the
/// speedometer overlay on every D3D12 `Present` / `Present1`.
pub unsafe fn install(host_base: usize, game_base: usize) -> bool {
    if INSTALLED.swap(true, AcqRel) {
        return true;
    }
    GAME_BASE.store(game_base, Release);
    unsafe {
        *STATE.0.get() = Some(OverlayState::new());
    }

    // Pre-seed ORIG_CF1 / ORIG_CF2 from dxgi.dll if already loaded so a call racing hook_iat
    // always has a valid target.
    let dxgi_mod = unsafe { GetModuleHandleW(wide("dxgi.dll").as_ptr()) };
    if !dxgi_mod.is_null() {
        let p1 = unsafe { GetProcAddress(dxgi_mod, c"CreateDXGIFactory1".as_ptr()) };
        if !p1.is_null() {
            ORIG_CF1.store(p1 as usize, Release);
        }
        let p2 = unsafe { GetProcAddress(dxgi_mod, c"CreateDXGIFactory2".as_ptr()) };
        if !p2.is_null() {
            ORIG_CF2.store(p2 as usize, Release);
        }
    }

    let iat1 = unsafe {
        hook_iat(
            host_base,
            "dxgi.dll",
            "CreateDXGIFactory1",
            hk_create_factory1 as *const () as usize,
        )
    };
    if let Some(orig) = iat1 {
        ORIG_CF1.store(orig, Release);
    }

    let iat2 = unsafe {
        hook_iat(
            host_base,
            "dxgi.dll",
            "CreateDXGIFactory2",
            hk_create_factory2 as *const () as usize,
        )
    };
    if let Some(orig) = iat2 {
        ORIG_CF2.store(orig, Release);
    }

    // Hook the real System32\dxgi.dll factory vtable first so proxy dxgi.dll wrappers
    // (OptiScaler, DLSSG-to-FSR3, ReShade, Special K) cannot hide the post-FG swapchain.
    let sys_probe_hooked = unsafe { ensure_system_dxgi_hooked() };

    // Also probe the host-loaded dxgi.dll in case it differs (proxy or non-standard path).
    let mut probe_hooked = sys_probe_hooked;
    let create1 = ORIG_CF1.load(Acquire);
    if create1 != 0 {
        let f: CreateFactory1Fn = unsafe { std::mem::transmute(create1) };
        let mut obj: *mut c_void = null_mut();
        let hr = unsafe { f(&IID_FACTORY1, &mut obj) };
        if hr >= 0 && !obj.is_null() {
            unsafe {
                hook_factory(obj);
                release_raw(obj);
            }
            probe_hooked = true;
        }
    }

    // Pin our own DLL so hooked COM vtables can never jump into unloaded code.
    let mut pinned: *mut c_void = null_mut();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            (hk_present as *const () as usize) as *const u16,
            &mut pinned,
        );
    }

    let ok = iat1.is_some() || iat2.is_some() || probe_hooked;
    crate::log(&format!(
        "villain-fpv: d3d12 overlay install={ok} (iat1={}, iat2={}, probe={probe_hooked}, sys_dxgi={sys_probe_hooked}, ring={RING_LEN})",
        iat1.is_some(),
        iat2.is_some()
    ));
    ok
}
