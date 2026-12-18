//! What a GameCube disc image tells of itself: its game, its disc number and its title, from the
//! disc's own header, wherever its format keeps it. A few hundred bytes are read, whatever its size.

use super::archives::{is_archive, GameFile};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// The formats a GameCube or Wii disc is kept in. Other consoles' discs share them: the header tells.
pub(crate) const DISC_EXTENSIONS: [&str; 7] = ["iso", "gcm", "wbfs", "rvz", "wia", "gcz", "ciso"];

/// What is read of a disc's header: its identity, the console's mark and its title.
const HEADER_LEN: usize = 0x60;
/// What every GameCube disc carries at 0x1C.
const GAMECUBE_MARK: [u8; 4] = [0xC2, 0x33, 0x9F, 0x3D];
/// What every Wii disc carries at 0x18.
const WII_MARK: [u8; 4] = [0x5D, 0x1C, 0x9E, 0xA3];

/// Which console a Dolphin-compatible disc belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiscConsole {
    GameCube,
    Wii,
}

impl DiscConsole {
    pub(crate) fn platform(self) -> &'static str {
        match self {
            Self::GameCube => "GameCube",
            Self::Wii => "Wii",
        }
    }
}

/// A GameCube or Wii disc, as its header names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Disc {
    /// Game, region and maker: "GZ2P01" (GC) or "RMGE01" (Wii).
    pub(crate) id: String,
    /// 0 for a game's first disc, 1 for its second.
    pub(crate) number: u8,
    pub(crate) revision: u8,
    /// Its title, when it is written in plain letters: "SUPER MARIO SUNSHINE".
    pub(crate) title: String,
    /// Whether this header carries the GameCube or Wii magic word.
    pub(crate) console: DiscConsole,
}

/// What has to be read of an image in an archive to find the disc's header: a GCZ keeps it past the list of
/// its blocks, a megabyte for a whole disc.
const HEAD_IN_ARCHIVE: u64 = 0x9000;
const GCZ_HEAD_IN_ARCHIVE: u64 = 4 * 1024 * 1024;

/// The GameCube or Wii disc an image holds, alone or in an archive. `None` for any other file.
pub(crate) fn read_any_disc(path: &Path) -> Option<Disc> {
    if is_archive(path) {
        let image = GameFile::at(path).filter(|image| DISC_EXTENSIONS.contains(&image.ext.as_str()))?;
        let head = if image.ext == "gcz" { GCZ_HEAD_IN_ARCHIVE } else { HEAD_IN_ARCHIVE };
        return disc_in(&mut Cursor::new(image.start(head)?));
    }
    disc_in(&mut File::open(path).ok()?)
}

/// The GameCube disc an image holds, alone or in an archive. `None` for Wii discs or any other file.
pub(crate) fn read_disc(path: &Path) -> Option<Disc> {
    read_any_disc(path).filter(|d| d.console == DiscConsole::GameCube)
}

/// The code of the disc `path` holds: an image's, alone or in an archive, or a folder's laid out from one
/// (`sys/boot.bin`, Dolphin's `DATA/sys/boot.bin`). `None` when nothing tells it.
pub(crate) fn disc_id_of(path: &Path) -> Option<String> {
    if !path.is_dir() {
        return read_any_disc(path).map(|disc| disc.id);
    }
    let boot = [path.join("sys").join("boot.bin"), path.join("DATA").join("sys").join("boot.bin")];
    boot.iter().find_map(|boot| {
        let mut id = [0u8; 6];
        File::open(boot).and_then(|mut file| file.read_exact(&mut id)).ok()?;
        id.iter().all(u8::is_ascii_alphanumeric).then(|| String::from_utf8_lossy(&id).into_owned())
    })
}

/// The Wii disc an image holds, alone or in an archive. `None` for GameCube discs or any other file.
pub(crate) fn read_wii_disc(path: &Path) -> Option<Disc> {
    read_any_disc(path).filter(|d| d.console == DiscConsole::Wii)
}

