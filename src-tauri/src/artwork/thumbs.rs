//! Small copies of the covers for the tiles, kept on disk: they weigh a fraction of the
//! originals and still show offline. Each one is made once, the first time it is shown.

use super::*;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::ImageDecoder;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

/// Raised whenever thumbnails are made differently, so that older copies are no longer served.
const THUMB_VERSION: u32 = 1;
/// The interface asks for the size of its largest tile. Requests are rounded up to a step and
/// bounded, so that few sizes end up on disk.
const MIN_SIDE: u32 = 128;
const MAX_SIDE: u32 = 1024;
const SIDE_STEP: u32 = 64;
const DEFAULT_SIDE: u32 = 512;
/// Indistinguishable from the original at tile size, for a fraction of its weight.
const JPEG_QUALITY: u8 = 82;
/// Past this weight, the thumbnails shown the longest ago are removed when Mango starts. It was 1,500
/// files: a library of 2,000 games lost its first ones at every start, and made them again.
const MAX_CACHED_BYTES: u64 = 512 * 1024 * 1024;
/// How often a thumbnail shown again is marked so on the disk.
const MARK_EVERY: Duration = Duration::from_secs(24 * 3600);
/// Catalog cover URLs are capped at 600 characters, local paths are shorter still.
const MAX_SOURCE_LEN: usize = 2048;

/// Downloads of covers running at once.
static DOWNLOADS: Semaphore = Semaphore::const_new(4);
/// Thumbnails being decoded, reduced and encoded at once, the library's then the catalog's. Each has its turns:
/// the first time, two thousand games of the library kept the catalog without a cover for 40 s.
static LIBRARY_WORK: Semaphore = Semaphore::const_new(4);
static CATALOG_WORK: Semaphore = Semaphore::const_new(4);

/// Media types a thumbnail may have, with the extension it is kept under.
const FORMATS: [(&str, &str); 3] = [
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/webp", "webp"),
];

/// A thumbnail and its media type, ready to be served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

fn normalize_side(requested: u32) -> u32 {
    requested
        .div_ceil(SIDE_STEP)
        .saturating_mul(SIDE_STEP)
        .clamp(MIN_SIDE, MAX_SIDE)
}

/// Name of the cached thumbnail of `source` at `side`, without its extension: always the same
/// for the same source and side, made only of hex digits, a dash and the side.
fn thumb_key(source: &str, side: u32) -> String {
    // FNV-1a 64-bit, like the stable game ids: nothing to keep secret, only sources to tell apart
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in format!("{}|{}|{}", THUMB_VERSION, side, source).bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:016x}-{}", hash, side)
}

/// Reads the path and query of a `thumb://localhost/<source>?side=<px>` request, where the
/// source is a percent-encoded https URL or local path. None when anything is malformed.
pub fn parse_thumb_request(path: &str, query: Option<&str>) -> Option<(String, u32)> {
    let source = percent_decode_strict(path.strip_prefix('/').unwrap_or(path))?;
    if source.is_empty() || source.len() > MAX_SOURCE_LEN || source.chars().any(char::is_control)
    {
        return None;
    }
    let side = match query.and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("side="))) {
        Some(value) => normalize_side(value.parse().ok()?),
        None => DEFAULT_SIDE,
    };
    Some((source, side))
}

/// Percent-decoding that refuses broken escapes and text that is not UTF-8.
fn percent_decode_strict(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let value = hex(bytes.get(i + 1))? * 16 + hex(bytes.get(i + 2))?;
            out.push(value as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Media type of an image the interface can show as it is.
fn web_mime(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::Png => Some("image/png"),
        ImageFormat::WebP => Some("image/webp"),
        _ => None,
    }
}

/// Decodes within the covers' limits, then turns the picture the way its EXIF data asks, as
/// the interface does when it shows the original.
fn decode_upright(bytes: &[u8]) -> Result<DynamicImage, String> {
    let mut img = decode_image_bytes(bytes)?;
    let orientation = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_decoder().ok())
        .and_then(|mut decoder| decoder.orientation().ok());
    if let Some(orientation) = orientation {
        img.apply_orientation(orientation);
    }
    Ok(img)
}

