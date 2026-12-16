use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

fn default_language() -> String {
    "fr".to_string()
}

fn default_library_sort() -> String {
    "default".to_string()
}

fn default_controller_glyphs() -> String {
    "auto".to_string()
}

fn default_game_choice() -> String {
    "game".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GlobalGraphicsConfig {
    /// "game" | "windowed" | "borderless" | "fullscreen"
    #[serde(default = "default_game_choice")]
    pub display_mode: String,
    /// "game" | "720p" | "1080p" | "1440p" | "2160p" | "3440x1440" | "5120x1440"
    #[serde(default = "default_game_choice")]
    pub resolution: String,
    /// "game" | "16:9" | "16:10" | "21:9" | "32:9" | "auto"
    #[serde(default = "default_game_choice")]
    pub aspect_ratio: String,
    /// "game" | "30" | "60" | "90" | "120" | "144" | "display" | "unlimited"
    #[serde(default = "default_game_choice")]
    pub fps_limit: String,
    /// "game" | "off" | "fast" | "on"
    #[serde(default = "default_game_choice")]
    pub vsync: String,
    /// "game" | "off" | "dlss" | "fsr3" | "fsr4"
    #[serde(default = "default_game_choice")]
    pub upscaler: String,
    /// "game" | "native" | "quality" | "balanced" | "performance" | "ultra_performance"
    #[serde(default = "default_game_choice")]
    pub upscaler_quality: String,
    /// "game" | "default" | "k" | "j" | "m" | "l" | "e"
    #[serde(default = "default_game_choice")]
    pub dlss_preset: String,
    /// "game" | "off" | "auto" | "2x" | "3x" | "4x"
    #[serde(default = "default_game_choice")]
    pub frame_gen: String,
    /// "game" | "off" | "on"
    #[serde(default = "default_game_choice")]
    pub hdr: String,
    /// "game" | "off" | "on" | "boost"
    #[serde(default = "default_game_choice")]
    pub low_latency: String,
    /// "game" | "off" | "fps" | "full"
    #[serde(default = "default_game_choice")]
    pub perf_overlay: String,
    /// "game" | "4" | "8" | "16"
    #[serde(default = "default_game_choice")]
    pub aniso: String,
    /// "game" | "fr" | "en-US" | "en-GB" | "de" | "es" | "it" | "ja"
    #[serde(default = "default_game_choice")]
    pub game_language: String,
    /// "game" | "nintendo" | "xbox" | "playstation" | "pc"
    #[serde(default = "default_game_choice")]
    pub button_prompts: String,
    /// "game" | "auto" | "stereo" | "5.1"
    #[serde(default = "default_game_choice")]
    pub audio_channels: String,
}

impl Default for GlobalGraphicsConfig {
    fn default() -> Self {
        Self {
            display_mode: "game".into(),
            resolution: "game".into(),
            aspect_ratio: "game".into(),
            fps_limit: "game".into(),
            vsync: "game".into(),
            upscaler: "game".into(),
            upscaler_quality: "game".into(),
            dlss_preset: "game".into(),
            frame_gen: "game".into(),
            hdr: "game".into(),
            low_latency: "game".into(),
            perf_overlay: "game".into(),
            aniso: "game".into(),
            game_language: "game".into(),
            button_prompts: "game".into(),
            audio_channels: "game".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameGraphicsPreview {
    pub game_id: String,
    pub game_name: String,
    pub platform: String,
    pub has_ini: bool,
    pub ini_exists: bool,
    pub use_global_graphics: bool,
    pub overrides: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyGraphicsResult {
    pub applied_games: usize,
    pub skipped_games: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MangoConfig {
    pub scan_dirs: Vec<String>,
    pub default_install_dir: String,
    pub theme: String,
    pub sounds_enabled: bool,
    pub controller_layout: String,
    /// `"auto"` | `"nintendo"` | `"xbox"` | `"playstation"`
    #[serde(default = "default_controller_glyphs")]
    pub controller_glyphs: String,
    pub steamgriddb_api_key: String,
    pub minimize_on_launch: bool,
    pub view_mode: String,
    /// `"default"` | `"recent"` | `"playtime"` | `"title"`
    #[serde(default = "default_library_sort")]
    pub library_sort: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub global_graphics: GlobalGraphicsConfig,
    /// Per-emulator settings driven directly by Mango for all supported consoles.
    #[serde(default)]
    pub emulator_settings: EmulatorSettingsConfig,
    #[serde(default)]
    pub catalog_url: String,
    #[serde(default = "default_true")]
    pub show_unprepared: bool,
    /// A game starts past its project's own screen, where Mango knows how (`launcher::direct_args`).
    #[serde(default = "default_true")]
    pub direct_play: bool,
    /// Where the player keeps their dumps (ROMs, ISOs, .nup, XCI/NSP...), searched with their
    /// subfolders to fill in the prepare wizard.
    #[serde(default)]
    pub dump_dirs: Vec<String>,
    /// Consoles whose recomps Mango shows, in the catalog and the library. `None` in settings
    /// older than this choice, until `config::settle_consoles` reads it from the library: every
    /// console is shown until then, as before.
    #[serde(default)]
    pub recomp_consoles: Option<Vec<String>>,
    /// Consoles whose ROMs, from the dump folders, join the library, played through Mango's engine
    /// for that console.
    #[serde(default)]
    pub emulated_consoles: Vec<String>,
    /// The N64 emulation switch of older settings, read once by `config::settle_consoles`.
    #[serde(default, skip_serializing)]
    pub n64_emulation: bool,
    /// The first launch has been through its setup screens. Settings from before they existed
    /// count as set up.
    #[serde(default = "default_true")]
    pub setup_done: bool,
    /// A newer Mango is put in place as soon as it is found, and starts at the next launch.
    #[serde(default = "default_true")]
    pub mango_auto_update: bool,
    /// On Linux / Steam Deck: run Windows-only recomps through Steam Proton automatically.
    #[serde(default = "default_true")]
    pub use_proton: bool,
    /// On Linux / Steam Deck: optional explicit Proton runtime name or path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proton_path: Option<String>,
    /// Switch-style user-defined game groups / collections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<GameCollection>,
    /// Optional shared folder (Syncthing, OneDrive, NAS...) for BYO save synchronization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_sync_dir: Option<String>,
    /// Automatically push saves to `save_sync_dir` after a game closes.
    #[serde(default)]
    pub save_sync_auto: bool,
    /// User-saved custom global graphics presets shown alongside built-in presets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_graphics_presets: Vec<CustomGraphicsPreset>,
    /// Strict airplane / offline mode: blocks 100% of outbound network requests.
    #[serde(default)]
    pub offline_mode: bool,
    /// Per-game Linux / Steam Deck launch tweaks (MangoHud, Gamescope FPS limit).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub linux_game_options: HashMap<String, LinuxGameOptions>,
}

/// Per-game Linux / Steam Deck launch options stored in `config.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinuxGameOptions {
    pub mangohud: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamescope_fps: Option<u32>,
}

/// User-defined global graphics profile saved in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomGraphicsPreset {
    pub id: String,
    pub name: String,
    pub graphics: GlobalGraphicsConfig,
}

/// Synchronization status between a game's local saves and the configured BYO sync folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveSyncStatus {
    pub configured: bool,
    pub remote_exists: bool,
    pub remote_updated_at: Option<String>,
    pub remote_size_bytes: u64,
    pub local_updated_at: Option<String>,
    pub remote_newer: bool,
    pub local_newer: bool,
}

/// One Switch-style custom library group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCollection {
    pub id: String,
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub game_ids: Vec<String>,
}

impl Default for MangoConfig {
    /// Missing fields in an older or hand-edited `config.json` fall back to these defaults
    /// instead of failing the whole parse.
    fn default() -> Self {
        crate::config::default_config()
    }
}

impl MangoConfig {
    /// The ROMs of this console, from the dump folders, join the library.
    pub fn emulates(&self, console: &str) -> bool {
        self.emulated_consoles.iter().any(|c| c == console)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoFetchResult {
    pub library: Vec<GameEntry>,
    pub updated_count: usize,
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterKind {
    TotkRecomp,
    DkbRecomp,
    Longshot,
    MkwRecomp,
    OdysseyRecomp,
    LasRecomp,
    RecompManifest,
    Manual,
    /// An N64 ROM from the dump folders, played through the emulator (`GameEntry::rom`).
    Emulated,
}

/// The ROM behind an emulated game.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RomRef {
    pub path: String,
    /// What its console calls the game: an N64 cartridge's media, two letters and region ("NSMP"), a
    /// GameCube disc's code ("GZ2P01"), a Wii U title ("0005000010143600"). Empty for the SNES.
    pub game_code: String,
    /// SHA-256 of the ROM in .z64 order, once computed: the emulator names saves after it.
    #[serde(default)]
    pub sha256: Option<String>,
    /// Size and modification time (seconds) of the file when its header was read: found again
    /// unchanged, it is not read again.
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified: u64,
    /// The further discs of a game in several, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discs: Vec<String>,
    /// Grouped Switch update packages (`...800`) found alongside this base game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updates: Vec<String>,
    /// Grouped Switch DLC packages (`...1xxx`) found alongside this base game.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dlcs: Vec<String>,
    /// Highest patch/update version detected for this ROM (e.g. "v131072").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingChoice {
    pub label: String,
    pub set: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingDef {
    pub id: String,
    pub label: String,
    pub group: Option<String>,
    pub help: Option<String>,
    pub choices: Vec<SettingChoice>,
    pub defaults: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: Option<String>,
    pub latest_version: String,
    pub release_name: String,
    pub published_at: String,
    pub release_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub has_update: bool,
    /// True when the project has no stable release with a Windows build, so an alpha/beta one is used.
    #[serde(default)]
    pub prerelease: bool,
}

/// A file or folder of the player's that fits one input of the prepare wizard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpCandidate {
    pub path: String,
    /// An extracted game (a folder holding exefs and romfs).
    pub folder: bool,
    /// verified (a known good dump), id (title or cartridge ID), file (the name the project
    /// expects), name (the game's name), keys (prod.keys / title.keys found in the dump folders),
    /// emulator (keys from an emulator's folder).
    pub reason: String,
    /// The emulator the keys come from, for `emulator`.
    pub source: Option<String>,
    /// Sure enough to fill the input on its own.
    pub confident: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrepareInputSpec {
    pub id: String,
    pub label: String,
    pub role: String,
    pub optional: bool,
    pub accepts_file: bool,
    pub accepts_folder: bool,
    pub extensions: Vec<String>,
    /// The kinds of file that make it needed although it is `optional`, by the id of the input they are
    /// given for: the keys of an encrypted image, which an archive does without.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub needed_for: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrepareOptionSpec {
    pub id: String,
    pub label: String,
    pub note: Option<String>,
    pub args: Vec<String>,
    pub default_checked: bool,
    pub gpu: Option<String>,
}

/// The files and options of a game's last successful preparation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PrepareChoice {
    /// The player's file or folder for each input, by the input's id. One left empty is not there.
    #[serde(default)]
    pub inputs: BTreeMap<String, String>,
    /// Every option offered then, by its id: checked or not.
    #[serde(default)]
    pub options: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameEntry {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub adapter: AdapterKind,
    pub install_dir: String,
    pub data_dir: String,
    pub exe_path: String,
    pub launch_args: Vec<String>,
    pub launch_env: HashMap<String, String>,
    pub repo: Option<String>,
    pub installed_version: Option<String>,
    /// The release tag Mango last installed or updated to, so hotfix tags (`v0.2.5b` when
    /// `VERSION` omits the letter) are never offered again once installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_release_tag: Option<String>,
    /// When the installed release's build was published or updated (RFC 3339), so fixed rolling
    /// tags (`rolling`, `ci-dev-build`) detect newer builds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_release_at: Option<String>,
    pub game_version: Option<String>,
    pub ini_path: Option<String>,
    pub saves_dir: Option<String>,
    /// Further save folders or files the manifest lists beside `saves_dir` (e.g. profile folders
    /// and active-profile markers like Savage Wind's `save-profiles` and `save_profile.txt`),
    /// backed up and restored atomically alongside `saves_dir`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_saves_paths: Vec<String>,
    pub mods_dir: Option<String>,
    pub logs_dir: Option<String>,
    pub cover_path: Option<String>,
    pub icon_path: Option<String>,
    pub accent_color: String,
    pub playtime_seconds: u64,
    pub last_played: Option<String>,
    pub settings_schema: Vec<SettingDef>,
    pub prepare_program: Option<String>,
    pub prepare_args: Vec<String>,
    #[serde(default)]
    pub prepare_label: Option<String>,
    #[serde(default)]
    pub prepare_done: Vec<String>,
    #[serde(default)]
    pub prepare_inputs: Vec<PrepareInputSpec>,
    #[serde(default)]
    pub prepare_options: Vec<PrepareOptionSpec>,
    /// Environment variables the manifest gives its prepare program (`prepare.env`).
    #[serde(default)]
    pub prepare_env: HashMap<String, String>,
    #[serde(default)]
    pub needs_prepare: bool,
    /// The installed version the last successful preparation was made for: a new release has to
    /// be prepared again before it plays.
    #[serde(default)]
    pub prepared_version: Option<String>,
    /// What that preparation was made with, to make the next release's the same way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare_choice: Option<PrepareChoice>,
    /// The disc a recomp was last started on: it keeps its saves by region, and another disc found since
    /// does not take its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_disc: Option<String>,
    pub manual: bool,
    pub hidden: bool,
    #[serde(default)]
    pub favorite: bool,
    /// Optional local completion status: `"backlog"` | `"playing"` | `"completed"` | `"mastered"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_status: Option<String>,
    #[serde(default = "default_true")]
    pub use_global_graphics: bool,
    /// Cannot be played right now: its drive is unplugged, or its files are missing.
    #[serde(default)]
    pub offline: bool,
    /// With `offline`: its drive is there but files of the game are not (deleted, quarantined by
    /// an antivirus...). A reinstall puts them back.
    #[serde(default)]
    pub missing_files: bool,
    /// For `AdapterKind::Emulated`: the ROM to play.
    #[serde(default)]
    pub rom: Option<RomRef>,
    /// Optional per-game emulator setting overrides (merged over the console's global emulator settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emulator_overrides: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub game_id: String,
    pub title: String,
    pub stage: String,
    pub progress: f64,
    /// Shown as it is: what a game's own tool prints, a label from its manifest, an error.
    /// Empty when `key` is set.
    pub message: String,
    /// Mango's own words, worded by the interface in the player's language: a `progress.*` key
    /// of its dictionary, and the `values` it names (`{dir}`, `{version}`...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub values: serde_json::Map<String, serde_json::Value>,
    pub log_line: Option<String>,
    pub done: bool,
    pub error: Option<String>,
    /// The end of an operation that leaves the player something to do: a dump to find, an engine
    /// still to install. Shown apart from a success.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warning: bool,
}

/// One cover found by the automatic search, sent as soon as it is saved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtworkUpdatedEvent {
    pub game_id: String,
    pub cover_path: String,
    pub icon_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameStatusEvent {
    pub game_id: String,
    pub running: bool,
    pub playtime_seconds: u64,
    pub last_played: Option<String>,
    /// Why the game ended as soon as it started, as a coded error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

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
    /// folders and puts it there. SNES recomps take one dump of their game and no other.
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
    /// "snesrecomp" for the launcher RetroPortingToolKit's SNES recomps share, "dkc", "sdl2"...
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamGridGame {
    pub id: u64,
    pub name: String,
    pub release_date: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamGridAsset {
    pub id: u64,
    pub url: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
    pub style: Option<String>,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddManualGameRequest {
    pub name: String,
    pub platform: String,
    pub install_dir: String,
    pub exe_path: String,
    pub launch_args: Vec<String>,
    pub repo: Option<String>,
    pub ini_path: Option<String>,
    pub accent_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredFolder {
    pub path: String,
    pub game_count: usize,
    pub sample_games: Vec<String>,
    pub already_added: bool,
    /// The consoles of its recomps: the first launch shows them.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// A folder that holds dumps, and what is in it, subfolders included.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DumpFolder {
    pub path: String,
    pub n64_roms: usize,
    /// SNES ROMs, zipped or not.
    #[serde(default)]
    pub snes_roms: usize,
    /// GameCube discs, in any format.
    #[serde(default)]
    pub gamecube: usize,
    /// Wii discs, in any format (ISO, WBFS, RVZ, WIA, GCZ, CISO).
    #[serde(default)]
    pub wii: usize,
    /// Wii U games Mango can read: `.wua` archives and extracted games.
    #[serde(default)]
    pub wiiu: usize,
    /// Wii U disc images, which take keys Mango never has.
    #[serde(default)]
    pub wiiu_locked: usize,
    /// `.nup` packages.
    pub nup: usize,
    /// XCI and NSP files, compressed or not.
    pub packages: usize,
    pub iso: usize,
    /// Extracted Switch games: folders holding exefs and romfs.
    pub extracted: usize,
    /// Holds a prod.keys.
    pub keys: bool,
}

/// A disk games can be installed on, as the first launch shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallDrive {
    /// "F:"
    pub letter: String,
    /// The name of the disk, when it has one.
    pub label: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
    /// Where games would go on this disk.
    pub folder: String,
    /// The one to offer first.
    pub suggested: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DllInfo {
    pub name: String,
    pub present: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameRuntimeStatus {
    pub game_id: String,
    pub game_name: String,
    pub platform: String,
    pub target_dir: String,
    pub target_dir_exists: bool,
    pub supports_dlss: bool,
    pub supports_dlss_fg: bool,
    pub supports_fsr4: bool,
    pub dlss: DllInfo,
    pub dlss_fg: DllInfo,
    pub fsr4: DllInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeVaultStatus {
    pub vault_dir: String,
    pub dlss: DllInfo,
    pub dlss_fg: DllInfo,
    pub fsr4_loader: DllInfo,
    pub fsr4_upscaler: DllInfo,
    pub fsr4_fg: DllInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeOverview {
    pub vault: RuntimeVaultStatus,
    pub games: Vec<GameRuntimeStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeDeployResult {
    pub deployed_games: usize,
    pub copied_files: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    pub driver_version: String,
    pub vram_mb: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemDiagnostics {
    pub mango_version: String,
    pub portable_mode: bool,
    pub data_dir: String,
    pub os_info: String,
    pub cpu_threads: usize,
    pub vulkan_present: bool,
    pub vcredist_present: bool,
    pub gpus: Vec<GpuInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogFileInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_iso: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLine {
    pub line_no: usize,
    /// "error" | "warn" | "info"
    pub level: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameLogsResponse {
    pub files: Vec<LogFileInfo>,
    pub selected_path: Option<String>,
    pub lines: Vec<LogLine>,
    pub error_count: usize,
    pub warn_count: usize,
    pub total_lines: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub enabled: bool,
    pub priority: usize,
    pub size_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModListResponse {
    pub mods_dir: Option<String>,
    pub uses_ini_order: bool,
    pub mods: Vec<ModItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveBackupInfo {
    pub id: String,
    pub filename: String,
    pub path: String,
    pub label: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub auto_created: bool,
}

fn default_global() -> String {
    "global".to_string()
}

fn default_str(s: &str) -> String {
    s.to_string()
}

/// Complete settings for Lichii (Switch 2 emulator), mapped 1:1 to `qt-config.ini` & NX2 switches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LichiiSettings {
    /// "global" | "borderless" | "exclusive"
    pub fullscreen_mode: String,
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "0.5x" | "0.75x" | "1x" | "1.25x" | "1.5x" | "2x" | "3x" | "4x"
    pub resolution_setup: String,
    /// "global" | "16:9" | "4:3" | "21:9" | "16:10" | "stretch"
    pub aspect_ratio: String,
    /// "fsr3" | "fsr" | "scaleforce" | "bilinear" | "bicubic" | "lanczos" | "nearest" | "sgsr"
    pub scaling_filter: String,
    /// 0..=100 (UI sharpness percentage; converted to `200 - 2 * pct` for `fsr_sharpening_slider`)
    pub fsr_sharpness: u8,
    /// "none" | "fxaa" | "smaa"
    pub anti_aliasing: String,
    /// "global" | "off" | "mailbox" | "fifo" | "fifo_relaxed"
    pub vsync: String,
    /// 0 = auto/follow global, else 1..=480
    pub fps_limit: u32,
    /// Switch 2 virtual display refresh rate: 30..=240
    pub nx2_frame_rate_limit: u16,
    /// "global" | "off" | "on" | "auto"
    pub hdr_mode: String,
    /// "hdr10" | "scrgb"
    pub hdr_swapchain: String,
    /// "global" | "fsr3" | "nvidia_dlss" | "amd_fsr4" | "game_dlss"
    pub upscaler: String,
    /// "global" | "auto" | "native" | "quality" | "balanced" | "performance" | "ultra_performance"
    pub nvidia_dlss_quality: String,
    /// "global" | "m" | "default" | "e" | "f" | "j" | "k" | "l"
    pub nvidia_dlss_preset: String,
    /// "global" | "off" | "on"
    pub frame_gen: String,
    /// "flyhigh" | "dlss_g" | "optical_flow" | "lsfg"
    pub frame_gen_type: String,
    /// 2..=4
    pub frame_gen_multiplier: u8,
    pub frame_gen_flyhigh_protect_hud: bool,
    pub frame_gen_flyhigh_precise_motion: bool,
    pub frame_gen_flyhigh_gpu_priority: bool,
    /// "global" | "off" | "on"
    pub perf_overlay: String,
    /// "low" | "high"
    pub gpu_accuracy: String,
    /// "default" | "unsafe" | "safe"
    pub dma_accuracy: String,
    /// "global" | "auto" | "default" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "gpu" | "cpu" | "cpu_async"
    pub accelerate_astc: String,
    /// "bc3" | "bc1" | "uncompressed"
    pub astc_recompression: String,
    /// "conservative" | "aggressive"
    pub vram_usage_mode: String,
    /// "gpu" | "cpu" | "off"
    pub nvdec_emulation: String,
    /// "auto" | "30" | "60" | "90" | "120"
    pub frame_pacing_mode: String,
    pub use_disk_shader_cache: bool,
    pub use_asynchronous_shaders: bool,
    pub async_presentation: bool,
    pub use_reactive_flushing: bool,
    pub render_thread: bool,
    /// "off" | "ask" | "always"
    pub precache_shaders: String,
    /// "bounded" | "wait" | "skip"
    pub native_async_draws: String,
    /// "auto" | "native" | "compute"
    pub mesh_shaders: String,
    /// "disabled" | "eds1" | "eds2" | "eds3"
    pub dyna_state: String,
    pub force_max_clock: bool,
    /// NX2 switches (env): "2" | "1" | "0"
    pub nx2_split: String,
    pub nx2_fence_batch: bool,
    /// "auto" | "0" | "1"
    pub nx2_frames_ahead: String,
    /// System / CPU / Audio / Controls
    pub docked_mode: bool,
    /// "global" | "en-US" | "fr" | "de" | "it" | "es" | "ja" | "en-GB" | "ko" | "zh"
    pub language: String,
    /// "usa" | "europe" | "japan" | "australia"
    pub region: String,
    /// "auto" | "accurate" | "unsafe" | "paranoid"
    pub cpu_accuracy: String,
    /// "normal" | "boost" | "overclock"
    pub cpu_clock: String,
    /// "normal" | "boost" | "overclock"
    pub gpu_clock: String,
    /// "4gb" | "6gb" | "8gb" | "10gb" | "12gb"
    pub memory_layout: String,
    pub use_speed_limit: bool,
    pub speed_limit: u16,
    /// "auto" | "cubeb" | "sdl3" | "null"
    pub audio_engine: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_mode: String,
    pub volume: u8,
    pub vibration_enabled: bool,
    pub motion_enabled: bool,
    /// Optional user-selected Lichii executable overriding Mango's managed build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for LichiiSettings {
    fn default() -> Self {
        Self {
            fullscreen_mode: default_global(),
            fullscreen: default_global(),
            resolution_setup: default_global(),
            aspect_ratio: default_global(),
            scaling_filter: default_str("fsr3"),
            fsr_sharpness: 88,
            anti_aliasing: default_str("fxaa"),
            vsync: default_global(),
            fps_limit: 0,
            nx2_frame_rate_limit: 60,
            hdr_mode: default_global(),
            hdr_swapchain: default_str("hdr10"),
            upscaler: default_global(),
            nvidia_dlss_quality: default_global(),
            nvidia_dlss_preset: default_global(),
            frame_gen: default_global(),
            frame_gen_type: default_str("flyhigh"),
            frame_gen_multiplier: 2,
            frame_gen_flyhigh_protect_hud: true,
            frame_gen_flyhigh_precise_motion: false,
            frame_gen_flyhigh_gpu_priority: false,
            perf_overlay: default_global(),
            gpu_accuracy: default_str("low"),
            dma_accuracy: default_str("default"),
            max_anisotropy: default_global(),
            accelerate_astc: default_str("gpu"),
            astc_recompression: default_str("bc3"),
            vram_usage_mode: default_str("conservative"),
            nvdec_emulation: default_str("gpu"),
            frame_pacing_mode: default_str("auto"),
            use_disk_shader_cache: true,
            use_asynchronous_shaders: true,
            async_presentation: true,
            use_reactive_flushing: true,
            render_thread: true,
            precache_shaders: default_str("off"),
            native_async_draws: default_str("bounded"),
            mesh_shaders: default_str("auto"),
            dyna_state: default_str("eds2"),
            force_max_clock: false,
            nx2_split: default_str("2"),
            nx2_fence_batch: true,
            nx2_frames_ahead: default_str("auto"),
            docked_mode: true,
            language: default_global(),
            region: default_str("europe"),
            cpu_accuracy: default_str("auto"),
            cpu_clock: default_str("normal"),
            gpu_clock: default_str("boost"),
            memory_layout: default_str("4gb"),
            use_speed_limit: true,
            speed_limit: 100,
            audio_engine: default_str("auto"),
            audio_mode: default_global(),
            volume: 100,
            vibration_enabled: true,
            motion_enabled: true,
            custom_exe: None,
            dlss5: false,
        }
    }
}

/// Complete settings for Eden (Switch 1 emulator), mapped 1:1 to Eden v0.2.1 `qt-config.ini`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EdenSettings {
    /// "vulkan" | "opengl"
    pub backend: String,
    /// "global" | "borderless" | "exclusive"
    pub fullscreen_mode: String,
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "0.5x" | "0.75x" | "1x" | "1.25x" | "1.5x" | "2x" | "3x" | "4x"
    pub resolution_setup: String,
    /// "global" | "16:9" | "4:3" | "21:9" | "16:10" | "stretch"
    pub aspect_ratio: String,
    /// "fsr" | "scaleforce" | "bilinear" | "bicubic" | "lanczos" | "nearest" | "area"
    pub scaling_filter: String,
    /// 0..=100 (UI sharpness percentage; converted to `200 - 2 * pct`)
    pub fsr_sharpness: u8,
    /// "none" | "fxaa" | "smaa"
    pub anti_aliasing: String,
    /// "global" | "off" | "mailbox" | "fifo" | "fifo_relaxed"
    pub vsync: String,
    /// "low" | "medium" | "high"
    pub gpu_accuracy: String,
    /// "default" | "unsafe" | "safe"
    pub dma_accuracy: String,
    /// "global" | "auto" | "default" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "gpu" | "cpu" | "cpu_async"
    pub accelerate_astc: String,
    /// "uncompressed" | "bc1" | "bc3"
    pub astc_recompression: String,
    /// "conservative" | "aggressive"
    pub vram_usage_mode: String,
    /// "gpu" | "cpu" | "off"
    pub nvdec_emulation: String,
    /// "auto" | "30" | "60" | "90" | "120"
    pub frame_pacing_mode: String,
    pub use_disk_shader_cache: bool,
    pub use_asynchronous_shaders: bool,
    pub async_presentation: bool,
    pub use_reactive_flushing: bool,
    /// "disabled" | "eds1" | "eds2" | "eds3"
    pub dyna_state: String,
    pub force_max_clock: bool,
    /// "normal" | "medium" | "high" (`[Renderer] fast_gpu_time`)
    pub gpu_overclock: String,
    /// System / CPU / Audio / Controls
    pub docked_mode: bool,
    /// "global" | "en-US" | "fr" | "de" | "it" | "es" | "ja" | "en-GB" | "ko" | "zh"
    pub language: String,
    /// "usa" | "europe" | "japan" | "australia"
    pub region: String,
    /// "auto" | "accurate" | "unsafe" | "paranoid"
    pub cpu_accuracy: String,
    /// "off" | "boost" | "fast" (`[Cpu] fast_cpu_time`)
    pub cpu_clock: String,
    /// "4gb" | "6gb" | "8gb" | "10gb" | "12gb"
    pub memory_layout: String,
    pub use_speed_limit: bool,
    pub speed_limit: u16,
    /// "auto" | "cubeb" | "sdl2" | "null"
    pub audio_engine: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_mode: String,
    pub volume: u8,
    pub vibration_enabled: bool,
    pub motion_enabled: bool,
    /// Optional user-selected Eden executable overriding Mango's managed build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for EdenSettings {
    fn default() -> Self {
        Self {
            backend: default_str("vulkan"),
            fullscreen_mode: default_global(),
            fullscreen: default_global(),
            resolution_setup: default_global(),
            aspect_ratio: default_global(),
            scaling_filter: default_str("fsr"),
            fsr_sharpness: 88,
            anti_aliasing: default_str("none"),
            vsync: default_global(),
            gpu_accuracy: default_str("medium"),
            dma_accuracy: default_str("default"),
            max_anisotropy: default_global(),
            accelerate_astc: default_str("gpu"),
            astc_recompression: default_str("uncompressed"),
            vram_usage_mode: default_str("conservative"),
            nvdec_emulation: default_str("gpu"),
            frame_pacing_mode: default_str("auto"),
            use_disk_shader_cache: true,
            use_asynchronous_shaders: false,
            async_presentation: false,
            use_reactive_flushing: true,
            dyna_state: default_str("eds2"),
            force_max_clock: false,
            gpu_overclock: default_str("medium"),
            docked_mode: true,
            language: default_global(),
            region: default_str("europe"),
            cpu_accuracy: default_str("auto"),
            cpu_clock: default_str("off"),
            memory_layout: default_str("4gb"),
            use_speed_limit: true,
            speed_limit: 100,
            audio_engine: default_str("auto"),
            audio_mode: default_global(),
            volume: 100,
            vibration_enabled: true,
            motion_enabled: true,
            custom_exe: None,
            dlss5: false,
        }
    }
}

/// Complete settings for Cemu 2.6 (Wii U emulator), mapped 1:1 to `portable/settings.xml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CemuSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "vulkan" | "opengl"
    pub graphics_api: String,
    /// "global" | "off" | "double" | "triple" | "match"
    pub vsync: String,
    /// "bilinear" | "bicubic" | "hermite" | "nearest"
    pub upscale_filter: String,
    /// "bilinear" | "bicubic" | "hermite" | "nearest"
    pub downscale_filter: String,
    /// "keep_aspect" | "stretch"
    pub fullscreen_scaling: String,
    pub async_compile: bool,
    pub accurate_barriers: bool,
    pub gx2_drawdone_sync: bool,
    /// "global" | "off" | "top_left" | "top_right" | "bottom_left" | "bottom_right"
    pub fps_overlay: String,
    /// "directsound" | "xaudio2" | "cubeb"
    pub audio_api: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_channels: String,
    pub volume: u8,
    /// "global" | "en" | "fr" | "de" | "it" | "es" | "ja" | "nl" | "pt" | "ru" | "zh" | "ko"
    pub console_language: String,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for CemuSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            graphics_api: default_str("vulkan"),
            vsync: default_global(),
            upscale_filter: default_str("bilinear"),
            downscale_filter: default_str("bilinear"),
            fullscreen_scaling: default_str("keep_aspect"),
            async_compile: true,
            accurate_barriers: true,
            gx2_drawdone_sync: true,
            fps_overlay: default_global(),
            audio_api: default_str("directsound"),
            audio_channels: default_global(),
            volume: 100,
            console_language: default_global(),
            dlss5: false,
        }
    }
}

/// Complete settings for Dolphin 2609b (GameCube emulator), mapped 1:1 to `Dolphin.ini`, `GFX.ini`, `Qt.ini`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DolphinSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "vulkan" | "d3d12" | "d3d11" | "opengl"
    pub backend: String,
    /// "global" | "auto" | "1x" | "2x" | "3x" | "4x" | "5x" | "6x"
    pub internal_resolution: String,
    /// "1x" | "2x" | "4x" | "8x"
    pub msaa: String,
    pub ssaa: bool,
    /// "global" | "1x" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    /// "global" | "auto" | "16:9" | "4:3" | "stretch"
    pub aspect_ratio: String,
    /// "global" | "on" | "off"
    pub widescreen_hack: String,
    /// "hybrid" | "sync" | "uber" | "skip"
    pub shader_compilation_mode: String,
    pub wait_for_shaders: bool,
    /// "global" | "on" | "off"
    pub show_fps: String,
    pub hires_textures: bool,
    pub force_true_color: bool,
    pub dual_core: bool,
    pub fast_disc_speed: bool,
    pub enable_cheats: bool,
    pub overclock_enable: bool,
    /// 50..=400 (%)
    pub overclock_percent: u16,
    pub audio_stretch: bool,
    pub volume: u8,
    /// "global" | "en" | "de" | "fr" | "es" | "it" | "nl"
    pub console_language: String,
    /// Wii controller layout: "classic" | "nunchuk" | "sideways"
    pub wiimote_profile: String,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for DolphinSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            backend: default_str("vulkan"),
            internal_resolution: default_global(),
            msaa: default_str("1x"),
            ssaa: false,
            max_anisotropy: default_global(),
            vsync: default_global(),
            aspect_ratio: default_global(),
            widescreen_hack: default_global(),
            shader_compilation_mode: default_str("hybrid"),
            wait_for_shaders: false,
            show_fps: default_global(),
            hires_textures: false,
            force_true_color: true,
            dual_core: true,
            fast_disc_speed: false,
            enable_cheats: false,
            overclock_enable: false,
            overclock_percent: 100,
            audio_stretch: false,
            volume: 100,
            console_language: default_global(),
            wiimote_profile: default_str("nunchuk"),
            dlss5: false,
        }
    }
}

/// Complete settings for gopher64 1.2.4 (N64 emulator), mapped 1:1 to `portable_data/config/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Gopher64Settings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "1x" | "2x" | "4x" | "8x"
    pub upscale: String,
    /// "global" | "on" | "off"
    pub widescreen: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    pub ssaa: bool,
    pub integer_scaling: bool,
    pub crt: bool,
    pub overclock: bool,
    pub disable_expansion_pak: bool,
    pub rewind: bool,
    /// 0..=30 (%)
    pub deadzone: u8,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for Gopher64Settings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            upscale: default_global(),
            widescreen: default_global(),
            vsync: default_global(),
            ssaa: false,
            integer_scaling: false,
            crt: false,
            overclock: false,
            disable_expansion_pak: false,
            rewind: false,
            deadzone: 5,
            dlss5: false,
        }
    }
}

/// Complete settings for ares v148 (SNES emulator), mapped 1:1 to `settings.bml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AresSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "OpenGL 3.2" | "Direct3D 9.0" | "GDI"
    pub video_driver: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    /// "Scale" | "Center" | "Stretch"
    pub output: String,
    /// "Standard" | "Pixel" | "None"
    pub aspect_correction: String,
    pub color_emulation: bool,
    pub interframe_blending: bool,
    pub overscan: bool,
    pub color_bleed: bool,
    pub deep_black_boost: bool,
    pub pixel_accuracy: bool,
    /// 50..=100 (maps to 0.5..=1.0)
    pub luminance: u8,
    /// 0..=200 (maps to 0.0..=2.0)
    pub saturation: u8,
    /// 100..=200 (maps to 1.0..=2.0)
    pub gamma: u8,
    pub run_ahead: bool,
    pub rewind: bool,
    /// "WASAPI" | "XAudio2" | "DirectSound 7.0"
    pub audio_driver: String,
    /// 0..=200 (maps to 0.0..=2.0)
    pub audio_volume: u8,
    /// 0..=100 (ms)
    pub audio_latency: u8,
    /// "NTSC-U" | "NTSC-J" | "PAL"
    pub region_prefer: String,
}

impl Default for AresSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            video_driver: default_str("OpenGL 3.2"),
            vsync: default_global(),
            output: default_str("Scale"),
            aspect_correction: default_str("Standard"),
            color_emulation: true,
            interframe_blending: true,
            overscan: true,
            color_bleed: false,
            deep_black_boost: false,
            pixel_accuracy: false,
            luminance: 100,
            saturation: 100,
            gamma: 100,
            run_ahead: false,
            rewind: false,
            audio_driver: default_str("WASAPI"),
            audio_volume: 100,
            audio_latency: 0,
            region_prefer: default_str("NTSC-U"),
        }
    }
}

/// All per-emulator settings stored in `config.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EmulatorSettingsConfig {
    pub lichii: LichiiSettings,
    pub eden: EdenSettings,
    pub cemu: CemuSettings,
    pub dolphin: DolphinSettings,
    pub gopher64: Gopher64Settings,
    pub ares: AresSettings,
}

/// Live status of an emulator engine, shown in Settings -> Emulators.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorStatus {
    pub console: String,
    pub engine_id: String,
    pub engine_name: String,
    pub version: String,
    pub installed: bool,
    pub has_keys: Option<bool>,
    pub has_firmware: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    pub config_path: String,
}

/// Result of checking Lichii's public GitHub releases for a newer build.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LichiiReleaseInfo {
    pub current: String,
    pub latest: String,
    pub has_update: bool,
    pub release_url: String,
    pub asset_name: Option<String>,
    pub download_url: Option<String>,
}

