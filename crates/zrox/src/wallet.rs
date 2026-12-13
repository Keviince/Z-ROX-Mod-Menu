//! Story-mode currency management distinguishing **Pocket Cash** (`CURRENCY_CASH` in the wallet
//! bucket, safe shop cap `$20,000`) and **Bank Account / BuckMe** (`BUCKET_BANK`, cap
//! `$999,999,999`) for Scarlett `1.0.2.1`.
//!
//! All raw balance getters and inventory currency-bucket walks are signature-checked against the
//! verified Scarlett `1.0.2.1` bytes and guarded with `VirtualQuery` readability/writability
//! checks before any memory access.

use alloc::vec::Vec;

use crate::{Error, Result};

/// Maximum pocket cash accepted reliably by story-mode cash shops and pickups.
pub const POCKET_CASH_CAP: u64 = 20_000;
/// Maximum bank account (BuckMe) balance supported by the wallet editor.
pub const BANK_CAP: u64 = 999_999_999;

/// All four currency balances reported by Scarlett `1.0.2.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Balances {
    pub cash: i64,
    pub bank: i64,
    pub stash: i64,
    pub total: i64,
}

const CURRENCY_CASH_HASH: u32 = 0x7C40_7083;
#[allow(dead_code)]
const BUCKET_CASH: u32 = 0x96F2_DE61;
#[allow(dead_code)]
const BUCKET_BANK: u32 = 0x545A_A73A;
#[allow(dead_code)]
const BUCKET_STASH: u32 = 0xA176_8710;

