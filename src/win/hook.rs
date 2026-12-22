//! Win64 near-jump (±2 GiB) trampoline allocator and `pengvin_mod::StageEx` implementation.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Mutex;

use pengvin_mod::HookEx;

use crate::win::ffi::{
    MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_READWRITE,
    VirtualAlloc, VirtualProtect, VirtualQuery, flush_icache, make_rwx, restore_protect,
};

const ALLOC_GRANULARITY: usize = 0x1_0000; // 64 KiB
const MAX_NEAR_DIST: usize = 0x7000_0000; // 1.75 GiB (safely within ±2 GiB rel32)

static POOL: Mutex<Vec<usize>> = Mutex::new(Vec::new());

thread_local! {
    static RET_STACK: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "win64" fn push_ret(orig_ret: u64) {
    RET_STACK.with(|s| s.borrow_mut().push(orig_ret));
}

unsafe extern "win64" fn pop_ret() -> u64 {
    RET_STACK.with(|s| s.borrow_mut().pop().unwrap_or(0))
}

unsafe fn try_alloc_page_near(target: usize) -> Option<usize> {
    let min_addr = target.saturating_sub(MAX_NEAR_DIST).max(ALLOC_GRANULARITY);
    let max_addr = target.saturating_add(MAX_NEAR_DIST);

    // Scan upward from target.
    let mut addr = (target.saturating_add(ALLOC_GRANULARITY)) & !(ALLOC_GRANULARITY - 1);
    while addr < max_addr {
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let got = unsafe {
            VirtualQuery(
                addr as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if got == 0 || mbi.region_size == 0 {
            break;
        }
        let region_end = (mbi.base_address as usize).saturating_add(mbi.region_size);
        if mbi.state == MEM_FREE {
            let cand = (addr.saturating_add(ALLOC_GRANULARITY - 1)) & !(ALLOC_GRANULARITY - 1);
            if cand < max_addr && cand.saturating_add(ALLOC_GRANULARITY) <= region_end {
                let ptr = unsafe {
                    VirtualAlloc(
                        cand as *const c_void,
                        0x1000,
                        MEM_COMMIT | MEM_RESERVE,
                        PAGE_READWRITE,
                    )
                };
                if !ptr.is_null() {
                    return Some(ptr as usize);
                }
            }
        }
        if region_end <= addr {
            break;
        }
        addr = region_end;
    }

    // Scan downward from target.
    let mut addr = target.saturating_sub(ALLOC_GRANULARITY) & !(ALLOC_GRANULARITY - 1);
    while addr >= min_addr {
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let got = unsafe {
            VirtualQuery(
                addr as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if got == 0 || mbi.region_size == 0 {
            break;
        }
        let region_start = mbi.base_address as usize;
        if mbi.state == MEM_FREE {
            let cand = addr & !(ALLOC_GRANULARITY - 1);
            if cand >= region_start
                && cand >= min_addr
                && cand.saturating_add(ALLOC_GRANULARITY)
                    <= region_start.saturating_add(mbi.region_size)
            {
                let ptr = unsafe {
                    VirtualAlloc(
                        cand as *const c_void,
                        0x1000,
                        MEM_COMMIT | MEM_RESERVE,
                        PAGE_READWRITE,
                    )
                };
                if !ptr.is_null() {
                    return Some(ptr as usize);
                }
            }
        }
        if region_start < ALLOC_GRANULARITY || region_start <= min_addr {
            break;
        }
        addr = region_start - ALLOC_GRANULARITY;
    }

    None
}

/// Allocates a dedicated W^X (`PAGE_READWRITE`) 4 KiB page within ±2 GiB of `target`.
/// Call [`seal_near_rx`] after writing machine code to transition it to `PAGE_EXECUTE_READ`.
pub unsafe fn alloc_near(target: usize, len: usize) -> Option<*mut u8> {
    if len == 0 || len > 0x1000 {
        return None;
    }
    let base = unsafe { try_alloc_page_near(target)? };
    let ptr = base as *mut u8;
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    pool.push(base);
    Some(ptr)
}

/// Transitions a trampoline page allocated by [`alloc_near`] from `PAGE_READWRITE` to
/// `PAGE_EXECUTE_READ` (W^X) and flushes the instruction cache.
pub unsafe fn seal_near_rx(ptr: *mut u8, len: usize) -> bool {
    let mut old = 0u32;
    let ok = unsafe { VirtualProtect(ptr.cast::<c_void>(), len, PAGE_EXECUTE_READ, &mut old) != 0 };
    if ok {
        unsafe { flush_icache(ptr as usize, len) };
    }
    ok
}

/// Saves all GPRs, RFLAGS, entry RSP, and XMM0..XMM15 onto the stack in exact `pengvin_mod::RegsEx`
/// layout (`0x190` bytes). Assumes `[RSP]` on entry is `RegsEx.ret` (`RSP % 16 == 8`).
/// Leaves `RSP == &RegsEx` (`RSP % 16 == 0`).
fn emit_save_regs(buf: &mut Vec<u8>) {
    // [rsp] is already ret (+0x188).
    buf.push(0x9C); // pushfq (+0x180)
    buf.push(0x50); // push rax (+0x178)
    buf.push(0x51); // push rcx (+0x170)
    buf.push(0x52); // push rdx (+0x168)
    buf.extend_from_slice(&[0x41, 0x50]); // push r8  (+0x160)
    buf.extend_from_slice(&[0x41, 0x51]); // push r9  (+0x158)
    buf.extend_from_slice(&[0x41, 0x52]); // push r10 (+0x150)
    buf.extend_from_slice(&[0x41, 0x53]); // push r11 (+0x148)
    buf.push(0x53); // push rbx (+0x140)
    buf.push(0x56); // push rsi (+0x138)
    buf.push(0x57); // push rdi (+0x130)
    buf.push(0x55); // push rbp (+0x128)
    buf.extend_from_slice(&[0x41, 0x54]); // push r12 (+0x120)
    buf.extend_from_slice(&[0x41, 0x55]); // push r13 (+0x118)
    buf.extend_from_slice(&[0x41, 0x56]); // push r14 (+0x110)
    buf.extend_from_slice(&[0x41, 0x57]); // push r15 (+0x108)
    // lea rax, [rsp + 0x80] (original entry RSP)
    buf.extend_from_slice(&[0x48, 0x8D, 0x84, 0x24, 0x80, 0x00, 0x00, 0x00]);
    buf.push(0x50); // push rax (+0x100: rsp)
    // sub rsp, 0x100 (space for xmm0..xmm15 at +0x000..+0x100)
    buf.extend_from_slice(&[0x48, 0x81, 0xEC, 0x00, 0x01, 0x00, 0x00]);
    for i in 0..16u8 {
        // movdqu [rsp + i*16], xmm{i}
        buf.push(0xF3);
        if i >= 8 {
            buf.push(0x44); // REX.R
        }
        buf.extend_from_slice(&[0x0F, 0x7F, 0x84 | ((i & 7) << 3), 0x24]);
        buf.extend_from_slice(&((i as u32) * 16).to_le_bytes());
    }
}

/// Restores XMM0..XMM15, GPRs, and RFLAGS from `RegsEx` at `[RSP]`, leaving `RSP` pointing at
/// `RegsEx.ret`.
fn emit_restore_regs(buf: &mut Vec<u8>) {
    for i in 0..16u8 {
        // movdqu xmm{i}, [rsp + i*16]
        buf.push(0xF3);
        if i >= 8 {
            buf.push(0x44); // REX.R
        }
        buf.extend_from_slice(&[0x0F, 0x6F, 0x84 | ((i & 7) << 3), 0x24]);
        buf.extend_from_slice(&((i as u32) * 16).to_le_bytes());
    }
    // add rsp, 0x108 (skip xmm[0..16] + saved rsp)
    buf.extend_from_slice(&[0x48, 0x81, 0xC4, 0x08, 0x01, 0x00, 0x00]);
    buf.extend_from_slice(&[0x41, 0x5F]); // pop r15
    buf.extend_from_slice(&[0x41, 0x5E]); // pop r14
    buf.extend_from_slice(&[0x41, 0x5D]); // pop r13
    buf.extend_from_slice(&[0x41, 0x5C]); // pop r12
    buf.push(0x5D); // pop rbp
    buf.push(0x5F); // pop rdi
    buf.push(0x5E); // pop rsi
    buf.push(0x5B); // pop rbx
    buf.extend_from_slice(&[0x41, 0x5B]); // pop r11
    buf.extend_from_slice(&[0x41, 0x5A]); // pop r10
    buf.extend_from_slice(&[0x41, 0x59]); // pop r9
    buf.extend_from_slice(&[0x41, 0x58]); // pop r8
    buf.push(0x5A); // pop rdx
    buf.push(0x59); // pop rcx
    buf.push(0x58); // pop rax
    buf.push(0x9D); // popfq
}

fn emit_mov_rax_imm64(buf: &mut Vec<u8>, imm: u64) {
    buf.extend_from_slice(&[0x48, 0xB8]);
    buf.extend_from_slice(&imm.to_le_bytes());
}

fn emit_call_win64(buf: &mut Vec<u8>, target: usize) {
    buf.extend_from_slice(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 0x20
    emit_mov_rax_imm64(buf, target as u64);
    buf.extend_from_slice(&[0xFF, 0xD0]); // call rax
    buf.extend_from_slice(&[0x48, 0x83, 0xC4, 0x20]); // add rsp, 0x20
}

fn emit_jmp_abs(buf: &mut Vec<u8>, target: usize) {
    buf.extend_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip+0]
    buf.extend_from_slice(&(target as u64).to_le_bytes());
}

fn emit_jz_placeholder(buf: &mut Vec<u8>) -> usize {
    buf.extend_from_slice(&[0x0F, 0x84, 0, 0, 0, 0]);
    buf.len() - 4
}

fn emit_jne_placeholder(buf: &mut Vec<u8>) -> usize {
    buf.extend_from_slice(&[0x0F, 0x85, 0, 0, 0, 0]);
    buf.len() - 4
}

fn patch_rel32(buf: &mut [u8], disp_off: usize, target_off: usize) {
    let rel = (target_off as isize - (disp_off + 4) as isize) as i32;
    buf[disp_off..disp_off + 4].copy_from_slice(&rel.to_le_bytes());
}

/// Builds the trampoline machine code for an entry or call hook.
fn build_trampoline(
    address: usize,
    displaced: Option<&[u8]>,
    hook: &HookEx,
) -> (Vec<u8>, Option<(usize, usize)>) {
    let mut code = Vec::with_capacity(512);

    emit_save_regs(&mut code);

    // Optional gate check: if *gate == 0, bypass both before and after.
    let gate_jz = if !hook.gate.is_null() {
        emit_mov_rax_imm64(&mut code, hook.gate as u64);
        code.extend_from_slice(&[0x48, 0x8B, 0x00]); // mov rax, [rax]
        code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
        Some(emit_jz_placeholder(&mut code))
    } else {
        None
    };

    let mut skip_jne = None;
    if let Some(before) = hook.before {
        code.extend_from_slice(&[0x48, 0x89, 0xE1]); // mov rcx, rsp (&RegsEx)
        emit_call_win64(&mut code, before as usize);
        if hook.call_target != 0 && hook.skippable {
            // cmp qword ptr [rsp + 0x178], 0 (RegsEx.rax)
            code.extend_from_slice(&[0x48, 0x83, 0xBC, 0x24, 0x78, 0x01, 0x00, 0x00, 0x00]);
            skip_jne = Some(emit_jne_placeholder(&mut code));
        }
    }

    let mut after_addr_patch = None;
    if hook.after.is_some() {
        // mov rcx, [rsp + 0x188] (RegsEx.ret)
        code.extend_from_slice(&[0x48, 0x8B, 0x8C, 0x24, 0x88, 0x01, 0x00, 0x00]);
        emit_call_win64(&mut code, push_ret as *const () as usize);
        // mov rax, <after_stub_addr>
        code.extend_from_slice(&[0x48, 0xB8]);
        let imm_off = code.len();
        code.extend_from_slice(&0u64.to_le_bytes());
        after_addr_patch = Some(imm_off);
        // mov [rsp + 0x188], rax
        code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24, 0x88, 0x01, 0x00, 0x00]);
    }

    let bypass_off = code.len();
    if let Some(jz) = gate_jz {
        patch_rel32(&mut code, jz, bypass_off);
    }

    emit_restore_regs(&mut code);

    if let Some(bytes) = displaced {
        // Entry hook: run displaced prologue, then jump to address + bytes.len().
        code.extend_from_slice(bytes);
        emit_jmp_abs(&mut code, address + bytes.len());
    } else {
        // Call hook: tail-jump to call_target with original stack intact.
        emit_jmp_abs(&mut code, hook.call_target);
    }

    if let Some(jne) = skip_jne {
        let skip_off = code.len();
        patch_rel32(&mut code, jne, skip_off);
        emit_restore_regs(&mut code);
        code.push(0xC3); // ret
    }

    let after_patch = if let (Some(after), Some(imm_off)) = (hook.after, after_addr_patch) {
        while code.len() % 16 != 0 {
            code.push(0xCC);
        }
        let after_stub_off = code.len();
        code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x08]); // sub rsp, 8 (ret slot)
        emit_save_regs(&mut code);
        emit_call_win64(&mut code, pop_ret as *const () as usize);
        // mov [rsp + 0x188], rax (restore original ret)
        code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24, 0x88, 0x01, 0x00, 0x00]);
        code.extend_from_slice(&[0x48, 0x89, 0xE1]); // mov rcx, rsp (&RegsEx)
        emit_call_win64(&mut code, after as usize);
        emit_restore_regs(&mut code);
        code.push(0xC3); // ret
        Some((imm_off, after_stub_off))
    } else {
        None
    };

    (code, after_patch)
}

