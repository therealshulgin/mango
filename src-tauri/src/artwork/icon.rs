//! The HD icon made from a cover: an `.ico` for Windows, a `.png` for Linux.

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

/// `img` brought down at once, when it is larger still, to four times what will be made of it on its shorter side. A
/// cover of 8,000 pixels was read twice, copied, then brought down with care six times: ten seconds and 1.5 GB (JAQ-05).
pub(super) fn brought_near(img: DynamicImage, side: u32) -> DynamicImage {
    let ((w, h), enough) = (img.dimensions(), side.saturating_mul(4));
    let shorter = w.min(h);
    if shorter <= enough {
        return img;
    }
    let less = |length: u32| (u64::from(length) * u64::from(enough) / u64::from(shorter)) as u32;
    img.thumbnail_exact(less(w), less(h))
}

/// The middle square of a cover.
fn square_of(img: DynamicImage) -> Result<DynamicImage, String> {
    let img = brought_near(img, SIZES[0]);
    let (w, h) = img.dimensions();
    let side = w.min(h);
    match side {
        0 => Err("IMAGE_EMPTY".into()),
        _ if w == h => Ok(img),
        _ => Ok(img.crop_imm((w - side) / 2, (h - side) / 2, side, side)),
    }
}

/// `square` as a PNG of `size` pixels.
fn png_frame(square: &DynamicImage, size: u32, rounded: bool) -> Result<Vec<u8>, String> {
    let mut rgba = square.resize_exact(size, size, FilterType::Lanczos3).to_rgba8();
    if rounded {
        apply_rounded_corners(&mut rgba, 0.16);
    }
    let mut buf = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| format!("IMAGE_ENCODE_FAILED|{}", e))?;
    Ok(buf.into_inner())
}

/// The icon of a game's desktop entry, made from its cover.
#[cfg(not(windows))]
pub fn generate_icon(src_image_path: &Path, game_id: &str, rounded: bool) -> Result<PathBuf, String> {
    ensure_safe_game_id(game_id)?;
    let png = png_frame(&square_of(open_image_robust(src_image_path)?)?, SIZES[0], rounded)?;
    let out_path = icons_dir().join(format!("{}.png", game_id));
    crate::config::write_atomic(&out_path, &png)?;
    Ok(out_path)
}

/// What an icon holds, the largest first, in pixels.
const SIZES: [u32; 6] = [256, 128, 64, 48, 32, 16];

/// The icon of a game's shortcut, made from its cover.
#[cfg(windows)]
pub fn generate_hd_ico(src_image_path: &Path, game_id: &str, rounded: bool) -> Result<PathBuf, String> {
    ensure_safe_game_id(game_id)?;
    let icon = icon_of(open_image_robust(src_image_path)?, rounded)?;
    let out_path = icons_dir().join(format!("{}.ico", game_id));
    crate::config::write_atomic(&out_path, &icon)?;
    Ok(out_path)
}

/// Center-crops any image to a square and produces a high-DPI multi-resolution Windows `.ico` of it, each size a PNG.
pub(super) fn icon_of(img: DynamicImage, rounded: bool) -> Result<Vec<u8>, String> {
    let cropped = square_of(img)?;
    let mut png_frames: Vec<(u32, Vec<u8>)> = Vec::with_capacity(SIZES.len());
    for size in SIZES {
        png_frames.push((size, png_frame(&cropped, size, rounded)?));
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

    Ok(ico_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_picture_is_brought_down_once() {
        // JAQ-05: what is made of it is worked out on a picture of four times its size at most, its shape kept
        let wide = DynamicImage::ImageRgb8(image::RgbImage::new(3000, 1500));
        assert_eq!(brought_near(wide, 256).dimensions(), (2048, 1024));
        let usual = DynamicImage::ImageRgb8(image::RgbImage::from_fn(700, 500, |x, _| if (100..600).contains(&x) { image::Rgb([200, 10, 10]) } else { image::Rgb([0, 0, 0]) }));
        assert_eq!(brought_near(usual.clone(), 256).dimensions(), (700, 500));
        // The middle square, in every size
        let icon = icon_of(usual, false).unwrap();
        assert_eq!(icon[..6], [0, 0, 1, 0, 6, 0]);
        let sizes: Vec<u8> = icon[6..].chunks(16).take(6).map(|entry| entry[0]).collect();
        assert_eq!(sizes, [0, 128, 64, 48, 32, 16]);
        let first = u32::from_le_bytes([icon[18], icon[19], icon[20], icon[21]]) as usize;
        let largest = image::load_from_memory(&icon[first..]).unwrap().to_rgb8();
        assert_eq!((largest.dimensions(), largest.get_pixel(2, 128).0, largest.get_pixel(253, 128).0), ((256, 256), [200, 10, 10], [200, 10, 10]));
    }
}
