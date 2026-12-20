export type AdapterKind =
  | "totk_recomp"
  | "dkb_recomp"
  | "longshot"
  | "mkw_recomp"
  | "odyssey_recomp"
  | "las_recomp"
  | "recomp_manifest"
  | "manual"
  /** An N64 ROM from the dump folders, played through the emulator (`GameEntry.rom`). */
  | "emulated";

/** The ROM behind an emulated game. */
export interface RomRef {
  path: string;
  /** What its console calls the game: "NSMP" on an N64 cartridge, "GZ2P01" on a GameCube disc. */
  game_code: string;
  sha256?: string | null;
  /** The further discs of a game in several. */
  discs?: string[];
  /** Grouped Switch update packages found alongside this base game. */
  updates?: string[];
  /** Grouped Switch DLC packages found alongside this base game. */
  dlcs?: string[];
  /** Highest patch/update version detected (e.g. "v131072"). */
  patch_version?: string | null;
}

export interface GlobalGraphicsConfig {
  display_mode: string;
  resolution: string;
  aspect_ratio: string;
  fps_limit: string;
  vsync: string;
  upscaler: string;
  upscaler_quality: string;
  dlss_preset: string;
  frame_gen: string;
  hdr: string;
  low_latency: string;
  perf_overlay: string;
  aniso: string;
  game_language: string;
  button_prompts: string;
  audio_channels: string;
}

export interface GameGraphicsPreview {
  game_id: string;
  game_name: string;
  platform: string;
  has_ini: boolean;
  ini_exists: boolean;
  use_global_graphics: boolean;
  overrides: [string, string][];
}

export interface ApplyGraphicsResult {
  applied_games: number;
  skipped_games: number;
  /** The games, and the emulators, whose settings could not be written, and why. */
  errors: { name: string; error: string }[];
}

export interface GameCollection {
  id: string;
  name: string;
  color: string;
  game_ids: string[];
}

export interface CustomGraphicsPreset {
  id: string;
  name: string;
  graphics: GlobalGraphicsConfig;
}

export interface SaveSyncStatus {
  configured: boolean;
  remote_exists: boolean;
  remote_updated_at?: string | null;
  remote_size_bytes: number;
  local_updated_at?: string | null;
  remote_newer: boolean;
  local_newer: boolean;
}

export interface ScreenshotItem {
  path: string;
  file_name: string;
  source: string;
  platform?: string | null;
  game_id?: string | null;
  game_name?: string | null;
  modified_at?: string | null;
  modified_unix: number;
  size_bytes: number;
}

export interface ProfileExportResult {
  path: string;
  collections_count: number;
  presets_count: number;
  games_count: number;
  artworks_count: number;
  /** Pictures there was no room for. */
  artworks_left: number;
  size_bytes: number;
}

export interface ProfileImportResult {
  config: MangoConfig;
  library: GameEntry[];
  collections_count: number;
  presets_count: number;
  matched_games: number;
  artworks_count: number;
  /** Nothing of the profile had to be left out, unreadable. */
  whole: boolean;
}

export type CompletionStatus = "backlog" | "playing" | "completed" | "mastered";