fn disc_in(file: &mut (impl Read + Seek)) -> Option<Disc> {
    let start = read_at(file, 0)?;
    let header = match start.get(..4)? {
        // Both keep the header as it is, for programs that only list games
        b"RVZ\x01" | b"WIA\x01" => read_at(file, 0x58)?,
        b"CISO" => read_at(file, 0x8000)?,
        // WBFS: byte 0x08 is hd_sector_size_shift (usually 9 => 0x200), followed immediately by the Wii disc header
        b"WBFS" => {
            let shift = *start.get(8)?;
            if !(9..=16).contains(&shift) {
                return None;
            }
            read_at(file, 1u64 << shift)?
        }
        [0x01, 0xC0, 0x0B, 0xB1] => gcz_header(file, &start)?,
        // .iso, .gcm, and NKit's images, which start like the disc
        _ => start,
    };
    disc_from(&header)
}

fn read_at(file: &mut (impl Read + Seek), at: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut data = vec![0u8; HEADER_LEN];
    file.read_exact(&mut data).ok()?;
    Some(data)
}

/// The disc's header in a GCZ's first block, which is packed with zlib unless its pointer says not.
fn gcz_header(file: &mut (impl Read + Seek), start: &[u8]) -> Option<Vec<u8>> {
    const AS_IT_IS: u64 = 1 << 63;
    let blocks = u64::from(super::headers::u32_at(start, 0x1C)?);
    let first = super::headers::u64_at(start, 0x20)?;
    // After 0x20 bytes, each block has 8 bytes of pointer and 4 of checksum
    let data = blocks.checked_mul(12)?.checked_add(0x20)?.checked_add(first & !AS_IT_IS)?;
    if first & AS_IT_IS != 0 {
        return read_at(file, data);
    }
    file.seek(SeekFrom::Start(data)).ok()?;
    let mut header = vec![0u8; HEADER_LEN];
    flate2::read::ZlibDecoder::new(file.take(0x10_0000)).read_exact(&mut header).ok()?;
    Some(header)
}

