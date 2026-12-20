//! Universal controller & keyboard suppression for Z-ROX menu navigation.
//!
//! Combines three complementary layers so menu navigation works seamlessly on any controller
//! (Xbox, DualSense, DualShock 4, Switch Pro) and any GTA VI compatibility runner (VIctory,
//! Larp, Foxhound, Darner, Ocean Drive, Vodka) without leaking inputs or leaving movement stuck:
//! 1. **17 Scarlett `WRITE_BUTTON`/`WRITE_TRIGGER`/`WRITE_LEFT_STICK` hooks** (60–120 Hz):
//!    zeros controller buttons, triggers, and left stick forwarded into the title while open.
//! 2. **`IGameInputReading` COM vtable hooks**:
//!    - slot 22 (`GetGamepadState`): reads navigation buttons for the menu and clears D-pad
//!      (Up = phone, Down = HUD), A/B/X/Y, LB/RB, triggers, and left stick from the game
//!      (covering HID/SDL3/XInput pads alike).
//!    - slots 14/15 (`GetKeyCount` / `GetKeyState`): hides keyboard keys while typing/navigating.
//! 3. **Runner IAT keyboard hooks** (`GetAsyncKeyState`, `GetKeyState`, `GetKeyboardState`,
//!    `GetRawInputData`): hides keyboard presses (such as typing vehicle names) from the runner
//!    and other mods, while explicitly letting `RI_KEY_BREAK` key-up events pass through so no
//!    key can ever stick, and never blocking mouse buttons.
//!
//! Blocking uses a **500 ms auto-expiring `GetTickCount64` watchdog** (`SUPPRESS_UNTIL_MS`), so
//! closing the menu, pausing, loading, or unloading immediately restores normal gameplay controls.

pub(crate) const PAD_UP: u16 = 1;
pub(crate) const PAD_DOWN: u16 = 2;
pub(crate) const PAD_LEFT: u16 = 4;
pub(crate) const PAD_A: u16 = 8;
pub(crate) const PAD_B: u16 = 16;
pub(crate) const PAD_LB: u16 = 32;
pub(crate) const PAD_RB: u16 = 64;
pub(crate) const PAD_RIGHT: u16 = 128;
pub(crate) const PAD_Y: u16 = 256;

/// Maps `GameInputGamepadButtons` bits to Z-ROX menu button flags.
#[inline]
pub(crate) fn map_gi_buttons(b: u32) -> u16 {
    let mut out = 0u16;
    if b & 0x0040 != 0 {
        out |= PAD_UP;
    }
    if b & 0x0080 != 0 {
        out |= PAD_DOWN;
    }
    if b & 0x0100 != 0 {
        out |= PAD_LEFT;
    }
    if b & 0x0200 != 0 {
        out |= PAD_RIGHT;
    }
    if b & 0x0004 != 0 {
        out |= PAD_A;
    }
    if b & 0x0008 != 0 {
        out |= PAD_B;
    }
    if b & 0x0020 != 0 {
        out |= PAD_Y;
    }
    if b & 0x0400 != 0 {
        out |= PAD_LB;
    }
    if b & 0x0800 != 0 {
        out |= PAD_RB;
    }
    out
}