export interface MangoConfig {
  scan_dirs: string[];
  default_install_dir: string;
  theme: "dark" | "light" | string;
  sounds_enabled: boolean;
  controller_layout: "auto" | "nintendo" | "xbox" | string;
  /** Button glyphs shown in UI hints: `"auto"` | `"nintendo"` | `"xbox"` | `"playstation"`. */
  controller_glyphs?: "auto" | "nintendo" | "xbox" | "playstation" | string;
  steamgriddb_api_key: string;
  minimize_on_launch: boolean;
  view_mode: "carousel" | "grid" | string;
  /** Library sort order: `"default"` | `"recent"` | `"playtime"` | `"title"`. */
  library_sort?: "default" | "recent" | "playtime" | "title" | string;
  language: "fr" | "en" | string;
  global_graphics: GlobalGraphicsConfig;
  emulator_settings?: EmulatorSettingsConfig;
  catalog_url: string;
  show_unprepared: boolean;
  /** A game starts past its project's own screen, where Mango knows how. */
  direct_play: boolean;
  /** Where the player keeps their dumps, searched (subfolders included) by the prepare wizard. */
  dump_dirs: string[];
  /** Consoles whose recomps Mango shows: the Switches unless the player chose. */
  recomp_consoles: string[] | null;
  /** Consoles whose ROMs, from the dump folders, join the library through Mango's engine. */
  emulated_consoles: string[];
  /** The first launch has been through its setup screens. */
  setup_done: boolean;
  /** A newer Mango is put in place as soon as it is found, and starts at the next launch. */
  mango_auto_update: boolean;
  /** On Linux / Steam Deck: run Windows-only recomps through Steam Proton. */
  use_proton?: boolean;
  /** On Linux / Steam Deck: optional explicit Proton runtime name or path. */
  proton_path?: string | null;
  /** Switch-style custom library collections / groups. */
  collections?: GameCollection[];
  /** Optional shared folder (Syncthing, OneDrive, NAS...) for BYO save sync. */
  save_sync_dir?: string | null;
  /** Automatically push saves to `save_sync_dir` when a game closes. */
  save_sync_auto?: boolean;
  /** User-saved custom global graphics profiles. */
  custom_graphics_presets?: CustomGraphicsPreset[];
  /** Strict offline / airplane mode: blocks all outbound network requests. */
  offline_mode?: boolean;
  /** Per-game Linux / Steam Deck launch options (MangoHud, Gamescope FPS cap). */
  linux_game_options?: Record<string, LinuxGameOptions>;
}

export interface LinuxGameOptions {
  mangohud: boolean;
  gamescope_fps?: number | null;
}

/** A newer Mango, found at start. */
export interface MangoUpdate {
  version: string;
  /** Mango may write beside its exe; where it may not, the release page is opened instead. */
  can_install: boolean;
  /** The new exe is in place, and starts at the next launch. */
  ready: boolean;
}

export interface AutoFetchResult {
  library: GameEntry[];
  updated_count: number;
  failed: string[];
}

export interface SettingChoice {
  label: string;
  set: Record<string, string>;
}

export interface SettingDef {
  id: string;
  label: string;
  group?: string | null;
  help?: string | null;
  choices: SettingChoice[];
  defaults: Record<string, string>;
  /** The settings file that holds it, when it is not the game's main one. */
  file?: string | null;
}

export interface UpdateInfo {
  current_version?: string | null;
  latest_version: string;
  release_name: string;
  published_at: string;
  release_url: string;
  download_url?: string | null;
  asset_name?: string | null;
  has_update: boolean;
  /** True when the project has no stable Windows release, so an alpha/beta one is used. */
  prerelease?: boolean;
}

/** The room left on the disk a game is prepared on, and what its preparation may take, in bytes. */
export interface PrepareRoom {
  needed: number;
  free: number;
  /** The disk as the player knows it: `I:`, or the folder of a Linux one. */
  disk: string;
}

/** A file or folder of the player's that fits one input of the prepare wizard. */
export interface DumpCandidate {
  path: string;
  /** An extracted game (a folder holding exefs and romfs). */
  folder: boolean;
  /** verified, id, file, name, keys (found in the dump folders), emulator (keys of an emulator) or last (the last preparation's). */
  reason: "verified" | "id" | "file" | "name" | "keys" | "emulator" | "last" | string;
  /** The emulator the keys come from. */
  source?: string | null;
  /** Sure enough to fill the input on its own. */
  confident: boolean;
  size: number;
}

export interface PrepareInputSpec {
  id: string;
  label: string;
  role: string;
  optional: boolean;
  accepts_file: boolean;
  accepts_folder: boolean;
  extensions: string[];
  /** The kinds of file that make it needed although it is optional, by the id of the input they are for. */
  needed_for?: Record<string, string[]>;
  /** The engine of Mango's that does without it when installed: `dolphin`, for the Wii's common key. */
  spared_by?: string | null;
}

