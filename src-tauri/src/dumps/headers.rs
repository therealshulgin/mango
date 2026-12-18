//! What can be read from a file cheaply and without keys: title IDs, N64 ROM headers, CRC32.

use super::*;

pub(super) const N64_EXTENSIONS: &[&str] = &["z64", "n64", "v64", "rom", "bin"];

pub(super) fn facts_of(f: &Found, open: bool) -> Facts {
    let mut facts = Facts::default();
    if open {
        if f.wiiu {
            facts.wiiu.extend(wiiu::folder_title(&f.path));
        } else if f.folder {
            facts.title_ids.extend(npdm_program_id(&f.path));
            facts.program_ids = facts.title_ids.clone();
        } else {
            match f.ext.as_str() {
                "nup" => match nup_titles(&f.path) {
                    Some(titles) => {
                        for (id, code) in titles {
                            facts.title_ids.push(id);
                            if code {
                                facts.program_ids.push(id);
                            }
                        }
                    }
                    None => facts.not_nup = true,
                },
                "nsp" | "nsz" => facts.title_ids = nsp_ticket_ids(&f.path),
                "wua" => facts.wiiu = wiiu::archive_titles(&f.path).unwrap_or_default(),
                // A Wii disc's code too: a disc of another game or region is no game's input (W-1)
                ext if discs::DISC_EXTENSIONS.contains(&ext) => facts.disc = discs::read_any_disc(&f.path),
                ext if N64_EXTENSIONS.contains(&ext) => facts.n64 = n64_game_code(&f.path),
                _ => {}
            }
        }
    }
    if facts.title_ids.is_empty() {
        facts.title_ids = ids_in_name(&f.context);
    }
    facts.title_ids.sort_unstable();
    facts.title_ids.dedup();
    facts
}

/// A Switch or Switch 2 title ID (16 hex digits, 01… or 04…).
pub(super) fn switch_title_id(text: &str) -> Option<u64> {
    if text.len() != 16 {
        return None;
    }
    let id = u64::from_str_radix(text, 16).ok()?;
    plausible_title_id(id).then_some(id)
}

pub(super) fn plausible_title_id(id: u64) -> bool {
    matches!(id >> 56, 0x01 | 0x04)
}

/// The game a title belongs to: its update (…800) and DLC (…1xxx above) share the base game's.
pub(super) fn family(id: u64) -> u64 {
    id & !0x1FFF
}

pub(super) fn kind(id: u64) -> Kind {
    match id & 0x1FFF {
        0 => Kind::Base,
        0x800 => Kind::Update,
        _ => Kind::Dlc,
    }
}

/// Title IDs written in a name: "Game [0100F2C0115B6000][v0]".
pub(super) fn ids_in_name(text: &str) -> Vec<u64> {
    let b = text.as_bytes();
    let mut ids = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_hexdigit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_hexdigit() {
            i += 1;
        }
        let bounded = (start == 0 || !b[start - 1].is_ascii_alphanumeric())
            && (i == b.len() || !b[i].is_ascii_alphanumeric());
        if bounded && i - start == 16 {
            if let Some(id) = switch_title_id(&text[start..i]) {
                ids.push(id);
            }
        }
    }
    ids
}

pub(super) fn read_prefix(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(max).read_to_end(&mut data).ok()?;
    Some(data)
}

pub(super) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

pub(super) fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The titles of a `.nup` package (game, update, DLC), each with whether it holds code, or
/// `None` if the file isn't one (`crate::nup` reads the format). None at all when one of them
/// doesn't look like a Switch title ID.
pub(super) fn nup_titles(path: &Path) -> Option<Vec<(u64, bool)>> {
    let mut titles = crate::nup::title_ids(path)?;
    if !titles.iter().all(|(id, _)| plausible_title_id(*id)) {
        titles.clear();
    }
    Some(titles)
}