/// Linux / Steam Deck runtime environment summary (Proton tools + Gamescope detection).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinuxEnvironment {
    pub in_gamescope: bool,
    pub is_steam_deck: bool,
    pub protons: Vec<crate::launcher::proton::ProtonRuntime>,
}

/// Result of registering or updating Mango as a non-Steam shortcut in Steam.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SteamShortcutResult {
    pub updated_profiles: usize,
    pub app_id: u32,
    pub steam_root: String,
}

/// Disk footprint breakdown for one library entry (game/ROM, saves, mods, and shader cache).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameStorageInfo {
    pub game_bytes: u64,
    pub saves_bytes: u64,
    pub mods_bytes: u64,
    pub shader_cache_bytes: u64,
    pub shader_cache_paths: Vec<String>,
}

/// One Cemu Graphic Pack matching a Wii U title's ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CemuGraphicPack {
    pub filename: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub enabled: bool,
}

/// All Cemu Graphic Packs available for one Wii U title.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CemuGraphicPacksResponse {
    pub packs_dir: String,
    pub packs: Vec<CemuGraphicPack>,
}

/// A Switch 1 / Switch 2 Update or DLC dump whose base game was not found in dump folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrphanSwitchAddon {
    pub platform: String,
    pub kind: String,
    pub file_name: String,
    pub path: String,
    pub base_title_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_title: Option<String>,
}