/// Atomically writes an x86-64 5-byte `opcode + rel32` instruction (plus any trailing `0x90` NOPs
/// up to `patch_len`) using a single 8-byte `lock xchg` for the leading 8 bytes so no concurrent
/// thread can execute a torn instruction.
pub(crate) unsafe fn patch_rel32_atomic(
    address: usize,
    opcode: u8,
    rel32: i32,
    patch_len: usize,
) -> bool {
    let protect_len = patch_len.max(8);
    let Some(old_prot) = (unsafe { make_rwx(address, protect_len) }) else {
        return false;
    };
    unsafe {
        let mut lead = std::ptr::read_unaligned(address as *const [u8; 8]);
        lead[0] = opcode;
        lead[1..5].copy_from_slice(&rel32.to_le_bytes());
        for b in &mut lead[5..patch_len.min(8)] {
            *b = 0x90;
        }
        let word = u64::from_le_bytes(lead);
        #[cfg(target_arch = "x86_64")]
        {
            core::arch::asm!(
                "lock xchg qword ptr [{addr}], {val}",
                addr = in(reg) address,
                val = inout(reg) word => _,
                options(nostack, preserves_flags),
            );
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            std::ptr::write_unaligned(address as *mut u64, word);
        }
        if patch_len > 8 {
            let tail = std::slice::from_raw_parts_mut((address + 8) as *mut u8, patch_len - 8);
            tail.fill(0x90);
        }
        restore_protect(address, protect_len, old_prot);
        flush_icache(address, protect_len);
    }
    true
}

