//! High-frequency (60–120 Hz) pad writer hooks at Scarlett 1.0.2.1's pad-to-game boundary.
//!
//! Instead of relying on `DISABLE_CONTROL_ACTION` at ~30 Hz (which can miss inputs between ticks
//! or leave movement controls stuck in `CControl` on close), this chains onto the game's 17
//! `WRITE_BUTTON`, `WRITE_TRIGGER`, and `WRITE_LEFT_STICK` call sites so that while menu input
//! blocking is active:
//! * real controller menu buttons are sampled reliably at full polling rate (including D-pad,
//!   A, B, LB, RB) even without `pad_share` or XInput;
//! * all 14 gamepad buttons, both triggers, and the left stick forwarded to the game are cleanly
//!   zeroed, and immediately pass through untouched when the menu closes or blocking is switched off.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

pub(crate) const PAD_UP: u8 = 1;
pub(crate) const PAD_DOWN: u8 = 2;
pub(crate) const PAD_LEFT: u8 = 4;
pub(crate) const PAD_A: u8 = 8;
pub(crate) const PAD_B: u8 = 16;
pub(crate) const PAD_LB: u8 = 32;
pub(crate) const PAD_RB: u8 = 64;
pub(crate) const PAD_RIGHT: u8 = 128;

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use core::ffi::c_void;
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

    static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static SUPPRESS: AtomicBool = AtomicBool::new(false);
    static HOOKED_PAD_BITS: AtomicU8 = AtomicU8::new(0);
    static ACTIVE_DEVICE: AtomicUsize = AtomicUsize::new(0);

    static PREV_BUTTON: [AtomicUsize; 14] = [const { AtomicUsize::new(0) }; 14];
    static PREV_LT: AtomicUsize = AtomicUsize::new(0);
    static PREV_RT: AtomicUsize = AtomicUsize::new(0);
    static PREV_LS: AtomicUsize = AtomicUsize::new(0);
    static HANDLE: sys::Mutex<Option<ChainHandle>> = sys::Mutex::new(None);

    #[inline]
    fn menu_bit_and_fallback_vk(button_idx: u32) -> Option<(u8, i32)> {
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

        let target = if SUPPRESS.load(Ordering::Acquire) {
            IMAGE_BASE.load(Ordering::Acquire) + WRITE_BUTTON as usize
        } else {
            PREV_BUTTON[slot].load(Ordering::Acquire)
        };
        if target == 0 {
            return;
        }
        let f: unsafe extern "system" fn(*mut u8, u32, u32) = core::mem::transmute(target);
        let out_pressed = if SUPPRESS.load(Ordering::Acquire) { 0 } else { raw_pressed };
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
        let suppress = SUPPRESS.load(Ordering::Acquire);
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
        let suppress = SUPPRESS.load(Ordering::Acquire);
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
        let mut sites = alloc::vec::Vec::with_capacity(17);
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
        match unsafe { hooks::chain_call_sites(base, size, &sites) } {
            Ok(handle) => {
                *HANDLE.lock() = Some(handle);
                INSTALLED.store(true, Ordering::Release);
                crate::log!("pad: installed 60-120Hz pad-writer hooks (17 sites)");
                true
            }
            Err(e) => {
                crate::log!("pad: pad-writer hooks not installed ({e}); using control fallback");
                false
            }
        }
    }

    pub fn uninstall() {
        SUPPRESS.store(false, Ordering::Release);
        HOOKED_PAD_BITS.store(0, Ordering::Release);
        ACTIVE_DEVICE.store(0, Ordering::Release);
        if let Some(mut handle) = HANDLE.lock().take() {
            // SAFETY: restoring the pre-hook call sites saved during `install`.
            unsafe { handle.restore() };
        }
        INSTALLED.store(false, Ordering::Release);
    }

    pub fn is_installed() -> bool {
        INSTALLED.load(Ordering::Acquire)
    }

    pub fn set_suppress(on: bool) {
        SUPPRESS.store(on, Ordering::Release);
    }

    pub fn menu_buttons() -> u8 {
        if win32::is_available() && win32::focused_window().is_none() {
            return 0;
        }
        HOOKED_PAD_BITS.load(Ordering::Acquire)
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    pub fn install() -> bool {
        false
    }
    pub fn uninstall() {}
    pub fn is_installed() -> bool {
        false
    }
    pub fn set_suppress(_on: bool) {}
    pub fn menu_buttons() -> u8 {
        0
    }
}

pub use imp::{install, is_installed, menu_buttons, set_suppress, uninstall};
