//! The DLLs the player brought themself that NVIDIA or AMD did not sign, modified builds: kept as they are, given to
//! the games like the signed ones, never taken back by a harvest. The one each took the place of, in the vault or in a
//! game, is kept beside it, to go back to (D-3).

use super::*;

/// The modified builds of the vault, by name, with the print they came with: one changed since, or put there by
/// anything else, is never given.
pub(super) const BROUGHT_FILE: &str = "modified.json";
/// Every modified build ever brought: one of them in a game is there by Mango, never the game's own.
const SEEN_FILE: &str = "modified-seen.json";
/// Where the vault keeps the signed DLLs modified ones took the place of.
const ORIGINALS: &str = "originals";
/// Beside a game's DLL: the one it had before a modified build.
const KEPT_BESIDE: &str = ".mango-original";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Brought {
    pub sha256: String,
    pub size: u64,
}

fn read_list<T: Default + serde::de::DeserializeOwned>(path: &Path) -> T {
    fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

pub(super) fn read_brought(vdir: &Path) -> BTreeMap<String, Brought> {
    read_list(&vdir.join(BROUGHT_FILE))
}

fn write_brought(vdir: &Path, list: &BTreeMap<String, Brought>) -> Result<(), String> {
    let path = vdir.join(BROUGHT_FILE);
    if list.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    crate::config::write_atomic(&path, &bytes)
}

fn is_print(path: &Path, build: &Brought) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == build.size)
        && crate::emulation::engine::sha256_file(path).is_ok_and(|print| print.eq_ignore_ascii_case(&build.sha256))
}

/// Whether the vault's `name` is still the modified build the player brought: the print it came with.
pub(super) fn is_players_build(vdir: &Path, name: &str, list: &BTreeMap<String, Brought>) -> bool {
    list.get(name).is_some_and(|kept| is_print(&vdir.join(name), kept))
}

/// The vault's DLLs a game may get: signed by NVIDIA or AMD, or the modified build the player brought.
pub(super) fn deployable(vdir: &Path) -> Vec<&'static str> {
    let list = read_brought(vdir);
    TRACKED
        .into_iter()
        .filter(|name| {
            let src = vdir.join(name);
            src.is_file() && is_valid_pe_file(&src) && (is_vendor_signed(&src) || is_players_build(vdir, name, &list))
        })
        .collect()
}

/// The DLL at `source` in the vault as `name`. A modified build is written down before it is there: without its print,
/// cut short in between, it would pass for a DLL nobody brought and never be given. The signed one before it is kept.
pub(super) fn keep_in_vault(source: &Path, vdir: &Path, name: &str, signed: bool) -> Result<(), String> {
    let dest = vdir.join(name);
    let before = read_brought(vdir);
    let mut list = before.clone();
    if signed {
        list.remove(name);
    } else {
        let build = Brought {
            sha256: crate::emulation::engine::sha256_file(source).map_err(|e| e.to_string())?,
            size: fs::metadata(source).map(|m| m.len()).unwrap_or(0),
        };
        let mut seen: Vec<Brought> = read_list(&vdir.join(SEEN_FILE));
        if !seen.contains(&build) {
            seen.push(build.clone());
            let bytes = serde_json::to_vec_pretty(&seen).map_err(|e| e.to_string())?;
            crate::config::write_atomic(&vdir.join(SEEN_FILE), &bytes)?;
        }
        if dest.is_file() && !before.contains_key(name) {
            copy_dll_safe(&dest, &vdir.join(ORIGINALS).join(name))?;
        }
        list.insert(name.to_string(), build);
        write_brought(vdir, &list)?;
    }
    if let Err(e) = copy_dll_safe(source, &dest) {
        let _ = write_brought(vdir, &before);
        return Err(e);
    }
    if signed {
        write_brought(vdir, &list)?;
        let _ = fs::remove_file(vdir.join(ORIGINALS).join(name));
    }
    Ok(())
}

fn beside(dll: &Path) -> PathBuf {
    let name = dll.file_name().unwrap_or_default().to_string_lossy();
    dll.with_file_name(format!("{name}{KEPT_BESIDE}"))
}

/// What the modified builds brought so far are: a game's DLL that is one of them is there by Mango.
pub(super) struct Builds(Vec<Brought>);

impl Builds {
    pub(super) fn brought(vdir: &Path) -> Self {
        Self(read_list(&vdir.join(SEEN_FILE)))
    }

    fn has(&self, dll: &Path) -> bool {
        self.0.iter().any(|build| is_print(dll, build))
    }