export interface PrepareOptionSpec {
  id: string;
  label: string;
  note?: string | null;
  args: string[];
  default_checked: boolean;
  gpu?: string | null;
}

/** The files and options of a game's last successful preparation, by their ids. */
export interface PrepareChoice {
  inputs: Record<string, string>;
  options: Record<string, boolean>;
}

export interface GameEntry {
  id: string;
  name: string;
  platform: string;
  adapter: AdapterKind;
  install_dir: string;
  data_dir: string;
  exe_path: string;
  launch_args: string[];
  launch_env: Record<string, string>;
  repo?: string | null;
  installed_version?: string | null;
  installed_release_tag?: string | null;
  installed_release_at?: string | null;
  game_version?: string | null;
  ini_path?: string | null;
  saves_dir?: string | null;
  extra_saves_paths?: string[];
  mods_dir?: string | null;
  logs_dir?: string | null;
  cover_path?: string | null;
  icon_path?: string | null;
  accent_color: string;
  playtime_seconds: number;
  last_played?: string | null;
  settings_schema: SettingDef[];
  prepare_program?: string | null;
  prepare_args: string[];
  prepare_label?: string | null;
  prepare_done: string[];
  prepare_inputs: PrepareInputSpec[];
  prepare_options: PrepareOptionSpec[];
  /** Environment variables the manifest gives its prepare program. */
  prepare_env: Record<string, string>;
  needs_prepare: boolean;
  /** The installed version the last successful preparation was made for. */
  prepared_version?: string | null;
  /** Its files say it is built, though Mango asks to prepare it: it may be played as it is. */
  looks_built?: boolean;
  /** What that preparation was made with: the next release is prepared the same way, by itself. */
  prepare_choice?: PrepareChoice | null;
  manual: boolean;
  hidden: boolean;
  /** Pinned favorite game shown with a gold star badge. */
  favorite?: boolean;
  /** Optional local completion badge (`backlog` | `playing` | `completed` | `mastered`). */
  completion_status?: CompletionStatus | null;
  use_global_graphics: boolean;
  /** Cannot be played right now: its drive is unplugged, or its files are missing. */
  offline: boolean;
  /** With `offline`: the drive is there but files of the game are not. A reinstall repairs it. */
  missing_files: boolean;
  /** For `emulated` games: the ROM to play. */
  rom?: RomRef | null;
  /** Optional per-game emulator setting overrides merged over global emulator settings. */
  emulator_overrides?: Record<string, unknown> | null;
}

/** One cover found by the automatic search, sent as soon as it is saved. */
export interface ArtworkUpdatedEvent {
  game_id: string;
  cover_path: string;
  icon_path: string;
}

export interface ProgressEvent {
  game_id: string;
  title: string;
  stage: string;
  progress: number;
  /** Shown as it is: a game's own tool, a manifest label, an error. Empty with `key`. */
  message: string;
  /** Mango's own words: a `progress.*` key and the values it names (numbers in the player's format). */
  key?: string | null;
  values?: Record<string, string | number>;
  log_line?: string | null;
  done: boolean;
  error?: string | null;
  /** The end of an operation that leaves the player something to do: shown apart from a success. */
  warning?: boolean;
  /** Seconds a build has left, when something tells it: the builder, its last time, its pace. */
  seconds_left?: number | null;
  /** A failure Mango told of itself, whose report it kept: set by the window, never by Mango. */
  reportable?: boolean;
}

export interface GameStatusEvent {
  /** Why the game ended as soon as it started, as a coded error. */
  error?: string;
  /** Said as it starts, as a coded message: DLSS 5 not applied, and why. */
  note?: string;
  game_id: string;
  running: boolean;
  playtime_seconds: number;
  last_played?: string | null;
}

