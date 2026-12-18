//! The catalog: each project Mango can install, what it asks for, and whether it can still be downloaded.

use super::*;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogItem {
    pub id: String,
    pub name: String,
    pub project_name: String,
    pub platform: String,
    /// French description (Mango's default language); may be empty.
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description_en: Option<String>,
    pub repo: String,
    #[serde(default)]
    pub website: Option<String>,
    pub adapter: AdapterKind,
    pub default_folder_name: String,
    pub accent_color: String,
    /// Square cover shown in the catalog (https only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags_en: Vec<String>,
    /// For N64 projects: the two-letter cartridge IDs of the game they recompile ("SM" for
    /// Super Mario 64), the same in every region. Links a ROM to its recomp.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub n64_ids: Vec<String>,
    /// What its program takes to start the game past the project's own screen, while the player
    /// keeps "start the game directly" on: `--game dk64` skips an N64 recomp's menu.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub play_args: Vec<String>,
    /// The player's own ROM the project looks for beside its exe: Mango finds it in the dump
    /// folders and puts it there. SNES and NES recomps take one dump of their game and no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rom: Option<RomWanted>,
    /// The player's own disc the project starts on: Mango finds it in the dump folders, where it
    /// stays, and tells the project where it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc: Option<DiscWanted>,
    /// Where the project keeps its saves, when its own folder says nothing of it: the first of these
    /// that is there. Written as in a manifest, `{install}`, `{config}` or `{local}` first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saves: Vec<String>,
    /// What Mango knows of how the project is set up beyond its ROM, a profile of `recomp_setup`:
    /// "snesrecomp" for the launcher RetroPortingToolKit's SNES recomps share, "nesrecomp" for the NES
    /// ones, "dkc", "sdl2"...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    /// The program that plays the game, when the one Mango would pick is not it: a launcher, or a
    /// build that ignores some controllers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// The version of its game Mango puts forward, where the one it would choose by itself does
    /// not suit: a mod rather than the game, a project given up. One per game at most.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub recommended: bool,
    /// Whether it publishes a Linux build Mango can install. Left out: not that Mango knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux: Option<bool>,
    /// Brought by the catalog the player added, not by Mango's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

/// The one dump of its game a recomp is built from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RomWanted {
    /// The dump as No-Intro names it, for the player: "Legend of Zelda, The - A Link to the Past (USA)".
    pub name: String,
    /// The file name the project looks for beside its exe.
    pub file: String,
    /// CRC-32 of the ROM without a copier header, in 8 hexadecimal digits, as No-Intro gives it.
    pub crc32: String,
    /// Its SHA-256, when the project checks that too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// Its SHA-1, as No-Intro gives it: the dump itself, not one that shares its CRC-32.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
}

/// The disc a GameCube recomp starts on, one per region most of the time, and how it is told of it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscWanted {
    /// What the player is asked for: "The Legend of Zelda: Twilight Princess (GameCube)".
    pub name: String,
    /// The six characters each disc it takes starts with, "GZ2P01", and the revision when only one
    /// will do: "GALE01@2".
    pub ids: Vec<String>,
    /// The formats the project reads, when it does not read them all: "iso", "gcm"...
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formats: Vec<String>,
    /// What its program takes to start on the disc, past its own screen: the whole command, whatever its
    /// manifest says. `{disc}` is the disc's path, `{fullscreen}` is `true` or `false`, `{fullscreen01}`
    /// is `1` or `0`. `GLMP01?--pal-disc` is for that disc alone, `fullscreen?--fullscreen` for a game
    /// that fills the screen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// The same in its environment, for a project that reads it there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The program that plays each disc, by the disc's code, for a project that has one per region:
    /// "ttyd-eu.exe" for "G8MP01".
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub programs: BTreeMap<String, String>,
}

/// The catalog in use (`catalog::current`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogResponse {
    pub items: Vec<CatalogItem>,
    /// Where Mango's own list comes from: "remote" (its repository, just now), "cache" (the copy
    /// kept of it) or "builtin" (this build's, when it is the most recent).
    pub source: String,
    /// When that list last changed.
    pub updated_at: Option<String>,
    /// Why the last refresh failed, as a coded error.
    pub warning: Option<String>,
}

/// Whether a catalog project can still be downloaded, as last checked online.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogItemStatus {
    /// "ok" | "no_release" | "not_found"
    pub state: String,
    pub latest_tag: Option<String>,
    pub published_at: Option<String>,
    pub prerelease: bool,
    /// RFC 3339 time of the check.
    pub checked_at: String,
}