    /// The vault's `src` given to a game at `dst`: whether it was, when the game had not that one already.
    ///
    /// A modified build goes whatever its version, the player chose it; the game's own DLL is kept beside it. A signed one
    /// never takes the place of a later one, unless that is a modified build Mango gave: the game's own comes back then,
    /// or the vault's when it is later.
    pub(super) fn give(&self, src: &Path, dst: &Path, modified: bool) -> Result<bool, String> {
        let version = |path: &Path| parse_ver_tuple(read_pe_file_version(path).as_deref());
        let there = dst.is_file();
        // One made for another kind of processor is loaded by none of them
        if pe_machine(src) != if there { pe_machine(dst) } else { Some(MACHINE_X64) } {
            return Ok(false);
        }
        if modified {
            if there && same_content(src, dst) {
                return Ok(false);
            }
            let own = beside(dst);
            let keeps = there && !self.has(dst);
            if keeps {
                crate::guards::retrying(|| fs::rename(dst, &own)).map_err(|e| e.to_string())?;
            }
            return copy_dll_safe(src, dst).map(|()| true).inspect_err(|_| {
                if keeps {
                    let _ = fs::rename(&own, dst);
                }
            });
        }
        if there && self.has(dst) {
            let own = beside(dst);
            if own.is_file() && version(&own) >= version(src) {
                crate::guards::retrying(|| fs::rename(&own, dst)).map_err(|e| e.to_string())?;
                return Ok(true);
            }
            copy_dll_safe(src, dst)?;
            let _ = fs::remove_file(&own);
            return Ok(true);
        }
        // Never replace a newer DLL the game already has with an older one from the vault
        if there && (version(dst) > version(src) || same_content(src, dst)) {
            return Ok(false);
        }
        copy_dll_safe(src, dst).map(|()| true)
    }
}

fn same_content(a: &Path, b: &Path) -> bool {
    let size = |path: &Path| fs::metadata(path).map(|m| m.len()).ok();
    let print = |path: &Path| crate::emulation::engine::sha256_file(path).ok();
    size(a).is_some() && size(a) == size(b) && print(a).is_some() && print(a) == print(b)
}

pub(super) const MACHINE_X64: u16 = 0x8664;

/// The processor a program or a DLL is made for.
pub(super) fn pe_machine(path: &Path) -> Option<u16> {
    let mut f = fs::File::open(path).ok()?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos).ok()?;
    let header = u32::from_le_bytes([dos[0x3C], dos[0x3D], dos[0x3E], dos[0x3F]]);
    f.seek(SeekFrom::Start(u64::from(header))).ok()?;
    let mut head = [0u8; 6];
    f.read_exact(&mut head).ok()?;
    (&head[..4] == b"PE\0\0").then(|| u16::from_le_bytes([head[4], head[5]]))
}

/// The modified build `name` taken out of the vault and of the games, each with the DLL it had before. How many games
/// got theirs back.
pub fn give_back_originals(games: &[GameEntry], name: &str) -> Result<usize, String> {
    give_back_in(games, &runtimes_dir(), name)
}

pub(super) fn give_back_in(games: &[GameEntry], vdir: &Path, name: &str) -> Result<usize, String> {
    if !TRACKED.contains(&name) {
        return Err("INVALID_REQUEST".into());
    }
    let builds = Builds::brought(vdir);
    let (in_vault, original) = (vdir.join(name), vdir.join(ORIGINALS).join(name));
    let mut list = read_brought(vdir);
    if list.remove(name).is_some() {
        if original.is_file() {
            crate::guards::retrying(|| fs::rename(&original, &in_vault)).map_err(|e| format!("DLL_COPY_FAILED|{name}|{e}"))?;
        } else if in_vault.is_file() {
            crate::guards::retrying(|| fs::remove_file(&in_vault)).map_err(|e| format!("DLL_COPY_FAILED|{name}|{e}"))?;
        }
        write_brought(vdir, &list).map_err(|e| format!("DLL_COPY_FAILED|{name}|{e}"))?;
    }
    let mut given_back = 0;
    for game in games.iter().filter(|g| !g.offline) {
        let target = runtime_target_dir(game);
        for dll in [target.join(name), target.join("ngx").join(name)] {
            let own = beside(&dll);
            if !builds.has(&dll) {
                // The game was updated since: what it has now is its own
                let _ = fs::remove_file(&own);
                continue;
            }
            let done = match own.is_file() {
                true => crate::guards::retrying(|| fs::rename(&own, &dll)),
                // It had none
                false => crate::guards::retrying(|| fs::remove_file(&dll)),
            };
            given_back += usize::from(done.is_ok());
        }
    }
    Ok(given_back)
}
