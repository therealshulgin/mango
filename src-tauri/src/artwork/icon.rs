//! The HD Windows icon made from a cover.

use super::*;

/// Applies a clean Nintendo Switch–style rounded-square alpha mask to a square RGBA image.
fn apply_rounded_corners(img: &mut RgbaImage, radius_ratio: f32) {
    let (w, h) = img.dimensions();
    let r = (w.min(h) as f32) * radius_ratio;
    let wf = w as f32;
    let hf = h as f32;

    for y in 0..h {
        for x in 0..w {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;

            let dx = if px < r {
                r - px
            } else if px > wf - r {
                px - (wf - r)
            } else {
                0.0
            };
            let dy = if py < r {
                r - py
            } else if py > hf - r {
                py - (hf - r)
            } else {
                0.0
            };

            if dx > 0.0 && dy > 0.0 {
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > r + 0.5 {
                    img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                } else if dist > r - 0.5 {
                    let alpha_scale = (r + 0.5 - dist).clamp(0.0, 1.0);
                    let mut p = *img.get_pixel(x, y);
                    p[3] = ((p[3] as f32) * alpha_scale) as u8;
                    img.put_pixel(x, y, p);
                }
            }
        }
    }
}

/// Center-crops any image to a square and produces a high-DPI multi-resolution Windows `.ico`
/// (256, 128, 64, 48, 32, 16 px PNG-in-ICO frames).
pub fn generate_hd_ico(src_image_path: &Path, game_id: &str, rounded: bool) -> Result<PathBuf, String> {
    ensure_safe_game_id(game_id)?;
    let img = open_image_robust(src_image_path)?;
    let (w, h) = img.dimensions();
    let side = w.min(h);
    if side == 0 {
        return Err("Invalid image: empty".into());
    }
    let x0 = (w - side) / 2;
    let y0 = (h - side) / 2;
    let cropped = img.crop_imm(x0, y0, side, side);

    let sizes: [u32; 6] = [256, 128, 64, 48, 32, 16];
    let mut png_frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for sz in sizes {
        let resized = cropped.resize_exact(sz, sz, FilterType::Lanczos3);
        let mut rgba = resized.to_rgba8();
        if rounded {
            apply_rounded_corners(&mut rgba, 0.16);
        }
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba)
            .write_to(&mut buf, ImageFormat::Png)
            .map_err(|e| format!("Encodage PNG échoué: {}", e))?;
        png_frames.push((sz, buf.into_inner()));
    }

    // Build standard ICO binary header + directory + PNG payloads
    let count = png_frames.len() as u16;
    let mut ico_bytes = Vec::new();
    // ICONDIR: reserved(2)=0, type(2)=1, count(2)
    ico_bytes.extend_from_slice(&0u16.to_le_bytes());
    ico_bytes.extend_from_slice(&1u16.to_le_bytes());
    ico_bytes.extend_from_slice(&count.to_le_bytes());

    let mut offset: u32 = 6 + (16 * png_frames.len() as u32);
    for (sz, data) in &png_frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico_bytes.push(dim); // width
        ico_bytes.push(dim); // height
        ico_bytes.push(0);   // color palette
        ico_bytes.push(0);   // reserved
        ico_bytes.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico_bytes.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico_bytes.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }

    for (_, data) in &png_frames {
        ico_bytes.extend_from_slice(data);
    }

    let out_path = icons_dir().join(format!("{}.ico", game_id));
    crate::config::write_atomic(&out_path, &ico_bytes)
        .map_err(|e| format!("Écriture .ico échouée: {}", e))?;
    Ok(out_path)
}
