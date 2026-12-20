#!/usr/bin/env python3
"""Scan Z-ROX Chinese UI strings, update Haxe @:font ranges in Menu.hx,
and optionally download & verify Noto Sans SC static TrueType fonts.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
import urllib.request
from pathlib import Path

MENU_DIR = Path(__file__).resolve().parent
REPO_ROOT = MENU_DIR.parents[2]
MENU_HX = MENU_DIR / "Menu.hx"

DEFAULT_SCAN_FILES = [
    REPO_ROOT / "mods/examples/trainer/src/lib.rs",
    REPO_ROOT / "mods/examples/trainer/src/cheats.rs",
    REPO_ROOT / "mods/examples/trainer/src/favorites.rs",
    MENU_HX,
    REPO_ROOT / "crates/zrox/src/runtime.rs",
    REPO_ROOT / "crates/zrox/src/catalog.rs",
]

GOOGLE_FONTS_CSS2_URL = "https://fonts.googleapis.com/css2?family=Noto+Sans+SC:wght@400;700"
FALLBACK_FONT_URLS = {
    "regular": "https://fonts.gstatic.com/s/notosanssc/v41/k3kCo84MPvpLmixcA63oeAL7Iqp5IZJF9bmaG9_FnYw.ttf",
    "bold": "https://fonts.gstatic.com/s/notosanssc/v41/k3kCo84MPvpLmixcA63oeAL7Iqp5IZJF9bmaGzjCnYw.ttf",
}
OFL_LICENSE_URL = "https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/OFL.txt"

REGULAR_TTF = MENU_DIR / "NotoSansSC-Regular.ttf"
BOLD_TTF = MENU_DIR / "NotoSansSC-Bold.ttf"
OFL_FILE = MENU_DIR / "NotoSansSC-OFL.txt"


def base_codepoints() -> set[int]:
    """Always include printable ASCII, Latin-1 symbols, and common Chinese/UI punctuation."""
    cps = set(range(0x0020, 0x007F))
    cps.update(range(0x00A0, 0x0100))
    cps.update(
        [
            0x00B7,  # ·
            0x2014,  # —
            0x2018,  # ‘
            0x2019,  # ’
            0x201C,  # “
            0x201D,  # ”
            0x2026,  # …
            0x203A,  # ›
            0x2605,  # ★
            0x3000,  # Ideographic space
            0x3001,  # 、
            0x3002,  # 。
            0x300A,  # 《
            0x300B,  # 》
            0x300C,  # 「
            0x300D,  # 」
            0x300E,  # 『
            0x300F,  # 』
            0x3010,  # 【
            0x3011,  # 】
            0xFF01,  # ！
            0xFF08,  # （
            0xFF09,  # ）
            0xFF0C,  # ，
            0xFF0D,  # －
            0xFF0E,  # ．
            0xFF1A,  # ：
            0xFF1B,  # ；
            0xFF1F,  # ？
            0xFF5E,  # ～
        ]
    )
    return cps


def gb2312_codepoints() -> set[int]:
    """Return all 6,763 Simplified Chinese characters from GB2312 Level 1 and Level 2."""
    cps: set[int] = set()
    for b1 in range(0xB0, 0xF8):
        for b2 in range(0xA1, 0xFF):
            try:
                ch = bytes((b1, b2)).decode("gb2312")
                cps.add(ord(ch))
            except UnicodeDecodeError:
                pass
    return cps


def extra_game_codepoints() -> set[int]:
    """Common modern/transliterated CJK characters outside GB2312 seen in GTA/game names."""
    extra = (
        "啰炫飙靓飒钛铠枭隼鲲冥曜昊晟煜煊烨焱淼鑫"
        "咔哒嗒嘀哐咣嘭嗡嗖咻哔哩喵"
        "娅娜莉莎琳琪瑶瑜瑾璇璐璟曦岚汐沫"
    )
    return {ord(ch) for ch in extra}


def extract_string_literals_non_ascii(text: str) -> set[int]:
    """Extract non-ASCII codepoints from Rust/Haxe string literals (ignoring comments)."""
    cps: set[int] = set()
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        # Line comment //
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            nl = text.find("\n", i)
            i = n if nl == -1 else nl + 1
            continue
        # Block comment /* ... */
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            i = n if end == -1 else end + 2
            continue
        # Rust raw string r#"..."# / r"..."
        if ch == "r" and i + 1 < n and text[i + 1] in ('"', "#"):
            hashes = 0
            j = i + 1
            while j < n and text[j] == "#":
                hashes += 1
                j += 1
            if j < n and text[j] == '"':
                j += 1
                closing = '"' + ("#" * hashes)
                end = text.find(closing, j)
                if end == -1:
                    end = n
                for c in text[j:end]:
                    if ord(c) >= 0x80:
                        cps.add(ord(c))
                i = end + len(closing)
                continue
        # Normal double-quoted string "..."
        if ch == '"':
            j = i + 1
            while j < n:
                c = text[j]
                if c == "\\":
                    j += 2
                    continue
                if c == '"':
                    j += 1
                    break
                if ord(c) >= 0x80:
                    cps.add(ord(c))
                j += 1
            i = j
            continue
        # Single-quoted string in Haxe (skip Rust lifetimes like 'a / '_)
        if ch == "'":
            # Look ahead to distinguish char literal / Haxe string vs Rust lifetime
            # Haxe uses '...' for strings; Rust uses '...' for char literals or lifetimes.
            j = i + 1
            if j < n and text[j] == "\\":
                j += 2
                if j < n and text[j] == "'":
                    i = j + 1
                    continue
            elif j + 1 < n and text[j + 1] == "'":
                if ord(text[j]) >= 0x80:
                    cps.add(ord(text[j]))
                i = j + 2
                continue
        i += 1
    return cps


def collect_codepoints(files: list[Path]) -> tuple[set[int], set[int]]:
    all_cps = base_codepoints()
    all_cps.update(gb2312_codepoints())
    all_cps.update(extra_game_codepoints())
    non_ascii: set[int] = set()
    for path in files:
        content = path.read_text(encoding="utf-8")
        found = extract_string_literals_non_ascii(content)
        non_ascii.update(found)
        all_cps.update(found)
    return all_cps, non_ascii


def format_haxe_ranges(codepoints: set[int]) -> str:
    """Merge sorted BMP codepoints into compact \\uXXXX or \\uXXXX-\\uYYYY ranges."""
    sorted_cps = sorted(cp for cp in codepoints if cp <= 0xFFFF)
    if not sorted_cps:
        return r"\u0020-\u007E"
    ranges: list[tuple[int, int]] = []
    start = prev = sorted_cps[0]
    for cp in sorted_cps[1:]:
        if cp == prev + 1:
            prev = cp
        else:
            ranges.append((start, prev))
            start = prev = cp
    ranges.append((start, prev))

    parts: list[str] = []
    for a, b in ranges:
        if a == b:
            parts.append(f"\\u{a:04X}")
        else:
            parts.append(f"\\u{a:04X}-\\u{b:04X}")
    return "".join(parts)


def update_menu_hx(menu_hx: Path, range_str: str) -> None:
    text = menu_hx.read_text(encoding="utf-8")
    pattern = re.compile(
        r'(@:font\("NotoSansSC-(?:Regular|Bold)\.ttf",\s*")([^"]*)("\))'
    )
    matches = list(pattern.finditer(text))
    if len(matches) != 2:
        raise RuntimeError(
            f"Expected 2 @:font(NotoSansSC-*.ttf, ...) declarations in {menu_hx}, found {len(matches)}"
        )
    updated = pattern.sub(lambda m: f"{m.group(1)}{range_str}{m.group(3)}", text)
    menu_hx.write_text(updated, encoding="utf-8", newline="\n")


def fetch_bytes(url: str, user_agent: str = "curl/8.0") -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": user_agent})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return resp.read()


def resolve_google_fonts_urls() -> dict[str, str]:
    urls = dict(FALLBACK_FONT_URLS)
    try:
        css = fetch_bytes(GOOGLE_FONTS_CSS2_URL, user_agent="curl/8.0").decode("utf-8", errors="replace")
        for block in re.findall(r"@font-face\s*\{([^}]+)\}", css):
            w_match = re.search(r"font-weight:\s*(\d+)", block)
            u_match = re.search(r"url\((https://[^)]+\.ttf)\)", block)
            if not (w_match and u_match):
                continue
            weight = w_match.group(1)
            if weight == "400":
                urls["regular"] = u_match.group(1)
            elif weight == "700":
                urls["bold"] = u_match.group(1)
    except Exception as exc:
        print(f"[warn] CSS2 lookup failed ({exc}); using verified fallback TTF URLs", file=sys.stderr)
    return urls


HAXE_SUPPORTED_CMAP_FORMATS = {0, 4, 6, 12}


def sfnt_checksum(data: bytes) -> int:
    pad = (-len(data)) % 4
    padded = data + (b"\x00" * pad)
    count = len(padded) // 4
    return sum(struct.unpack(f">{count}I", padded)) & 0xFFFFFFFF


def cmap_subtable_formats(data: bytes, cmap_offset: int, cmap_len: int) -> list[tuple[int, int, int, int]]:
    cmap = data[cmap_offset : cmap_offset + cmap_len]
    if len(cmap) < 4:
        raise ValueError("Truncated cmap table")
    _ver, num_subtables = struct.unpack(">HH", cmap[:4])
    out: list[tuple[int, int, int, int]] = []
    for i in range(num_subtables):
        pos = 4 + i * 8
        pid, eid, sub_off = struct.unpack(">HHI", cmap[pos : pos + 8])
        if sub_off + 2 > len(cmap):
            raise ValueError(f"cmap subtable ({pid}, {eid}) offset {sub_off} out of range")
        fmt = struct.unpack(">H", cmap[sub_off : sub_off + 2])[0]
        out.append((pid, eid, fmt, sub_off))
    return out


def strip_unsupported_cmap_subtables(data: bytes) -> tuple[bytes, list[int]]:
    """Strip cmap subtables unsupported by Haxe 4 (e.g. format 14) and rebuild SFNT."""
    sfnt_version, tables = read_ttf_tables(data)
    if "cmap" not in tables or "head" not in tables:
        raise ValueError("Missing required cmap or head table")
    cmap_off, cmap_len = tables["cmap"]
    cmap = data[cmap_off : cmap_offset_end(cmap_off, cmap_len)]
    ver, _ = struct.unpack(">HH", cmap[:4])
    subtables = cmap_subtable_formats(data, cmap_off, cmap_len)
    removed = sorted({fmt for _, _, fmt, _ in subtables if fmt not in HAXE_SUPPORTED_CMAP_FORMATS})
    if not removed:
        return data, []

    kept = [(pid, eid, fmt, sub_off) for pid, eid, fmt, sub_off in subtables if fmt in HAXE_SUPPORTED_CMAP_FORMATS]
    if not kept:
        raise ValueError("No Haxe-supported cmap subtables remain after stripping")

    kept.sort(key=lambda item: (item[0], item[1]))
    dir_size = 4 + 8 * len(kept)
    payloads: list[bytes] = []
    new_off_map: dict[int, int] = {}
    cur_payload_off = dir_size
    for _pid, _eid, fmt, sub_off in kept:
        if sub_off in new_off_map:
            continue
        if fmt in (0, 4, 6):
            sub_len = struct.unpack(">H", cmap[sub_off + 2 : sub_off + 4])[0]
        elif fmt == 12:
            sub_len = struct.unpack(">I", cmap[sub_off + 4 : sub_off + 8])[0]
        else:
            raise ValueError(f"Unexpected cmap format {fmt}")
        chunk = cmap[sub_off : sub_off + sub_len]
        if len(chunk) != sub_len:
            raise ValueError(f"Truncated cmap format {fmt} subtable at {sub_off}")
        new_off_map[sub_off] = cur_payload_off
        payloads.append(chunk)
        cur_payload_off += sub_len

    new_cmap = bytearray(struct.pack(">HH", ver, len(kept)))
    for pid, eid, _fmt, sub_off in kept:
        new_cmap.extend(struct.pack(">HHI", pid, eid, new_off_map[sub_off]))
    for chunk in payloads:
        new_cmap.extend(chunk)

    table_blobs: dict[bytes, bytes] = {}
    for tag, (off, length) in tables.items():
        table_blobs[tag.encode("ascii")] = data[off : off + length]
    table_blobs[b"cmap"] = bytes(new_cmap)

    head_ba = bytearray(table_blobs[b"head"])
    head_ba[8:12] = b"\x00\x00\x00\x00"
    table_blobs[b"head"] = bytes(head_ba)

    sorted_tags = sorted(table_blobs.keys())
    n_tbl = len(sorted_tags)
    entry_selector = n_tbl.bit_length() - 1 if n_tbl > 0 else 0
    search_range = (1 << entry_selector) * 16
    range_shift = n_tbl * 16 - search_range
    header = struct.pack(">IHHHH", sfnt_version, n_tbl, search_range, entry_selector, range_shift)

    cur_off = 12 + 16 * n_tbl
    dir_entries: list[bytes] = []
    padded_tables: list[bytes] = []
    head_file_off = None
    for tag in sorted_tags:
        raw_tbl = table_blobs[tag]
        pad = (-len(raw_tbl)) % 4
        padded = raw_tbl + (b"\x00" * pad)
        if tag == b"head":
            head_file_off = cur_off
        dir_entries.append(struct.pack(">4sIII", tag, sfnt_checksum(raw_tbl), cur_off, len(raw_tbl)))
        padded_tables.append(padded)
        cur_off += len(padded)

    assert head_file_off is not None
    full = bytearray(header + b"".join(dir_entries) + b"".join(padded_tables))
    adj = (0xB1B0AFBA - sfnt_checksum(full)) & 0xFFFFFFFF
    full[head_file_off + 8 : head_file_off + 12] = struct.pack(">I", adj)
    return bytes(full), removed


def cmap_offset_end(off: int, length: int) -> int:
    return off + length


def read_ttf_tables(data: bytes) -> tuple[int, dict[str, tuple[int, int]]]:
    if len(data) < 12:
        raise ValueError("File too small to be a TrueType font")
    sfnt_version, num_tables = struct.unpack(">IH", data[:6])
    if sfnt_version not in (0x00010000, 0x74727565):  # 0x00010000 or 'true'
        raise ValueError(f"Unsupported SFNT header 0x{sfnt_version:08X} (expected TrueType 0x00010000)")
    tables: dict[str, tuple[int, int]] = {}
    offset = 12
    for _ in range(num_tables):
        if offset + 16 > len(data):
            raise ValueError("Truncated SFNT table directory")
        tag_bytes, _checksum, tbl_offset, tbl_len = struct.unpack(">4sIII", data[offset : offset + 16])
        tag = tag_bytes.decode("ascii", errors="replace")
        tables[tag] = (tbl_offset, tbl_len)
        offset += 16
    return sfnt_version, tables


def parse_cmap(data: bytes, cmap_offset: int, cmap_len: int) -> set[int]:
    """Return all Unicode codepoints mapped to a non-zero glyph ID in the TTF cmap."""
    cmap = data[cmap_offset : cmap_offset + cmap_len]
    if len(cmap) < 4:
        raise ValueError("Truncated cmap table")
    _ver, num_subtables = struct.unpack(">HH", cmap[:4])
    subtables: list[tuple[int, int, int]] = []
    for i in range(num_subtables):
        pos = 4 + i * 8
        pid, eid, sub_off = struct.unpack(">HHI", cmap[pos : pos + 8])
        subtables.append((pid, eid, sub_off))

    # Prefer Unicode full-repertoire (3,10) or (0,4), then BMP (3,1) or (0,3)
    mapped: set[int] = set()
    for pid, eid, sub_off in subtables:
        if (pid, eid) not in ((3, 10), (3, 1), (0, 4), (0, 3), (0, 0)):
            continue
        if sub_off + 4 > len(cmap):
            continue
        fmt = struct.unpack(">H", cmap[sub_off : sub_off + 2])[0]
        if fmt == 4:
            seg_count_x2 = struct.unpack(">H", cmap[sub_off + 6 : sub_off + 8])[0]
            seg_count = seg_count_x2 // 2
            end_codes_off = sub_off + 14
            start_codes_off = end_codes_off + seg_count_x2 + 2
            id_delta_off = start_codes_off + seg_count_x2
            id_range_off = id_delta_off + seg_count_x2
            for s in range(seg_count):
                end_c = struct.unpack(">H", cmap[end_codes_off + s * 2 : end_codes_off + s * 2 + 2])[0]
                start_c = struct.unpack(">H", cmap[start_codes_off + s * 2 : start_codes_off + s * 2 + 2])[0]
                id_delta = struct.unpack(">h", cmap[id_delta_off + s * 2 : id_delta_off + s * 2 + 2])[0]
                id_range_val = struct.unpack(">H", cmap[id_range_off + s * 2 : id_range_off + s * 2 + 2])[0]
                if start_c == 0xFFFF and end_c == 0xFFFF:
                    continue
                for cp in range(start_c, end_c + 1):
                    if id_range_val == 0:
                        gid = (cp + id_delta) & 0xFFFF
                    else:
                        glyph_addr = id_range_off + s * 2 + id_range_val + (cp - start_c) * 2
                        if glyph_addr + 2 > len(cmap):
                            gid = 0
                        else:
                            gid = struct.unpack(">H", cmap[glyph_addr : glyph_addr + 2])[0]
                            if gid != 0:
                                gid = (gid + id_delta) & 0xFFFF
                    if gid != 0:
                        mapped.add(cp)
        elif fmt == 12:
            num_groups = struct.unpack(">I", cmap[sub_off + 12 : sub_off + 16])[0]
            g_off = sub_off + 16
            for g in range(num_groups):
                pos = g_off + g * 12
                start_c, end_c, start_gid = struct.unpack(">III", cmap[pos : pos + 12])
                if start_gid == 0 and end_c == start_c:
                    continue
                # Only care about BMP for Haxe SWF embedding, plus keep loop fast
                hi = min(end_c, 0xFFFF)
                for cp in range(start_c, hi + 1):
                    gid = start_gid + (cp - start_c)
                    if gid != 0:
                        mapped.add(cp)
    return mapped


def verify_ttf(path: Path, required_cps: set[int]) -> list[int]:
    data = path.read_bytes()
    sfnt_ver, tables = read_ttf_tables(data)
    for req_tbl in ("head", "glyf", "cmap"):
        if req_tbl not in tables:
            raise ValueError(f"{path.name} missing required TrueType table '{req_tbl}'")
    cmap_off, cmap_len = tables["cmap"]
    subtables = cmap_subtable_formats(data, cmap_off, cmap_len)
    unsupported = sorted({fmt for _, _, fmt, _ in subtables if fmt not in HAXE_SUPPORTED_CMAP_FORMATS})
    if unsupported:
        raise ValueError(f"{path.name} contains cmap format(s) unsupported by Haxe 4: {unsupported}")
    formats = sorted({fmt for _, _, fmt, _ in subtables})
    mapped = parse_cmap(data, cmap_off, cmap_len)
    missing = sorted(cp for cp in required_cps if cp not in mapped)
    print(
        f"[verify] {path.name}: {len(data):,} bytes, sfnt=0x{sfnt_ver:08X}, "
        f"tables={len(tables)} (glyf+cmap ok, cmap formats={formats}), missing={len(missing)}"
    )
    return missing


def download_fonts(force: bool = False) -> None:
    urls = resolve_google_fonts_urls()
    targets = [
        (REGULAR_TTF, urls["regular"], "Regular (400)"),
        (BOLD_TTF, urls["bold"], "Bold (700)"),
    ]
    for path, url, label in targets:
        need = force or not path.exists()
        if not need:
            try:
                raw = path.read_bytes()
                _, tables = read_ttf_tables(raw)
                if "glyf" not in tables or "cmap" not in tables:
                    need = True
                else:
                    cleaned, removed = strip_unsupported_cmap_subtables(raw)
                    if removed:
                        path.write_bytes(cleaned)
                        print(f"[sanitize] {path.name}: stripped cmap format(s) {removed} ({len(cleaned):,} bytes)")
            except Exception:
                need = True
        if need:
            print(f"[download] {label}: {url}")
            data = fetch_bytes(url)
            _, tables = read_ttf_tables(data)
            if "glyf" not in tables or "cmap" not in tables:
                raise RuntimeError(f"Downloaded font for {label} is not a valid TrueType font")
            data, removed = strip_unsupported_cmap_subtables(data)
            path.write_bytes(data)
            extra = f", stripped cmap format(s) {removed}" if removed else ""
            print(f"[saved] {path} ({len(data):,} bytes{extra})")
        else:
            print(f"[cached] {path.name} already present and valid")

    if force or not OFL_FILE.exists():
        try:
            ofl = fetch_bytes(OFL_LICENSE_URL)
            OFL_FILE.write_bytes(ofl)
            print(f"[saved] {OFL_FILE.name}")
        except Exception as exc:
            print(f"[warn] Could not download OFL license ({exc})", file=sys.stderr)


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync Haxe font Unicode ranges for Z-ROX CN.")
    parser.add_argument("--download-fonts", action="store_true", help="Download NotoSansSC Regular & Bold TTFs")
    parser.add_argument("--force-download", action="store_true", help="Re-download TTFs even if cached")
    parser.add_argument("--verify-fonts", action="store_true", help="Verify TTF cmap covers all extracted glyphs")
    parser.add_argument("files", nargs="*", help="Extra source files to scan")
    args = parser.parse_args()

    scan_files = list(DEFAULT_SCAN_FILES) + [Path(f).resolve() for f in args.files]
    all_cps, non_ascii = collect_codepoints(scan_files)
    range_str = format_haxe_ranges(all_cps)
    update_menu_hx(MENU_HX, range_str)

    cjk_count = sum(1 for cp in non_ascii if 0x4E00 <= cp <= 0x9FFF)
    print(
        f"[sync] Scanned {len(scan_files)} file(s): {len(non_ascii)} unique non-ASCII chars "
        f"({cjk_count} CJK ideographs), {len(all_cps)} total embedded codepoints."
    )
    print(f"[sync] Updated {MENU_HX} (@:font ranges length={len(range_str)} chars)")

    if args.download_fonts or args.force_download:
        download_fonts(force=args.force_download)

    if args.verify_fonts:
        missing_any = False
        for ttf in (REGULAR_TTF, BOLD_TTF):
            if not ttf.exists():
                print(f"[error] Missing font file: {ttf}", file=sys.stderr)
                return 1
            missing = verify_ttf(ttf, all_cps)
            if missing:
                missing_any = True
                preview = ", ".join(f"U+{cp:04X}({chr(cp)})" for cp in missing[:20])
                print(f"[error] {ttf.name} missing {len(missing)} glyph(s): {preview}", file=sys.stderr)
        if missing_any:
            return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