/// Plans updated quantities across existing bank currency stacks so the resulting bank total
/// reaches `target_total` (clamped to `0..=BANK_CAP`) while keeping at least `$1` in every stack
/// so the game never deletes a currency item node.
pub(crate) fn plan_bank_stacks(
    stacks: &[i64],
    current_total: i64,
    target_total: i64,
    clamp_min: bool,
) -> Option<Vec<i64>> {
    if stacks.is_empty() {
        return None;
    }
    let target = target_total.clamp(0, BANK_CAP as i64);
    let mut next = stacks.to_vec();
    if target >= current_total {
        let add = target - current_total;
        next[0] = next[0].saturating_add(add);
        return Some(next);
    }
    let mut cut = current_total - target;
    for q in next.iter_mut() {
        if cut == 0 {
            break;
        }
        let available = (*q - 1).max(0);
        let take = available.min(cut);
        *q -= take;
        cut -= take;
    }
    if cut == 0 || clamp_min {
        Some(next)
    } else {
        None
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod imp {
    use super::*;
    use core::sync::atomic::{AtomicU8, Ordering};
    use zrox_rt::{engine, hooks, win32};

    const ITEM_QTY_OFF: usize = 0x18;
    const ITEM_DEF_OFF: usize = 0x38;
    const DEF_HASH_OFF: usize = 0x08;
    const INV_ID_OFF: usize = 0x0C;
    const INV_STORAGE_OFF: usize = 0x10;
    const MAX_PLAUSIBLE: i64 = 1_000_000_000_000;

    const WALLET_HUD_UPDATE: u32 = 0x00B7_CA60;
    const WALLET_LOCAL_BANK: u32 = 0x00B7_C910;
    const WALLET_LOCAL_STASH: u32 = 0x00B7_C990;
    const WALLET_LOCAL_CASH: u32 = 0x00B7_C9E0;
    const WALLET_LOCAL_TOTAL: u32 = 0x00B7_CA30;
    const INV_READY: u32 = 0x0012_9270;
    const CURRENCY_DEF: u32 = 0x0333_8D40;
    const INV_FOR_EACH_CURRENCY: u32 = 0x02EB_7360;
    const INV_ITEM_LOOKUP: u32 = 0x02EB_6CA0;
    const CALLBACK_COPY16: u32 = 0x008D_04C0;
    const CALLBACK_NOOP: u32 = 0x0000_4380;

    const SIGS: &[(u32, [u8; 12])] = &[
        (
            WALLET_HUD_UPDATE,
            [0x48, 0x83, 0xEC, 0x48, 0x48, 0x8D, 0x44, 0x24, 0x40, 0x4C, 0x8D, 0x5C],
        ),
        (
            WALLET_LOCAL_BANK,
            [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x1D, 0xA5, 0xFD, 0x09, 0x48],
        ),
        (
            WALLET_LOCAL_STASH,
            [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x9D, 0xA4, 0xFD, 0x09, 0x48],
        ),
        (
            WALLET_LOCAL_CASH,
            [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x4D, 0xA4, 0xFD, 0x09, 0x48],
        ),
        (
            WALLET_LOCAL_TOTAL,
            [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0xFD, 0xA3, 0xFD, 0x09, 0x48],
        ),
        (
            INV_READY,
            [0x48, 0x89, 0xD0, 0x48, 0x85, 0xD2, 0x74, 0x0A, 0x89, 0xCA, 0x48, 0x89],
        ),
        (
            CURRENCY_DEF,
            [0x56, 0x48, 0x8B, 0x05, 0x58, 0xE8, 0x87, 0x07, 0x48, 0x85, 0xC0, 0x74],
        ),
        (
            INV_FOR_EACH_CURRENCY,
            [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xF8, 0x00, 0x00, 0x00],
        ),
        (
            INV_ITEM_LOOKUP,
            [0x56, 0x57, 0x66, 0x85, 0xD2, 0x74, 0x6D, 0x0F, 0xB7, 0xD2, 0xC1, 0xE2],
        ),
        (
            CALLBACK_COPY16,
            [0x48, 0x85, 0xC9, 0x74, 0x08, 0xC5, 0xF8, 0x10, 0x02, 0xC5, 0xF8, 0x11],
        ),
        (
            CALLBACK_NOOP,
            [0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC],
        ),
    ];

    // 0 = unchecked, 1 = verified, 2 = mismatch/unsupported
    static SIG_STATE: AtomicU8 = AtomicU8::new(0);

    type BalanceFn = unsafe extern "win64" fn() -> i64;
    type ReadyFn = unsafe extern "win64" fn(u32, u64) -> u32;
    type CurrencyDefFn = unsafe extern "win64" fn(u32) -> usize;
    type ForEachFn = unsafe extern "win64" fn(usize, usize, *mut InplaceCallback);
    type ItemLookupFn = unsafe extern "win64" fn(usize, u16, u32, u32) -> usize;
    type HudUpdateFn = unsafe extern "win64" fn(i64, i64, i64, i64);

    #[repr(C, align(16))]
    pub(super) struct InplaceCallback {
        pub(super) payload: [usize; 10],
        pub(super) invoke: usize,
        pub(super) copy: usize,
        pub(super) destroy: usize,
    }

    const _: () = assert!(core::mem::offset_of!(InplaceCallback, invoke) == 0x50);
    const _: () = assert!(core::mem::offset_of!(InplaceCallback, destroy) == 0x60);

    #[repr(C)]
    struct MoneyScan {
        lookup: ItemLookupFn,
        count: usize,
        items: [usize; 8],
    }

    unsafe extern "win64" fn collect_item(
        payload: *mut usize,
        element: usize,
        variant: u32,
    ) -> u32 {
        if !win32::is_readable(payload as usize, core::mem::size_of::<usize>())
            || !win32::is_readable(element.saturating_add(0x08), 10)
        {
            return 1;
        }
        let scan = &mut *(*payload as *mut MoneyScan);
        let list = core::ptr::read_unaligned((element + 0x08) as *const usize);
        let count = core::ptr::read_unaligned((element + 0x10) as *const u16);
        if list != 0 && count != 0 {
            let item = (scan.lookup)(list, count, CURRENCY_CASH_HASH, variant);
            if item != 0
                && !scan.items[..scan.count].contains(&item)
                && scan.count < scan.items.len()
            {
                scan.items[scan.count] = item;
                scan.count += 1;
            }
        }
        1
    }

    fn ensure_sigs() -> Result<usize> {
        let base = hooks::game_base();
        if base == 0 {
            return Err(Error::Unsupported("wallet functions require a linked game image"));
        }
        match SIG_STATE.load(Ordering::Acquire) {
            1 => return Ok(base),
            2 => return Err(Error::Unsupported("wallet signatures do not match this build")),
            _ => {}
        }
        for &(rva, expected) in SIGS {
            let addr = base + rva as usize;
            if !win32::is_readable(addr, expected.len()) {
                SIG_STATE.store(2, Ordering::Release);
                crate::log!("wallet: code at RVA {rva:#x} is not readable");
                return Err(Error::Unsupported("wallet signatures do not match this build"));
            }
            // SAFETY: `is_readable` checked all 12 bytes.
            let actual = unsafe { core::slice::from_raw_parts(addr as *const u8, expected.len()) };
            if actual != expected {
                SIG_STATE.store(2, Ordering::Release);
                crate::log!("wallet: signature mismatch at RVA {rva:#x}");
                return Err(Error::Unsupported("wallet signatures do not match this build"));
            }
        }
        SIG_STATE.store(1, Ordering::Release);
        Ok(base)
    }

    #[inline]
    unsafe fn balance_fn(base: usize, rva: u32) -> BalanceFn {
        core::mem::transmute(base + rva as usize)
    }

    pub fn read_balances() -> Result<Balances> {
        let base = ensure_sigs()?;
        // SAFETY: all 4 getter signatures verified for Scarlett 1.0.2.1.
        unsafe {
            let cash = balance_fn(base, WALLET_LOCAL_CASH)();
            let bank = balance_fn(base, WALLET_LOCAL_BANK)();
            let stash = balance_fn(base, WALLET_LOCAL_STASH)();
            let total = balance_fn(base, WALLET_LOCAL_TOTAL)();
            Ok(Balances {
                cash,
                bank,
                stash,
                total,
            })
        }
    }

    unsafe fn post_wallet_hud(base: usize, b: Balances) {
        let hud: HudUpdateFn = core::mem::transmute(base + WALLET_HUD_UPDATE as usize);
        hud(b.total, b.cash, b.stash, b.bank);
    }

    struct CollectedStacks {
        addrs: Vec<usize>,
        qtys: Vec<i64>,
    }

    unsafe fn collect_stacks(base: usize, inv: usize, bucket_hash: u32) -> Result<CollectedStacks> {
        if !win32::is_readable(inv + INV_ID_OFF, 12) {
            return Err(Error::NotReady);
        }
        let id = core::ptr::read_unaligned((inv + INV_ID_OFF) as *const u32);
        let storage = core::ptr::read_unaligned((inv + INV_STORAGE_OFF) as *const u64);
        let ready: ReadyFn = core::mem::transmute(base + INV_READY as usize);
        if ready(id, storage) == 0 {
            return Err(Error::NotReady);
        }
        let get_def: CurrencyDefFn = core::mem::transmute(base + CURRENCY_DEF as usize);
        let def = get_def(bucket_hash);
        if def == 0 {
            return Err(Error::NotFound);
        }

        let mut scan = MoneyScan {
            lookup: core::mem::transmute(base + INV_ITEM_LOOKUP as usize),
            count: 0,
            items: [0; 8],
        };
        let mut cb = InplaceCallback {
            payload: [0; 10],
            invoke: collect_item as *const () as usize,
            copy: base + CALLBACK_COPY16 as usize,
            destroy: base + CALLBACK_NOOP as usize,
        };
        cb.payload[0] = &mut scan as *mut MoneyScan as usize;

        let for_each: ForEachFn = core::mem::transmute(base + INV_FOR_EACH_CURRENCY as usize);
        for_each(inv, def, &mut cb);

        if scan.count == 0 {
            return Err(Error::NotFound);
        }

        let mut addrs = Vec::with_capacity(scan.count);
        let mut qtys = Vec::with_capacity(scan.count);
        for &item in &scan.items[..scan.count] {
            if !win32::is_readable(item + ITEM_QTY_OFF, 8)
                || !win32::is_readable(item + ITEM_DEF_OFF, 8)
            {
                return Err(Error::Failed("currency stack layout unreadable"));
            }
            let def_ptr = core::ptr::read_unaligned((item + ITEM_DEF_OFF) as *const usize);
            if def_ptr == 0 || !win32::is_readable(def_ptr + DEF_HASH_OFF, 4) {
                return Err(Error::Failed("currency item definition unreadable"));
            }
            let type_hash = core::ptr::read_unaligned((def_ptr + DEF_HASH_OFF) as *const u32);
            if type_hash != CURRENCY_CASH_HASH {
                return Err(Error::Failed("unexpected item type in currency bucket"));
            }
            let qty = core::ptr::read_unaligned((item + ITEM_QTY_OFF) as *const i64);
            if !(0..=MAX_PLAUSIBLE).contains(&qty) {
                return Err(Error::Failed("currency stack balance out of range"));
            }
            addrs.push(item);
            qtys.push(qty);
        }
        Ok(CollectedStacks { addrs, qtys })
    }

    unsafe fn write_stacks(addrs: &[usize], old_qtys: &[i64], new_qtys: &[i64]) -> Result<()> {
        for ((&item, &old_q), &new_q) in addrs.iter().zip(old_qtys).zip(new_qtys) {
            if new_q == old_q {
                continue;
            }
            let qty_addr = item + ITEM_QTY_OFF;
            if !win32::is_writable(qty_addr, 8) {
                return Err(Error::Failed("currency stack balance is not writable"));
            }
            core::ptr::write_unaligned(qty_addr as *mut i64, new_q);
        }
        Ok(())
    }

    pub unsafe fn add_bank(inv: usize, amount: u64) -> Result<(i64, i64)> {
        if amount == 0 {
            return Err(Error::InvalidArgument("bank amount must be positive"));
        }
        let base = ensure_sigs()?;
        let collected = collect_stacks(base, inv, BUCKET_BANK)?;
        let before = balance_fn(base, WALLET_LOCAL_BANK)();
        if before >= BANK_CAP as i64 {
            return Err(Error::Refused("bank balance is already at the $999,999,999 cap"));
        }
        let target = before
            .saturating_add(amount.min(BANK_CAP) as i64)
            .min(BANK_CAP as i64);
        let next = plan_bank_stacks(&collected.qtys, before, target, false)
            .ok_or(Error::Failed("failed to plan bank balance update"))?;
        write_stacks(&collected.addrs, &collected.qtys, &next)?;
        let after = balance_fn(base, WALLET_LOCAL_BANK)();
        crate::log!(
            "wallet: bank add stacks {:?} -> {:?}, balance {} -> {}",
            collected.qtys,
            next,
            before,
            after
        );
        Ok((before, after))
    }

    pub unsafe fn take_bank(inv: usize, amount: u64) -> Result<(i64, i64)> {
        if amount == 0 {
            return Err(Error::InvalidArgument("bank amount must be positive"));
        }
        let base = ensure_sigs()?;
        let collected = collect_stacks(base, inv, BUCKET_BANK)?;
        let before = balance_fn(base, WALLET_LOCAL_BANK)();
        let target = before.saturating_sub(amount.min(BANK_CAP) as i64).max(1);
        let next = plan_bank_stacks(&collected.qtys, before, target, true)
            .ok_or(Error::Failed("failed to plan bank balance update"))?;
        if next == collected.qtys {
            return Err(Error::Refused(
                "bank balance is already at minimum ($1 per stack)",
            ));
        }
        write_stacks(&collected.addrs, &collected.qtys, &next)?;
        let after = balance_fn(base, WALLET_LOCAL_BANK)();
        crate::log!(
            "wallet: bank take stacks {:?} -> {:?}, balance {} -> {}",
            collected.qtys,
            next,
            before,
            after
        );
        Ok((before, after))
    }

    pub unsafe fn set_bank(inv: usize, target: u64) -> Result<(i64, i64)> {
        let base = ensure_sigs()?;
        let collected = collect_stacks(base, inv, BUCKET_BANK)?;
        let before = balance_fn(base, WALLET_LOCAL_BANK)();
        let clamped = target.clamp(1, BANK_CAP) as i64;
        let next = plan_bank_stacks(&collected.qtys, before, clamped, true)
            .ok_or(Error::Failed("failed to plan bank balance update"))?;
        write_stacks(&collected.addrs, &collected.qtys, &next)?;
        let after = balance_fn(base, WALLET_LOCAL_BANK)();
        crate::log!(
            "wallet: bank set stacks {:?} -> {:?}, balance {} -> {}",
            collected.qtys,
            next,
            before,
            after
        );
        Ok((before, after))
    }

    fn read_pocket_cash_u64(inv: usize) -> u64 {
        if let Ok(b) = read_balances() {
            return b.cash.max(0) as u64;
        }
        // SAFETY: caller provides a live inventory pointer.
        unsafe { engine::item_count(inv, CURRENCY_CASH_HASH) as u64 }
    }

    pub unsafe fn give_pocket_cash(inv: usize, amount: u32) -> Result<u32> {
        if amount == 0 {
            return Err(Error::InvalidArgument("cash amount must be positive"));
        }
        let current = read_pocket_cash_u64(inv);
        if current >= POCKET_CASH_CAP {
            return Err(Error::Refused("pocket cash is already at the $20,000 cap"));
        }
        let add = (amount as u64).min(POCKET_CASH_CAP - current) as u32;
        if add == 0 {
            return Err(Error::Refused("pocket cash is already at the $20,000 cap"));
        }
        if engine::item_def(CURRENCY_CASH_HASH).is_some()
            && engine::give_items(inv, CURRENCY_CASH_HASH, add)
        {
            return Ok(add);
        }
        // Fallback: adjust existing pocket cash stack directly and post the wallet HUD update.
        let base = ensure_sigs()?;
        let collected = collect_stacks(base, inv, BUCKET_CASH)
            .map_err(|_| Error::Refused("the wallet couldn't accept more cash"))?;
        let mut next = collected.qtys.clone();
        next[0] = next[0].saturating_add(add as i64);
        write_stacks(&collected.addrs, &collected.qtys, &next)?;
        if let Ok(b) = read_balances() {
            post_wallet_hud(base, b);
        }
        Ok(add)
    }

    pub unsafe fn take_pocket_cash(inv: usize, amount: u32) -> Result<u32> {
        let current = read_pocket_cash_u64(inv);
        let take = (amount as u64).min(current) as u32;
        if take == 0 {
            return Ok(0);
        }
        if engine::take_items(inv, CURRENCY_CASH_HASH, take) {
            Ok(take)
        } else {
            Err(Error::Refused("the wallet refused to give up the cash"))
        }
    }

    /// Triggers a real `$1` pocket-cash inventory transaction so the game commits a wallet event
    /// and redraws the top-right HUD (with in-game sound). Returns the inverse delta (`-1` or `+1`)
    /// that must be applied a moment later so pocket cash net change is `$0`.
    pub(crate) unsafe fn start_hud_nudge(inv: usize) -> Option<i32> {
        let current = read_pocket_cash_u64(inv);
        if current < POCKET_CASH_CAP
            && engine::item_def(CURRENCY_CASH_HASH).is_some()
            && engine::give_items(inv, CURRENCY_CASH_HASH, 1)
        {
            return Some(-1);
        }
        if current > 0 && engine::take_items(inv, CURRENCY_CASH_HASH, 1) {
            return Some(1);
        }
        None
    }

    /// Reverses the `$1` transaction started by [`start_hud_nudge`].
    pub(crate) unsafe fn finish_hud_nudge(inv: usize, revert_delta: i32) {
        if revert_delta < 0 {
            let _ = engine::take_items(inv, CURRENCY_CASH_HASH, 1);
        } else if revert_delta > 0 {
            let _ = engine::give_items(inv, CURRENCY_CASH_HASH, 1);
        }
    }
}

#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
mod imp {
    use super::*;

    pub fn read_balances() -> Result<Balances> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub unsafe fn add_bank(_inv: usize, _amount: u64) -> Result<(i64, i64)> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub unsafe fn take_bank(_inv: usize, _amount: u64) -> Result<(i64, i64)> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub unsafe fn set_bank(_inv: usize, _target: u64) -> Result<(i64, i64)> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub unsafe fn give_pocket_cash(_inv: usize, _amount: u32) -> Result<u32> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub unsafe fn take_pocket_cash(_inv: usize, _amount: u32) -> Result<u32> {
        Err(Error::Unsupported("wallet functions require Windows x86_64"))
    }

    pub(crate) unsafe fn start_hud_nudge(_inv: usize) -> Option<i32> {
        None
    }

    pub(crate) unsafe fn finish_hud_nudge(_inv: usize, _revert_delta: i32) {}
}

pub use imp::{add_bank, give_pocket_cash, read_balances, set_bank, take_bank, take_pocket_cash};
pub(crate) use imp::{finish_hud_nudge, start_hud_nudge};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn currency_hash_matches_joaat() {
        assert_eq!(CURRENCY_CASH_HASH, zrox_rt::hash::joaat("CURRENCY_CASH"));
    }

    #[test]
    fn plan_bank_stacks_single_and_multi_stack() {
        assert_eq!(plan_bank_stacks(&[5_000], 5_000, 15_000, false), Some(alloc::vec![15_000]));
        assert_eq!(
            plan_bank_stacks(&[100], 100, (BANK_CAP + 500) as i64, false),
            Some(alloc::vec![BANK_CAP as i64])
        );
        // Two stacks [87315, 1500000] plus 1900 outside stacks => total 1,589,215 -> set 100,000
        assert_eq!(
            plan_bank_stacks(&[87_315, 1_500_000], 1_589_215, 100_000, true),
            Some(alloc::vec![1, 98_099])
        );
        // Taking past minimum leaves $1 per stack when clamping.
        assert_eq!(
            plan_bank_stacks(&[50, 200], 250, 1, true),
            Some(alloc::vec![1, 1])
        );
        assert_eq!(plan_bank_stacks(&[50, 200], 250, 1, false), None);
    }

    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    #[test]
    fn callback_layout_matches_scarlett() {
        assert_eq!(
            core::mem::offset_of!(imp::InplaceCallback, invoke),
            0x50
        );
        assert_eq!(
            core::mem::offset_of!(imp::InplaceCallback, destroy),
            0x60
        );
    }
}