/// `pengvin_mod::StageEx` implementation for native Win64 DLL injection.
pub unsafe extern "C" fn stage_ex(
    _ctx: *mut c_void,
    address: usize,
    expected: *const u8,
    expected_len: usize,
    hook_ptr: *const HookEx,
) -> bool {
    if address == 0 || hook_ptr.is_null() {
        return false;
    }
    let hook = unsafe { *hook_ptr };
    if (hook.size as usize) < size_of::<HookEx>() {
        return false;
    }

    let (patch_len, opcode, displaced) = if hook.call_target != 0 {
        // Call hook: verify E8 rel32 at address targets hook.call_target.
        let Some(bytes) = crate::read_mem::<[u8; 5]>(address) else {
            return false;
        };
        if bytes[0] != 0xE8 {
            return false;
        }
        let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        let dest = (address + 5).wrapping_add_signed(rel as isize);
        if dest != hook.call_target {
            return false;
        }
        (5usize, 0xE8u8, None)
    } else {
        // Entry hook: verify expected prologue bytes.
        if expected.is_null() || !(5..=19).contains(&expected_len) {
            return false;
        }
        let want = unsafe { std::slice::from_raw_parts(expected, expected_len) };
        let mut cur = vec![0u8; expected_len];
        for (i, b) in cur.iter_mut().enumerate() {
            let Some(v) = crate::read_mem::<u8>(address + i) else {
                return false;
            };
            *b = v;
        }
        if cur.as_slice() != want {
            return false;
        }
        (expected_len, 0xE9u8, Some(cur))
    };

    let (mut code, after_patch) = build_trampoline(address, displaced.as_deref(), &hook);
    let Some(tramp_ptr) = (unsafe { alloc_near(address, code.len()) }) else {
        return false;
    };
    let tramp_addr = tramp_ptr as usize;

    if let Some((imm_off, after_stub_off)) = after_patch {
        let after_abs = (tramp_addr + after_stub_off) as u64;
        code[imm_off..imm_off + 8].copy_from_slice(&after_abs.to_le_bytes());
    }

    let Ok(rel32) = i32::try_from(tramp_addr as i64 - (address + 5) as i64) else {
        return false;
    };

    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), tramp_ptr, code.len());
        if !seal_near_rx(tramp_ptr, code.len()) {
            return false;
        }
        if !patch_rel32_atomic(address, opcode, rel32, patch_len) {
            return false;
        }
    }

    true
}