/// One locally recorded play session (100% local in `sessions.json`, no paths stored).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaySession {
    pub game_id: String,
    pub game_name: String,
    pub platform: String,
    pub started_at: String,
    pub ended_at: String,
    pub duration_seconds: u64,
}

/// Diagnostic result of probing Steam Proton readiness for a Windows-only recomp on Linux.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtonTestResult {
    pub ok: bool,
    pub is_windows_pe: bool,
    pub runtime_name: Option<String>,
    pub runtime_path: Option<String>,
    pub prefix_dir: String,
    pub detail: String,
}

/// Optional one-shot launch overrides for a single game session (never modifies saved config).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LaunchSessionOptions {
    #[serde(default)]
    pub project_screen: bool,
    #[serde(default)]
    pub switch_docked: Option<bool>,
    #[serde(default)]
    pub disc_index: Option<usize>,
    #[serde(default)]
    pub disable_mods: bool,
    #[serde(default)]
    pub mangohud: Option<bool>,
}

/// Enabled/disabled state of Switch Update & DLC addons in the Switch emulator's `qt-config.ini`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchAddonState {
    pub update_enabled: bool,
    pub dlc_enabled: bool,
}

/// Integrity verification summary for an emulated game dump.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpVerifyResult {
    pub ok: bool,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub format: String,
    pub detail: String,
}

