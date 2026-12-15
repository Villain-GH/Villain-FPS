//! Minimal Win32 FFI bindings (no external crates required).

#![allow(dead_code, non_camel_case_types)]

use std::ffi::c_void;

pub const MEM_COMMIT: u32 = 0x0000_1000;
pub const MEM_RESERVE: u32 = 0x0000_2000;
pub const MEM_FREE: u32 = 0x0001_0000;

pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_GUARD: u32 = 0x100;

pub const DLL_PROCESS_ATTACH: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MEMORY_BASIC_INFORMATION {
    pub base_address: *mut c_void,
    pub allocation_base: *mut c_void,
    pub allocation_protect: u32,
    pub partition_id: u16,
    pub _pad0: u16,
    pub region_size: usize,
    pub state: u32,
    pub protect: u32,
    pub r#type: u32,
}

impl Default for MEMORY_BASIC_INFORMATION {
    fn default() -> Self {
        Self {
            base_address: std::ptr::null_mut(),
            allocation_base: std::ptr::null_mut(),
            allocation_protect: 0,
            partition_id: 0,
            _pad0: 0,
            region_size: 0,
            state: 0,
            protect: 0,
            r#type: 0,
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn VirtualAlloc(
        lp_address: *const c_void,
        dw_size: usize,
        fl_allocation_type: u32,
        fl_protect: u32,
    ) -> *mut c_void;

    pub fn VirtualProtect(
        lp_address: *const c_void,
        dw_size: usize,
        fl_new_protect: u32,
        lpfl_old_protect: *mut u32,
    ) -> i32;

    pub fn VirtualQuery(
        lp_address: *const c_void,
        lp_buffer: *mut MEMORY_BASIC_INFORMATION,
        dw_length: usize,
    ) -> usize;

    pub fn ReadProcessMemory(
        h_process: *mut c_void,
        lp_base_address: *const c_void,
        lp_buffer: *mut c_void,
        n_size: usize,
        lp_number_of_bytes_read: *mut usize,
    ) -> i32;

    pub fn GetCurrentProcess() -> *mut c_void;
    pub fn GetCurrentThreadId() -> u32;

    pub fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
    pub fn GetModuleFileNameW(h_module: *mut c_void, lp_filename: *mut u16, n_size: u32) -> u32;
    pub fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const i8) -> *mut c_void;
    pub fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut c_void;

    pub fn CreateThread(
        lp_thread_attributes: *const c_void,
        dw_stack_size: usize,
        lp_start_address: unsafe extern "system" fn(*mut c_void) -> u32,
        lp_parameter: *mut c_void,
        dw_creation_flags: u32,
        lp_thread_id: *mut u32,
    ) -> *mut c_void;

    pub fn CloseHandle(h_object: *mut c_void) -> i32;
    pub fn Sleep(dw_milliseconds: u32);

    pub fn FlushInstructionCache(
        h_process: *mut c_void,
        lp_base_address: *const c_void,
        dw_size: usize,
    ) -> i32;

    pub fn DisableThreadLibraryCalls(h_lib_module: *mut c_void) -> i32;
}

/// Makes `[addr, addr + len)` readable and writable, returning the previous protection flags.
pub unsafe fn make_rw(addr: usize, len: usize) -> Option<u32> {
    let mut old = 0u32;
    let ok = unsafe { VirtualProtect(addr as *const c_void, len, PAGE_READWRITE, &mut old) };
    (ok != 0).then_some(old)
}

/// Makes `[addr, addr + len)` readable, writable, and executable, returning the previous protection flags.
pub unsafe fn make_rwx(addr: usize, len: usize) -> Option<u32> {
    let mut old = 0u32;
    let ok = unsafe {
        VirtualProtect(
            addr as *const c_void,
            len,
            PAGE_EXECUTE_READWRITE,
            &mut old,
        )
    };
    (ok != 0).then_some(old)
}

/// Restores page protection flags previously returned by [`make_rw`] or [`make_rwx`].
pub unsafe fn restore_protect(addr: usize, len: usize, old: u32) {
    let mut dummy = 0u32;
    unsafe {
        VirtualProtect(addr as *const c_void, len, old, &mut dummy);
    }
}

/// Flushes the CPU instruction cache for `[addr, addr + len)`.
pub unsafe fn flush_icache(addr: usize, len: usize) {
    unsafe {
        FlushInstructionCache(GetCurrentProcess(), addr as *const c_void, len);
    }
}