export interface CatalogItem {
  id: string;
  name: string;
  project_name: string;
  platform: string;
  /** French description (may be empty). */
  description: string;
  description_en?: string | null;
  repo: string;
  website?: string | null;
  adapter: AdapterKind;
  default_folder_name: string;
  accent_color: string;
  /** Square cover (https), shown in the catalog. */
  cover_url?: string | null;
  tags: string[];
  tags_en?: string[];
  /** For N64 projects: the two-letter cartridge IDs of the game they recompile ("SM"). */
  n64_ids?: string[];
  /** What starts the game past its project's own screen, for "start the game directly". */
  play_args?: string[];
  /** The player's own ROM the project looks for beside its exe: Mango finds it and puts it there. */
  rom?: { name: string; file: string; crc32: string; sha256?: string; sha1?: string };
  /** The player's own disc the project starts on, found in the dump folders and left there. */
  disc?: { name: string; ids: string[]; formats?: string[]; args?: string[]; env?: Record<string, string> };
  /** Where the project keeps its saves, when its folder says nothing of it. */
  saves?: string[];
  /** How Mango sets the project up beyond its ROM: "snesrecomp", "dkc", "sdl2"... */
  setup?: string;
  /** The program that plays the game, when the one Mango would pick is not it. */
  exe?: string;
  /** The version of its game Mango puts forward, instead of the one `groupCatalog` would choose. */
  recommended?: boolean;
  /** Brought by the catalog the player added, not by Mango's own. */
  added?: boolean;
}

/** The catalog in use: Mango's own list, completed by the player's if they added one. */
export interface CatalogResponse {
  items: CatalogItem[];
  /** Where Mango's list comes from: its repository just now, the copy kept of it, this build. */
  source: "remote" | "cache" | "builtin" | string;
  /** When that list last changed. */
  updated_at?: string | null;
  /** Why the last refresh failed. */
  warning?: string | null;
}

/** Whether a catalog project can still be downloaded, as last checked online. */
export interface CatalogItemStatus {
  state: "ok" | "no_release" | "not_found" | string;
  latest_tag?: string | null;
  published_at?: string | null;
  prerelease: boolean;
  checked_at: string;
}

export interface SteamGridGame {
  id: number;
  name: string;
  release_date?: number | null;
}

export interface SteamGridAsset {
  id: number;
  url: string;
  thumb: string;
  width: number;
  height: number;
  style?: string | null;
  kind: string;
}

export interface AddManualGameRequest {
  name: string;
  platform: string;
  install_dir: string;
  exe_path: string;
  launch_args: string[];
  repo?: string | null;
  ini_path?: string | null;
  accent_color?: string | null;
}

export interface DiscoveredFolder {
  path: string;
  game_count: number;
  sample_games: string[];
  already_added: boolean;
  /** The consoles of its recomps. */
  platforms?: string[];
}

/** A folder that holds dumps, and what is in it, subfolders included. */
export interface DumpFolder {
  path: string;
  n64_roms: number;
  /** SNES ROMs, zipped or not. */
  snes_roms?: number;
  /** NES ROMs, zipped or not. */
  nes_roms?: number;
  /** GameCube discs, in any format. */
  gamecube?: number;
  /** Wii discs, in any format (ISO, WBFS, RVZ, WIA, GCZ, CISO). */
  wii?: number;
  /** Wii U games: `.wua` archives and extracted games. */
  wiiu?: number;
  /** Wii U disc images, which take keys. */
  wiiu_locked?: number;
  nup: number;
  /** XCI and NSP files, compressed or not. */
  packages: number;
  iso: number;
  /** Extracted games (exefs and romfs). */
  extracted: number;
  /** Holds a prod.keys. */
  keys: boolean;
}

/** A disk games can be installed on, as the first launch shows it. */
export interface InstallDrive {
  /** "F:" */
  letter: string;
  label: string;
  free_bytes: number;
  total_bytes: number;
  /** Where games would go on this disk. */
  folder: string;
  /** The one to offer first. */
  suggested: boolean;
}

export interface DllInfo {
  name: string;
  present: boolean;
  path?: string | null;
  version?: string | null;
  size_bytes: number;
  /** A build the player brought that NVIDIA or AMD did not sign (in the runtimes vault). */
  modified?: boolean;
}

