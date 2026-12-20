import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { homeDir } from "@tauri-apps/api/path";
import {
  open as openDialog,
  save as saveDialog,
  type OpenDialogOptions,
} from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { LINUX } from "./system";
import type {
  AddManualGameRequest,
  ApplyGraphicsResult,
  ArtworkUpdatedEvent,
  AutoFetchResult,
  CatalogItemStatus,
  CatalogResponse,
  CemuGraphicPacksResponse,
  CompletionStatus,
  DiscoveredFolder,
  Dlss5ImportResult,
  Dlss5Level,
  Dlss5Status,
  DumpCandidate,
  DumpFolder,
  PrepareRoom,
  DumpVerifyResult,
  DllInfo,
  EmulatorSettingsConfig,
  EmulatorStatus,
  GameEntry,
  GameGraphicsPreview,
  GameLogsResponse,
  GameStatusEvent,
  GameStorageInfo,
  GlobalGraphicsConfig,
  InstallDrive,
  LaunchSessionOptions,
  LinuxEnvironment,
  MangoConfig,
  MangoUpdate,
  ModListResponse,
  OrphanSwitchAddon,
  PlaySession,
  ProfileExportResult,
  ProfileImportResult,
  ProgressEvent,
  ProtonTestResult,
  RuntimeDeployResult,
  RuntimeOverview,
  SaveBackupInfo,
  SaveSyncStatus,
  ScreenshotItem,
  SteamGridAsset,
  SteamGridGame,
  SteamShortcutResult,
  SwitchAddonState,
  SystemDiagnostics,
  UpdateInfo,
} from "../types/mango";

/**
 * Side in device pixels of the cover thumbnails: the largest tile on this screen, that is the
 * carousel's (256 px) or a sixth of the screen in the six-column grid. Worked out each time: the window
 * may have gone to a television since Mango opened.
 */
const thumbSide = () =>
  Math.ceil(Math.max(256, window.screen.width / 6) * (window.devicePixelRatio || 1));

let picking = false;
let tellPicking: () => void = () => {};

/** Called, as long as it lasts, when a picker asked for is nowhere on the screen. */
export const onPickerAwaited = (tell: () => void): void => {
  tellPicking = tell;
};

/** Asks for one file or folder; null when the player gives up, or is already asked for one. */
async function pickOne(options: OpenDialogOptions): Promise<string | null> {
  // A double click on a button opened two pickers of Windows
  if (picking) {
    tellPicking();
    return null;
  }
  picking = true;
  // With a disk of the PC asleep, Windows gives its answer once it has woken, seconds after the
  // picker left the screen: it looked as if nothing had been chosen
  const telling = window.setInterval(() => {
    if (document.hasFocus()) tellPicking();
  }, 1000);
  try {
    // Left to itself, GTK opens on the files used last, where there is no folder to pick
    const from = LINUX ? await homeDir().catch(() => undefined) : undefined;
    const res: string | string[] | null = await openDialog({ defaultPath: from, ...options });
    return typeof res === "string" ? res : null;
  } finally {
    picking = false;
    window.clearInterval(telling);
  }
}

