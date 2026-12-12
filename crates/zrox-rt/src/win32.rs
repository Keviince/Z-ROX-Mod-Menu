//! Host Win32 API resolution from the Windows x64 PEB.
//!
//! Z-ROX mods are freestanding images with no import table of their own. Most OS
//! calls go through the game's IAT (`crate::sys`), which only exposes what the
//! Xbox title itself imports. When a mod needs host Win32 APIs that the title
//! does not import (such as `VirtualProtect`, `FlushInstructionCache`,
//! `GetAsyncKeyState`, or window subclassing), this module resolves them
//! directly from the host process's loaded DLLs via `gs:[0x60]` (`PEB.Ldr`).
//!
//! On non-Windows or non-x86_64 targets (such as host unit tests on macOS/Linux),
//! all helpers compile as safe stubs that return `None` / `false` / `0`.

use alloc::string::String;
use core::ffi::c_void;

pub type Hwnd = *mut c_void;
pub type Handle = *mut c_void;

pub const GWLP_WNDPROC: i32 = -4;
pub const WM_MOUSEWHEEL: u32 = 0x020A;

pub const MEM_COMMIT: u32 = 0x1000;
pub const MEM_RESERVE: u32 = 0x2000;
pub const MEM_RELEASE: u32 = 0x8000;
pub const PAGE_NOACCESS: u32 = 0x01;
pub const PAGE_READONLY: u32 = 0x02;
pub const PAGE_READWRITE: u32 = 0x04;
pub const PAGE_WRITECOPY: u32 = 0x08;
pub const PAGE_EXECUTE_READ: u32 = 0x20;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
pub const PAGE_GUARD: u32 = 0x100;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryBasicInformation {
    pub base_address: *mut c_void,
    pub allocation_base: *mut c_void,
    pub allocation_protect: u32,
    pub partition_id: u16,
    pub _pad0: u16,
    pub region_size: usize,
    pub state: u32,
    pub protect: u32,
    pub type_: u32,
    pub _pad1: u32,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const _: () = assert!(core::mem::size_of::<MemoryBasicInformation>() == 48);

    /// Resolved host Win32 function pointers.
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub struct Win32Api {
    pub virtual_alloc: unsafe extern "system" fn(*const c_void, usize, u32, u32) -> *mut c_void,
    pub virtual_free: unsafe extern "system" fn(*mut c_void, usize, u32) -> i32,
    pub virtual_protect: unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32,
    pub virtual_query: unsafe extern "system" fn(*const c_void, *mut MemoryBasicInformation, usize) -> usize,
    pub flush_instruction_cache: unsafe extern "system" fn(Handle, *const c_void, usize) -> i32,
    pub get_current_process: unsafe extern "system" fn() -> Handle,
    pub get_current_process_id: unsafe extern "system" fn() -> u32,
    pub get_tick_count64: unsafe extern "system" fn() -> u64,
    pub get_environment_variable_w: unsafe extern "system" fn(*const u16, *mut u16, u32) -> u32,
    pub load_library_w: unsafe extern "system" fn(*const u16) -> *const u8,
    pub get_async_key_state: unsafe extern "system" fn(i32) -> i16,
    pub get_foreground_window: unsafe extern "system" fn() -> Hwnd,
    pub get_window_thread_process_id: unsafe extern "system" fn(Hwnd, *mut u32) -> u32,
    pub get_window_long_ptr_w: unsafe extern "system" fn(Hwnd, i32) -> isize,
    pub set_window_long_ptr_w: unsafe extern "system" fn(Hwnd, i32, isize) -> isize,
    pub call_window_proc_w: unsafe extern "system" fn(isize, Hwnd, u32, usize, isize) -> isize,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use alloc::vec::Vec;
    use core::cell::UnsafeCell;
    use core::mem::MaybeUninit;
    use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

    struct ApiCell(UnsafeCell<MaybeUninit<Win32Api>>);
    unsafe impl Sync for ApiCell {}

    // 0 = uninit, 1 = initializing, 2 = ready, 3 = failed
    static API_STATE: AtomicU8 = AtomicU8::new(0);
    static API_CELL: ApiCell = ApiCell(UnsafeCell::new(MaybeUninit::uninit()));

    /// Returns the cached host Win32 API table, resolving it once from the PEB.
    /// Returns `None` if any required module or export cannot be resolved.
    pub fn api() -> Option<&'static Win32Api> {
        loop {
            match API_STATE.load(Ordering::Acquire) {
                2 => {
                    // SAFETY: initialized before state transitioned to 2.
                    return Some(unsafe { (*API_CELL.0.get()).assume_init_ref() });
                }
                3 => return None,
                0 => {
                    if API_STATE
                        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        match unsafe { resolve_all() } {
                            Some(resolved) => {
                                // SAFETY: we own state 1 exclusively.
                                unsafe { (*API_CELL.0.get()).write(resolved) };
                                API_STATE.store(2, Ordering::Release);
                                return Some(unsafe { (*API_CELL.0.get()).assume_init_ref() });
                            }
                            None => {
                                API_STATE.store(3, Ordering::Release);
                                return None;
                            }
                        }
                    }
                }
                _ => core::hint::spin_loop(),
            }
        }
    }

    /// Reads the current process's PEB pointer from `gs:[0x60]`.
    #[inline]
    unsafe fn peb_ptr() -> *const u8 {
        let peb: *const u8;
        core::arch::asm!(
            "mov {}, gs:[0x60]",
            out(reg) peb,
            options(nostack, pure, readonly)
        );
        peb
    }

    fn utf16_eq_ascii_ignore_case(wide: &[u16], ascii: &str) -> bool {
        let bytes = ascii.as_bytes();
        if wide.len() != bytes.len() {
            return false;
        }
        for (&w, &b) in wide.iter().zip(bytes.iter()) {
            if w > 0x7F || (w as u8).to_ascii_lowercase() != b.to_ascii_lowercase() {
                return false;
            }
        }
        true
    }

    /// Enumerates loaded modules in `PEB.Ldr.InMemoryOrderModuleList`, invoking
    /// `f(dll_base, full_name_utf16, base_name_utf16)` for each entry.
    ///
    /// # Safety
    /// Must only be called in a Windows x64 process.
    pub unsafe fn for_each_module(mut f: impl FnMut(*const u8, &[u16], &[u16])) {
        let peb = peb_ptr();
        if peb.is_null() {
            return;
        }
        let ldr = *(peb.add(0x18) as *const *const u8);
        if ldr.is_null() {
            return;
        }
        let head = ldr.add(0x20);
        let mut cur = *(head as *const *const u8);
        for _ in 0..4096 {
            if cur.is_null() || cur == head {
                break;
            }
            let dll_base = *(cur.add(0x20) as *const *const u8);
            if !dll_base.is_null() {
                let full_len = *(cur.add(0x38) as *const u16) as usize;
                let full_buf = *(cur.add(0x40) as *const *const u16);
                let full = if !full_buf.is_null() && full_len >= 2 {
                    core::slice::from_raw_parts(full_buf, full_len / 2)
                } else {
                    &[]
                };
                let base_len = *(cur.add(0x48) as *const u16) as usize;
                let base_buf = *(cur.add(0x50) as *const *const u16);
                let base = if !base_buf.is_null() && base_len >= 2 {
                    core::slice::from_raw_parts(base_buf, base_len / 2)
                } else {
                    &[]
                };
                f(dll_base, full, base);
            }
            cur = *(cur as *const *const u8);
        }
    }

    /// Finds a loaded module's base address by `BaseDllName` (case-insensitive) via `PEB.Ldr`.
    ///
    /// # Safety
    /// Must only be called in a Windows x64 process.
    pub unsafe fn find_module(name: &str) -> Option<*const u8> {
        let peb = peb_ptr();
        if peb.is_null() {
            return None;
        }
        // PEB.Ldr at +0x18
        let ldr = *(peb.add(0x18) as *const *const u8);
        if ldr.is_null() {
            return None;
        }
        // PEB_LDR_DATA.InMemoryOrderModuleList at +0x20
        let head = ldr.add(0x20);
        let mut cur = *(head as *const *const u8);
        for _ in 0..4096 {
            if cur.is_null() || cur == head {
                break;
            }
            // Relative to LDR_DATA_TABLE_ENTRY.InMemoryOrderLinks (+0x10):
            //   DllBase      at +0x30 - 0x10 = +0x20
            //   BaseDllName  at +0x58 - 0x10 = +0x48 (UNICODE_STRING: u16 Length, u16 MaxLength, u32 pad, *const u16 Buffer)
            let dll_base = *(cur.add(0x20) as *const *const u8);
            let name_len_bytes = *(cur.add(0x48) as *const u16) as usize;
            let name_buf = *(cur.add(0x50) as *const *const u16);
            if !dll_base.is_null() && !name_buf.is_null() && name_len_bytes >= 2 {
                let wide = core::slice::from_raw_parts(name_buf, name_len_bytes / 2);
                if utf16_eq_ascii_ignore_case(wide, name) {
                    return Some(dll_base);
                }
            }
            cur = *(cur as *const *const u8);
        }
        None
    }

    unsafe fn cstr_eq(ptr: *const u8, target: &[u8]) -> bool {
        for (i, &b) in target.iter().enumerate() {
            if *ptr.add(i) != b {
                return false;
            }
        }
        *ptr.add(target.len()) == 0
    }

    unsafe fn find_export_depth(
        module_base: *const u8,
        name: &str,
        depth: u8,
    ) -> Option<*const c_void> {
        if module_base.is_null() || depth > 4 {
            return None;
        }
        // DOS header magic "MZ"
        if *(module_base as *const u16) != 0x5A4D {
            return None;
        }
        let e_lfanew = *(module_base.add(0x3C) as *const u32) as usize;
        let nt = module_base.add(e_lfanew);
        // PE signature "PE\0\0"
        if *(nt as *const u32) != 0x0000_4550 {
            return None;
        }
        // Optional header magic PE32+ (0x020B) at nt + 0x18
        if *(nt.add(0x18) as *const u16) != 0x020B {
            return None;
        }
        // NumberOfRvaAndSizes at nt + 0x84
        let num_dirs = *(nt.add(0x84) as *const u32);
        if num_dirs == 0 {
            return None;
        }
        // Export Directory DataDirectory[0] at nt + 0x88
        let export_rva = *(nt.add(0x88) as *const u32) as usize;
        let export_size = *(nt.add(0x8C) as *const u32) as usize;
        if export_rva == 0 || export_size == 0 {
            return None;
        }

        let exp = module_base.add(export_rva);
        let num_funcs = *(exp.add(0x14) as *const u32) as usize;
        let num_names = *(exp.add(0x18) as *const u32) as usize;
        let funcs_rva = *(exp.add(0x1C) as *const u32) as usize;
        let names_rva = *(exp.add(0x20) as *const u32) as usize;
        let ords_rva = *(exp.add(0x24) as *const u32) as usize;
        if num_funcs == 0 || num_names == 0 || funcs_rva == 0 || names_rva == 0 || ords_rva == 0 {
            return None;
        }

        let funcs = module_base.add(funcs_rva) as *const u32;
        let names = module_base.add(names_rva) as *const u32;
        let ords = module_base.add(ords_rva) as *const u16;
        let target = name.as_bytes();

        for i in 0..num_names {
            let name_rva = *names.add(i) as usize;
            if name_rva == 0 {
                continue;
            }
            let sym_ptr = module_base.add(name_rva);
            if cstr_eq(sym_ptr, target) {
                let ord = *ords.add(i) as usize;
                if ord >= num_funcs {
                    return None;
                }
                let func_rva = *funcs.add(ord) as usize;
                if func_rva == 0 {
                    return None;
                }
                // Forwarded export: RVA falls inside the export directory table.
                if func_rva >= export_rva && func_rva < export_rva + export_size {
                    return resolve_forwarder(module_base.add(func_rva), depth + 1);
                }
                return Some(module_base.add(func_rva) as *const c_void);
            }
        }
        None
    }

    unsafe fn resolve_forwarder(fwd_ptr: *const u8, depth: u8) -> Option<*const c_void> {
        let mut len = 0usize;
        while len < 256 && *fwd_ptr.add(len) != 0 {
            len += 1;
        }
        let fwd = core::str::from_utf8(core::slice::from_raw_parts(fwd_ptr, len)).ok()?;
        let dot = fwd.rfind('.')?;
        let dll_stem = &fwd[..dot];
        let sym = &fwd[dot + 1..];
        if dll_stem.is_empty() || sym.is_empty() || sym.starts_with('#') {
            return None;
        }
        let mut dll_name = String::with_capacity(dll_stem.len() + 4);
        dll_name.push_str(dll_stem);
        if !dll_stem.ends_with(".dll") && !dll_stem.ends_with(".DLL") {
            dll_name.push_str(".dll");
        }
        let target_base = find_module(&dll_name)?;
        find_export_depth(target_base, sym, depth)
    }

    /// Resolves a named export from a loaded PE32+ module (following forwarded exports).
    ///
    /// # Safety
    /// `module_base` must point to a mapped PE32+ image.
    pub unsafe fn find_export(module_base: *const u8, name: &str) -> Option<*const c_void> {
        find_export_depth(module_base, name, 0)
    }

    /// Resolves a named export from a loaded module by DLL name (case-insensitive).
    ///
    /// # Safety
    /// Must only be called in a Windows x64 process.
    pub unsafe fn resolve_proc(module: &str, name: &str) -> Option<*const c_void> {
        let base = find_module(module)?;
        find_export(base, name)
    }

    unsafe fn resolve_kernel(
        kernelbase: Option<*const u8>,
        kernel32: Option<*const u8>,
        name: &str,
    ) -> Option<*const c_void> {
        if let Some(kb) = kernelbase {
            if let Some(p) = find_export(kb, name) {
                return Some(p);
            }
        }
        if let Some(k32) = kernel32 {
            if let Some(p) = find_export(k32, name) {
                return Some(p);
            }
        }
        None
    }

    unsafe fn resolve_all() -> Option<Win32Api> {
        let kernelbase = find_module("kernelbase.dll");
        let kernel32 = find_module("kernel32.dll");
        let user32 = find_module("user32.dll")?;

        let virtual_alloc = resolve_kernel(kernelbase, kernel32, "VirtualAlloc")?;
        let virtual_free = resolve_kernel(kernelbase, kernel32, "VirtualFree")?;
        let virtual_protect = resolve_kernel(kernelbase, kernel32, "VirtualProtect")?;
        let virtual_query = resolve_kernel(kernelbase, kernel32, "VirtualQuery")?;
        let flush_instruction_cache =
            resolve_kernel(kernelbase, kernel32, "FlushInstructionCache")?;
        let get_current_process = resolve_kernel(kernelbase, kernel32, "GetCurrentProcess")?;
        let get_current_process_id = resolve_kernel(kernelbase, kernel32, "GetCurrentProcessId")?;
        let get_tick_count64 = resolve_kernel(kernelbase, kernel32, "GetTickCount64")?;
        let get_environment_variable_w =
            resolve_kernel(kernelbase, kernel32, "GetEnvironmentVariableW")?;
        let load_library_w =
            resolve_kernel(kernel32, kernelbase, "LoadLibraryW")?;

        let get_async_key_state = find_export(user32, "GetAsyncKeyState")?;
        let get_foreground_window = find_export(user32, "GetForegroundWindow")?;
        let get_window_thread_process_id = find_export(user32, "GetWindowThreadProcessId")?;
        let get_window_long_ptr_w = find_export(user32, "GetWindowLongPtrW")?;
        let set_window_long_ptr_w = find_export(user32, "SetWindowLongPtrW")?;
        let call_window_proc_w = find_export(user32, "CallWindowProcW")?;

        Some(Win32Api {
            virtual_alloc: core::mem::transmute(virtual_alloc),
            virtual_free: core::mem::transmute(virtual_free),
            virtual_protect: core::mem::transmute(virtual_protect),
            virtual_query: core::mem::transmute(virtual_query),
            flush_instruction_cache: core::mem::transmute(flush_instruction_cache),
            get_current_process: core::mem::transmute(get_current_process),
            get_current_process_id: core::mem::transmute(get_current_process_id),
            get_tick_count64: core::mem::transmute(get_tick_count64),
            get_environment_variable_w: core::mem::transmute(get_environment_variable_w),
            load_library_w: core::mem::transmute(load_library_w),
            get_async_key_state: core::mem::transmute(get_async_key_state),
            get_foreground_window: core::mem::transmute(get_foreground_window),
            get_window_thread_process_id: core::mem::transmute(get_window_thread_process_id),
            get_window_long_ptr_w: core::mem::transmute(get_window_long_ptr_w),
            set_window_long_ptr_w: core::mem::transmute(set_window_long_ptr_w),
            call_window_proc_w: core::mem::transmute(call_window_proc_w),
        })
    }

    /// Reads a Windows environment variable via `GetEnvironmentVariableW`.
    pub fn env_var(name: &str) -> Option<String> {
        let api = api()?;
        let mut wide_name: Vec<u16> = name.encode_utf16().collect();
        wide_name.push(0);
        let mut buf = [0u16; 256];
        // SAFETY: valid NUL-terminated UTF-16 name and writable output buffer.
        let n = unsafe {
            (api.get_environment_variable_w)(wide_name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..n]))
    }

    /// Returns whether virtual key `vk` is currently held down (`GetAsyncKeyState(vk) < 0`).
    #[inline]
    pub fn async_key_down(vk: i32) -> bool {
        let Some(api) = api() else {
            return false;
        };
        // SAFETY: plain Win32 key-state query.
        unsafe { (api.get_async_key_state)(vk) < 0 }
    }

    /// Returns the foreground window handle if it belongs to the current process.
    pub fn focused_window() -> Option<Hwnd> {
        let api = api()?;
        let mut pid = 0u32;
        // SAFETY: plain Win32 foreground query.
        unsafe {
            let hwnd = (api.get_foreground_window)();
            if hwnd.is_null() {
                return None;
            }
            (api.get_window_thread_process_id)(hwnd, &mut pid);
            (pid == (api.get_current_process_id)()).then_some(hwnd)
        }
    }

    /// Reads `GetWindowLongPtrW(hwnd, index)`.
    ///
    /// # Safety
    /// `hwnd` must be a valid window handle.
    pub unsafe fn get_window_long_ptr(hwnd: Hwnd, index: i32) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.get_window_long_ptr_w)(hwnd, index)
    }

    /// Writes `SetWindowLongPtrW(hwnd, index, new_val)`.
    ///
    /// # Safety
    /// `hwnd` must be a valid window handle and `new_val` must be valid for `index`.
    pub unsafe fn set_window_long_ptr(hwnd: Hwnd, index: i32, new_val: isize) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.set_window_long_ptr_w)(hwnd, index, new_val)
    }

    /// Forwards a window message to `CallWindowProcW`.
    ///
    /// # Safety
    /// `prev` must be a valid previous `WNDPROC` for `hwnd`.
    pub unsafe fn call_window_proc(
        prev: isize,
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let Some(api) = api() else {
            return 0;
        };
        (api.call_window_proc_w)(prev, hwnd, msg, wparam, lparam)
    }

    /// Returns whether host Win32 API resolution succeeded.
    pub fn is_available() -> bool {
        api().is_some()
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct XInputGamepad {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct XInputState {
        packet_number: u32,
        gamepad: XInputGamepad,
    }

    type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;

    struct XInputCell(UnsafeCell<Option<XInputGetStateFn>>);
    unsafe impl Sync for XInputCell {}

    // 0 = uninit, 1 = initializing, 2 = ready, 3 = failed
    static XINPUT_STATE: AtomicU8 = AtomicU8::new(0);
    static XINPUT_FN: XInputCell = XInputCell(UnsafeCell::new(None));
    static ACTIVE_SLOTS: AtomicU8 = AtomicU8::new(0);
    static LAST_SCAN_MS: AtomicU64 = AtomicU64::new(0);

    unsafe fn resolve_xinput() -> Option<XInputGetStateFn> {
        let api = api()?;
        for dll in ["xinput1_4.dll", "xinput9_1_0.dll", "xinput1_3.dll"] {
            let mut base = find_module(dll);
            if base.is_none() {
                let mut wide: Vec<u16> = dll.encode_utf16().collect();
                wide.push(0);
                let loaded = (api.load_library_w)(wide.as_ptr());
                if !loaded.is_null() {
                    base = Some(loaded);
                }
            }
            if let Some(mod_base) = base {
                if let Some(proc_ptr) = find_export(mod_base, "XInputGetState") {
                    return Some(core::mem::transmute(proc_ptr));
                }
            }
        }
        None
    }

    fn xinput_fn() -> Option<XInputGetStateFn> {
        loop {
            match XINPUT_STATE.load(Ordering::Acquire) {
                2 => return unsafe { *XINPUT_FN.0.get() },
                3 => return None,
                0 => {
                    if XINPUT_STATE
                        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
                        .is_ok()
                    {
                        match unsafe { resolve_xinput() } {
                            Some(f) => {
                                unsafe { *XINPUT_FN.0.get() = Some(f) };
                                XINPUT_STATE.store(2, Ordering::Release);
                                return Some(f);
                            }
                            None => {
                                XINPUT_STATE.store(3, Ordering::Release);
                                return None;
                            }
                        }
                    }
                }
                _ => core::hint::spin_loop(),
            }
        }
    }

    /// Polls connected Windows XInput gamepads and returns the combined `XINPUT_GAMEPAD::wButtons`
    /// bitmask, or `None` when XInput is unavailable or no XInput controller is connected.
    pub fn xinput_buttons(now_ms: u64) -> Option<u16> {
        let get_state = xinput_fn()?;
        if focused_window().is_none() {
            return (ACTIVE_SLOTS.load(Ordering::Relaxed) != 0).then_some(0);
        }
        let prev_slots = ACTIVE_SLOTS.load(Ordering::Relaxed);
        let last_scan = LAST_SCAN_MS.load(Ordering::Relaxed);
        let scan_all = prev_slots == 0 || last_scan == 0 || now_ms.saturating_sub(last_scan) >= 1000;
        if scan_all {
            LAST_SCAN_MS.store(now_ms, Ordering::Relaxed);
        }
        let mut connected = 0u8;
        let mut buttons = 0u16;
        for slot in 0..4u32 {
            let bit = 1u8 << slot;
            if !scan_all && (prev_slots & bit) == 0 {
                continue;
            }
            let mut state = XInputState::default();
            // SAFETY: valid XInputGetState pointer and writable out struct.
            if unsafe { get_state(slot, &mut state) } == 0 {
                connected |= bit;
                buttons |= state.gamepad.buttons;
            }
        }
        if scan_all {
            ACTIVE_SLOTS.store(connected, Ordering::Relaxed);
        } else {
            let still_active = prev_slots & connected;
            ACTIVE_SLOTS.store(still_active, Ordering::Relaxed);
            connected = still_active;
        }
        (connected != 0).then_some(buttons)
    }

    /// Returns `GetCurrentProcessId()`.
    pub fn current_process_id() -> u32 {
        let Some(api) = api() else {
            return 0;
        };
        unsafe { (api.get_current_process_id)() }
    }

    fn query_range_mask(addr: usize, len: usize, mask: u32) -> bool {
        if addr < 0x10000 || len == 0 {
            return false;
        }
        let Some(end) = addr.checked_add(len) else {
            return false;
        };
        let Some(api) = api() else {
            return false;
        };
        let mut q = addr & !0xFFF;
        while q < end {
            let mut mbi = MemoryBasicInformation {
                base_address: core::ptr::null_mut(),
                allocation_base: core::ptr::null_mut(),
                allocation_protect: 0,
                partition_id: 0,
                _pad0: 0,
                region_size: 0,
                state: 0,
                protect: 0,
                type_: 0,
                _pad1: 0,
            };
            // SAFETY: querying memory protection metadata via VirtualQuery.
            let got = unsafe {
                (api.virtual_query)(
                    q as *const c_void,
                    &mut mbi,
                    core::mem::size_of::<MemoryBasicInformation>(),
                )
            };
            if got == 0
                || mbi.state != MEM_COMMIT
                || (mbi.protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0
                || (mbi.protect & mask) == 0
            {
                return false;
            }
            let next = (mbi.base_address as usize).saturating_add(mbi.region_size);
            if next <= q {
                return false;
            }
            q = next;
        }
        true
    }

    /// Returns whether `[addr, addr + len)` is committed readable memory.
    pub fn is_readable(addr: usize, len: usize) -> bool {
        const READ_MASK: u32 = PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY;
        query_range_mask(addr, len, READ_MASK)
    }

    /// Returns `GetTickCount64()`.
    pub fn tick_count64() -> u64 {
        let Some(api) = api() else {
            return 0;
        };
        // SAFETY: plain monotonic millisecond counter query.
        unsafe { (api.get_tick_count64)() }
    }

    /// Calls `VirtualProtect` on `[addr, addr + len)` and returns the previous protection flags.
    ///
    /// # Safety
    /// `[addr, addr + len)` must point to committed memory.
    pub unsafe fn virtual_protect_ptr(addr: usize, len: usize, new_protect: u32) -> Option<u32> {
        let api = api()?;
        let mut old = 0u32;
        if (api.virtual_protect)(addr as *const c_void, len, new_protect, &mut old) != 0 {
            Some(old)
        } else {
            None
        }
    }

    /// Returns whether `[addr, addr + len)` is committed writable memory.
    pub fn is_writable(addr: usize, len: usize) -> bool {
        const WRITE_MASK: u32 = PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY;
        query_range_mask(addr, len, WRITE_MASK)
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    use super::*;

    pub unsafe fn find_module(_name: &str) -> Option<*const u8> {
        None
    }

    pub unsafe fn find_export(_module_base: *const u8, _name: &str) -> Option<*const c_void> {
        None
    }

    pub unsafe fn resolve_proc(_module: &str, _name: &str) -> Option<*const c_void> {
        None
    }

    pub fn env_var(_name: &str) -> Option<String> {
        None
    }

    pub fn async_key_down(_vk: i32) -> bool {
        false
    }

    pub fn focused_window() -> Option<Hwnd> {
        None
    }

    pub unsafe fn get_window_long_ptr(_hwnd: Hwnd, _index: i32) -> isize {
        0
    }

    pub unsafe fn set_window_long_ptr(_hwnd: Hwnd, _index: i32, _new_val: isize) -> isize {
        0
    }

    pub unsafe fn call_window_proc(
        _prev: isize,
        _hwnd: Hwnd,
        _msg: u32,
        _wparam: usize,
        _lparam: isize,
    ) -> isize {
        0
    }

    pub fn current_process_id() -> u32 {
        0
    }

    pub fn is_available() -> bool {
        false
    }

    pub fn xinput_buttons(_now_ms: u64) -> Option<u16> {
        None
    }

    pub fn is_readable(_addr: usize, _len: usize) -> bool {
        false
    }

    pub fn is_writable(_addr: usize, _len: usize) -> bool {
        false
    }

    pub fn tick_count64() -> u64 {
        0
    }

    pub unsafe fn virtual_protect_ptr(_addr: usize, _len: usize, _new_protect: u32) -> Option<u32> {
        None
    }

    pub unsafe fn for_each_module(_f: impl FnMut(*const u8, &[u16], &[u16])) {}
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub use imp::api;
pub use imp::{
    async_key_down, call_window_proc, current_process_id, env_var, find_export, find_module,
    focused_window, for_each_module, get_window_long_ptr, is_available, is_readable, is_writable,
    resolve_proc, set_window_long_ptr, tick_count64, virtual_protect_ptr, xinput_buttons,
};