export interface GameRuntimeStatus {
  game_id: string;
  game_name: string;
  platform: string;
  target_dir: string;
  target_dir_exists: boolean;
  supports_dlss: boolean;
  supports_dlss_fg: boolean;
  supports_fsr4: boolean;
  dlss: DllInfo;
  dlss_fg: DllInfo;
  fsr4: DllInfo;
}

export interface RuntimeVaultStatus {
  vault_dir: string;
  dlss: DllInfo;
  dlss_fg: DllInfo;
  fsr4_loader: DllInfo;
  fsr4_upscaler: DllInfo;
  fsr4_fg: DllInfo;
}

export interface RuntimeOverview {
  vault: RuntimeVaultStatus;
  games: GameRuntimeStatus[];
}

export interface RuntimeDeployResult {
  deployed_games: number;
  copied_files: number;
  errors: string[];
}

export interface Dlss5ComponentStatus {
  present: boolean;
  version?: string | null;
  nvidia_signed?: boolean | null;
  file_count: number;
}

export interface Dlss5Status {
  supported: boolean;
  ready: boolean;
  has_vault_files?: boolean;
  vault_dir: string;
  reshade: Dlss5ComponentStatus;
  dfc: Dlss5ComponentStatus;
  feeder: Dlss5ComponentStatus;
  shaders: Dlss5ComponentStatus;
  ngx_dlss: Dlss5ComponentStatus;
  ngx_dlssnr: Dlss5ComponentStatus;
  ngx_dlssd: Dlss5ComponentStatus;
  ngx_dlssg: Dlss5ComponentStatus;
  missing_components: string[];
  /** The graphics card DLSS 5 would run on, when it is an NVIDIA RTX. */
  gpu?: string | null;
  /** Windows said which cards there are: without its answer, nothing is said of them. */
  gpu_known?: boolean;
  /** An RTX 50: NVIDIA's own neural rendering DLL runs on those alone. */
  gpu_rtx50?: boolean;
  /** The nvngx_dlssnr.dll games get fits this card. */
  dlssnr_fits?: boolean;
  /** Its version is one Deep Fried Chicken says it works with. */
  dlssnr_known?: boolean;
  /** A feeder is needed: only beside a Deep Fried Chicken from before 7.0. */
  feeder_needed?: boolean;
  dfc_altered?: string[];
  dfc_missing?: string[];
  addons?: Dlss5AddonStatus[];
  /** How strongly it changes the picture; "custom" when set in game, or not the same in every emulator. */
  level?: Dlss5Level | "custom" | null;
}

export type Dlss5Level = "light" | "normal" | "strong";

export interface Dlss5AddonStatus {
  id: string;
  /** "feeder", "neural" or "other". */
  kind: string;
  bits: number;
  enabled: boolean;
}

export interface Dlss5ImportResult {
  imported_files: string[];
  /** What could not be opened or kept: an archive under a password, a .rar without 7-Zip, a full disk. */
  notes?: string[];
  status: Dlss5Status;
}

export interface GpuInfo {
  name: string;
  driver_version: string;
  vram_mb: number;
}

export interface SystemDiagnostics {
  mango_version: string;
  portable_mode: boolean;
  data_dir: string;
  os_info: string;
  cpu_threads: number;
  vulkan_present: boolean;
  vcredist_present: boolean;
  gpus: GpuInfo[];
}

export interface LogFileInfo {
  name: string;
  path: string;
  size_bytes: number;
  modified_iso: string;
}

export interface LogLine {
  line_no: number;
  level: "error" | "warn" | "info" | string;
  text: string;
}

export interface GameLogsResponse {
  files: LogFileInfo[];
  selected_path?: string | null;
  lines: LogLine[];
  error_count: number;
  warn_count: number;
  total_lines: number;
}

export interface ModItem {
  id: string;
  name: string;
  path: string;
  enabled: boolean;
  priority: number;
  size_bytes: number;
  file_count: number;
}