/// JPEG when every pixel is opaque, PNG otherwise so that transparency is kept.
fn encode_compact(img: &DynamicImage) -> Result<Thumbnail, String> {
    let opaque = !img.color().has_alpha() || img.to_rgba8().pixels().all(|p| p[3] == u8::MAX);
    let mut out = Vec::new();
    let (written, mime) = if opaque {
        let encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
        (DynamicImage::ImageRgb8(img.to_rgb8()).write_with_encoder(encoder), "image/jpeg")
    } else {
        let encoder =
            PngEncoder::new_with_quality(&mut out, CompressionType::Best, PngFilter::Adaptive);
        (DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(encoder), "image/png")
    };
    written.map_err(|e| format!("IMAGE_ENCODE_FAILED|{}", e))?;
    Ok(Thumbnail { bytes: out, mime })
}

/// Makes the thumbnail of an encoded image: at most `side` pixels on its longer edge, never
/// enlarged. An image already that small stays as it is unless the copy is lighter by a fifth
/// at least: eShop covers are JPEGs already, and a second encoding would gain them little.
fn make_thumbnail(bytes: &[u8], side: u32) -> Result<Thumbnail, String> {
    let img = decode_upright(bytes)?;
    let fits = img.width() <= side && img.height() <= side;
    let reduced = if fits {
        img
    } else {
        img.resize(side, side, FilterType::Lanczos3)
    };
    let thumb = encode_compact(&reduced)?;
    match web_mime(bytes) {
        Some(mime) if fits && thumb.bytes.len() * 5 > bytes.len() * 4 => Ok(Thumbnail {
            bytes: bytes.to_vec(),
            mime,
        }),
        _ => Ok(thumb),
    }
}

async fn read_cached(dir: &Path, key: &str) -> Option<Thumbnail> {
    for (mime, ext) in FORMATS {
        let path = dir.join(format!("{}.{}", key, ext));
        if let Ok(bytes) = tokio::fs::read(&path).await {
            if !bytes.is_empty() {
                mark_shown(path);
                return Some(Thumbnail { bytes, mime });
            }
        }
    }
    None
}

/// Dates a thumbnail shown again, at most once a day: the cache loses those shown the longest ago.
fn mark_shown(path: PathBuf) {
    tokio::task::spawn_blocking(move || {
        let now = SystemTime::now();
        let shown = fs::metadata(&path).and_then(|meta| meta.modified());
        if shown.is_ok_and(|at| now.duration_since(at).is_ok_and(|ago| ago > MARK_EVERY)) {
            let _ = fs::File::options().write(true).open(&path).and_then(|file| file.set_modified(now));
        }
    });
}

/// Keeps a thumbnail. One that cannot be written is still served.
fn store(dir: &Path, key: &str, thumb: &Thumbnail) {
    let ext = FORMATS
        .iter()
        .find(|(mime, _)| *mime == thumb.mime)
        .map_or("img", |(_, ext)| *ext);
    let path = dir.join(format!("{}.{}", key, ext));
    if let Err(e) = crate::config::write_atomic(&path, &thumb.bytes) {
        eprintln!("[mango] could not keep thumbnail {}: {}", key, e);
    }
}

/// One client for every cover, so that downloads from the same host share their connection.
fn http_client() -> Result<&'static reqwest::Client, String> {
    crate::net::ensure_online()?;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = crate::net::http_client(30)?;
    Ok(CLIENT.get_or_init(|| client))
}

/// Thumbnail of a remote image (public https only): downloaded and reduced once, then read
/// from disk, online or not.
pub async fn remote_thumbnail(url: &str, side: u32) -> Result<Thumbnail, String> {
    remote_thumbnail_in(crate::config::thumbs_dir(), url, side).await
}

