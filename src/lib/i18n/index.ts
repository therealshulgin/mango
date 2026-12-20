import type { CatalogItem, ProgressEvent } from "../../types/mango";
import { own } from "../own";
import { en } from "./en";
import { fr } from "./fr";

export type Lang = "fr" | "en";

export function resolveLang(raw?: string | null): Lang {
  return raw?.toLowerCase().startsWith("en") ? "en" : "fr";
}

const DICT = { fr, en };

export type TranslationKey = keyof typeof DICT.fr;

export function t(
  lang: Lang,
  key: TranslationKey,
  params?: Record<string, string | number>
): string {
  let str: string = DICT[lang][key] ?? DICT.fr[key];
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      // As it is: "$$" or "$&" in a game's name is no replacement pattern
      str = str.replaceAll(`{${k}}`, () => String(v));
    }
  }
  return str;
}

/** Texts that count: `key` for several, `keyOne` for a single one. */
type CountKey = {
  [K in TranslationKey]: `${K}One` extends TranslationKey ? K : never;
}[TranslationKey];

/** A text with its `{count}`, in the singular when the language wants it (French does for 0). */
export function tCount(lang: Lang, key: CountKey, count: number): string {
  const single = lang === "fr" ? count < 2 : count === 1;
  return t(lang, single ? `${key}One` : key, { count });
}

/**
 * Coded backend errors, `CODE` or `CODE|value|value...`: the key that words each one, then the
 * names of its values in order. The last value takes the rest of the line, `|` included, and a
 * value named `detail` may itself be a coded error.
 */