export const api = {
  getConfig: () => invoke<MangoConfig>("get_config"),
  saveConfig: (newConfig: MangoConfig) =>
    invoke<MangoConfig>("save_config", { newConfig }),
  exportProfile: (destPath: string) =>
    invoke<ProfileExportResult>("export_profile", { destPath }),
  importProfile: (srcPath: string) =>
    invoke<ProfileImportResult>("import_profile", { srcPath }),

  getLibrary: () => invoke<GameEntry[]>("get_library"),
  /** `recompsOnly`: the ROMs are left as the library has them, to be read next. */
  scanLibrary: (recompsOnly = false) => invoke<GameEntry[]>("scan_library", { recompsOnly }),
  discoverRecompFolders: () =>
    invoke<DiscoveredFolder[]>("discover_recomp_folders"),

  // First launch
  listInstallDrives: () => invoke<InstallDrive[]>("list_install_drives"),
  discoverDumpFolders: () => invoke<DumpFolder[]>("discover_dump_folders"),
  inspectDumpFolder: (path: string) =>
    invoke<DumpFolder>("inspect_dump_folder", { path }),
  inspectRecompFolder: (path: string) =>
    invoke<DiscoveredFolder>("inspect_recomp_folder", { path }),

  addManualGame: (req: AddManualGameRequest) =>
    invoke<GameEntry[]>("add_manual_game", { req }),
  updateGameMetadata: (game: GameEntry) =>
    invoke<GameEntry[]>("update_game_metadata", { game }),
  toggleGameFavorite: (gameId: string) =>
    invoke<GameEntry[]>("toggle_game_favorite", { gameId }),
  setGameCompletionStatus: (gameId: string, status: CompletionStatus | null) =>
    invoke<GameEntry[]>("set_game_completion_status", { gameId, status }),
  removeGame: (gameId: string) => invoke<GameEntry[]>("remove_game", { gameId }),
  restoreRemovedGames: () => invoke<GameEntry[]>("restore_removed_games"),

  getRunningGames: () => invoke<string[]>("get_running_games"),
  /** With `projectScreen` or `session`, launches with one-shot overrides without altering config. */
  launchGame: (gameId: string, projectScreen = false, session?: LaunchSessionOptions) =>
    invoke<void>("launch_game", {
      gameId,
      projectScreen,
      session: session ?? null,
    }),

  installEmulationEngine: (console: string) =>
    invoke<void>("install_emulation_engine", { console }),
  getEmulatorStatuses: () => invoke<EmulatorStatus[]>("get_emulator_statuses"),
  saveEmulatorSettings: (settings: EmulatorSettingsConfig, console?: string | null) =>
    invoke<string[]>("save_emulator_settings", {
      settings,
      console: console || null,
    }),
  setGameEmulatorOverrides: (
    gameId: string,
    overrides: Record<string, unknown> | null
  ) => invoke<GameEntry[]>("set_game_emulator_overrides", { gameId, overrides }),
  syncSwitchKeys: () => invoke<EmulatorStatus[]>("sync_switch_keys"),
  importSwitchKeys: (console: string, sourcePath: string) =>
    invoke<EmulatorStatus[]>("import_switch_keys", { console, sourcePath }),
  importSwitchFirmware: (console: string, sourcePath: string) =>
    invoke<EmulatorStatus[]>("import_switch_firmware", { console, sourcePath }),
  listCemuGraphicPacks: (gameId: string) =>
    invoke<CemuGraphicPacksResponse>("list_cemu_graphic_packs", { gameId }),
  setCemuGraphicPackEnabled: (gameId: string, filename: string, enabled: boolean) =>
    invoke<CemuGraphicPacksResponse>("set_cemu_graphic_pack_enabled", {
      gameId,
      filename,
      enabled,
    }),
  listOrphanSwitchAddons: () =>
    invoke<OrphanSwitchAddon[]>("list_orphan_switch_addons"),
  getSwitchAddonState: (gameId: string) =>
    invoke<SwitchAddonState>("get_switch_addon_state", { gameId }),
  setSwitchAddonEnabled: (
    gameId: string,
    addon: "Update" | "DLC",
    enabled: boolean
  ) =>
    invoke<SwitchAddonState>("set_switch_addon_enabled", {
      gameId,
      addon,
      enabled,
    }),
  verifyGameDump: (gameId: string) =>
    invoke<DumpVerifyResult>("verify_game_dump", { gameId }),
  addGameToSteam: (gameId: string) =>
    invoke<SteamShortcutResult>("add_game_to_steam", { gameId }),
  testProtonLaunch: (gameId: string) =>
    invoke<ProtonTestResult>("test_proton_launch", { gameId }),
  listPlaySessions: () => invoke<PlaySession[]>("list_play_sessions"),
  getGameStorageInfo: (gameId: string) =>
    invoke<GameStorageInfo>("get_game_storage_info", { gameId }),
  clearGameShaderCache: (gameId: string) =>
    invoke<number>("clear_game_shader_cache", { gameId }),
  openEmulatorFolder: (console: string, kind: "keys" | "firmware" | "user") =>
    invoke<void>("open_emulator_folder", { console, kind }),
  getLinuxEnvironment: () => invoke<LinuxEnvironment>("get_linux_environment"),
  /** Installs the Visual C++ runtime an emulator needs: Windows asks the player first. */
  installVcredist: (engine: string) => invoke<void>("install_vcredist", { engine }),
  stopGame: (gameId: string) => invoke<void>("stop_game", { gameId }),

  readIni: (path: string) => invoke<Record<string, string>>("read_ini", { path }),
  writeIni: (path: string, updates: Record<string, string>) =>
    invoke<void>("write_ini", { path, updates }),

  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  listScreenshots: () => invoke<ScreenshotItem[]>("list_screenshots"),
  deleteScreenshot: (path: string) => invoke<void>("delete_screenshot", { path }),
  openExternalUrl: async (url: string) => {
    if (!isWebUrl(url)) throw new Error(`Invalid URL: ${url}`);
    await (LINUX ? invoke("open_link", { url }) : openUrl(url));
  },

  checkMangoUpdate: () => invoke<MangoUpdate | null>("check_mango_update"),
  installMangoUpdate: () => invoke<MangoUpdate>("install_mango_update"),
  restartMango: () => invoke<void>("restart_mango"),

  checkGameUpdate: (gameId: string) =>
    invoke<UpdateInfo>("check_game_update", { gameId }),
  checkAllUpdates: () =>
    invoke<Record<string, UpdateInfo>>("check_all_updates"),
  runUpdatePipeline: (gameId: string) =>
    invoke<GameEntry>("run_update_pipeline", { gameId }),
  reinstallGame: (gameId: string) =>
    invoke<GameEntry>("reinstall_game", { gameId }),

  /** The catalog as it stands, at once. */
  getCatalog: () => invoke<CatalogResponse>("get_catalog"),
  /** Read again where it is published, at most every few hours unless forced. */
  fetchCatalog: (forceRefresh = false) =>
    invoke<CatalogResponse>("fetch_catalog", { forceRefresh }),
  checkCatalogStatus: (force = false) =>
    invoke<Record<string, CatalogItemStatus>>("check_catalog_status", { force }),
  installFromCatalog: (catalogId: string, customInstallDir?: string) =>
    invoke<GameEntry>("install_from_catalog", {
      catalogId,
      customInstallDir: customInstallDir || null,
    }),

  sgdbSearchGames: (query: string) =>
    invoke<SteamGridGame[]>("sgdb_search_games", { query }),
  sgdbGetArtwork: (sgdbGameId: number) =>
    invoke<SteamGridAsset[]>("sgdb_get_artwork", { sgdbGameId }),
  nintendoSearchArtwork: (query: string, platform?: string | null) =>
    invoke<SteamGridAsset[]>("nintendo_search_artwork", {
      query,
      platform: platform || null,
    }),
  applyArtworkUrl: (gameId: string, url: string) =>
    invoke<GameEntry>("apply_artwork_url", { gameId, url }),
  applyArtworkFile: (gameId: string, filePath: string) =>
    invoke<GameEntry>("apply_artwork_file", { gameId, filePath }),
  /** `again`: those found nowhere lately are searched for too, as the player asks. */
  autoFetchMissingArtwork: (
    force = false,
    provider: "auto" | "nintendo" | "steamgriddb" = "auto",
    again = false
  ) => invoke<AutoFetchResult>("auto_fetch_missing_artwork", { force, provider, again }),

  previewGlobalGraphics: (overrideCfg?: GlobalGraphicsConfig) =>
    invoke<GameGraphicsPreview[]>("preview_global_graphics", {
      overrideCfg: overrideCfg || null,
    }),
  applyGlobalGraphicsAll: (overrideCfg?: GlobalGraphicsConfig) =>
    invoke<ApplyGraphicsResult>("apply_global_graphics_all", {
      overrideCfg: overrideCfg || null,
    }),
  setGameUseGlobalGraphics: (gameId: string, enabled: boolean) =>
    invoke<GameEntry[]>("set_game_use_global_graphics", { gameId, enabled }),

  inspectRuntimes: () => invoke<RuntimeOverview>("inspect_runtimes"),
  importRuntimeDll: (filePath: string) =>
    invoke<DllInfo>("import_runtime_dll", { filePath }),
  syncRuntimesFromLibrary: () => invoke<number>("sync_runtimes_from_library"),
  deployRuntimesToGame: (
    gameId: string,
    includeDlss = true,
    includeDlssg = true,
    includeFsr = true
  ) =>
    invoke<number>("deploy_runtimes_to_game", {
      gameId,
      includeDlss,
      includeDlssg,
      includeFsr,
    }),
  deployRuntimesAll: (
    includeDlss = true,
    includeDlssg = true,
    includeFsr = true
  ) =>
    invoke<RuntimeDeployResult>("deploy_runtimes_all", {
      includeDlss,
      includeDlssg,
      includeFsr,
    }),

  /** Takes a modified DLL out of the vault and of the games, each with the one it had before. How many games got theirs. */
  giveBackOriginalRuntime: (name: string) => invoke<number>("give_back_original_runtime", { name }),

  inspectDlss5: () => invoke<Dlss5Status>("inspect_dlss5"),
  /** All of it together: what one brings may complete another. */
  importDlss5: (paths: string[]) => invoke<Dlss5ImportResult>("import_dlss5", { paths }),
  clearDlss5Vault: () => invoke<Dlss5Status>("clear_dlss5_vault"),
  setDlss5Addon: (id: string, enabled: boolean) =>
    invoke<Dlss5Status>("set_dlss5_addon", { id, enabled }),
  setDlss5Level: (level: Dlss5Level) => invoke<Dlss5Status>("set_dlss5_level", { level }),

  getSystemDiagnostics: () =>
    invoke<SystemDiagnostics>("get_system_diagnostics"),
  /** The makers of the PC's graphics cards: "nvidia", "amd", "intel". */
  gpuVendors: () => invoke<string[]>("gpu_vendors"),
  readGameLogs: (gameId: string, filePath?: string | null, maxLines = 400) =>
    invoke<GameLogsResponse>("read_game_logs", {
      gameId,
      filePath: filePath || null,
      maxLines,
    }),
  buildDiagnosticReport: (gameId: string) =>
    invoke<string>("build_diagnostic_report", { gameId }),
  /** The report of the last operation on a game, when it failed: ready for an issue, it names nobody. */
  failureReport: (gameId: string) => invoke<string>("failure_report", { gameId }),

  createShortcut: (gameId: string, roundedIcon = true) =>
    invoke<string>("create_shortcut", { gameId, roundedIcon }),
  addMangoToSteam: () => invoke<SteamShortcutResult>("add_mango_to_steam"),
  readImageDataUrl: (path: string) =>
    invoke<string>("read_image_data_url", { path }),

  // Mod Manager
  listGameMods: (gameId: string) =>
    invoke<ModListResponse>("list_game_mods", { gameId }),
  setModEnabled: (gameId: string, modName: string, enabled: boolean) =>
    invoke<ModListResponse>("set_mod_enabled", { gameId, modName, enabled }),
  reorderGameMods: (gameId: string, orderedNames: string[]) =>
    invoke<ModListResponse>("reorder_game_mods", { gameId, orderedNames }),
  installModFromPath: (gameId: string, sourcePath: string) =>
    invoke<ModListResponse>("install_mod_from_path", { gameId, sourcePath }),
  deleteGameMod: (gameId: string, modName: string) =>
    invoke<ModListResponse>("delete_game_mod", { gameId, modName }),

  // Save Backups & Restore
  listSaveBackups: (gameId: string) =>
    invoke<SaveBackupInfo[]>("list_save_backups", { gameId }),
  createSaveBackup: (gameId: string, label?: string | null) =>
    invoke<SaveBackupInfo>("create_save_backup", {
      gameId,
      label: label || null,
    }),
  restoreSaveBackup: (gameId: string, backupPath: string) =>
    invoke<SaveBackupInfo[]>("restore_save_backup", { gameId, backupPath }),
  deleteSaveBackup: (gameId: string, backupPath: string) =>
    invoke<SaveBackupInfo[]>("delete_save_backup", { gameId, backupPath }),
  getSaveSyncStatus: (gameId: string) =>
    invoke<SaveSyncStatus>("get_save_sync_status", { gameId }),
  pushSaveSync: (gameId: string) =>
    invoke<SaveSyncStatus>("push_save_sync", { gameId }),
  pullSaveSync: (gameId: string) =>
    invoke<SaveSyncStatus>("pull_save_sync", { gameId }),
  openBackupsFolder: (gameId: string) =>
    invoke<void>("open_backups_folder", { gameId }),

  // Prepare Wizard
  findDumpCandidates: (gameId: string) =>
    invoke<Record<string, DumpCandidate[]>>("find_dump_candidates", { gameId }),
  runPrepareWizard: (
    gameId: string,
    inputs: Record<string, string>,
    optionIds: string[],
    /** The wizard told the player how much room the disk has: a short disk does not stop it. */
    roomSeen = true
  ) => invoke<GameEntry>("run_prepare_wizard", { gameId, inputs, optionIds, roomSeen }),
  /** The room on the game's disk, and what preparing it with these files may take. */
  /** The inputs of a preparation that Mango's engines spare the player now: the Wii's key, with Dolphin. */
  sparedInputs: (gameId: string) => invoke<string[]>("spared_inputs", { gameId }),
  prepareRoom: (gameId: string, inputs: Record<string, string>) =>
    invoke<PrepareRoom | null>("prepare_room", { gameId, inputs }),
  /** Prepares a game just updated as it was the last time; null when the wizard has to ask. */
  prepareAgain: (gameId: string) => invoke<GameEntry | null>("prepare_again", { gameId }),
  stopPrepare: (gameId: string) => invoke<void>("stop_prepare", { gameId }),
  /** Mango was asked to close while it prepares a game, which would end with it. */
  onClosing: (cb: () => void): Promise<UnlistenFn> => listen("closing", () => cb()),
  stayOpen: () => invoke<void>("stay_open"),
  closeMango: () => invoke<void>("close_mango"),
  /** Mango was asked to close with the settings open: what was changed there is kept first. */
  onKeepSettings: (cb: () => void): Promise<UnlistenFn> => listen("keep-settings", () => cb()),
  settingsToKeep: (some: boolean) => invoke<void>("settings_to_keep", { some }),
  closeAgain: () => invoke<void>("close_again"),

  /** What came while Mango had no page, there for a game alone, and what became of the player's own files: told once. */
  takeWaiting: () =>
    invoke<{ game: string | null; error: string | null; note: string | null; files: string[] }>("take_waiting"),
  onWaiting: (cb: () => void): Promise<UnlistenFn> => listen("waiting", () => cb()),

  pickFolder: (title: string): Promise<string | null> =>
    pickOne({ directory: true, multiple: false, title }),

  pickFile: (title: string, extensions: string[]): Promise<string | null> =>
    pickOne({
      directory: false,
      multiple: false,
      title,
      filters: extensions.length > 0 ? [{ name: title, extensions }] : [],
    }),

  pickSaveFile: async (
    title: string,
    defaultName: string,
    extensions: string[]
  ): Promise<string | null> => {
    if (picking) {
      tellPicking();
      return null;
    }
    picking = true;
    const telling = window.setInterval(() => {
      if (document.hasFocus()) tellPicking();
    }, 1000);
    try {
      const base = LINUX ? await homeDir().catch(() => undefined) : undefined;
      const defaultPath = base ? `${base.replace(/\/+$/, "")}/${defaultName}` : defaultName;
      const res = await saveDialog({
        title,
        defaultPath,
        filters: extensions.length > 0 ? [{ name: title, extensions }] : [],
      });
      return typeof res === "string" ? res : null;
    } finally {
      picking = false;
      window.clearInterval(telling);
    }
  },

  assetUrl: (filePath?: string | null): string | null => {
    if (!filePath) return null;
    return convertFileSrc(filePath);
  },

  /** Light copy of a cover (an https URL or a local path), made once and kept by Mango. */
  thumbUrl: (source: string): string =>
    `${convertFileSrc(source, "thumb")}?side=${thumbSide()}`,

  onUpdateProgress: (cb: (ev: ProgressEvent) => void): Promise<UnlistenFn> =>
    listen<ProgressEvent>("update-progress", (e) => cb(e.payload)),

  onGameStatus: (cb: (ev: GameStatusEvent) => void): Promise<UnlistenFn> =>
    listen<GameStatusEvent>("game-status", (e) => cb(e.payload)),

  /** The settings after a scan found a game in a renamed folder: its groups know it by its new id. */
  onSettingsFollowed: (cb: (config: MangoConfig) => void): Promise<UnlistenFn> =>
    listen<MangoConfig>("settings-followed", (e) => cb(e.payload)),

  /** One cover found by the automatic search, as soon as it is saved. */
  onArtworkUpdated: (cb: (ev: ArtworkUpdatedEvent) => void): Promise<UnlistenFn> =>
    listen<ArtworkUpdatedEvent>("artwork-updated", (e) => cb(e.payload)),
};