fn disc_from(header: &[u8]) -> Option<Disc> {
    let console = if header.get(0x1C..0x20) == Some(GAMECUBE_MARK.as_slice()) {
        DiscConsole::GameCube
    } else if header.get(0x18..0x1C) == Some(WII_MARK.as_slice()) {
        DiscConsole::Wii
    } else {
        return None;
    };
    let id = header.get(..6)?;
    if !id.iter().all(u8::is_ascii_alphanumeric) {
        return None;
    }
    let title = header.get(0x20..HEADER_LEN)?.split(|&b| b == 0).next().unwrap_or(&[]);
    // A Japanese title is written in Shift-JIS: the file's name says more
    let readable = title.iter().all(|b| b.is_ascii_graphic() || *b == b' ');
    Some(Disc {
        id: String::from_utf8_lossy(id).to_ascii_uppercase(),
        number: header[6],
        revision: header[7],
        title: if readable { String::from_utf8_lossy(title).trim().to_string() } else { String::new() },
        console,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// The start of a GameCube disc.
    pub(crate) fn header(id: &str, number: u8, revision: u8, title: &str) -> Vec<u8> {
        let mut data = vec![0u8; 0x4000];
        data[..6].copy_from_slice(id.as_bytes());
        data[6] = number;
        data[7] = revision;
        data[0x1C..0x20].copy_from_slice(&GAMECUBE_MARK);
        data[0x20..0x20 + title.len()].copy_from_slice(title.as_bytes());
        data
    }

    /// The start of a Wii disc.
    pub(crate) fn wii_header(id: &str, number: u8, revision: u8, title: &str) -> Vec<u8> {
        let mut data = vec![0u8; 0x4000];
        data[..6].copy_from_slice(id.as_bytes());
        data[6] = number;
        data[7] = revision;
        data[0x18..0x1C].copy_from_slice(&WII_MARK);
        data[0x20..0x20 + title.len()].copy_from_slice(title.as_bytes());
        data
    }

    fn read(data: &[u8]) -> Option<Disc> {
        let path = std::env::temp_dir().join(format!("mango-disc-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, data).unwrap();
        let disc = read_disc(&path);
        let _ = std::fs::remove_file(&path);
        disc
    }

    fn read_wii(data: &[u8]) -> Option<Disc> {
        let path = std::env::temp_dir().join(format!("mango-wii-disc-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, data).unwrap();
        let disc = read_wii_disc(&path);
        let _ = std::fs::remove_file(&path);
        disc
    }

    /// A GCZ of two blocks, the first one packed or not.
    fn gcz(disc: &[u8], packed: bool) -> Vec<u8> {
        let first = if packed {
            let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(disc).unwrap();
            encoder.finish().unwrap()
        } else {
            disc.to_vec()
        };
        let mut data = vec![0x01, 0xC0, 0x0B, 0xB1, 0, 0, 0, 0];
        data.extend((first.len() as u64).to_le_bytes());
        data.extend((2 * disc.len() as u64).to_le_bytes());
        data.extend((disc.len() as u32).to_le_bytes());
        data.extend(2u32.to_le_bytes());
        data.extend((if packed { 0 } else { 1u64 << 63 }).to_le_bytes());
        data.extend((first.len() as u64).to_le_bytes());
        data.extend([0u8; 8]); // the checksums
        data.extend(first);
        data
    }

    #[test]
    fn a_disc_is_the_same_in_every_format() {
        let disc = header("GZ2P01", 0, 1, "The Legend of Zelda Twilight Princess");
        let known = Disc {
            id: "GZ2P01".into(),
            number: 0,
            revision: 1,
            title: "The Legend of Zelda Twilight Princess".into(),
            console: DiscConsole::GameCube,
        };
        assert_eq!(read(&disc), Some(known.clone()), "iso");
        for magic in [b"RVZ\x01", b"WIA\x01"] {
            let mut image = vec![0u8; 0x58];
            image[..4].copy_from_slice(magic);
            image.extend(&disc[..0x80]);
            assert_eq!(read(&image), Some(known.clone()), "{magic:?}");
        }
        let mut ciso = vec![0u8; 0x8000];
        ciso[..4].copy_from_slice(b"CISO");
        ciso.extend(&disc);
        assert_eq!(read(&ciso), Some(known.clone()), "ciso");
        assert_eq!(read(&gcz(&disc, true)), Some(known.clone()), "gcz");
        assert_eq!(read(&gcz(&disc, false)), Some(known), "gcz, its first block as it is");
    }

    #[test]
    fn a_game_s_second_disc_and_a_japanese_title() {
        let second = read(&header("GGSEA4", 1, 0, "Metal Gear Solid")).unwrap();
        assert_eq!((second.id.as_str(), second.number), ("GGSEA4", 1));
        let mut japanese = header("GAFJ01", 0, 0, "");
        japanese[0x20..0x24].copy_from_slice(&[0x82, 0xC7, 0x82, 0xA4]);
        assert_eq!(read(&japanese).unwrap().title, "");
    }

    #[test]
    fn a_wii_disc_is_read_in_iso_rvz_and_wbfs() {
        let disc = wii_header("RMGE01", 0, 0, "SUPER MARIO GALAXY");
        let expected = Disc {
            id: "RMGE01".into(),
            number: 0,
            revision: 0,
            title: "SUPER MARIO GALAXY".into(),
            console: DiscConsole::Wii,
        };
        assert_eq!(read_wii(&disc), Some(expected.clone()), "iso");
        assert_eq!(read(&disc), None, "Wii disc is never misread as GameCube");

        // RVZ container
        let mut rvz = vec![0u8; 0x58];
        rvz[..4].copy_from_slice(b"RVZ\x01");
        rvz.extend(&disc[..0x80]);
        assert_eq!(read_wii(&rvz), Some(expected.clone()), "rvz");

        // WBFS container (hd_sector_size_shift = 9 => disc header at 0x200)
        let mut wbfs = vec![0u8; 0x200];
        wbfs[..4].copy_from_slice(b"WBFS");
        wbfs[8] = 9;
        wbfs.extend(&disc[..0x80]);
        assert_eq!(read_wii(&wbfs), Some(expected), "wbfs");
    }

    #[test]
    fn other_files_are_no_gamecube_disc() {
        let disc = header("GZ2P01", 0, 0, "Zelda");
        // A Wii disc carries its own mark, elsewhere
        let mut wii = disc.clone();
        wii[0x18..0x1C].copy_from_slice(&[0x5D, 0x1C, 0x9E, 0xA3]);
        wii[0x1C..0x20].fill(0);
        assert_eq!(read(&wii), None);
        assert_eq!(read(&vec![0u8; 0x4000]), None, "a Windows image");
        assert_eq!(read(&disc[..0x40]), None, "cut short");
        assert_eq!(read(b""), None);
        // Pointers that lead nowhere
        let mut broken = gcz(&disc, true);
        broken[0x1C..0x20].fill(0xFF);
        assert_eq!(read(&broken), None);
        let mut broken = gcz(&disc, true);
        broken[0x20..0x28].fill(0x7F);
        assert_eq!(read(&broken), None);
    }
}