export const CODED_ERRORS: Record<string, readonly [TranslationKey, ...string[]]> = {
  UAC_CANCELLED: ["err.uacCancelled"],
  ALREADY_RUNNING: ["err.alreadyRunning"],
  NOT_RUNNING: ["err.notRunning"],
  GAME_RUNNING: ["err.gameRunning"],
  GAME_BUSY: ["err.gameBusy"],
  PATH_NOT_ALLOWED: ["err.pathNotAllowed"],
  NETWORK_PATH: ["err.networkPath"],
  NO_API_KEY: ["err.noApiKey"],
  NO_SAVES_DIR: ["err.noSavesDir"],
  NO_SAVE_FILES: ["err.noSaveFiles"],
  INVALID_GAME_ID: ["err.invalidGameId"],
  INVALID_REQUEST: ["err.invalidRequest"],
  REINSTALL_NOT_NEEDED: ["err.reinstallNotNeeded"],
  REINSTALL_DIR_IN_USE: ["err.reinstallDirInUse", "dir"],
  GAME_DIR_SHARED: ["err.gameDirShared", "dir"],
  INSTALL_DIR_IN_USE: ["err.installDirInUse", "dir"],
  INSTALL_NO_EXE: ["err.installNoExe", "dir"],
  INSTALL_NO_PARENT: ["err.installNoParent"],
  INSTALL_PATH_REFUSED: ["err.installPathRefused"],
  CATALOG_ITEM_NOT_FOUND: ["err.catalogItemNotFound"],
  STAGING_INVALID: ["err.stagingInvalid"],
  NAME_REFUSED: ["err.nameRefused", "field"],
  NO_REPO: ["err.noRepo"],
  REPO_INVALID: ["err.repoInvalid", "repo"],
  RELEASE_REPO_NOT_FOUND: ["err.releaseRepoNotFound", "repo"],
  RELEASE_NONE: ["err.releaseNone", "repo"],
  RELEASE_NO_WINDOWS: ["err.releaseNoWindows", "repo"],
  RELEASE_NO_LINUX: ["err.releaseNoLinux", "repo"],
  RELEASE_HTTP: ["err.releaseHttp", "repo", "status"],
  GITHUB_RATE_LIMIT: ["err.githubRateLimit", "minutes"],
  NETWORK_FAILED: ["err.networkFailed", "detail"],
  URL_INVALID: ["err.urlInvalid", "url"],
  URL_NOT_HTTPS: ["err.urlNotHttps"],
  URL_CREDENTIALS: ["err.urlCredentials"],
  URL_NOT_PUBLIC: ["err.urlNotPublic", "host"],
  DNS_FAILED: ["err.dnsFailed", "host"],
  RESPONSE_TOO_LARGE: ["err.responseTooLarge"],
  DOWNLOAD_FAILED: ["err.downloadFailed", "detail"],
  DOWNLOAD_TOO_LARGE: ["err.downloadTooLarge"],
  DOWNLOAD_STALLED: ["err.downloadStalled"],
  DOWNLOAD_INTERRUPTED: ["err.downloadInterrupted", "detail"],
  ZIP_INVALID: ["err.zipInvalid"],
  ZIP_UNREADABLE: ["err.zipUnreadable", "detail"],
  ZIP_TOO_MANY_FILES: ["err.zipTooManyFiles", "max"],
  ZIP_TOO_LARGE: ["err.zipTooLarge"],
  COPY_FAILED: ["err.copyFailed", "path", "detail"],
  BACKUP_BEFORE_FAILED: ["err.backupBeforeFailed", "detail"],
  PREPARE_FAILED: ["err.prepareFailed", "detail"],
  PREPARE_EXIT_CODE: ["err.prepareExitCode", "code"],
  PREPARE_NOTHING_BUILT: ["err.prepareNothingBuilt", "path"],
  PREPARE_STOPPED: ["err.prepareStopped"],
  PREPARE_CANCELLED: ["err.prepareCancelled"],
  PREPARE_NONE: ["err.prepareNone"],
  PREPARE_PROGRAM_REFUSED: ["err.prepareProgramRefused", "path"],
  PREPARE_PROGRAM_MISSING: ["err.prepareProgramMissing", "path"],
  PROGRAM_START_FAILED: ["err.programStartFailed", "path", "detail"],
  PREPARE_INPUT_MISSING: ["err.prepareInputMissing", "label"],
  // The disk last: a Linux one's folder may hold a bar
  LOW_SPACE: ["err.lowSpace", "needed", "free", "disk"],
  DISK_FULL: ["err.diskFull", "free", "disk"],
  WII_EXTRACT_FAILED: ["err.wiiExtractFailed", "detail"],
  WII_EXTRACT_NO_DOLPHIN: ["err.wiiExtractNoDolphin"],
  WII_EXTRACT_TIMEOUT: ["err.wiiExtractTimeout"],
  WII_EXTRACT_DAMAGED: ["err.wiiExtractDamaged", "file"],
  NO_FAILURE: ["err.noFailure"],
  PREPARE_INPUT_INVALID: ["err.prepareInputInvalid", "label"],
  PREPARE_PATH_NOT_FOUND: ["err.preparePathNotFound", "path", "label"],
  PREPARE_FOLDER_NOT_FOUND: ["err.prepareFolderNotFound", "path", "label"],
  PREPARE_FILE_NOT_FOUND: ["err.prepareFileNotFound", "path", "label"],
  PREPARE_WRONG_DISC: ["err.prepareWrongDisc", "found", "label"],
  NUP_INCOMPLETE: ["err.nupIncomplete", "found", "want"],
  EMU_ROM_MISSING: ["err.emuRomMissing", "path"],
  EMU_ENGINE_CHECK: ["err.emuEngineCheck"],
  EMU_ENGINE_SIGNATURE: ["err.emuEngineSignature"],
  EMU_ENGINE_FAILED: ["err.emuEngineFailed", "detail"],
  EMU_GAME_FAILED: ["err.emuGameFailed", "engine"],
  EMU_VCREDIST: ["err.emuVcredist", "engine"],
  EMU_SWITCH_KEYS: ["err.emuSwitchKeys", "engine"],
  EMU_LINUX_OWN: ["err.emuLinuxOwn", "engine"],
  EMU_VCREDIST_REFUSED: ["err.emuVcredistRefused"],
  EMU_VCREDIST_FAILED: ["err.emuVcredistFailed", "detail"],
  SELF_UPDATE_SIGNATURE: ["err.selfUpdateSignature"],
  SELF_UPDATE_FILE: ["err.selfUpdateFile"],
  SELF_UPDATE_NONE: ["err.selfUpdateNone"],
  SELF_UPDATE_BUSY: ["err.selfUpdateBusy"],
  SELF_UPDATE_GAME_RUNNING: ["err.selfUpdateGameRunning"],
  SELF_UPDATE_PREPARING: ["err.selfUpdatePreparing"],
  GAME_NOT_FOUND: ["err.gameNotFound"],
  EXE_NOT_FOUND: ["err.exeNotFound", "path"],
  GAME_FAILED: ["err.gameFailed", "detail"],
  LIBRARY_MISSING: ["err.libraryMissing", "name"],
  SYSTEM_TOO_OLD: ["err.systemTooOld", "name"],
  FILE_NOT_FOUND: ["err.fileNotFound"],
  PATH_INVALID: ["err.pathInvalid", "path"],
  PATH_TOO_LONG: ["err.pathTooLong", "path"],
  FILE_WRITE_FAILED: ["err.fileWriteFailed", "path", "detail"],
  FILE_READ_FAILED: ["err.fileReadFailed", "path", "detail"],
  FILE_READ_ONLY: ["err.fileReadOnly", "path"],
  GAME_SETTINGS_DAMAGED: ["err.gameSettingsDamaged", "path"],
  GRAPHICS_NOT_SET: ["err.graphicsNotSet", "detail"],
  SETTINGS_PART_LOST: ["err.settingsPartLost", "file"],
  SETTINGS_FROM_COPY: ["err.settingsFromCopy", "file"],
  SETTINGS_LOST: ["err.settingsLost", "file"],
  LIBRARY_PART_LOST: ["err.libraryPartLost", "file"],
  LIBRARY_FROM_COPY: ["err.libraryFromCopy", "file"],
  LIBRARY_LOST: ["err.libraryLost", "file"],
  FILE_IN_USE: ["err.fileInUse", "path", "detail"],
  DELETE_FAILED: ["err.deleteFailed", "path", "detail"],
  BACKUP_UNREADABLE: ["err.backupUnreadable"],
  BACKUP_TOO_MANY_FILES: ["err.backupTooManyFiles", "max"],
  BACKUP_TOO_LARGE: ["err.backupTooLarge"],
  FOLDER_UNREADABLE: ["err.folderUnreadable", "path", "detail"],
  BACKUP_NOT_FOUND: ["err.backupNotFound"],
  BACKUP_PATH_REFUSED: ["err.backupPathRefused"],
  BACKUP_OTHER_ROM: ["err.backupOtherRom"],
  SWITCH_SAVE_OTHER_USER: ["err.switchSaveOtherUser"],
  ARCHIVE_UNREADABLE: ["err.archiveUnreadable", "path"],
  ZIP_UNSAFE_PATH: ["err.zipUnsafePath"],
  SAVES_DIR_INVALID: ["err.savesDirInvalid"],
  RESTORE_SAFETY_BACKUP_FAILED: ["err.restoreSafetyBackupFailed", "detail"],
  SAVES_IN_USE: ["err.savesInUse", "detail"],
  SAVES_RESTORE_FAILED: ["err.savesRestoreFailed", "detail"],
  SYNC_DIR_NOT_SET: ["err.syncDirNotSet"],
  SYNC_NO_REMOTE: ["err.syncNoRemote"],
  SYNC_CHECKSUM_MISMATCH: ["err.syncChecksumMismatch"],
  SYNC_PATH_REFUSED: ["err.syncPathRefused"],
  OFFLINE_MODE: ["err.offlineMode"],
  PROFILE_INVALID: ["err.profileInvalid"],
  NO_MODS_DIR: ["err.noModsDir"],
  INI_NOT_FOUND: ["err.iniNotFound"],
  MOD_NAME_INVALID: ["err.modNameInvalid"],
  MOD_NAME_TAKEN: ["err.modNameTaken"],
  MOD_COMMA_CLASH: ["err.modCommaClash", "safe", "name"],
  MOD_RENAME_FAILED: ["err.modRenameFailed", "detail"],
  MOD_ENABLE_FAILED: ["err.modEnableFailed", "detail"],
  MOD_DISABLE_FAILED: ["err.modDisableFailed", "detail"],
  MOD_ALREADY_THERE: ["err.modAlreadyThere"],
  MOD_ALREADY_IN_GAME: ["err.modAlreadyInGame"],
  MOD_INTO_ITSELF: ["err.modIntoItself"],
  MOD_FORMAT: ["err.modFormat"],
  MOD_ZIP_EMPTY: ["err.modZipEmpty"],
  MOD_SOURCE_NOT_FOUND: ["err.modSourceNotFound"],
  IMAGE_EMPTY: ["err.imageEmpty"],
  IMAGE_TOO_LARGE: ["err.imageTooLarge", "max"],
  IMAGE_FILE_TOO_LARGE: ["err.imageFileTooLarge"],
  IMAGE_UNREADABLE: ["err.imageUnreadable", "detail"],
  IMAGE_FORMAT: ["err.imageFormat"],
  ICO_INVALID: ["err.icoInvalid"],
  IMAGE_ENCODE_FAILED: ["err.imageEncodeFailed", "detail"],
  ARTWORK_NOT_FOUND: ["err.artworkNotFound", "name"],
  SGDB_FAILED: ["err.sgdbFailed", "detail"],
  ESHOP_FAILED: ["err.eshopFailed", "detail"],
  DESKTOP_NOT_FOUND: ["err.desktopNotFound"],
  SHORTCUT_FAILED: ["err.shortcutFailed", "detail"],
  STEAM_NOT_FOUND: ["err.steamNotFound"],
  SHORTCUTS_VDF_INVALID: ["err.shortcutsVdfInvalid"],
  ELEVATION_FAILED: ["err.elevationFailed", "detail"],
  UAC_TIMEOUT: ["err.uacTimeout"],
  GAME_STARTING: ["err.gameStarting"],
  STOP_FAILED: ["err.stopFailed", "detail"],
  STOP_REFUSED: ["err.stopRefused"],
  DLL_UNSUPPORTED: ["err.dllUnsupported", "name"],
  DLL_INVALID: ["err.dllInvalid", "name"],
  DLL_COPY_FAILED: ["err.dllCopyFailed", "name", "detail"],
  DLSS5_UNSUPPORTED_OS: ["err.dlss5UnsupportedOs"],
  DLSS5_INCOMPLETE: ["err.dlss5Incomplete"],
  DLSS5_NOT_VULKAN: ["err.dlss5NotVulkan"],
  DLSS5_OTHER_DFC: ["err.dlss5OtherDfc"],
  DLSS5_OTHER_ADDONS: ["err.dlss5OtherAddons", "names"],
  DLSS5_HELD_OFF: ["err.dlss5HeldOff", "name"],
  DLSS5_NOT_APPLIED: ["err.dlss5NotApplied"],
  DLSS5_NO_FILES_FOUND: ["err.dlss5NoFilesFound"],
  DLSS5_RESHADE_NOT_ADDON: ["err.dlss5ReshadeNotAddon"],
  DLSS5_INVALID_ARCHIVE: ["err.dlss5InvalidArchive", "detail"],
  DLSS5_ARCHIVE_PASSWORD: ["err.dlss5ArchivePassword", "name"],
  DLSS5_RAR_NEEDS_7ZIP: ["err.dlss5RarNeeds7zip", "name"],
  DLSS5_ARCHIVE_TOO_BIG: ["err.dlss5ArchiveTooBig", "name"],
  DLSS5_ARCHIVE_UNREADABLE: ["err.dlss5ArchiveUnreadable", "name"],
  DLSS5_FOLDER_TOO_BIG: ["err.dlss5FolderTooBig", "path"],
  DLSS5_VAULT_IN_USE: ["err.dlss5VaultInUse"],
  DLSS5_ADMINISTRATOR: ["err.dlss5Administrator"],
  INI_REFUSED: ["err.iniRefused", "path"],
  INI_LINE_BREAK: ["err.iniLineBreak"],
  INI_KEY_INVALID: ["err.iniKeyInvalid", "key"],
  CATALOG_INVALID: ["err.catalogInvalid"],
  CATALOG_HTTP: ["err.catalogHttp", "status"],
};