/// Returns whether virtual key `vk` is a keyboard key (`0x08..=0xFE`), leaving mouse buttons
/// (`0x01..=0x06`) untouched.
#[inline]
pub(crate) fn is_blocked_vk(vk: i32) -> bool {
    (0x08..=0xFE).contains(&vk)
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use alloc::vec::Vec;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicUsize, Ordering};
    use zrox_rt::hooks::{self, ChainCallSite, ChainHandle};
    use zrox_rt::{sys, win32};

    const WRITE_BUTTON: u32 = 0x0439_EEB0;
    const WRITE_TRIGGER: u32 = 0x0439_EEF0;
    const WRITE_LEFT_STICK: u32 = 0x001F_EC90;

    const BUTTON_SITES: [u32; 14] = [
        0x007A_4339,
        0x007A_4350,
        0x007A_4364,
        0x007A_4378,
        0x007A_438C,
        0x007A_43A0,
        0x007A_43B4,
        0x007A_43CB,
        0x007A_43E2,
        0x007A_43F6,
        0x007A_440A,
        0x007A_4421,
        0x007A_4438,
        0x007A_444E,
    ];
    const LEFT_TRIGGER_SITE: u32 = 0x007A_4494;
    const RIGHT_TRIGGER_SITE: u32 = 0x007A_44DD;
    const LEFT_STICK_SITE: u32 = 0x007A_4671;

    const SUPPRESS_HOLD_MS: u64 = 500;
    const GI_SCAN_INTERVAL_MS: u64 = 1000;

    const GI_KIND_KEYBOARD: u32 = 0x10;
    const GI_KIND_GAMEPAD: u32 = 0x40000;
    const GI_SLOT_RELEASE: usize = 2;
    const GI_SLOT_GET_CURRENT_READING: usize = 4;
    const GI_SLOT_KEY_COUNT: usize = 14;
    const GI_SLOT_KEY_STATE: usize = 15;
    const GI_SLOT_GAMEPAD_STATE: usize = 22;
    /// A, B, X, Y, D-pad (Up/Down/Left/Right), LB, RB.
    const GI_BLOCKED_BUTTONS: u32 = 0x0FFC;

    #[repr(C)]
    struct GameInputGamepadState {
        buttons: u32,
        left_trigger: f32,
        right_trigger: f32,
        left_thumbstick_x: f32,
        left_thumbstick_y: f32,
        right_thumbstick_x: f32,
        right_thumbstick_y: f32,
    }

    static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static GI_PAD_HOOKED: AtomicBool = AtomicBool::new(false);
    static GI_KEY_HOOKED: AtomicBool = AtomicBool::new(false);
    static SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
    static LAST_GI_SCAN_MS: AtomicU64 = AtomicU64::new(0);
    static ACTIVE_CALLS: AtomicU32 = AtomicU32::new(0);

    static HOOKED_PAD_BITS: AtomicU16 = AtomicU16::new(0);
    static GI_PAD_BITS: AtomicU16 = AtomicU16::new(0);
    static ACTIVE_DEVICE: AtomicUsize = AtomicUsize::new(0);

    static PREV_BUTTON: [AtomicUsize; 14] = [const { AtomicUsize::new(0) }; 14];
    static PREV_LT: AtomicUsize = AtomicUsize::new(0);
    static PREV_RT: AtomicUsize = AtomicUsize::new(0);
    static PREV_LS: AtomicUsize = AtomicUsize::new(0);
    static HANDLE: sys::Mutex<Option<ChainHandle>> = sys::Mutex::new(None);

    static GI_INPUT: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GI_GAMEPAD_STATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GI_KEY_COUNT: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GI_KEY_STATE: AtomicUsize = AtomicUsize::new(0);

    static ORIG_GET_ASYNC_KEY_STATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GET_KEY_STATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GET_KEYBOARD_STATE: AtomicUsize = AtomicUsize::new(0);
    static ORIG_GET_RAW_INPUT_DATA: AtomicUsize = AtomicUsize::new(0);

    static PATCHED_SLOTS: sys::Mutex<Vec<(usize, usize)>> = sys::Mutex::new(Vec::new());

    struct ActiveGuard;
    impl ActiveGuard {
        #[inline]
        fn enter() -> Self {
            ACTIVE_CALLS.fetch_add(1, Ordering::AcqRel);
            Self
        }
    }
    impl Drop for ActiveGuard {
        #[inline]
        fn drop(&mut self) {
            ACTIVE_CALLS.fetch_sub(1, Ordering::AcqRel);
        }
    }

    #[inline]
    fn is_pad_suppressed() -> bool {
        let until = SUPPRESS_UNTIL_MS.load(Ordering::Acquire);
        until != 0 && win32::tick_count64() < until
    }

    #[inline]
    fn is_key_suppressed() -> bool {
        win32::is_available() && is_pad_suppressed()
    }

    #[inline]
    fn menu_bit_and_fallback_vk(button_idx: u32) -> Option<(u16, i32)> {
        match button_idx {
            0x2 => Some((PAD_LB, b'Q' as i32)),
            0x3 => Some((PAD_RB, b'E' as i32)),
            0x5 => Some((PAD_B, 0x08)),  // Backspace
            0x6 => Some((PAD_A, 0x0D)),  // Enter
            0xC => Some((PAD_UP, 0x26)),
            0xD => Some((PAD_RIGHT, 0x27)),
            0xE => Some((PAD_DOWN, 0x28)),
            0xF => Some((PAD_LEFT, 0x25)),
            _ => None,
        }
    }

    #[inline]
    unsafe fn write_button_common(slot: usize, device: *mut u8, button_idx: u32, raw_pressed: u32) {
        if let Some((pad_bit, fallback_vk)) = menu_bit_and_fallback_vk(button_idx) {
            let dev = device as usize;
            let hw_down = raw_pressed != 0 && !win32::async_key_down(fallback_vk);
            if hw_down {
                let prev = ACTIVE_DEVICE.swap(dev, Ordering::AcqRel);
                if prev != dev {
                    HOOKED_PAD_BITS.store(pad_bit, Ordering::Release);
                } else {
                    HOOKED_PAD_BITS.fetch_or(pad_bit, Ordering::AcqRel);
                }
            } else if ACTIVE_DEVICE.load(Ordering::Acquire) == dev {
                HOOKED_PAD_BITS.fetch_and(!pad_bit, Ordering::AcqRel);
            }
        }

        let suppress = is_pad_suppressed();
        let target = if suppress {
            IMAGE_BASE.load(Ordering::Acquire) + WRITE_BUTTON as usize
        } else {
            PREV_BUTTON[slot].load(Ordering::Acquire)
        };
        if target == 0 {
            return;
        }
        let f: unsafe extern "system" fn(*mut u8, u32, u32) = core::mem::transmute(target);
        let out_pressed = if suppress { 0 } else { raw_pressed };
        f(device, button_idx, out_pressed);
    }

    macro_rules! button_trampolines {
        ($($idx:literal => $fn_name:ident),* $(,)?) => {
            $(
                unsafe extern "system" fn $fn_name(device: *mut u8, button_idx: u32, raw_pressed: u32) {
                    write_button_common($idx, device, button_idx, raw_pressed);
                }
            )*
            const BUTTON_HOOKS: [*const c_void; 14] = [
                $($fn_name as *const c_void),*
            ];
        };
    }

    button_trampolines!(
        0 => write_button_0,
        1 => write_button_1,
        2 => write_button_2,
        3 => write_button_3,
        4 => write_button_4,
        5 => write_button_5,
        6 => write_button_6,
        7 => write_button_7,
        8 => write_button_8,
        9 => write_button_9,
        10 => write_button_10,
        11 => write_button_11,
        12 => write_button_12,
        13 => write_button_13,
    );

    #[inline]
    unsafe fn write_trigger_common(
        prev_slot: &AtomicUsize,
        device: *mut u8,
        axis: u32,
        raw: f32,
        deadzone: f32,
        limit: f32,
    ) {
        let suppress = is_pad_suppressed();
        let target = if suppress {
            IMAGE_BASE.load(Ordering::Acquire) + WRITE_TRIGGER as usize
        } else {
            prev_slot.load(Ordering::Acquire)
        };
        if target == 0 {
            return;
        }
        let f: unsafe extern "system" fn(*mut u8, u32, f32, f32, f32) =
            core::mem::transmute(target);
        f(device, axis, if suppress { 0.0 } else { raw }, deadzone, limit);
    }

    unsafe extern "system" fn write_lt_hook(
        device: *mut u8,
        axis: u32,
        raw: f32,
        deadzone: f32,
        limit: f32,
    ) {
        write_trigger_common(&PREV_LT, device, axis, raw, deadzone, limit);
    }

    unsafe extern "system" fn write_rt_hook(
        device: *mut u8,
        axis: u32,
        raw: f32,
        deadzone: f32,
        limit: f32,
    ) {
        write_trigger_common(&PREV_RT, device, axis, raw, deadzone, limit);
    }

    unsafe extern "system" fn write_ls_hook(device: *mut u8, x: f32, y: f32) {
        let suppress = is_pad_suppressed();
        let target = if suppress {
            IMAGE_BASE.load(Ordering::Acquire) + WRITE_LEFT_STICK as usize
        } else {
            PREV_LS.load(Ordering::Acquire)
        };
        if target == 0 {
            return;
        }
        let f: unsafe extern "system" fn(*mut u8, f32, f32) = core::mem::transmute(target);
        if suppress {
            f(device, 0.0, 0.0);
        } else {
            f(device, x, y);
        }
    }

    // ---- Shared PE & slot patching helpers ----

    unsafe fn pe_info(base: usize) -> Option<(usize, u32)> {
        if !win32::is_readable(base, 0x40) {
            return None;
        }
        if core::ptr::read_unaligned(base as *const u16) != 0x5A4D {
            return None;
        }
        let lfanew = core::ptr::read_unaligned((base + 0x3C) as *const u32) as usize;
        if !(0x40..=0x1000).contains(&lfanew) {
            return None;
        }
        let nt = base.checked_add(lfanew)?;
        if !win32::is_readable(nt, 0x108) {
            return None;
        }
        if core::ptr::read_unaligned(nt as *const u32) != 0x0000_4550 {
            return None;
        }
        if core::ptr::read_unaligned((nt + 0x18) as *const u16) != 0x020B {
            return None;
        }
        let size_of_image = core::ptr::read_unaligned((nt + 0x50) as *const u32);
        Some((nt, size_of_image))
    }

    unsafe fn cstr_len(addr: usize, max: usize) -> Option<&'static [u8]> {
        for i in 0..max {
            let p = addr.checked_add(i)?;
            if !win32::is_readable(p, 1) {
                return None;
            }
            if *(p as *const u8) == 0 {
                return Some(core::slice::from_raw_parts(addr as *const u8, i));
            }
        }
        None
    }

    fn bytes_eq_ascii_ignore_case(a: &[u8], b: &str) -> bool {
        let bb = b.as_bytes();
        a.len() == bb.len()
            && a.iter()
                .zip(bb.iter())
                .all(|(&x, &y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
    }

    fn bytes_starts_with_ascii_ignore_case(a: &[u8], prefix: &str) -> bool {
        let pb = prefix.as_bytes();
        a.len() >= pb.len()
            && a[..pb.len()]
                .iter()
                .zip(pb.iter())
                .all(|(&x, &y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
    }

    fn utf16_eq_ascii_ignore_case(w: &[u16], ascii: &str) -> bool {
        let b = ascii.as_bytes();
        w.len() == b.len()
            && w.iter()
                .zip(b.iter())
                .all(|(&x, &y)| x <= 0x7F && (x as u8).to_ascii_lowercase() == y.to_ascii_lowercase())
    }

    fn utf16_starts_with_ascii_ignore_case(w: &[u16], prefix: &str) -> bool {
        let b = prefix.as_bytes();
        w.len() >= b.len()
            && w[..b.len()]
                .iter()
                .zip(b.iter())
                .all(|(&x, &y)| x <= 0x7F && (x as u8).to_ascii_lowercase() == y.to_ascii_lowercase())
    }

    unsafe fn patch_pointer_slot(slot_ptr: usize, replacement: usize, orig_slot: &AtomicUsize) -> bool {
        if !win32::is_readable(slot_ptr, 8) {
            return false;
        }
        let cur = core::ptr::read_unaligned(slot_ptr as *const usize);
        if cur == replacement || cur == 0 || !win32::is_readable(cur, 1) {
            return cur == replacement;
        }
        let _ = orig_slot.compare_exchange(0, cur, Ordering::AcqRel, Ordering::Acquire);
        let Some(old) = win32::virtual_protect_ptr(slot_ptr, 8, win32::PAGE_READWRITE) else {
            return false;
        };
        core::ptr::write_volatile(slot_ptr as *mut usize, replacement);
        let _ = win32::virtual_protect_ptr(slot_ptr, 8, old);
        let mut list = PATCHED_SLOTS.lock();
        if !list.iter().any(|&(s, _)| s == slot_ptr) {
            list.push((slot_ptr, cur));
        }
        true
    }

    // ---- Universal GameInput COM vtable hooks ----

    unsafe fn find_gameinput_create(base: usize, image_size: usize) -> Option<usize> {
        if let Some((nt, pe_size)) = pe_info(base) {
            let size = pe_size as usize;
            let imp_rva = core::ptr::read_unaligned((nt + 0x90) as *const u32) as usize;
            if imp_rva != 0 && imp_rva + 20 <= size {
                for desc_idx in 0..512 {
                    let desc = base + imp_rva + desc_idx * 20;
                    if !win32::is_readable(desc, 20) {
                        break;
                    }
                    let oft = core::ptr::read_unaligned(desc as *const u32) as usize;
                    let name_rva = core::ptr::read_unaligned((desc + 12) as *const u32) as usize;
                    let ft = core::ptr::read_unaligned((desc + 16) as *const u32) as usize;
                    if name_rva == 0 && ft == 0 {
                        break;
                    }
                    if name_rva == 0 || name_rva >= size || ft == 0 || ft >= size {
                        continue;
                    }
                    let Some(dll_name) = cstr_len(base + name_rva, 128) else {
                        continue;
                    };
                    if !bytes_eq_ascii_ignore_case(dll_name, "gameinput.dll") {
                        continue;
                    }
                    for i in 0..64 {
                        let iat_entry = base + ft + i * 8;
                        if !win32::is_readable(iat_entry, 8) {
                            break;
                        }
                        let fn_addr = core::ptr::read_unaligned(iat_entry as *const usize);
                        if fn_addr == 0 {
                            break;
                        }
                        let matched = if oft == 0 || oft >= size {
                            true
                        } else {
                            let oft_entry = base + oft + i * 8;
                            if !win32::is_readable(oft_entry, 8) {
                                false
                            } else {
                                let thunk = core::ptr::read_unaligned(oft_entry as *const u64);
                                if thunk & (1u64 << 63) != 0 {
                                    (thunk & 0xFFFF) == 1
                                } else {
                                    let hint_rva = thunk as usize;
                                    hint_rva + 2 < size
                                        && cstr_len(base + hint_rva + 2, 64).is_some_and(|n| {
                                            bytes_eq_ascii_ignore_case(n, "GameInputCreate")
                                        })
                                }
                            }
                        };
                        if matched && win32::is_readable(fn_addr, 1) {
                            return Some(fn_addr);
                        }
                    }
                }
            }

            // Fallback for larp and forks that point Import Directory at an empty terminator.
            let num_sec = core::ptr::read_unaligned((nt + 0x06) as *const u16) as usize;
            let opt_size = core::ptr::read_unaligned((nt + 0x14) as *const u16) as usize;
            let sec_base = nt + 0x18 + opt_size;
            const TARGET_NAME: &[u8] = b"GameInput.dll\0";
            for si in 0..num_sec.min(64) {
                let sh = sec_base + si * 40;
                if !win32::is_readable(sh, 40) {
                    break;
                }
                let vsize = core::ptr::read_unaligned((sh + 0x08) as *const u32) as usize;
                let va = core::ptr::read_unaligned((sh + 0x0C) as *const u32) as usize;
                let ch = core::ptr::read_unaligned((sh + 0x24) as *const u32);
                const MEM_READ: u32 = 0x4000_0000;
                const MEM_EXECUTE: u32 = 0x2000_0000;
                if (ch & MEM_EXECUTE) != 0 || (ch & MEM_READ) == 0 || va >= size {
                    continue;
                }
                let len = vsize.min(size - va);
                if len < TARGET_NAME.len() || !win32::is_readable(base + va, len) {
                    continue;
                }
                let sec = core::slice::from_raw_parts((base + va) as *const u8, len);
                for off in 0..=(len - TARGET_NAME.len()) {
                    if sec[off] != b'G' && sec[off] != b'g' {
                        continue;
                    }
                    if !bytes_eq_ascii_ignore_case(&sec[off..off + 13], "gameinput.dll")
                        || sec[off + 13] != 0
                    {
                        continue;
                    }
                    let name_rva = (va + off) as u32;
                    let mut j = 12usize;
                    while j + 8 <= len {
                        let w = core::ptr::read_unaligned(sec.as_ptr().add(j) as *const u32);
                        if w == name_rva {
                            let desc_ptr = sec.as_ptr().add(j - 12);
                            let d_oft = core::ptr::read_unaligned(desc_ptr as *const u32) as usize;
                            let d_ft =
                                core::ptr::read_unaligned(desc_ptr.add(16) as *const u32) as usize;
                            if d_ft != 0 && d_ft + 8 <= size && d_oft < size {
                                let iat_ptr = base + d_ft;
                                if win32::is_readable(iat_ptr, 8) {
                                    let fn_addr =
                                        core::ptr::read_unaligned(iat_ptr as *const usize);
                                    if fn_addr != 0
                                        && (fn_addr < base || fn_addr >= base + image_size)
                                        && (fn_addr >> 63) == 0
                                        && win32::is_readable(fn_addr, 1)
                                    {
                                        return Some(fn_addr);
                                    }
                                }
                            }
                        }
                        j += 4;
                    }
                }
            }
        }

        if let Some(gi_mod) = win32::find_module("gameinput.dll") {
            if let Some(proc_ptr) = win32::find_export(gi_mod, "GameInputCreate") {
                return Some(proc_ptr as usize);
            }
        }
        None
    }

    unsafe extern "win64" fn hooked_gi_gamepad_state(
        reading: usize,
        out: *mut GameInputGamepadState,
    ) -> u8 {
        let _guard = ActiveGuard::enter();
        let orig = ORIG_GI_GAMEPAD_STATE.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "win64" fn(usize, *mut GameInputGamepadState) -> u8 =
            core::mem::transmute(orig);
        let ok = f(reading, out);
        if ok != 0 && !out.is_null() {
            let state = &mut *out;
            GI_PAD_BITS.store(map_gi_buttons(state.buttons), Ordering::Release);
            if is_pad_suppressed() {
                state.buttons &= !GI_BLOCKED_BUTTONS;
                state.left_trigger = 0.0;
                state.right_trigger = 0.0;
                state.left_thumbstick_x = 0.0;
                state.left_thumbstick_y = 0.0;
            }
        }
        ok
    }

    unsafe extern "win64" fn hooked_gi_key_count(reading: usize) -> u32 {
        let _guard = ActiveGuard::enter();
        if is_key_suppressed() {
            return 0;
        }
        let orig = ORIG_GI_KEY_COUNT.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "win64" fn(usize) -> u32 = core::mem::transmute(orig);
        f(reading)
    }

    unsafe extern "win64" fn hooked_gi_key_state(
        reading: usize,
        count: u32,
        out: *mut u8,
    ) -> u32 {
        let _guard = ActiveGuard::enter();
        if is_key_suppressed() {
            return 0;
        }
        let orig = ORIG_GI_KEY_STATE.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "win64" fn(usize, u32, *mut u8) -> u32 = core::mem::transmute(orig);
        f(reading, count, out)
    }

    unsafe fn try_hook_gameinput_inner() {
        if GI_PAD_HOOKED.load(Ordering::Acquire) && GI_KEY_HOOKED.load(Ordering::Acquire) {
            return;
        }
        let base = IMAGE_BASE.load(Ordering::Acquire);
        let size = hooks::game_size();
        if base == 0 || size == 0 {
            return;
        }
        let mut gi = GI_INPUT.load(Ordering::Acquire);
        if gi == 0 {
            let Some(create_addr) = find_gameinput_create(base, size) else {
                return;
            };
            let create: unsafe extern "win64" fn(*mut usize) -> i32 =
                core::mem::transmute(create_addr);
            let mut created = 0usize;
            if create(&mut created) < 0 || created == 0 {
                return;
            }
            if GI_INPUT
                .compare_exchange(0, created, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                if win32::is_readable(created, 8) {
                    let ivt = core::ptr::read_unaligned(created as *const usize);
                    if win32::is_readable(ivt + GI_SLOT_RELEASE * 8, 8) {
                        let rel: unsafe extern "win64" fn(usize) -> u32 = core::mem::transmute(
                            core::ptr::read_unaligned((ivt + GI_SLOT_RELEASE * 8) as *const usize),
                        );
                        rel(created);
                    }
                }
                gi = GI_INPUT.load(Ordering::Acquire);
            } else {
                gi = created;
            }
        }
        if gi == 0 || !win32::is_readable(gi, 8) {
            return;
        }
        let ivt = core::ptr::read_unaligned(gi as *const usize);
        if !win32::is_readable(ivt + GI_SLOT_GET_CURRENT_READING * 8, 8) {
            return;
        }
        let get_current: unsafe extern "win64" fn(usize, u32, usize, *mut usize) -> i32 =
            core::mem::transmute(core::ptr::read_unaligned(
                (ivt + GI_SLOT_GET_CURRENT_READING * 8) as *const usize,
            ));

        if !GI_PAD_HOOKED.load(Ordering::Acquire) {
            let mut reading = 0usize;
            if get_current(gi, GI_KIND_GAMEPAD, 0, &mut reading) >= 0 && reading != 0 {
                if win32::is_readable(reading, 8) {
                    let vtbl = core::ptr::read_unaligned(reading as *const usize);
                    let slot_ptr = vtbl + GI_SLOT_GAMEPAD_STATE * 8;
                    if patch_pointer_slot(
                        slot_ptr,
                        hooked_gi_gamepad_state as *const () as usize,
                        &ORIG_GI_GAMEPAD_STATE,
                    ) {
                        GI_PAD_HOOKED.store(true, Ordering::Release);
                        crate::log!("pad: hooked GameInput::GetGamepadState (vtable slot 22)");
                    }
                    if win32::is_readable(vtbl + GI_SLOT_RELEASE * 8, 8) {
                        let rel: unsafe extern "win64" fn(usize) -> u32 = core::mem::transmute(
                            core::ptr::read_unaligned((vtbl + GI_SLOT_RELEASE * 8) as *const usize),
                        );
                        rel(reading);
                    }
                }
            }
        }

        if !GI_KEY_HOOKED.load(Ordering::Acquire) {
            let mut reading = 0usize;
            if get_current(gi, GI_KIND_KEYBOARD, 0, &mut reading) >= 0 && reading != 0 {
                if win32::is_readable(reading, 8) {
                    let vtbl = core::ptr::read_unaligned(reading as *const usize);
                    let ok_count = patch_pointer_slot(
                        vtbl + GI_SLOT_KEY_COUNT * 8,
                        hooked_gi_key_count as *const () as usize,
                        &ORIG_GI_KEY_COUNT,
                    );
                    let ok_state = patch_pointer_slot(
                        vtbl + GI_SLOT_KEY_STATE * 8,
                        hooked_gi_key_state as *const () as usize,
                        &ORIG_GI_KEY_STATE,
                    );
                    if ok_count && ok_state {
                        GI_KEY_HOOKED.store(true, Ordering::Release);
                        crate::log!(
                            "pad: hooked GameInput::GetKeyCount/GetKeyState (vtable slots 14/15)"
                        );
                    }
                    if win32::is_readable(vtbl + GI_SLOT_RELEASE * 8, 8) {
                        let rel: unsafe extern "win64" fn(usize) -> u32 = core::mem::transmute(
                            core::ptr::read_unaligned((vtbl + GI_SLOT_RELEASE * 8) as *const usize),
                        );
                        rel(reading);
                    }
                }
            }
        }
    }

    // ---- Runner IAT Keyboard hooks ----

    unsafe extern "system" fn hooked_get_async_key_state(vk: i32) -> i16 {
        let _guard = ActiveGuard::enter();
        if is_key_suppressed() && is_blocked_vk(vk) {
            return 0;
        }
        let orig = ORIG_GET_ASYNC_KEY_STATE.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "system" fn(i32) -> i16 = core::mem::transmute(orig);
        f(vk)
    }

    unsafe extern "system" fn hooked_get_key_state(vk: i32) -> i16 {
        let _guard = ActiveGuard::enter();
        if is_key_suppressed() && is_blocked_vk(vk) {
            return 0;
        }
        let orig = ORIG_GET_KEY_STATE.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "system" fn(i32) -> i16 = core::mem::transmute(orig);
        f(vk)
    }

    unsafe extern "system" fn hooked_get_keyboard_state(buf: *mut u8) -> i32 {
        let _guard = ActiveGuard::enter();
        let orig = ORIG_GET_KEYBOARD_STATE.load(Ordering::Acquire);
        if orig == 0 {
            return 0;
        }
        let f: unsafe extern "system" fn(*mut u8) -> i32 = core::mem::transmute(orig);
        let ok = f(buf);
        if ok != 0 && !buf.is_null() && is_key_suppressed() {
            for vk in 0x08usize..=0xFEusize {
                *buf.add(vk) &= 0x7F;
            }
        }
        ok
    }

    unsafe extern "system" fn hooked_get_raw_input_data(
        h: usize,
        cmd: u32,
        data: *mut u8,
        size: *mut u32,
        hdr_size: u32,
    ) -> u32 {
        let _guard = ActiveGuard::enter();
        let orig = ORIG_GET_RAW_INPUT_DATA.load(Ordering::Acquire);
        if orig == 0 {
            return u32::MAX;
        }
        let f: unsafe extern "system" fn(usize, u32, *mut u8, *mut u32, u32) -> u32 =
            core::mem::transmute(orig);
        let ret = f(h, cmd, data, size, hdr_size);
        const RID_INPUT: u32 = 0x1000_0003;
        if is_key_suppressed()
            && cmd == RID_INPUT
            && !data.is_null()
            && ret != u32::MAX
            && ret >= 40
        {
            let dw_type = core::ptr::read_unaligned(data as *const u32);
            let flags = core::ptr::read_unaligned(data.add(0x1A) as *const u16);
            let vkey = core::ptr::read_unaligned(data.add(0x1E) as *const u16);
            // RIM_TYPEKEYBOARD == 1; only suppress key-down ((flags & 1) == 0), never key-up.
            if dw_type == 1 && (flags & 1) == 0 && is_blocked_vk(vkey as i32) {
                core::ptr::write_unaligned(data.add(0x1E) as *mut u16, 0x00FF);
                core::ptr::write_unaligned(data.add(0x18) as *mut u16, 0);
            }
        }
        ret
    }

    unsafe fn patch_module_key_iat(mod_base: usize) -> usize {
        let Some((nt, size)) = pe_info(mod_base) else {
            return 0;
        };
        let size = size as usize;
        let imp_rva = core::ptr::read_unaligned((nt + 0x90) as *const u32) as usize;
        if imp_rva == 0 || imp_rva >= size {
            return 0;
        }
        let mut count = 0usize;
        for desc_idx in 0..512 {
            let desc = mod_base + imp_rva + desc_idx * 20;
            if !win32::is_readable(desc, 20) {
                break;
            }
            let oft = core::ptr::read_unaligned(desc as *const u32) as usize;
            let name_rva = core::ptr::read_unaligned((desc + 12) as *const u32) as usize;
            let ft = core::ptr::read_unaligned((desc + 16) as *const u32) as usize;
            if name_rva == 0 && ft == 0 {
                break;
            }
            if oft == 0 || oft >= size || ft == 0 || ft >= size || name_rva >= size {
                continue;
            }
            let Some(dll_name) = cstr_len(mod_base + name_rva, 128) else {
                continue;
            };
            if bytes_starts_with_ascii_ignore_case(dll_name, "xinput") {
                continue;
            }
            for i in 0..4096 {
                let iat_entry = mod_base + ft + i * 8;
                let oft_entry = mod_base + oft + i * 8;
                if !win32::is_readable(iat_entry, 8) || !win32::is_readable(oft_entry, 8) {
                    break;
                }
                if core::ptr::read_unaligned(iat_entry as *const usize) == 0 {
                    break;
                }
                let thunk = core::ptr::read_unaligned(oft_entry as *const u64);
                if thunk & (1u64 << 63) != 0 {
                    continue;
                }
                let hint_rva = thunk as usize;
                if hint_rva + 2 >= size {
                    continue;
                }
                let Some(fn_name) = cstr_len(mod_base + hint_rva + 2, 64) else {
                    continue;
                };
                let patched = if bytes_eq_ascii_ignore_case(fn_name, "GetAsyncKeyState") {
                    patch_pointer_slot(
                        iat_entry,
                        hooked_get_async_key_state as *const () as usize,
                        &ORIG_GET_ASYNC_KEY_STATE,
                    )
                } else if bytes_eq_ascii_ignore_case(fn_name, "GetKeyState") {
                    patch_pointer_slot(
                        iat_entry,
                        hooked_get_key_state as *const () as usize,
                        &ORIG_GET_KEY_STATE,
                    )
                } else if bytes_eq_ascii_ignore_case(fn_name, "GetKeyboardState") {
                    patch_pointer_slot(
                        iat_entry,
                        hooked_get_keyboard_state as *const () as usize,
                        &ORIG_GET_KEYBOARD_STATE,
                    )
                } else if bytes_eq_ascii_ignore_case(fn_name, "GetRawInputData") {
                    patch_pointer_slot(
                        iat_entry,
                        hooked_get_raw_input_data as *const () as usize,
                        &ORIG_GET_RAW_INPUT_DATA,
                    )
                } else {
                    false
                };
                if patched {
                    count += 1;
                }
            }
        }
        count
    }

    unsafe fn install_key_iat_hooks(game_base: usize) -> usize {
        if let Some(user32) = win32::find_module("user32.dll") {
            for (name, slot) in [
                ("GetAsyncKeyState", &ORIG_GET_ASYNC_KEY_STATE),
                ("GetKeyState", &ORIG_GET_KEY_STATE),
                ("GetKeyboardState", &ORIG_GET_KEYBOARD_STATE),
                ("GetRawInputData", &ORIG_GET_RAW_INPUT_DATA),
            ] {
                if let Some(proc_ptr) = win32::find_export(user32, name) {
                    let _ = slot.compare_exchange(0, proc_ptr as usize, Ordering::AcqRel, Ordering::Acquire);
                }
            }
        }

        let self_addr = install_key_iat_hooks as *const () as usize;
        let mut modules: Vec<(usize, Vec<u16>, Vec<u16>)> = Vec::new();
        win32::for_each_module(|base, full, base_name| {
            modules.push((base as usize, full.to_vec(), base_name.to_vec()));
        });
        let exe_dir: Vec<u16> = modules
            .first()
            .and_then(|(_, full, _)| {
                full.iter()
                    .rposition(|&c| c == b'\\' as u16 || c == b'/' as u16)
                    .map(|idx| full[..=idx].to_vec())
            })
            .unwrap_or_default();

        let mut total = 0usize;
        for (idx, (m_base, full, base_name)) in modules.iter().enumerate() {
            if let Some((_, pe_size)) = pe_info(*m_base) {
                if self_addr >= *m_base && self_addr < *m_base + pe_size as usize {
                    continue;
                }
            }
            let is_host_or_game = idx == 0 || *m_base == game_base;
            let in_exe_dir = !exe_dir.is_empty()
                && full.len() >= exe_dir.len()
                && full[..exe_dir.len()]
                    .iter()
                    .zip(exe_dir.iter())
                    .all(|(&a, &b)| {
                        let al = if a <= 0x7F { (a as u8).to_ascii_lowercase() as u16 } else { a };
                        let bl = if b <= 0x7F { (b as u8).to_ascii_lowercase() as u16 } else { b };
                        al == bl
                    });
            if !is_host_or_game && !in_exe_dir {
                continue;
            }
            if !is_host_or_game
                && (utf16_starts_with_ascii_ignore_case(base_name, "xinput")
                    || utf16_eq_ascii_ignore_case(base_name, "SDL3.dll")
                    || utf16_eq_ascii_ignore_case(base_name, "user32.dll")
                    || utf16_eq_ascii_ignore_case(base_name, "kernel32.dll")
                    || utf16_eq_ascii_ignore_case(base_name, "kernelbase.dll")
                    || utf16_eq_ascii_ignore_case(base_name, "ntdll.dll"))
            {
                continue;
            }
            total += patch_module_key_iat(*m_base);
        }
        total
    }

    pub fn install() -> bool {
        if INSTALLED.load(Ordering::Acquire) {
            return true;
        }
        let base = hooks::game_base();
        let size = hooks::game_size();
        if base == 0 || size == 0 {
            return false;
        }
        IMAGE_BASE.store(base, Ordering::Release);

        let mut sites = Vec::with_capacity(17);
        for (i, &call_rva) in BUTTON_SITES.iter().enumerate() {
            sites.push(ChainCallSite {
                call_rva,
                replacement: BUTTON_HOOKS[i],
                prev_out: &PREV_BUTTON[i],
            });
        }
        sites.push(ChainCallSite {
            call_rva: LEFT_TRIGGER_SITE,
            replacement: write_lt_hook as *const c_void,
            prev_out: &PREV_LT,
        });
        sites.push(ChainCallSite {
            call_rva: RIGHT_TRIGGER_SITE,
            replacement: write_rt_hook as *const c_void,
            prev_out: &PREV_RT,
        });
        sites.push(ChainCallSite {
            call_rva: LEFT_STICK_SITE,
            replacement: write_ls_hook as *const c_void,
            prev_out: &PREV_LS,
        });

        // SAFETY: `base..base + size` is the mapped Scarlett 1.0.2.1 game image.
        let writer_ok = match unsafe { hooks::chain_call_sites(base, size, &sites) } {
            Ok(handle) => {
                *HANDLE.lock() = Some(handle);
                INSTALLED.store(true, Ordering::Release);
                crate::log!("pad: installed 60-120Hz pad-writer hooks (17 sites)");
                true
            }
            Err(e) => {
                crate::log!("pad: pad-writer hooks not installed ({e})");
                false
            }
        };

        // SAFETY: enumerates PEB modules and hooks runner keyboard IAT entries.
        let key_slots = unsafe { install_key_iat_hooks(base) };
        if key_slots > 0 {
            crate::log!("pad: installed keyboard IAT filter on {key_slots} import slot(s)");
        }
        // SAFETY: attempts lazy GameInput vtable hook installation if readings exist already.
        unsafe { try_hook_gameinput_inner() };

        writer_ok || GI_PAD_HOOKED.load(Ordering::Acquire)
    }

    pub fn tick_install(now_ms: u64) {
        if GI_PAD_HOOKED.load(Ordering::Acquire) && GI_KEY_HOOKED.load(Ordering::Acquire) {
            return;
        }
        let last = LAST_GI_SCAN_MS.load(Ordering::Relaxed);
        if now_ms < last.saturating_add(GI_SCAN_INTERVAL_MS) && last != 0 {
            return;
        }
        LAST_GI_SCAN_MS.store(now_ms, Ordering::Relaxed);
        // SAFETY: probes GameInput for active gamepad/keyboard reading vtables.
        unsafe { try_hook_gameinput_inner() };
    }

    pub fn refresh_suppress(on: bool, _now_ms: u64) {
        if on {
            if !GI_PAD_HOOKED.load(Ordering::Acquire) || !GI_KEY_HOOKED.load(Ordering::Acquire) {
                // SAFETY: attaches GameInput filters before opening/suppressing game input.
                unsafe { try_hook_gameinput_inner() };
            }
            let until = win32::tick_count64().saturating_add(SUPPRESS_HOLD_MS).max(1);
            SUPPRESS_UNTIL_MS.store(until, Ordering::Release);
        } else {
            SUPPRESS_UNTIL_MS.store(0, Ordering::Release);
        }
    }

    pub fn set_suppress(on: bool) {
        refresh_suppress(on, 0);
    }

    pub fn has_pad_blocker() -> bool {
        GI_PAD_HOOKED.load(Ordering::Acquire) || INSTALLED.load(Ordering::Acquire)
    }

    pub fn is_installed() -> bool {
        has_pad_blocker()
    }

    pub fn menu_buttons() -> u16 {
        if win32::is_available() && win32::focused_window().is_none() {
            return 0;
        }
        GI_PAD_BITS.load(Ordering::Acquire) | HOOKED_PAD_BITS.load(Ordering::Acquire)
    }

    pub fn uninstall() {
        SUPPRESS_UNTIL_MS.store(0, Ordering::Release);
        GI_PAD_BITS.store(0, Ordering::Release);
        HOOKED_PAD_BITS.store(0, Ordering::Release);
        ACTIVE_DEVICE.store(0, Ordering::Release);

        let slots = {
            let mut guard = PATCHED_SLOTS.lock();
            core::mem::take(&mut *guard)
        };
        for (slot_ptr, orig) in slots {
            // SAFETY: checks slot readability before restoring original pointer.
            unsafe {
                if win32::is_readable(slot_ptr, 8) {
                    if let Some(old) =
                        win32::virtual_protect_ptr(slot_ptr, 8, win32::PAGE_READWRITE)
                    {
                        core::ptr::write_volatile(slot_ptr as *mut usize, orig);
                        let _ = win32::virtual_protect_ptr(slot_ptr, 8, old);
                    }
                }
            }
        }

        if let Some(mut handle) = HANDLE.lock().take() {
            // SAFETY: restoring the pre-hook call sites saved during `install`.
            unsafe { handle.restore() };
        }
        for _ in 0..10_000 {
            if ACTIVE_CALLS.load(Ordering::Acquire) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        INSTALLED.store(false, Ordering::Release);
        GI_PAD_HOOKED.store(false, Ordering::Release);
        GI_KEY_HOOKED.store(false, Ordering::Release);
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    pub fn install() -> bool {
        false
    }
    pub fn uninstall() {}
    pub fn tick_install(_now_ms: u64) {}
    pub fn refresh_suppress(_on: bool, _now_ms: u64) {}
    pub fn has_pad_blocker() -> bool {
        false
    }
    pub fn is_installed() -> bool {
        false
    }
    pub fn set_suppress(_on: bool) {}
    pub fn menu_buttons() -> u16 {
        0
    }
}

pub use imp::{
    has_pad_blocker, install, is_installed, menu_buttons, refresh_suppress, set_suppress,
    tick_install, uninstall,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_gameinput_buttons() {
        assert_eq!(map_gi_buttons(0), 0);
        assert_eq!(map_gi_buttons(0x0040 | 0x0080), PAD_UP | PAD_DOWN);
        assert_eq!(map_gi_buttons(0x0100 | 0x0200), PAD_LEFT | PAD_RIGHT);
        assert_eq!(map_gi_buttons(0x0004 | 0x0008), PAD_A | PAD_B);
        assert_eq!(map_gi_buttons(0x0020), PAD_Y);
        assert_eq!(map_gi_buttons(0x0400 | 0x0800), PAD_LB | PAD_RB);
        // Unmapped bits (e.g., Menu/View/LS/RS) should not map to menu nav bits.
        assert_eq!(map_gi_buttons(0x3003), 0);
    }

    #[test]
    fn blocked_vks_exclude_mouse_buttons() {
        for vk in 0x01..=0x06 {
            assert!(!is_blocked_vk(vk));
        }
        assert!(is_blocked_vk(0x08)); // Backspace
        assert!(is_blocked_vk(0x0D)); // Enter
        assert!(is_blocked_vk(0x1B)); // Esc
        assert!(is_blocked_vk(0x26)); // Up
        assert!(is_blocked_vk(b'W' as i32));
        assert!(is_blocked_vk(b'S' as i32));
        assert!(is_blocked_vk(0x68)); // Numpad 8
        assert!(!is_blocked_vk(0xFF));
    }
}
