use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

mod catalog;
mod emulator_settings;
pub use self::catalog::{CatalogItem, RomWanted, DiscWanted, CatalogResponse, CatalogItemStatus};
pub use self::emulator_settings::{
    ares_names, LichiiSettings, EdenSettings, CemuSettings, DolphinSettings, Gopher64Settings, AresSettings,
    EmulatorSettingsConfig, EmulatorStatus,
};
#[allow(unused_imports)]
use self::catalog::*;
#[allow(unused_imports)]
use self::emulator_settings::*;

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

impl GlobalGraphicsConfig {
    /// What a new player starts with: every game on the whole screen, without the exclusive mode that keeps
    /// Mango's overlay and the desktop away. The rest is left to each game, as `default()` leaves all of it.
    pub fn starting() -> Self {
        Self { display_mode: "borderless".into(), ..Self::default() }
    }
}

fn starting_graphics() -> GlobalGraphicsConfig {
    GlobalGraphicsConfig::starting()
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
    pub errors: Vec<GraphicsFailure>,
}

/// A game, or an emulator, whose settings could not be written, and why.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsFailure {
    pub name: String,
    pub error: String,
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
    /// Settings saved before Mango had graphics settings start as a new player's do
    #[serde(default = "starting_graphics")]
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
    /// What a release of Mango changed once in the settings an older one saved, never again after:
    /// `lichii-precache` (0.8.2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<String>,
    /// The settings of a later Mango, kept as they are for when the player goes back to it.
    #[serde(flatten)]
    pub later: serde_json::Map<String, serde_json::Value>,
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
    /// The settings file that holds it, when the manifest names another than the game's main one (`in`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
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
    /// The engine of Mango's that reads what it is needed for without it, when installed: `dolphin`, for
    /// the Wii's common key, which Mango never gives (Dolphin lays out an encrypted image with its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spared_by: Option<String>,
    /// The codes of the discs its builder takes (`check.ids`): "SB4E01", the American Super Mario Galaxy 2.
    /// A disc of another game, or of another region, is refused before anything is laid out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disc_ids: Vec<String>,
    /// Its builder keeps what it needs of it (`keeps_copy`), and has it now: not asked for, nor given, again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub copy_kept: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrepareOptionSpec {
    pub id: String,
    pub label: String,
    pub note: Option<String>,
    pub args: Vec<String>,
    /// What the program is told when the option is left unchecked (a manifest's `off`): `--no-dlss`,
    /// for one that would take the option by itself, and refuses `--dlss` and `--no-dlss` together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off_args: Vec<String>,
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

/// A kind of recomp only a later Mango knows passes for one with a manifest: the next scan says which it is.
fn kind_of_game<'de, D: serde::Deserializer<'de>>(read: D) -> Result<AdapterKind, D::Error> {
    let kind = String::deserialize(read)?;
    Ok(serde_json::from_value(kind.into()).unwrap_or(AdapterKind::RecompManifest))
}

fn own_settings<'de, D: serde::Deserializer<'de>>(read: D) -> Result<Option<serde_json::Value>, D::Error> {
    Ok(Option::deserialize(read)?.map(emulator_settings::ares_names))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameEntry {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(deserialize_with = "kind_of_game")]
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
    /// Its files say it is built, though Mango asks to prepare it (a build cut short, another launcher's): the player
    /// may play it as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looks_built: bool,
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
    #[serde(default, deserialize_with = "own_settings", skip_serializing_if = "Option::is_none")]
    pub emulator_overrides: Option<serde_json::Value>,
    /// The ids it had before, made from a folder it has left or from what its ROM told then: its groups,
    /// its sessions and its shortcuts know it by them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_ids: Vec<String>,
}

impl GameEntry {
    /// The game has the id `to` from now on. The copies of its saves and what is known of its builds follow.
    pub fn takes_id(&mut self, to: &str) {
        if self.id == to {
            return;
        }
        let from = std::mem::replace(&mut self.id, to.to_string());
        self.knew_as(&from);
    }

    /// `from` was this game too, under an id that goes.
    pub fn knew_as(&mut self, from: &str) {
        crate::backups::adopt(from, &self.id);
        crate::updater::adopt_history(from, &self.id);
        self.former_ids.retain(|id| id != from && *id != self.id);
        self.former_ids.push(from.to_string());
    }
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
    /// Seconds a build has left, when something tells it: the builder itself, the time it took
    /// last time, or its pace so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_left: Option<u64>,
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
    /// Said as it starts, as a coded message: DLSS 5 not applied, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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
    /// NES ROMs, zipped or not.
    #[serde(default)]
    pub nes_roms: usize,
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
    /// A build the player brought that NVIDIA or AMD did not sign (in the runtimes vault)
    #[serde(default)]
    pub modified: bool,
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
    /// The graphics card DLSS 5 would run on, when it is an NVIDIA RTX
    #[serde(default)]
    pub gpu: Option<String>,
    /// Windows said which cards there are: without its answer, nothing is said of them
    #[serde(default)]
    pub gpu_known: bool,
    /// An RTX 50: NVIDIA's own neural rendering DLL runs on those alone
    #[serde(default)]
    pub gpu_rtx50: bool,
    /// The `nvngx_dlssnr.dll` games get fits this card (on an RTX 20, 30 or 40, a community one)
    #[serde(default)]
    pub dlssnr_fits: bool,
    /// Its version is one Deep Fried Chicken says it works with
    #[serde(default)]
    pub dlssnr_known: bool,
    /// A feeder is needed: only beside a Deep Fried Chicken from before 7.0
    #[serde(default)]
    pub feeder_needed: bool,
    /// Deep Fried Chicken's files not as released, or not brought, by its own manifest
    #[serde(default)]
    pub dfc_altered: Vec<String>,
    #[serde(default)]
    pub dfc_missing: Vec<String>,
    /// The other add-ons the player brought
    #[serde(default)]
    pub addons: Vec<Dlss5AddonStatus>,
    /// How strongly it changes the picture: `light`, `normal`, `strong`, or `custom` when set in game or not the same
    /// in every emulator
    #[serde(default)]
    pub level: Option<String>,
}

/// An add-on the player brought besides Deep Fried Chicken, and whether it is switched on.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Dlss5AddonStatus {
    pub id: String,
    /// `feeder`, `neural` or `other`
    pub kind: String,
    pub bits: u8,
    pub enabled: bool,
}

/// Summary returned after importing local files or downloading open-source DLSS 5 components.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dlss5ImportResult {
    pub imported_files: Vec<String>,
    /// What could not be opened, as codes the window says (an archive under a password, a `.rar` without 7-Zip)
    #[serde(default)]
    pub notes: Vec<String>,
    pub status: Dlss5Status,
}