export function formatPlaytime(seconds: number, lang: "fr" | "en" = "fr"): string {
  if (!seconds || seconds < 60) return lang === "en" ? "New" : "Nouveau";
  const mins = Math.floor(seconds / 60);
  if (mins < 60) return `${mins} min`;
  const hours = Math.floor(mins / 60);
  const rem = mins % 60;
  if (lang === "en") {
    return rem > 0 ? `${hours}h ${rem}m` : `${hours}h`;
  }
  return rem > 0 ? `${hours} h ${rem} min` : `${hours} h`;
}

export function formatBytes(bytes: number, lang: "fr" | "en" = "fr"): string {
  const units = lang === "en" ? ["B", "KB", "MB", "GB"] : ["o", "Ko", "Mo", "Go"];
  if (!bytes || bytes < 1024) return `${bytes || 0} ${units[0]}`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} ${units[1]}`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb.toFixed(1)} ${units[2]}`;
  return `${(mb / 1024).toFixed(2)} ${units[3]}`;
}

/** Room on a disk, rounded for the eye: "27 Go", "2,4 To". */
export function formatRoom(bytes: number, lang: "fr" | "en" = "fr"): string {
  const gb = bytes / 1024 ** 3;
  const [value, unit] =
    gb < 1000 ? [gb, lang === "en" ? "GB" : "Go"] : [gb / 1024, lang === "en" ? "TB" : "To"];
  const digits = new Intl.NumberFormat(lang, { maximumFractionDigits: value < 10 ? 1 : 0 });
  return `${digits.format(value)} ${unit}`;
}

/** A path to compare with others: on Linux, another case is another file. */
const pathKey = (path: string) => {
  const plain = path.trim().replace(/[\\/]+$/, "");
  return LINUX ? plain : plain.toLowerCase();
};

export const samePath = (a: string, b: string): boolean => pathKey(a) === pathKey(b);

/** True for a folder and everything in it. */
export function isWithin(path: string, folder: string): boolean {
  const key = pathKey(path);
  const root = pathKey(folder);
  // No folder; "/" holds everything, and is written with nothing left either
  if (!root) return folder.trim() !== "" && key !== "";
  return key === root || key.startsWith(`${root}\\`) || key.startsWith(`${root}/`);
}

/** Last path component, for both `\` and `/` separators. */
export function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() || path;
}

/** A page Mango opens in the player's browser: https alone. */
export function isWebUrl(url: string): boolean {
  try {
    return new URL(url).protocol === "https:";
  } catch {
    return false;
  }
}