export interface ModListResponse {
  mods_dir?: string | null;
  uses_ini_order: boolean;
  mods: ModItem[];
}

export interface SaveBackupInfo {
  id: string;
  filename: string;
  path: string;
  label: string;
  created_at: string;
  size_bytes: number;
  auto_created: boolean;
}

export interface LichiiSettings {
  fullscreen_mode: string;
  fullscreen: string;
  resolution_setup: string;
  aspect_ratio: string;
  scaling_filter: string;
  fsr_sharpness: number;
  anti_aliasing: string;
  vsync: string;
  fps_limit: number;
  nx2_frame_rate_limit: number;
  hdr_mode: string;
  hdr_swapchain: string;
  upscaler: string;
  nvidia_dlss_quality: string;
  nvidia_dlss_preset: string;
  frame_gen: string;
  frame_gen_type: string;
  frame_gen_multiplier: number;
  frame_gen_flyhigh_protect_hud: boolean;
  frame_gen_flyhigh_precise_motion: boolean;
  frame_gen_flyhigh_gpu_priority: boolean;
  perf_overlay: string;
  gpu_accuracy: string;
  dma_accuracy: string;
  max_anisotropy: string;
  accelerate_astc: string;
  astc_recompression: string;
  vram_usage_mode: string;
  nvdec_emulation: string;
  frame_pacing_mode: string;
  use_disk_shader_cache: boolean;
  use_asynchronous_shaders: boolean;
  async_presentation: boolean;
  use_reactive_flushing: boolean;
  render_thread: boolean;
  precache_shaders: string;
  native_async_draws: string;
  mesh_shaders: string;
  dyna_state: string;
  force_max_clock: boolean;
  nx2_split: string;
  nx2_fence_batch: boolean;
  nx2_frames_ahead: string;
  docked_mode: boolean;
  language: string;
  region: string;
  cpu_accuracy: string;
  cpu_clock: string;
  gpu_clock: string;
  memory_layout: string;
  use_speed_limit: boolean;
  speed_limit: number;
  audio_engine: string;
  audio_mode: string;
  volume: number;
  vibration_enabled: boolean;
  motion_enabled: boolean;
  custom_exe?: string | null;
  dlss5?: boolean;
}

export interface EdenSettings {
  backend: string;
  fullscreen_mode: string;
  fullscreen: string;
  resolution_setup: string;
  aspect_ratio: string;
  scaling_filter: string;
  fsr_sharpness: number;
  anti_aliasing: string;
  vsync: string;
  gpu_accuracy: string;
  dma_accuracy: string;
  max_anisotropy: string;
  accelerate_astc: string;
  astc_recompression: string;
  vram_usage_mode: string;
  nvdec_emulation: string;
  frame_pacing_mode: string;
  use_disk_shader_cache: boolean;
  use_asynchronous_shaders: boolean;
  async_presentation: boolean;
  use_reactive_flushing: boolean;
  dyna_state: string;
  force_max_clock: boolean;
  gpu_overclock: string;
  docked_mode: boolean;
  language: string;
  region: string;
  cpu_accuracy: string;
  cpu_clock: string;
  memory_layout: string;
  use_speed_limit: boolean;
  speed_limit: number;
  audio_engine: string;
  audio_mode: string;
  volume: number;
  vibration_enabled: boolean;
  motion_enabled: boolean;
  custom_exe?: string | null;
  dlss5?: boolean;
}

export interface CemuSettings {
  fullscreen: string;
  graphics_api: string;
  vsync: string;
  upscale_filter: string;
  downscale_filter: string;
  fullscreen_scaling: string;
  async_compile: boolean;
  accurate_barriers: boolean;
  gx2_drawdone_sync: boolean;
  fps_overlay: string;
  audio_api: string;
  audio_channels: string;
  volume: number;
  console_language: string;
  wiimote_profile: string;
  dlss5?: boolean;
}

