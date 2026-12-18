//! DKR-R (Diddy Kong Racing): started past its screen with `--rom` and the ROM the player gave it last,
//! whose path it keeps in `last-rom.txt` in its data folder. Without one, its screen asks for it.

use std::path::{Path, PathBuf};

/// The ROM DKR-R played last, when it is still there.
pub(super) fn last_rom() -> Option<String> {
    let data = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        dirs::data_dir()
    }?;
    last_rom_in(&data.join("DKRPort"))
}

/// The path `last-rom.txt` holds in `folder`, if it names a file that is there.
fn last_rom_in(folder: &Path) -> Option<String> {
    let text = std::fs::read_to_string(folder.join("last-rom.txt")).ok()?;
    let rom = text.lines().next()?.trim();
    let path = Path::new(rom);
    (path.is_absolute() && path.is_file()).then(|| rom.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rom_it_played_last_while_it_is_there() {
        let folder = std::env::temp_dir().join(format!("mango-dkr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(last_rom_in(&folder), None, "never played");

        let rom = folder.join("Diddy Kong Racing (USA) (En,Fr).z64");
        std::fs::write(&rom, b"rom").unwrap();
        std::fs::write(folder.join("last-rom.txt"), format!("{}\r\n", rom.display())).unwrap();
        assert_eq!(last_rom_in(&folder), Some(rom.to_string_lossy().into_owned()));

        std::fs::remove_file(&rom).unwrap();
        assert_eq!(last_rom_in(&folder), None, "moved or deleted since: its screen asks again");
        std::fs::write(folder.join("last-rom.txt"), "dkr.us.v77.z64").unwrap();
        assert_eq!(last_rom_in(&folder), None, "a name alone is no path");

        let _ = std::fs::remove_dir_all(&folder);
    }
}
