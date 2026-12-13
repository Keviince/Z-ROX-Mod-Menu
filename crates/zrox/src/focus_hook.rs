//! Infinite Focus (无限专注) hook for Scarlett 1.0.2.1.
//!
//! Hooks the meter `ApplyDelta(meter, delta, mode)` function at `0x008DC650`.
//! When enabled, negative updates (`delta < 0.0`) on the player's combat Focus meter
//! (verified by both derived vtable `0x062F8CA0` at `meter - 8` and callback
//! `0x05B5AB80` at `meter + 0x18`) are clamped to `0.0` so Focus never drains,
//! while natural recharge and all other meters remain untouched.
//!
//! Installing the detour lazily on first activation and cleanly restoring the original
//! prologue bytes on mod unload leaves the game completely stock when unused or unloaded.

use crate::{Error, Result};

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

const APPLY_DELTA_RVA: u32 = 0x008D_C650;
const NEGATIVE_BRANCH_RVA: u32 = 0x008D_C6D6;
const FOCUS_VTABLE_RVA: usize = 0x062F_8CA0;
const FOCUS_CALLBACK_RVA: usize = 0x05B5_AB80;

const ENTRY_BYTES: [u8; 25] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x48, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x30, 0xC5,
    0xF8, 0x29, 0x74, 0x24, 0x20, 0xC5, 0xF8, 0x57, 0xC0,
];
/// Ends right after `vmovaps [rsp+0x30], xmm7` (zero RIP-relative instructions).
const PROLOGUE_LEN: usize = 15;

const NEGATIVE_BYTES: [u8; 22] = [
    0xFF, 0xC8, 0x0F, 0x98, 0xC1, 0xC5, 0xF8, 0x2E, 0xF0, 0x0F, 0x93, 0xC2, 0x08, 0xCA, 0x75, 0xDA,
    0x89, 0xC0, 0xC5, 0xC0, 0x57, 0xFF,
];

