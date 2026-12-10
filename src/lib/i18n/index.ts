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
      str = str.replaceAll(`{${k}}`, String(v));
    }
  }
  return str;
}

/**
 * Coded backend errors, `CODE` or `CODE|value|value...`: the key that words each one, then the
 * names of its values in order. The last value takes the rest of the line, `|` included, and a
 * value named `detail` may itself be a coded error.
 */
const CODED_ERRORS: Record<string, readonly [TranslationKey, ...string[]]> = {
  UAC_CANCELLED: ["err.uacCancelled"],
  ALREADY_RUNNING: ["err.alreadyRunning"],
  NOT_RUNNING: ["err.notRunning"],
  GAME_RUNNING: ["err.gameRunning"],
  GAME_BUSY: ["err.gameBusy"],
  PATH_NOT_ALLOWED: ["err.pathNotAllowed"],
  NO_API_KEY: ["err.noApiKey"],
  NO_SAVES_DIR: ["err.noSavesDir"],
  NO_SAVE_FILES: ["err.noSaveFiles"],
  INVALID_GAME_ID: ["err.invalidGameId"],
  INVALID_REQUEST: ["err.invalidRequest"],
  REINSTALL_NOT_NEEDED: ["err.reinstallNotNeeded"],
  REINSTALL_DIR_IN_USE: ["err.reinstallDirInUse", "dir"],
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
  PREPARE_STOPPED: ["err.prepareStopped"],
  PREPARE_NONE: ["err.prepareNone"],
  PREPARE_PROGRAM_REFUSED: ["err.prepareProgramRefused", "path"],
  PREPARE_PROGRAM_MISSING: ["err.prepareProgramMissing", "path"],
  PROGRAM_START_FAILED: ["err.programStartFailed", "path", "detail"],
  PREPARE_INPUT_MISSING: ["err.prepareInputMissing", "label"],
  PREPARE_INPUT_INVALID: ["err.prepareInputInvalid", "label"],
  PREPARE_PATH_NOT_FOUND: ["err.preparePathNotFound", "path", "label"],
  PREPARE_FOLDER_NOT_FOUND: ["err.prepareFolderNotFound", "path", "label"],
  PREPARE_FILE_NOT_FOUND: ["err.prepareFileNotFound", "path", "label"],
  NUP_INCOMPLETE: ["err.nupIncomplete", "found", "want"],
  EMU_ROM_MISSING: ["err.emuRomMissing", "path"],
  EMU_ENGINE_CHECK: ["err.emuEngineCheck"],
  EMU_ENGINE_SIGNATURE: ["err.emuEngineSignature"],
  EMU_ENGINE_FAILED: ["err.emuEngineFailed", "detail"],
};

/** A code anywhere in the text (an error may come wrapped), and the values after it. */
const CODE_IN_TEXT = /\b([A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+)\b(?:\|([^\r\n]*))?/g;

export function formatBackendError(lang: Lang, raw: unknown): string {
  const s = raw instanceof Error ? raw.message : String(raw);
  if (s === "Jeu introuvable" || s === "Game not found") {
    return t(lang, "err.gameNotFound");
  }
  const exe = /^Executable not found: (.+)$/.exec(s);
  if (exe) return t(lang, "err.exeNotFound", { path: exe[1] });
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