/** A code anywhere in the text (an error may come wrapped), and the values after it. */
const CODE_IN_TEXT = /\b([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)\b(?:\|([^\r\n]*))?/g;

export function formatBackendError(lang: Lang, raw: unknown): string {
  const s = raw instanceof Error ? raw.message : String(raw);
  for (const match of s.matchAll(CODE_IN_TEXT)) {
    const coded = own(CODED_ERRORS, match[1]);
    if (!coded) continue;
    const [key, ...names] = coded;
    const parts = (match[2] ?? "").split("|");
    const params: Record<string, string> = {};
    names.forEach((name, i) => {
      const last = i === names.length - 1;
      const value = (last ? parts.slice(i).join("|") : parts[i] ?? "").trim();
      params[name] = name === "detail" ? formatBackendError(lang, value) : value;
    });
    if (match[1] === "GITHUB_RATE_LIMIT" && !params.minutes) params.minutes = "60";
    return t(lang, key, params);
  }
  return s;
}

/** The emulator that cannot start without Microsoft's Visual C++ runtime, when that is the error. */
export function missingRuntimeFor(raw: unknown): string | null {
  return /\bEMU_VCREDIST\|([^|\r\n]+)/.exec(raw instanceof Error ? raw.message : String(raw))?.[1] ?? null;
}

/**
 * What the progress banner says. Mango's own words come from the backend as a key and the values
 * it names, worded here in the interface language; a game's tool is shown as it speaks.
 */
export function progressText(
  lang: Lang,
  ev: Pick<ProgressEvent, "message" | "key" | "values">
): string {
  if (!ev.key || !Object.hasOwn(DICT.fr, ev.key)) return ev.message;
  const numbers = new Intl.NumberFormat(lang, { maximumFractionDigits: 1 });
  const params: Record<string, string> = {};
  for (const [name, value] of Object.entries(ev.values ?? {})) {
    params[name] = typeof value === "number" ? numbers.format(value) : String(value);
  }
  return t(lang, ev.key as TranslationKey, params);
}

/** Catalog texts in the UI language: English ones come from `catalog.json` when provided. */
export function localizeCatalogItem(
  lang: Lang,
  item: Pick<CatalogItem, "description" | "description_en" | "tags" | "tags_en">
): { description: string; tags: string[] } {
  if (lang === "en") {
    return {
      description: item.description_en || item.description,
      tags: item.tags_en && item.tags_en.length > 0 ? item.tags_en : item.tags,
    };
  }
  return { description: item.description, tags: item.tags };
}
