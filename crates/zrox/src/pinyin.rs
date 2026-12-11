//! Lightweight `#![no_std]` Simplified Chinese Pinyin conversion for search and sorting.

use alloc::string::String;

use crate::pinyin_table::{PINYIN_MAP, SYLLABLES};

/// Returns the tone-stripped lowercase Pinyin syllable (`"a"..="z"`) for a BMP CJK ideograph,
/// with `'ü'` encoded as `'v'`.
#[inline]
pub fn lookup(ch: char) -> Option<&'static str> {
    let cp = u16::try_from(ch as u32).ok()?;
    let idx = PINYIN_MAP.binary_search_by_key(&cp, |&(c, _)| c).ok()?;
    let syl_idx = PINYIN_MAP[idx].1 as usize;
    SYLLABLES.get(syl_idx).copied()
}

/// Converts `s` into compact lowercase Pinyin + ASCII alphanumerics (whitespace and punctuation removed).
/// If `v_as_u` is `true`, CJK syllables containing `'v'` (e.g. `"lv"`) are normalized to `'u'`.
pub fn full_compact_with(s: &str, v_as_u: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if let Some(py) = lookup(ch) {
            if v_as_u && py.contains('v') {
                for b in py.bytes() {
                    out.push(if b == b'v' { 'u' } else { b as char });
                }
            } else {
                out.push_str(py);
            }
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

/// Converts `s` into compact lowercase Pinyin + ASCII alphanumerics (`'ü'` -> `'v'`).
#[inline]
pub fn full_compact(s: &str) -> String {
    full_compact_with(s, false)
}

/// Converts `s` into compact lowercase Pinyin + ASCII alphanumerics (`'ü'` -> `'u'`).
#[inline]
pub fn full_compact_u(s: &str) -> String {
    full_compact_with(s, true)
}

/// Converts `s` into space-separated lowercase Pinyin syllables and ASCII words.
pub fn full_spaced(s: &str, v_as_u: bool) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    let mut prev_cjk = false;
    for ch in s.chars() {
        if let Some(py) = lookup(ch) {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            if v_as_u && py.contains('v') {
                for b in py.bytes() {
                    out.push(if b == b'v' { 'u' } else { b as char });
                }
            } else {
                out.push_str(py);
            }
            prev_cjk = true;
        } else if ch.is_ascii_alphanumeric() {
            if prev_cjk && !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push(ch.to_ascii_lowercase());
            prev_cjk = false;
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
            prev_cjk = false;
        } else {
            prev_cjk = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Extracts Pinyin initials for CJK characters and keeps ASCII alphanumerics lowercase.
/// Example: `"亚班尼 查沃斯XS"` -> `"ybncwsxs"`.
pub fn initials(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if let Some(py) = lookup(ch) {
            if let Some(first) = py.as_bytes().first() {
                out.push(*first as char);
            }
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}
