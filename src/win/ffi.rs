//! Minimal Win32 FFI bindings (no external crates required).

#![allow(dead_code, non_camel_case_types)]

use std::ffi::c_void;
use std::ops::Range;
use std::sync::{Mutex, MutexGuard, PoisonError};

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

const TH32CS_SNAPTHREAD: u32 = 0x4;
const THREAD_SUSPEND_RESUME: u32 = 0x2;
const THREAD_GET_CONTEXT: u32 = 0x8;
/// `CONTEXT_CONTROL_AMD64`: only the instruction pointer, stack pointer, flags and segments.
const CONTEXT_CONTROL: u32 = 0x10_0001;

#[repr(C)]
#[derive(Default)]
struct THREADENTRY32 {
    size: u32,
    usage: u32,
    thread_id: u32,
    owner_process_id: u32,
    base_pri: i32,
    delta_pri: i32,
    flags: u32,
}

/// The x64 `CONTEXT`, naming only the fields we use. `GetThreadContext` fails unless it is
/// 16-byte aligned.
#[repr(C, align(16))]
struct ThreadContext {
    home: [u64; 6],
    flags: u32,
    _to_rip: [u8; 0xc4],
    rip: u64,
    _rest: [u8; 0x3d0],
}

const _: () = {
    assert!(size_of::<ThreadContext>() == 0x4d0);
    assert!(std::mem::offset_of!(ThreadContext, flags) == 0x30);
    assert!(std::mem::offset_of!(ThreadContext, rip) == 0xf8);
};

