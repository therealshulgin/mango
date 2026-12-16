//! Steam's binary VDF, read and written byte for byte, so the other shortcuts keep what they hold.

pub(super) const VDF_MAP: u8 = 0x00;
pub(super) const VDF_STR: u8 = 0x01;
pub(super) const VDF_U32: u8 = 0x02;
pub(super) const VDF_END: u8 = 0x08;

/// Binary VDF node keeping raw byte keys and string payloads intact so third-party Steam shortcuts
/// with non-UTF-8 (CP1252 / Latin-1) titles or extended scalar types round-trip losslessly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum VdfVal {
    Map(Vec<(Vec<u8>, VdfVal)>),
    Str(Vec<u8>),
    U32(u32),
    /// 4-byte scalar types (`0x03` float32, `0x04` ptr, `0x05` wstring/alt, `0x06` color).
    Fixed4(u8, [u8; 4]),
    /// 8-byte scalar types (`0x07` uint64, `0x0A` int64).
    Fixed8(u8, [u8; 8]),
}

pub(super) fn read_cstr_bytes(data: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    let start = *pos;
    let rel_end = data[start..]
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| "SHORTCUTS_VDF_INVALID".to_string())?;
    *pos = start + rel_end + 1;
    Ok(data[start..start + rel_end].to_vec())
}

pub(super) const MAX_VDF_DEPTH: usize = 16;

pub(super) fn parse_map(data: &[u8], pos: &mut usize) -> Result<Vec<(Vec<u8>, VdfVal)>, String> {
    parse_map_depth(data, pos, 0)
}

pub(super) fn parse_map_depth(
    data: &[u8],
    pos: &mut usize,
    depth: usize,
) -> Result<Vec<(Vec<u8>, VdfVal)>, String> {
    if depth > MAX_VDF_DEPTH {
        return Err("SHORTCUTS_VDF_INVALID".into());
    }
    let mut entries = Vec::new();
    while *pos < data.len() {
        let tag = data[*pos];
        *pos += 1;
        if tag == VDF_END {
            return Ok(entries);
        }
        let key = read_cstr_bytes(data, pos)?;
        let val = match tag {
            VDF_MAP => VdfVal::Map(parse_map_depth(data, pos, depth + 1)?),
            VDF_STR => VdfVal::Str(read_cstr_bytes(data, pos)?),
            VDF_U32 => {
                if *pos + 4 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let n = u32::from_le_bytes(data[*pos..*pos + 4].try_into().unwrap());
                *pos += 4;
                VdfVal::U32(n)
            }
            0x03..=0x06 => {
                if *pos + 4 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let raw: [u8; 4] = data[*pos..*pos + 4].try_into().unwrap();
                *pos += 4;
                VdfVal::Fixed4(tag, raw)
            }
            0x07 | 0x0A => {
                if *pos + 8 > data.len() {
                    return Err("SHORTCUTS_VDF_INVALID".into());
                }
                let raw: [u8; 8] = data[*pos..*pos + 8].try_into().unwrap();
                *pos += 8;
                VdfVal::Fixed8(tag, raw)
            }
            _ => return Err("SHORTCUTS_VDF_INVALID".into()),
        };
        entries.push((key, val));
    }
    if depth > 0 {
        return Err("SHORTCUTS_VDF_INVALID".into());
    }
    Ok(entries)
}

pub(super) fn write_cstr_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    for &byte in bytes {
        if byte != 0 {
            out.push(byte);
        }
    }
    out.push(0);
}

pub(super) fn write_map(out: &mut Vec<u8>, entries: &[(Vec<u8>, VdfVal)]) {
    for (k, v) in entries {
        match v {
            VdfVal::Map(children) => {
                out.push(VDF_MAP);
                write_cstr_bytes(out, k);
                write_map(out, children);
            }
            VdfVal::Str(s) => {
                out.push(VDF_STR);
                write_cstr_bytes(out, k);
                write_cstr_bytes(out, s);
            }
            VdfVal::U32(n) => {
                out.push(VDF_U32);
                write_cstr_bytes(out, k);
                out.extend_from_slice(&n.to_le_bytes());
            }
            VdfVal::Fixed4(tag, raw) => {
                out.push(*tag);
                write_cstr_bytes(out, k);
                out.extend_from_slice(raw);
            }
            VdfVal::Fixed8(tag, raw) => {
                out.push(*tag);
                write_cstr_bytes(out, k);
                out.extend_from_slice(raw);
            }
        }
    }
    out.push(VDF_END);
}

