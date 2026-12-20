//! Reading images safely: size and dimension limits, Windows `.ico` frames, data URLs.

use super::*;

const MAX_IMAGE_SIDE: u32 = 8192;
pub(crate) const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

fn image_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(512 * 1024 * 1024);
    limits
}

fn check_dimensions(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 {
        return Err("IMAGE_EMPTY".into());
    }
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE {
        return Err(format!("IMAGE_TOO_LARGE|{}", MAX_IMAGE_SIDE));
    }
    Ok(())
}

/// Decodes an in-memory image after checking its header dimensions, so a small file
/// declaring a huge canvas cannot exhaust memory.
pub(crate) fn decode_image_bytes(bytes: &[u8]) -> Result<DynamicImage, String> {
    let probe = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("IMAGE_UNREADABLE|{}", e))?;
    let (w, h) = probe
        .into_dimensions()
        .map_err(|e| format!("IMAGE_UNREADABLE|{}", e))?;
    check_dimensions(w, h)?;
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("IMAGE_UNREADABLE|{}", e))?;
    reader.limits(image_limits());
    reader
        .decode()
        .map_err(|e| format!("IMAGE_UNREADABLE|{}", e))
}

/// Validates raw image bytes (size, dimensions and real decode), supporting `.ico` embedded PNG frames.
pub(crate) fn validate_image_bytes(bytes: &[u8], ext: &str) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("IMAGE_EMPTY".into());
    }
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err("IMAGE_FILE_TOO_LARGE".into());
    }
    if ext.eq_ignore_ascii_case("ico") {
        if let Some(png_bytes) = extract_largest_ico_png(bytes) {
            if decode_image_bytes(&png_bytes).is_ok() {
                return Ok(());
            }
        }
    }
    decode_image_bytes(bytes).map(|_| ())
}

pub(super) fn read_image_file(path: &Path) -> Result<Vec<u8>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("IMAGE_UNREADABLE|{}", e))?;
    if !meta.is_file() {
        return Err("FILE_NOT_FOUND".into());
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err("IMAGE_FILE_TOO_LARGE".into());
    }
    fs::read(path).map_err(|e| format!("IMAGE_UNREADABLE|{}", e))
}

/// Extracts the highest-resolution embedded PNG frame from a Windows `.ico` file.
/// Handles non-standard headers (such as `planes == 0`) that `image::codecs::ico` rejects.
fn extract_largest_ico_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let ico_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 || bytes.len() < 6 + count * 16 {
        return None;
    }

    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        let w = if bytes[base] == 0 { 256u32 } else { bytes[base] as u32 };
        let h = if bytes[base + 1] == 0 { 256u32 } else { bytes[base + 1] as u32 };
        let size = u32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]) as usize;
        if size >= 8 && offset.saturating_add(size) <= bytes.len() {
            let slice = &bytes[offset..offset + size];
            if slice.starts_with(b"\x89PNG\r\n\x1a\n") {
                let area = w * h;
                if best.map(|b| area > b.0).unwrap_or(true) {
                    best = Some((area, offset, size));
                }
            }
        }
    }

    best.map(|(_, offset, size)| bytes[offset..offset + size].to_vec())
}

pub(super) fn open_image_robust(path: &Path) -> Result<DynamicImage, String> {
    open_image_with_bytes(path).map(|(_, img)| img)
}

/// An image file decoded, with the bytes it was decoded from: a `.ico`'s largest PNG frame, or
/// the whole file.
pub(crate) fn open_image_with_bytes(path: &Path) -> Result<(Vec<u8>, DynamicImage), String> {
    let raw = read_image_file(path)?;
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("ico"))
        .unwrap_or(false)
    {
        if let Some(png_bytes) = extract_largest_ico_png(&raw) {
            if let Ok(img) = decode_image_bytes(&png_bytes) {
                return Ok((png_bytes, img));
            }
        }
    }
    let img = decode_image_bytes(&raw)?;
    Ok((raw, img))
}

/// Cheap validity check (header only) used to decide whether existing artwork is usable.
pub fn can_decode_local_image(path: &Path) -> bool {
    let Ok(raw) = read_image_file(path) else {
        return false;
    };
    let bytes = if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("ico"))
        .unwrap_or(false)
    {
        extract_largest_ico_png(&raw).unwrap_or(raw)
    } else {
        raw
    };
    has_fair_size(&bytes)
}

/// True for a picture whose start gives a size Mango takes.
fn has_fair_size(bytes: &[u8]) -> bool {
    let reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok();
    reader.and_then(|r| r.into_dimensions().ok()).is_some_and(|(w, h)| check_dimensions(w, h).is_ok())
}

