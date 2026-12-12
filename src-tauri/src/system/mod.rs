//! What differs between Windows and Linux, in one place: the programs each one starts, the rights
//! of a file, a folder opened in the file manager, the environment a program gets.

#[cfg(windows)]
#[path = "windows.rs"]
mod here;
#[cfg(not(windows))]
#[path = "linux.rs"]
mod here;

pub(crate) use here::*;

/// A system whose builds Mango knows how to tell among the files of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    Windows,
    Linux,
}

/// What the tests share to run on both systems.
#[cfg(test)]
pub(crate) mod test_kit {
    /// The first bytes of a program of this system.
    pub(crate) const PROGRAM: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF\x02\x01\x01\0\0\0\0\0" };

    /// The file a program called `name` is in: `game.exe`, or `game`.
    pub(crate) fn exe(name: &str) -> String {
        if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
    }

    /// A path written for Windows, as this system has it: `F:\ROMS\a.z64` is `/f/ROMS/a.z64` on Linux.
    pub(crate) fn native(path: &str) -> String {
        if cfg!(windows) {
            return path.to_string();
        }
        let slashed = path.replace('\\', "/");
        match slashed.split_once(":/") {
            Some((letter, rest)) if letter.len() == 1 => format!("/{}/{rest}", letter.to_lowercase()),
            _ => slashed,
        }
    }
}

impl Os {
    pub(crate) const HERE: Os = if cfg!(windows) { Os::Windows } else { Os::Linux };
}