export interface DolphinSettings {
  fullscreen: string;
  backend: string;
  internal_resolution: string;
  msaa: string;
  ssaa: boolean;
  max_anisotropy: string;
  vsync: string;
  aspect_ratio: string;
  widescreen_hack: string;
  shader_compilation_mode: string;
  wait_for_shaders: boolean;
  show_fps: string;
  hires_textures: boolean;
  force_true_color: boolean;
  dual_core: boolean;
  fast_disc_speed: boolean;
  enable_cheats: boolean;
  overclock_enable: boolean;
  overclock_percent: number;
  audio_stretch: boolean;
  volume: number;
  console_language: string;
  wiimote_profile: string;
  dlss5?: boolean;
}

export interface Gopher64Settings {
  fullscreen: string;
  upscale: string;
  widescreen: string;
  vsync: string;
  ssaa: boolean;
  integer_scaling: boolean;
  crt: boolean;
  overclock: boolean;
  disable_expansion_pak: boolean;
  rewind: boolean;
  deadzone: number;
  dlss5?: boolean;
}

export interface AresSettings {
  fullscreen: string;
  video_driver: string;
  vsync: string;
  output: string;
  aspect_correction: string;
  color_emulation: boolean;
  interframe_blending: boolean;
  overscan: boolean;
  color_bleed: boolean;
  deep_black_boost: boolean;
  pixel_accuracy: boolean;
  luminance: number;
  saturation: number;
  gamma: number;
  run_ahead: boolean;
  rewind: boolean;
  audio_driver: string;
  audio_volume: number;
  audio_latency: number;
  region_prefer: string;
}

export interface EmulatorSettingsConfig {
  lichii: LichiiSettings;
  eden: EdenSettings;
  cemu: CemuSettings;
  dolphin: DolphinSettings;
  gopher64: Gopher64Settings;
  ares: AresSettings;
}

export interface EmulatorStatus {
  console: string;
  engine_id: string;
  engine_name: string;
  version: string;
  installed: boolean;
  has_keys?: boolean | null;
  has_firmware?: boolean | null;
  keys_dir?: string | null;
  firmware_dir?: string | null;
  firmware_count?: number | null;
  custom_exe?: string | null;
  config_path: string;
}

export interface ProtonRuntime {
  name: string;
  proton_script: string;
  steam_root: string;
  kind: string;
}

export interface LinuxEnvironment {
  in_gamescope: boolean;
  is_steam_deck: boolean;
  protons: ProtonRuntime[];
}

export interface SteamShortcutResult {
  updated_profiles: number;
  app_id: number;
  steam_root: string;
}

export interface GameStorageInfo {
  game_bytes: number;
  saves_bytes: number;
  mods_bytes: number;
  shader_cache_bytes: number;
  shader_cache_paths: string[];
}

export interface CemuGraphicPack {
  filename: string;
  name: string;
  category: string;
  description: string;
  enabled: boolean;
}

export interface CemuGraphicPacksResponse {
  packs_dir: string;
  packs: CemuGraphicPack[];
}

export interface OrphanSwitchAddon {
  platform: string;
  kind: "update" | "dlc" | string;
  file_name: string;
  path: string;
  base_title_id: string;
  known_title?: string | null;
}

export interface PlaySession {
  game_id: string;
  game_name: string;
  platform: string;
  started_at: string;
  ended_at: string;
  duration_seconds: number;
}

export interface ProtonTestResult {
  ok: boolean;
  is_windows_pe: boolean;
  runtime_name?: string | null;
  runtime_path?: string | null;
  prefix_dir: string;
  detail: string;
}

export interface LaunchSessionOptions {
  project_screen?: boolean;
  switch_docked?: boolean | null;
  disc_index?: number | null;
  disable_mods?: boolean;
  mangohud?: boolean | null;
}

export interface SwitchAddonState {
  update_enabled: boolean;
  dlc_enabled: boolean;
}

export interface DumpVerifyResult {
  ok: boolean;
  size_bytes: number;
  sha256?: string | null;
  format: string;
  detail: string;
}