/// Extracts the target of an existing 14-byte `jmp qword ptr [rip+0]` (`FF 25 00 00 00 00 <u64>`)
/// relay occupying the first 15 bytes of `0x008DC650` when the trailing 10 bytes still match
/// `ENTRY_BYTES[15..25]`.
pub(crate) fn existing_relay_target(entry: &[u8]) -> Option<usize> {
    if entry.len() < ENTRY_BYTES.len() {
        return None;
    }
    if entry[..6] != [0xFF, 0x25, 0x00, 0x00, 0x00, 0x00] {
        return None;
    }
    if entry[PROLOGUE_LEN..ENTRY_BYTES.len()] != ENTRY_BYTES[PROLOGUE_LEN..] {
        return None;
    }
    let bytes: [u8; 8] = entry[6..14].try_into().ok()?;
    let addr = u64::from_le_bytes(bytes) as usize;
    (addr >= 0x10000).then_some(addr)
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use core::ffi::c_void;
    use zrox_rt::hooks::{self, DetourHandle};
    use zrox_rt::{sys, win32};

    static GAME_BASE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_APPLY_DELTA: AtomicUsize = AtomicUsize::new(0);
    static ENABLED: AtomicBool = AtomicBool::new(false);
    static ACTIVE_CALLS: AtomicU32 = AtomicU32::new(0);

    enum HookKind {
        Detour(DetourHandle),
        ChainedRelay { ptr_addr: usize, prev_target: usize },
    }

    static HOOK: sys::Mutex<Option<HookKind>> = sys::Mutex::new(None);

    unsafe fn patch_relay_target(ptr_addr: usize, target: usize) -> bool {
        let Some(api) = win32::api() else {
            return false;
        };
        let mut old = 0u32;
        if (api.virtual_protect)(
            ptr_addr as *const c_void,
            core::mem::size_of::<u64>(),
            win32::PAGE_EXECUTE_READWRITE,
            &mut old,
        ) == 0
        {
            return false;
        }
        core::ptr::write_unaligned(ptr_addr as *mut u64, target as u64);
        let mut unused = 0u32;
        (api.virtual_protect)(
            ptr_addr as *const c_void,
            core::mem::size_of::<u64>(),
            old,
            &mut unused,
        );
        (api.flush_instruction_cache)(
            (api.get_current_process)(),
            ptr_addr as *const c_void,
            core::mem::size_of::<u64>(),
        );
        true
    }

    #[inline]
    unsafe fn is_focus_meter(meter: usize) -> bool {
        let base = GAME_BASE.load(Ordering::Relaxed);
        if base == 0 || meter < 8 {
            return false;
        }
        let Some(vtable_ptr) = meter.checked_sub(8) else {
            return false;
        };
        let Some(cb_ptr) = meter.checked_add(0x18) else {
            return false;
        };
        if !win32::is_readable(vtable_ptr, 8) || !win32::is_readable(cb_ptr, 8) {
            return false;
        }
        let vtable = core::ptr::read_unaligned(vtable_ptr as *const usize);
        let cb = core::ptr::read_unaligned(cb_ptr as *const usize);
        vtable == base + FOCUS_VTABLE_RVA && cb == base + FOCUS_CALLBACK_RVA
    }

    unsafe extern "win64" fn hooked_apply_delta(meter: usize, mut delta: f32, mode: u32) {
        ACTIVE_CALLS.fetch_add(1, Ordering::AcqRel);
        if ENABLED.load(Ordering::Acquire) && delta < 0.0 && is_focus_meter(meter) {
            delta = 0.0;
        }
        let orig_addr = ORIG_APPLY_DELTA.load(Ordering::Acquire);
        if orig_addr != 0 {
            let orig: unsafe extern "win64" fn(usize, f32, u32) = core::mem::transmute(orig_addr);
            orig(meter, delta, mode);
        }
        ACTIVE_CALLS.fetch_sub(1, Ordering::AcqRel);
    }

    pub fn set_enabled(on: bool) -> Result<()> {
        if !on {
            ENABLED.store(false, Ordering::Release);
            return Ok(());
        }
        if ORIG_APPLY_DELTA.load(Ordering::Acquire) != 0 {
            ENABLED.store(true, Ordering::Release);
            return Ok(());
        }

        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 {
            return Err(Error::Unsupported("infinite focus requires a linked game image"));
        }

        let entry_addr = base + APPLY_DELTA_RVA as usize;
        let neg_addr = base + NEGATIVE_BRANCH_RVA as usize;
        if !win32::is_readable(entry_addr, ENTRY_BYTES.len())
            || !win32::is_readable(neg_addr, NEGATIVE_BYTES.len())
        {
            return Err(Error::Unsupported("focus meter code pages are not readable"));
        }

        // SAFETY: `is_readable` verified both ranges.
        let (entry_match, neg_match, entry_actual) = unsafe {
            let e = core::slice::from_raw_parts(entry_addr as *const u8, ENTRY_BYTES.len());
            let n = core::slice::from_raw_parts(neg_addr as *const u8, NEGATIVE_BYTES.len());
            (e == ENTRY_BYTES, n == NEGATIVE_BYTES, e)
        };
        if !neg_match {
            crate::log!(
                "focus_hook: signature mismatch (entry={entry_match}, neg={neg_match}) on image {base:#x}; entry={entry_actual:02x?}"
            );
            return Err(Error::Unsupported("focus meter signature mismatch"));
        }

        if !entry_match {
            if let Some(prev_target) = existing_relay_target(entry_actual) {
                if win32::is_readable(prev_target, 1)
                    && prev_target != hooked_apply_delta as usize
                {
                    GAME_BASE.store(base, Ordering::Release);
                    ORIG_APPLY_DELTA.store(prev_target, Ordering::Release);
                    // SAFETY: `entry_addr + 6` is the verified 8-byte target slot of `ff 25 00 00 00 00`.
                    if unsafe { patch_relay_target(entry_addr + 6, hooked_apply_delta as usize) } {
                        *HOOK.lock() = Some(HookKind::ChainedRelay {
                            ptr_addr: entry_addr + 6,
                            prev_target,
                        });
                        ENABLED.store(true, Ordering::Release);
                        crate::log!(
                            "focus_hook: chained onto existing relay at {:#x} (prev={prev_target:#x})",
                            APPLY_DELTA_RVA
                        );
                        return Ok(());
                    }
                    ORIG_APPLY_DELTA.store(0, Ordering::Release);
                    return Err(Error::Unsupported("failed to chain focus meter relay"));
                }
            }
            crate::log!(
                "focus_hook: signature mismatch (entry={entry_match}, neg={neg_match}) on image {base:#x}; entry={entry_actual:02x?}"
            );
            return Err(Error::Unsupported("focus meter signature mismatch"));
        }

        GAME_BASE.store(base, Ordering::Release);
        // SAFETY: both signatures matched the verified Scarlett 1.0.2.1 routine, and
        // `hooked_apply_delta` matches the Windows x64 `(meter, delta, mode)` ABI.
        let res = unsafe {
            hooks::detour_prologue_restorable(
                base,
                size,
                APPLY_DELTA_RVA,
                &ENTRY_BYTES[..PROLOGUE_LEN],
                hooked_apply_delta as *const c_void,
                Some(&ORIG_APPLY_DELTA),
            )
        };
        match res {
            Ok(Some(handle)) => {
                *HOOK.lock() = Some(HookKind::Detour(handle));
                ENABLED.store(true, Ordering::Release);
                crate::log!("focus_hook: installed at {:#x}", APPLY_DELTA_RVA);
                Ok(())
            }
            Ok(None) => {
                crate::log!("focus_hook: entry {:#x} is already patched", APPLY_DELTA_RVA);
                Err(Error::Unsupported("focus meter entry already patched"))
            }
            Err(e) => {
                crate::log!("focus_hook: failed to install ({e})");
                Err(Error::Unsupported("failed to hook focus meter"))
            }
        }
    }

    pub fn is_enabled() -> bool {
        ENABLED.load(Ordering::Acquire)
    }

    pub fn uninstall() {
        ENABLED.store(false, Ordering::Release);
        if let Some(hook) = HOOK.lock().take() {
            match hook {
                HookKind::Detour(mut handle) => {
                    // SAFETY: target code page remains mapped until process exit.
                    unsafe { handle.restore() };
                }
                HookKind::ChainedRelay {
                    ptr_addr,
                    prev_target,
                } => {
                    // SAFETY: target code page remains mapped until process exit.
                    unsafe {
                        let _ = patch_relay_target(ptr_addr, prev_target);
                    }
                }
            }
        }
        for _ in 0..10_000 {
            if ACTIVE_CALLS.load(Ordering::Acquire) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        ORIG_APPLY_DELTA.store(0, Ordering::Release);
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    use super::*;

    pub fn set_enabled(_on: bool) -> Result<()> {
        Err(Error::Unsupported("infinite focus is only supported on Windows x86_64"))
    }

    pub fn is_enabled() -> bool {
        false
    }

    pub fn uninstall() {}
}

pub use imp::{is_enabled, set_enabled, uninstall};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_hook_signatures_match_expected_lengths() {
        assert_eq!(ENTRY_BYTES.len(), 25);
        assert_eq!(PROLOGUE_LEN, 15);
        assert_eq!(NEGATIVE_BYTES.len(), 22);
    }

    #[test]
    fn extracts_existing_14_byte_relay_target() {
        let vodka_relayed: [u8; 25] = [
            0xff, 0x25, 0x00, 0x00, 0x00, 0x00, 0x8a, 0x95, 0x31, 0x48, 0xfc, 0x7f, 0x00, 0x00,
            0x90, 0xc5, 0xf8, 0x29, 0x74, 0x24, 0x20, 0xc5, 0xf8, 0x57, 0xc0,
        ];
        assert_eq!(existing_relay_target(&vodka_relayed), Some(0x7ffc_4831_958a));
        assert_eq!(existing_relay_target(&ENTRY_BYTES), None);

        let mut bad_tail = vodka_relayed;
        bad_tail[24] ^= 0x01;
        assert_eq!(existing_relay_target(&bad_tail), None);
    }
}