/// True for a picture that is there to its end. One cut short by a full disk, or emptied by a power cut, still has its
/// name, shows nothing, and kept a game from getting another (JAQ-10). Its two ends tell, read alone: there may be
/// thousands. One that ends another way is opened.
pub fn is_whole_image(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let ends = || {
        let mut file = fs::File::open(path).ok()?;
        let (mut head, mut tail, length) = ([0u8; 12], [0u8; 12], file.metadata().ok()?.len());
        file.read_exact(&mut head).ok()?;
        file.seek(SeekFrom::End(-12)).ok()?;
        file.read_exact(&mut tail).ok()?;
        Some((head, tail, length))
    };
    let Some((head, tail, length)) = ends() else {
        return false;
    };
    let whole = match &head {
        [0x89, b'P', b'N', b'G', ..] => &tail[4..8] == b"IEND",
        [0xFF, 0xD8, ..] => tail.ends_with(&[0xFF, 0xD9]),
        [b'R', b'I', b'F', b'F', a, b, c, d, b'W', b'E', b'B', b'P'] => u64::from(u32::from_le_bytes([*a, *b, *c, *d])) + 8 <= length,
        // The window shows these, which Mango cannot open
        [b'G', b'I', b'F', b'8', ..] | [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f'] => true,
        _ => false,
    };
    whole || open_image_robust(path).is_ok()
}

/// Reads an image file (including `.ico` with non-standard headers) and returns a browser-ready data URL.
pub fn read_image_as_data_url(path: &Path) -> Result<String, String> {
    use base64::Engine;
    let raw = read_image_file(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext != "ico" {
        // By what it is, not by its name: a BMP named .png was refused (JAQ-10)
        let mime = match image::guess_format(&raw) {
            Ok(ImageFormat::Png) => Some("image/png"),
            Ok(ImageFormat::WebP) => Some("image/webp"),
            Ok(ImageFormat::Jpeg) => Some("image/jpeg"),
            _ => None,
        };
        if let Some(mime) = mime.filter(|_| has_fair_size(&raw) && is_whole_image(path)) {
            let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
            return Ok(format!("data:{};base64,{}", mime, b64));
        }
    }
    if ext == "ico" {
        if let Some(png_bytes) = extract_largest_ico_png(&raw) {
            if let Ok(probe) = image::ImageReader::new(Cursor::new(&png_bytes)).with_guessed_format() {
                if let Ok((w, h)) = probe.into_dimensions() {
                    if check_dimensions(w, h).is_ok() {
                        let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
                        return Ok(format!("data:image/png;base64,{}", b64));
                    }
                }
            }
        }
        if let Ok(img) = decode_image_bytes(&raw) {
            let mut buf = Cursor::new(Vec::new());
            if img.write_to(&mut buf, ImageFormat::Png).is_ok() {
                let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
                return Ok(format!("data:image/png;base64,{}", b64));
            }
        }
        // Only serve raw x-icon bytes when the ICO directory header itself is valid
        if raw.len() >= 22 && raw[0..4] == [0, 0, 1, 0] {
            let b64 = base64::engine::general_purpose::STANDARD.encode(raw);
            return Ok(format!("data:image/x-icon;base64,{}", b64));
        }
        return Err("ICO_INVALID".into());
    }
    let img = decode_image_bytes(&raw)?;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(format!("data:image/png;base64,{}", b64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_cut_short_passes_for_none() {
        // JAQ-10: it showed nothing, and kept its game from getting another cover
        let dir = std::env::temp_dir().join(format!("mango-whole-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([(x * 7) as u8, (y * 3) as u8, (x * y) as u8])));
        let file = |name: &str, bytes: &[u8]| {
            fs::write(dir.join(name), bytes).unwrap();
            dir.join(name)
        };
        for (format, kind) in [(ImageFormat::Png, "png"), (ImageFormat::Jpeg, "jpg"), (ImageFormat::WebP, "webp")] {
            let mut buf = Cursor::new(Vec::new());
            img.write_to(&mut buf, format).unwrap();
            let bytes = buf.into_inner();
            let whole = file(&format!("whole.{kind}"), &bytes);
            assert!(is_whole_image(&whole) && read_image_as_data_url(&whole).is_ok(), "{kind}");
            // As some programs leave them, with something after their end
            assert!(is_whole_image(&file(&format!("longer.{kind}"), &[bytes.as_slice(), b"made by a camera"].concat())), "{kind}");
            for length in [0, 5, 50] {
                let cut = file(&format!("cut-{length}.{kind}"), &bytes[..length]);
                assert!(!is_whole_image(&cut) && read_image_as_data_url(&cut).is_err(), "{kind}, {length} bytes");
            }
        }
        assert!(!is_whole_image(&dir.join("none.png")) && !is_whole_image(&dir));
        let mut bmp = Cursor::new(Vec::new());
        img.write_to(&mut bmp, ImageFormat::Bmp).unwrap();
        let misnamed = file("misnamed.png", &bmp.into_inner());
        assert!(is_whole_image(&misnamed) && read_image_as_data_url(&misnamed).unwrap().starts_with("data:image/png"));
        let _ = fs::remove_dir_all(&dir);
    }
}
