//! PE64 Import Address Table (IAT) hooker.

use std::ffi::{CStr, c_char};

use crate::win::ffi::{make_rw, restore_protect};

/// Finds the IAT slot for `dll_name!fn_name` in the PE64 module at `module_base`.
pub unsafe fn find_iat_slot(module_base: usize, dll_name: &str, fn_name: &str) -> Option<usize> {
    if module_base == 0 {
        return None;
    }
    let rd16 = |a: usize| unsafe { std::ptr::read_unaligned(a as *const u16) };
    let rd32 = |a: usize| unsafe { std::ptr::read_unaligned(a as *const u32) } as usize;
    let rd64 = |a: usize| unsafe { std::ptr::read_unaligned(a as *const u64) };

    // Validate DOS ("MZ"), PE ("PE\0\0"), and PE32+ (0x20B) headers.
    if rd16(module_base) != 0x5A4D {
        return None;
    }
    let pe = module_base.checked_add(rd32(module_base + 0x3C))?;
    if rd32(pe) != 0x0000_4550 || rd16(pe + 24) != 0x020B {
        return None;
    }

    // DataDirectory[1] (Import Table) RVA is at PE + 24 (OptionalHeader) + 112 + 8 = PE + 0x90.
    let imports_rva = rd32(pe + 24 + 112 + 8);
    if imports_rva == 0 {
        return None;
    }

    let mut desc = module_base + imports_rva;
    loop {
        let orig_first_thunk = rd32(desc);
        let name_rva = rd32(desc + 12);
        let first_thunk = rd32(desc + 16);
        if name_rva == 0 && first_thunk == 0 {
            return None;
        }
        if name_rva != 0 && first_thunk != 0 {
            let cur_dll = unsafe { CStr::from_ptr((module_base + name_rva) as *const c_char) }
                .to_string_lossy();
            if cur_dll.eq_ignore_ascii_case(dll_name) {
                if orig_first_thunk == 0 {
                    // Without an Import Lookup Table (ILT), FirstThunk contains resolved VAs
                    // after loader binding rather than IMAGE_IMPORT_BY_NAME RVAs.
                    desc += 20;
                    continue;
                }
                let lookup_rva = orig_first_thunk;
                let mut i = 0usize;
                loop {
                    let entry = rd64(module_base + lookup_rva + i * 8);
                    if entry == 0 {
                        break;
                    }
                    // Bit 63 clear => import by name (IMAGE_IMPORT_BY_NAME: u16 Hint + NUL name).
                    if entry >> 63 == 0 {
                        let name_ptr = (module_base + entry as usize + 2) as *const c_char;
                        let cur_fn = unsafe { CStr::from_ptr(name_ptr) }.to_string_lossy();
                        if cur_fn == fn_name {
                            return Some(module_base + first_thunk + i * 8);
                        }
                    }
                    i += 1;
                }
            }
        }
        desc += 20;
    }
}

/// Patches the IAT entry for `dll_name!fn_name` in `module_base` to point to `replacement`.
/// Matches `dll_name` case-insensitively and returns the original function pointer.
pub unsafe fn hook_iat(
    module_base: usize,
    dll_name: &str,
    fn_name: &str,
    replacement: usize,
) -> Option<usize> {
    let slot = unsafe { find_iat_slot(module_base, dll_name, fn_name)? };
    let orig = unsafe { std::ptr::read_volatile(slot as *const usize) };
    if orig == 0 || orig == replacement {
        return None;
    }
    let old_prot = unsafe { make_rw(slot, size_of::<usize>())? };
    unsafe {
        std::ptr::write_volatile(slot as *mut usize, replacement);
        restore_protect(slot, size_of::<usize>(), old_prot);
    }
    Some(orig)
}