/// Presence and metadata of one component inside Mango's DLSS 5 vault.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Dlss5ComponentStatus {
    pub present: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// For NVIDIA NGX DLLs: `Some(true)` = valid NVIDIA Authenticode signature,
    /// `Some(false)` = unsigned / community-patched (e.g. RTX 20/30/40 modified `nvngx_dlssnr.dll`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nvidia_signed: Option<bool>,
    #[serde(default)]
    pub file_count: usize,
}

/// Overview of Mango's community DLSS 5 pack for Vulkan emulators (Windows-only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Dlss5Status {
    pub supported: bool,
    pub ready: bool,
    #[serde(default)]
    pub has_vault_files: bool,
    pub vault_dir: String,
    pub reshade: Dlss5ComponentStatus,
    pub dfc: Dlss5ComponentStatus,
    pub feeder: Dlss5ComponentStatus,
    pub shaders: Dlss5ComponentStatus,
    pub ngx_dlss: Dlss5ComponentStatus,
    pub ngx_dlssnr: Dlss5ComponentStatus,
    pub ngx_dlssd: Dlss5ComponentStatus,
    pub ngx_dlssg: Dlss5ComponentStatus,
    pub missing_components: Vec<String>,
}

/// Summary returned after importing local files or downloading open-source DLSS 5 components.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dlss5ImportResult {
    pub imported_files: Vec<String>,
    pub status: Dlss5Status,
}
