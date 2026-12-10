import type { CatalogItem } from "../../types/mango";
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

export function formatBackendError(lang: Lang, raw: unknown): string {
  const s = raw instanceof Error ? raw.message : String(raw);
  if (s.includes("UAC_CANCELLED")) return t(lang, "err.uacCancelled");
  if (s.includes("ALREADY_RUNNING")) return t(lang, "err.alreadyRunning");
  if (s.includes("NOT_RUNNING")) return t(lang, "err.notRunning");
  if (s.includes("GAME_RUNNING")) return t(lang, "err.gameRunning");
  if (s.includes("GAME_BUSY")) return t(lang, "err.gameBusy");
  if (s.includes("PATH_NOT_ALLOWED")) return t(lang, "err.pathNotAllowed");
  if (s.includes("NO_API_KEY")) return t(lang, "err.noApiKey");
  if (s.includes("NO_SAVES_DIR")) return t(lang, "err.noSavesDir");
  if (s.includes("NO_SAVE_FILES")) return t(lang, "err.noSaveFiles");
  if (s.includes("REINSTALL_NOT_NEEDED")) return t(lang, "err.reinstallNotNeeded");
  if (s.includes("EMU_ENGINE_CHECK")) return t(lang, "err.emuEngineCheck");
  if (s.includes("EMU_ENGINE_SIGNATURE")) return t(lang, "err.emuEngineSignature");
  const emu = /(EMU_ROM_MISSING|EMU_ENGINE_FAILED)(?:\|([^\r\n]*))?/.exec(s);
  if (emu) {
    return emu[1] === "EMU_ROM_MISSING"
      ? t(lang, "err.emuRomMissing", { path: (emu[2] ?? "").trim() })
      : t(lang, "err.emuEngineFailed", { detail: (emu[2] ?? "").trim() });
  }
  if (s === "Jeu introuvable" || s === "Game not found") {
    return t(lang, "err.gameNotFound");
  }
  const exe = /^Executable not found: (.+)$/.exec(s);
  if (exe) return t(lang, "err.exeNotFound", { path: exe[1] });
  // Coded backend errors: `CODE|value`
  const coded =
    /(RELEASE_REPO_NOT_FOUND|RELEASE_NONE|RELEASE_NO_WINDOWS|GITHUB_RATE_LIMIT|INSTALL_NO_EXE|REINSTALL_DIR_IN_USE|INSTALL_DIR_IN_USE)\|([^\r\n]*)/.exec(
      s
    );
  if (coded) {
    const value = coded[2].trim();
    switch (coded[1]) {
      case "RELEASE_REPO_NOT_FOUND":
        return t(lang, "err.releaseRepoNotFound", { repo: value });
      case "RELEASE_NONE":
        return t(lang, "err.releaseNone", { repo: value });
      case "RELEASE_NO_WINDOWS":
        return t(lang, "err.releaseNoWindows", { repo: value });
      case "GITHUB_RATE_LIMIT":
        return t(lang, "err.githubRateLimit", { minutes: value || "60" });
      case "INSTALL_NO_EXE":
        return t(lang, "err.installNoExe", { dir: value });
      case "INSTALL_DIR_IN_USE":
        return t(lang, "err.installDirInUse", { dir: value });
      case "REINSTALL_DIR_IN_USE":
        return t(lang, "err.reinstallDirInUse", { dir: value });
    }
  }
  return s;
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