/// The title IDs of an NSP's (or NSZ's) tickets or `.cnmt.xml` metadata: its PFS0 file list names
/// each ticket after its rights ID (starting with the title ID), and ticketless NSPs carry
/// `<ContentMeta><Id>0x...</Id>` in plaintext inside `*.cnmt.xml`.
pub(super) fn nsp_ticket_ids(path: &Path) -> Vec<u64> {
    use std::io::{Seek, SeekFrom};

    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let mut head = [0u8; 0x10];
    if file.read_exact(&mut head).is_err() || &head[0..4] != b"PFS0" {
        return Vec::new();
    }
    let count = u32_at(&head, 4).unwrap_or(0) as usize;
    let strings = u32_at(&head, 8).unwrap_or(0) as usize;
    if count == 0 || count > 4096 || strings > 0x10_0000 {
        return Vec::new();
    }
    let table_len = count * 0x18 + strings;
    let mut table = vec![0u8; table_len];
    if file.read_exact(&mut table).is_err() {
        return Vec::new();
    }
    let data_start = 0x10u64 + table_len as u64;
    let (entries, names) = table.split_at(count * 0x18);
    let mut ids = Vec::new();
    let mut cnmt_xmls: Vec<(u64, usize)> = Vec::new();
    for entry in entries.chunks_exact(0x18) {
        let Some(offset) = u32_at(entry, 0x10) else { continue };
        let Some(rest) = names.get(offset as usize..) else { continue };
        let name = rest.split(|&b| b == 0).next().unwrap_or(&[]);
        let Ok(name) = std::str::from_utf8(name) else { continue };
        if let Some(rights) = name.strip_suffix(".tik") {
            if rights.len() == 32 && rights.is_ascii() {
                ids.extend(switch_title_id(&rights[..16]));
            }
        } else if name.ends_with(".cnmt.xml") && cnmt_xmls.len() < 16 {
            let Some(data_off) = u64_at(entry, 0x00) else { continue };
            let Some(size) = u64_at(entry, 0x08) else { continue };
            if (1..=65_536).contains(&size) {
                cnmt_xmls.push((data_off, size as usize));
            }
        }
    }
    let has_base = ids.iter().any(|&id| (id & 0x1FFF) < 0x800);
    if !has_base {
        for (data_off, size) in cnmt_xmls {
            let Some(abs) = data_start.checked_add(data_off) else { continue };
            if file.seek(SeekFrom::Start(abs)).is_err() {
                continue;
            }
            let mut xml = vec![0u8; size];
            if file.read_exact(&mut xml).is_err() {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(&xml) {
                if let Some(id) = cnmt_xml_title_id(text) {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
    }
    ids
}

/// Extracts `<ContentMeta><Version>...</Version>` from `.cnmt.xml` inside an NSP/NSZ, if present.
pub(super) fn nsp_cnmt_version(path: &Path) -> Option<u32> {
    use std::io::{Seek, SeekFrom};

    let mut file = File::open(path).ok()?;
    let mut head = [0u8; 0x10];
    file.read_exact(&mut head).ok()?;
    if &head[0..4] != b"PFS0" {
        return None;
    }
    let count = u32_at(&head, 4)? as usize;
    let strings = u32_at(&head, 8)? as usize;
    if count == 0 || count > 4096 || strings > 0x10_0000 {
        return None;
    }
    let table_len = count * 0x18 + strings;
    let mut table = vec![0u8; table_len];
    file.read_exact(&mut table).ok()?;
    let data_start = 0x10u64 + table_len as u64;
    let (entries, names) = table.split_at(count * 0x18);
    let mut best: Option<u32> = None;
    let mut scanned = 0usize;
    for entry in entries.chunks_exact(0x18) {
        if scanned >= 16 {
            break;
        }
        let Some(offset) = u32_at(entry, 0x10) else { continue };
        let Some(rest) = names.get(offset as usize..) else { continue };
        let name = rest.split(|&b| b == 0).next().unwrap_or(&[]);
        let Ok(name) = std::str::from_utf8(name) else { continue };
        if !name.ends_with(".cnmt.xml") {
            continue;
        }
        scanned += 1;
        let Some(data_off) = u64_at(entry, 0x00) else { continue };
        let Some(size) = u64_at(entry, 0x08) else { continue };
        if !(1..=65_536).contains(&size) {
            continue;
        }
        let Some(abs) = data_start.checked_add(data_off) else { continue };
        if file.seek(SeekFrom::Start(abs)).is_err() {
            continue;
        }
        let mut xml = vec![0u8; size as usize];
        if file.read_exact(&mut xml).is_err() {
            continue;
        }
        if let Ok(text) = std::str::from_utf8(&xml) {
            if let Some(ver) = cnmt_xml_version(text) {
                best = Some(best.map_or(ver, |prev| prev.max(ver)));
            }
        }
    }
    best
}

/// Extracts `<ContentMeta><Id>0x0100...</Id>` from a Switch `.cnmt.xml` header (before `<Content>`).
fn cnmt_xml_title_id(xml: &str) -> Option<u64> {
    let header = xml.split("<Content>").next().unwrap_or(xml);
    let after = header.split("<Id>").nth(1)?;
    let raw = after.split("</Id>").next()?.trim();
    let hex = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")).unwrap_or(raw);
    switch_title_id(hex)
}

/// Extracts `<ContentMeta><Version>65536</Version>` from a Switch `.cnmt.xml` header.
fn cnmt_xml_version(xml: &str) -> Option<u32> {
    let header = xml.split("<Content>").next().unwrap_or(xml);
    let after = header.split("<Version>").nth(1)?;
    let raw = after.split("</Version>").next()?.trim();
    raw.parse::<u32>().ok().filter(|&v| v > 0)
}

/// Parses a numeric Switch patch tag like `[v65536]`, `[v131072]`, `(v196608)` from a filename.
pub(super) fn version_in_name(text: &str) -> Option<u32> {
    let b = text.as_bytes();
    let mut best: Option<u32> = None;
    for i in 0..b.len() {
        if !matches!(b[i], b'[' | b'(' | b' ' | b'_' | b'-') {
            continue;
        }
        let v_pos = i + 1;
        if b.get(v_pos).is_none_or(|c| !matches!(c, b'v' | b'V')) {
            continue;
        }
        let start = v_pos + 1;
        let mut end = start;
        while end < b.len() && b[end].is_ascii_digit() {
            end += 1;
        }
        if end == start {
            continue;
        }
        let closed = end == b.len() || matches!(b[end], b']' | b')' | b' ' | b'_' | b'-' | b'.');
        if !closed {
            continue;
        }
        if let Ok(v) = text[start..end].parse::<u32>() {
            if v > 0 {
                best = Some(best.map_or(v, |prev| prev.max(v)));
            }
        }
    }
    best
}

/// The program ID of an extracted game, from `exefs/main.npdm` (its ACI0 section).
pub(crate) fn npdm_program_id(folder: &Path) -> Option<u64> {
    let data = read_prefix(&folder.join("exefs").join("main.npdm"), 0x10_000)?;
    if data.get(0..4)? != b"META" {
        return None;
    }
    let aci = u32_at(&data, 0x70)? as usize;
    if data.get(aci..aci + 4)? != b"ACI0" {
        return None;
    }
    let id = u64_at(&data, aci + 0x10)?;
    plausible_title_id(id).then_some(id)
}

/// An N64 ROM's game code (media, 2-letter cartridge ID, region: NSME) and byte order.
pub(super) fn n64_game_code(path: &Path) -> Option<(String, N64Order)> {
    let mut head = read_prefix(path, 0x40)?;
    if head.len() < 0x40 {
        return None;
    }
    let order = n64_order(&head)?;
    to_big_endian(&mut head, order);
    let code = &head[0x3B..0x3F];
    if !code[1..3].iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let code = code
        .iter()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                b.to_ascii_uppercase() as char
            } else {
                '?'
            }
        })
        .collect();
    Some((code, order))
}

/// An N64 ROM's byte order, from its first four bytes.
pub(super) fn n64_order(head: &[u8]) -> Option<N64Order> {
    match head.get(..4)? {
        [0x80, 0x37, 0x12, 0x40] => Some(N64Order::Big),
        [0x37, 0x80, 0x40, 0x12] => Some(N64Order::Swapped),
        [0x40, 0x12, 0x37, 0x80] => Some(N64Order::Little),
        _ => None,
    }
}

/// .v64 and .n64 ROMs back to the .z64 byte order, which dump CRCs are given for.
pub(super) fn to_big_endian(data: &mut [u8], order: N64Order) {
    match order {
        N64Order::Big => {}
        N64Order::Swapped => data.chunks_exact_mut(2).for_each(|c| c.swap(0, 1)),
        N64Order::Little => data.chunks_exact_mut(4).for_each(|c| c.reverse()),
    }
}

pub(super) fn crc_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        table
    })
}

pub(super) fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    let table = crc_table();
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc
}

/// The CRC32 of a whole file (of an N64 ROM in the .z64 byte order).
pub(super) fn crc32_file(path: &Path, order: Option<N64Order>) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut buf = vec![0u8; 1 << 20];
    let mut crc = !0u32;
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            match file.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        if filled == 0 {
            break;
        }
        let chunk = &mut buf[..filled];
        if let Some(order) = order {
            to_big_endian(chunk, order);
        }
        crc = crc32_update(crc, chunk);
        if filled < buf.len() {
            break;
        }
    }
    Some(!crc)
}