async fn remote_thumbnail_in(dir: PathBuf, url: &str, side: u32) -> Result<Thumbnail, String> {
    let key = thumb_key(url, side);
    if let Some(hit) = read_cached(&dir, &key).await {
        return Ok(hit);
    }
    let bytes = {
        let _permit = DOWNLOADS.acquire().await.map_err(|e| e.to_string())?;
        // Another request for the same cover may have made it in the meantime
        if let Some(hit) = read_cached(&dir, &key).await {
            return Ok(hit);
        }
        let parsed = crate::net::validate_public_https_url(url).await?;
        let resp = http_client()?
            .get(parsed)
            .send()
            .await
            .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?
            .error_for_status()
            .map_err(|e| format!("DOWNLOAD_FAILED|{}", e))?;
        crate::net::read_body_limited(resp, MAX_IMAGE_BYTES as usize).await?
    };
    let _permit = CATALOG_WORK.acquire().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let thumb = make_thumbnail(&bytes, side)?;
        store(&dir, &key, &thumb);
        Ok(thumb)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Thumbnail of a picture on disk (a cover in Mango's cache, an image in a game's folder),
/// made again whenever the file changes.
pub async fn local_thumbnail(path: PathBuf, side: u32) -> Result<Thumbnail, String> {
    local_thumbnail_in(crate::config::thumbs_dir(), path, side).await
}

async fn local_thumbnail_in(dir: PathBuf, path: PathBuf, side: u32) -> Result<Thumbnail, String> {
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| format!("IMAGE_UNREADABLE|{}", e))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key = thumb_key(&format!("{}|{}|{}", path.display(), meta.len(), modified), side);
    if let Some(hit) = read_cached(&dir, &key).await {
        return Ok(hit);
    }
    let _permit = LIBRARY_WORK.acquire().await.map_err(|e| e.to_string())?;
    if let Some(hit) = read_cached(&dir, &key).await {
        return Ok(hit);
    }
    tokio::task::spawn_blocking(move || {
        let thumb = make_thumbnail(&read_image_file(&path)?, side)?;
        store(&dir, &key, &thumb);
        Ok(thumb)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Keeps the cache bounded: past its size, the thumbnails shown the longest ago go. Returns how many
/// went.
pub fn prune_thumbnails() -> usize {
    prune_in(&crate::config::thumbs_dir(), MAX_CACHED_BYTES)
}

fn prune_in(dir: &Path, keep: u64) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file())?, e.path())))
        .map(|(meta, path)| (meta.modified().unwrap_or(UNIX_EPOCH), meta.len(), path))
        .collect();
    // The last shown first: those past `keep` go
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut kept = 0u64;
    files
        .iter()
        .filter(|(_, size, _)| {
            kept = kept.saturating_add(*size);
            kept > keep
        })
        .filter(|(_, _, path)| fs::remove_file(path).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb, RgbImage, RgbaImage};
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("mango-thumbs-{}-{}", tag, uuid::Uuid::new_v4()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// Gradients with grain, which formats compress like a real cover.
    fn picture(w: u32, h: u32) -> RgbImage {
        let mut seed: u32 = 0x9e37_79b9;
        ImageBuffer::from_fn(w, h, |x, y| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let grain = seed % 24;
            Rgb([
                (x * 230 / w + grain) as u8,
                (y * 230 / h + grain) as u8,
                ((x + y) * 230 / (w + h) + grain) as u8,
            ])
        })
    }

    fn png(img: DynamicImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn jpeg(img: DynamicImage, quality: u8) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))
            .unwrap();
        out
    }

    fn decode(bytes: &[u8]) -> DynamicImage {
        image::load_from_memory(bytes).unwrap()
    }

    #[test]
    fn thumbnail_keys_are_stable_and_safe_file_names() {
        let url = "https://example.com/Named_Boxarts/Super%20Mario%2064%20(USA).png";
        let key = thumb_key(url, 640);
        assert_eq!(key, thumb_key(url, 640));
        assert_ne!(key, thumb_key(url, 320));
        assert_ne!(key, thumb_key("https://example.com/Named_Boxarts/Mario%20Kart%2064.png", 640));
        assert!(key.ends_with("-640"));
        assert_eq!(key.len(), 16 + 4);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
    }

    #[test]
    fn requested_sides_are_rounded_up_and_bounded() {
        assert_eq!(normalize_side(1), MIN_SIDE);
        assert_eq!(normalize_side(600), 640);
        assert_eq!(normalize_side(640), 640);
        assert_eq!(normalize_side(u32::MAX), MAX_SIDE);
    }

    #[test]
    fn thumbnail_requests_are_read_strictly() {
        assert_eq!(
            parse_thumb_request(
                "/https%3A%2F%2Fexample.com%2FMario%2520Kart%2064.png",
                Some("side=600")
            ),
            Some(("https://example.com/Mario%20Kart 64.png".to_string(), 640))
        );
        assert_eq!(
            parse_thumb_request("/C%3A%5CMango%5Cartwork%5Ccat-mk64.png", None),
            Some((r"C:\Mango\artwork\cat-mk64.png".to_string(), DEFAULT_SIDE))
        );
        assert_eq!(parse_thumb_request("/", None), None);
        assert_eq!(parse_thumb_request("/https%3A%2", None), None);
        assert_eq!(parse_thumb_request("/%zz", None), None);
        assert_eq!(parse_thumb_request("/%FF", None), None);
        assert_eq!(parse_thumb_request("/a%0Ab", None), None);
        assert_eq!(parse_thumb_request("/a.png", Some("side=big")), None);
        assert_eq!(parse_thumb_request(&format!("/{}", "a".repeat(3000)), None), None);
    }

    #[test]
    fn large_opaque_pictures_become_small_jpegs() {
        let source = png(DynamicImage::ImageRgb8(picture(1200, 800)));
        let thumb = make_thumbnail(&source, 512).unwrap();
        assert_eq!(thumb.mime, "image/jpeg");
        assert!(thumb.bytes.len() * 4 < source.len());
        let img = decode(&thumb.bytes);
        assert_eq!((img.width(), img.height()), (512, 341));
    }

    #[test]
    fn an_opaque_png_already_small_enough_still_becomes_a_jpeg() {
        // N64 boxes are 512 px wide PNGs: their weight comes from the format, not the size
        let source = png(DynamicImage::ImageRgb8(picture(512, 357)));
        let thumb = make_thumbnail(&source, 640).unwrap();
        assert_eq!(thumb.mime, "image/jpeg");
        assert!(thumb.bytes.len() < source.len());
        let img = decode(&thumb.bytes);
        assert_eq!((img.width(), img.height()), (512, 357));
    }

    #[test]
    fn transparency_is_kept() {
        let rgb = picture(800, 600);
        let rgba: RgbaImage = ImageBuffer::from_fn(800, 600, |x, y| {
            let Rgb([r, g, b]) = *rgb.get_pixel(x, y);
            image::Rgba([r, g, b, if x < 400 { 0 } else { 255 }])
        });
        let thumb = make_thumbnail(&png(DynamicImage::ImageRgba8(rgba)), 400).unwrap();
        assert_eq!(thumb.mime, "image/png");
        let img = decode(&thumb.bytes).to_rgba8();
        assert_eq!(img.dimensions(), (400, 300));
        assert_eq!(img.get_pixel(10, 150)[3], 0);
        assert_eq!(img.get_pixel(390, 150)[3], 255);
    }

    #[test]
    fn small_pictures_are_never_enlarged_nor_made_heavier() {
        let source = jpeg(DynamicImage::ImageRgb8(picture(100, 60)), 40);
        let thumb = make_thumbnail(&source, 512).unwrap();
        assert_eq!(thumb.bytes, source);
        assert_eq!(thumb.mime, "image/jpeg");
    }

    #[test]
    fn a_jpeg_small_enough_keeps_its_file_when_a_copy_gains_little() {
        // Like the 500 px eShop covers: a second encoding would barely lighten them
        let source = jpeg(DynamicImage::ImageRgb8(picture(500, 500)), 85);
        let thumb = make_thumbnail(&source, 640).unwrap();
        assert_eq!(thumb.bytes, source);
    }

    #[test]
    fn what_is_not_an_image_is_refused() {
        assert!(make_thumbnail(b"not an image", 512).is_err());
        assert!(make_thumbnail(&[], 512).is_err());
    }

    #[test]
    fn pictures_are_turned_the_way_their_exif_data_says() {
        let plain = jpeg(DynamicImage::ImageRgb8(picture(40, 20)), 90);
        // An APP1 segment right after the start marker: EXIF orientation 6, a quarter turn
        let mut tiff = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
        tiff.extend_from_slice(&[1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        let mut payload = b"Exif\x00\x00".to_vec();
        payload.extend_from_slice(&tiff);
        let len = (payload.len() + 2) as u16;
        let mut rotated = plain[..2].to_vec();
        rotated.extend_from_slice(&[0xFF, 0xE1]);
        rotated.extend_from_slice(&len.to_be_bytes());
        rotated.extend_from_slice(&payload);
        rotated.extend_from_slice(&plain[2..]);

        let img = decode_upright(&rotated).unwrap();
        assert_eq!((img.width(), img.height()), (20, 40));
        let img = decode_upright(&plain).unwrap();
        assert_eq!((img.width(), img.height()), (40, 20));
    }

    #[tokio::test]
    async fn local_thumbnails_are_kept_and_follow_their_file() {
        let dir = temp_dir("local");
        let cache = dir.join("thumbs");
        let source = dir.join("cover.png");
        fs::write(&source, png(DynamicImage::ImageRgb8(picture(800, 600)))).unwrap();

        let first = local_thumbnail_in(cache.clone(), source.clone(), 256).await.unwrap();
        assert_eq!(first.mime, "image/jpeg");
        let kept: Vec<PathBuf> = fs::read_dir(&cache).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read(&kept[0]).unwrap(), first.bytes);

        // Served from the cache from then on
        fs::write(&kept[0], b"cached").unwrap();
        let again = local_thumbnail_in(cache.clone(), source.clone(), 256).await.unwrap();
        assert_eq!(again.bytes, b"cached");

        // A file changed in place gets a new thumbnail
        fs::write(&source, png(DynamicImage::ImageRgb8(picture(900, 600)))).unwrap();
        let changed = local_thumbnail_in(cache.clone(), source.clone(), 256).await.unwrap();
        assert_ne!(changed.bytes, b"cached");
        assert_eq!(decode(&changed.bytes).width(), 256);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_cache_keeps_the_thumbnails_last_shown() {
        let dir = temp_dir("prune");
        let now = SystemTime::now();
        for i in 0..5u64 {
            let path = dir.join(format!("{}.jpg", i));
            fs::write(&path, b"0123456789").unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - MARK_EVERY * (6 - i as u32)).unwrap();
        }
        // The oldest is shown again
        assert!(read_cached(&dir, "0").await.is_some());
        for _ in 0..100 {
            let shown = fs::metadata(dir.join("0.jpg")).unwrap().modified().unwrap();
            if now.duration_since(shown).map_or(true, |ago| ago < MARK_EVERY) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(prune_in(&dir, 35), 2);
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left, ["0.jpg", "3.jpg", "4.jpg"]);
        assert_eq!(prune_in(&dir, 35), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Weighs the thumbnails of every fourth catalog cover against the originals.
    #[tokio::test]
    #[ignore]
    async fn live_catalog_thumbnails_are_lighter() {
        let mut covers: Vec<(bool, String)> = crate::catalog::builtin_catalog()
            .into_iter()
            .filter_map(|item| item.cover_url.map(|url| (item.platform == "N64", url)))
            .collect();
        covers.sort();
        covers.dedup();
        let client = crate::net::http_client(30).unwrap();
        let sides = [256u32, 384, 640];
        // (covers, original bytes, thumbnail bytes per side) for N64 boxes, then Switch covers
        let mut totals = [(0usize, 0usize, [0usize; 3]); 2];
        for (n64, url) in covers.iter().step_by(4) {
            let bytes = client
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .unwrap()
                .bytes()
                .await
                .unwrap();
            let total = &mut totals[usize::from(!*n64)];
            total.0 += 1;
            total.1 += bytes.len();
            for (i, side) in sides.iter().enumerate() {
                total.2[i] += make_thumbnail(&bytes, *side).unwrap().bytes.len();
            }
        }
        for (label, (count, original, thumbs)) in ["N64", "Switch"].iter().zip(totals) {
            let kb = |b: usize| b / 1024;
            let per_side: Vec<String> = sides
                .iter()
                .zip(thumbs)
                .map(|(side, t)| {
                    format!("{} px {} Ko ({:.1}x)", side, kb(t), original as f64 / t as f64)
                })
                .collect();
            println!(
                "{}: {} covers, {} Ko -> {}",
                label,
                count,
                kb(original),
                per_side.join(", ")
            );
        }
        let (_, n64_original, n64_thumbs) = totals[0];
        assert!(n64_original > 3 * n64_thumbs[2], "N64 boxes at 640 px");
        assert!(n64_original > 8 * n64_thumbs[0], "N64 boxes at 256 px");
    }
}