impl ThreadContext {
    fn control() -> Self {
        Self {
            home: [0; 6],
            flags: CONTEXT_CONTROL,
            _to_rip: [0; 0xc4],
            rip: 0,
            _rest: [0; 0x3d0],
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

    fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
    fn Thread32First(h_snapshot: *mut c_void, lpte: *mut THREADENTRY32) -> i32;
    fn Thread32Next(h_snapshot: *mut c_void, lpte: *mut THREADENTRY32) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn OpenThread(dw_desired_access: u32, b_inherit_handle: i32, dw_thread_id: u32) -> *mut c_void;
    fn SuspendThread(h_thread: *mut c_void) -> u32;
    fn ResumeThread(h_thread: *mut c_void) -> u32;
    fn GetThreadContext(h_thread: *mut c_void, lp_context: *mut ThreadContext) -> i32;
    pub fn CloseHandle(h_object: *mut c_void) -> i32;
    pub fn Sleep(dw_milliseconds: u32);

    pub fn FlushInstructionCache(
        h_process: *mut c_void,
        lp_base_address: *const c_void,
        dw_size: usize,
    ) -> i32;

    pub fn DisableThreadLibraryCalls(h_lib_module: *mut c_void) -> i32;
}

/// Held while stopping threads: two of our own threads must never stop each other.
static TURN: Mutex<()> = Mutex::new(());

/// Every other thread of the game, stopped until this is dropped.
struct Frozen(Vec<*mut c_void>);

impl Frozen {
    /// Stops the other threads while none of them is running inside `range`.
    fn outside(range: &Range<usize>) -> Self {
        let ids = other_thread_ids();
        for _ in 0..50 {
            let frozen = Self::suspend(&ids);
            if !frozen.any_inside(range) {
                return frozen;
            }
            drop(frozen);
            unsafe { Sleep(1) };
        }
        Self::suspend(&ids)
    }

    /// Never allocates once a thread is stopped, because a stopped thread may hold the heap lock.
    fn suspend(ids: &[u32]) -> Self {
        let mut threads = Vec::with_capacity(ids.len());
        for &id in ids {
            unsafe {
                let thread = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, 0, id);
                if thread.is_null() {
                    continue;
                }
                if SuspendThread(thread) == u32::MAX {
                    CloseHandle(thread);
                } else {
                    threads.push(thread);
                }
            }
        }
        Self(threads)
    }

    /// Reading a thread's context also waits for its suspension to take effect.
    fn any_inside(&self, range: &Range<usize>) -> bool {
        let mut inside = false;
        for &thread in &self.0 {
            let mut ctx = ThreadContext::control();
            let read = unsafe { GetThreadContext(thread, &mut ctx) } != 0;
            inside |= read && range.contains(&(ctx.rip as usize));
        }
        inside
    }
}

impl Drop for Frozen {
    fn drop(&mut self) {
        for &thread in &self.0 {
            unsafe {
                ResumeThread(thread);
                CloseHandle(thread);
            }
        }
    }
}

fn other_thread_ids() -> Vec<u32> {
    let mut ids = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot as isize == -1 {
            return ids;
        }
        let (pid, me) = (GetCurrentProcessId(), GetCurrentThreadId());
        let mut entry = THREADENTRY32 {
            size: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.owner_process_id == pid && entry.thread_id != me {
                ids.push(entry.thread_id);
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    ids
}

/// Memory made writable while every other thread is stopped, so another mod cannot put the
/// protection back before our write lands. Dropping it restores the protection, then resumes
/// the threads. Do not allocate, log or take a lock while holding one.
pub struct Writable {
    addr: usize,
    len: usize,
    old: u32,
    _frozen: Frozen,
    /// Released last.
    _turn: MutexGuard<'static, ()>,
}

impl Writable {
    fn new(addr: usize, len: usize, protect: u32) -> Option<Self> {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let frozen = Frozen::outside(&(addr..addr + len));
        let mut old = 0u32;
        let ok = unsafe { VirtualProtect(addr as *const c_void, len, protect, &mut old) };
        if ok == 0 {
            return None;
        }
        Some(Self {
            addr,
            len,
            old,
            _frozen: frozen,
            _turn: turn,
        })
    }
}

impl Drop for Writable {
    fn drop(&mut self) {
        let mut dummy = 0u32;
        unsafe { VirtualProtect(self.addr as *const c_void, self.len, self.old, &mut dummy) };
    }
}

/// Makes `[addr, addr + len)` readable and writable until the guard is dropped.
pub unsafe fn make_rw(addr: usize, len: usize) -> Option<Writable> {
    Writable::new(addr, len, PAGE_READWRITE)
}

/// Makes `[addr, addr + len)` readable, writable and executable until the guard is dropped.
pub unsafe fn make_rwx(addr: usize, len: usize) -> Option<Writable> {
    Writable::new(addr, len, PAGE_EXECUTE_READWRITE)
}

/// Flushes the CPU instruction cache for `[addr, addr + len)`.
pub unsafe fn flush_icache(addr: usize, len: usize) {
    unsafe {
        FlushInstructionCache(GetCurrentProcess(), addr as *const c_void, len);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    fn page() -> usize {
        let page = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                0x1000,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READ,
            )
        };
        assert!(!page.is_null());
        page as usize
    }

    #[test]
    fn writes_survive_another_thread_reprotecting_the_page() {
        let page = page();
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut old = 0u32;
                while !stop.load(Ordering::Relaxed) {
                    unsafe {
                        VirtualProtect(page as *const c_void, 0x1000, PAGE_EXECUTE_READ, &mut old)
                    };
                }
            });
            for value in 1..=300usize {
                let guard = unsafe { make_rwx(page, 8) }.expect("page is ours");
                unsafe { (page as *mut usize).write_volatile(value) };
                drop(guard);
                assert_eq!(unsafe { (page as *const usize).read_volatile() }, value);
            }
            stop.store(true, Ordering::Relaxed);
        });
    }

    #[test]
    fn other_threads_stand_still_while_a_page_is_writable() {
        let page = page();
        let (stop, ticks) = (AtomicBool::new(false), AtomicUsize::new(0));
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    ticks.fetch_add(1, Ordering::Relaxed);
                }
            });
            while ticks.load(Ordering::Relaxed) == 0 {
                std::hint::spin_loop();
            }
            let guard = unsafe { make_rw(page, 8) }.expect("page is ours");
            let before = ticks.load(Ordering::Relaxed);
            unsafe { Sleep(20) };
            let after = ticks.load(Ordering::Relaxed);
            drop(guard);
            unsafe { Sleep(20) };
            let resumed = ticks.load(Ordering::Relaxed);
            stop.store(true, Ordering::Relaxed);
            assert_eq!(before, after);
            assert!(resumed > after);
        });
    }

    #[test]
    fn a_stopped_thread_reports_where_it_is() {
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    std::hint::spin_loop();
                }
            });
            let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
            let frozen = Frozen::suspend(&other_thread_ids());
            let anywhere = frozen.any_inside(&(0x1_0000..usize::MAX));
            let nowhere = frozen.any_inside(&(0..1));
            drop(frozen);
            stop.store(true, Ordering::Relaxed);
            assert!(anywhere && !nowhere);
        });
    }
}
