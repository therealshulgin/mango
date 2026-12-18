import type { DumpFolder } from "../types/mango";
import { t, tCount, type Lang } from "./i18n";
import type { Platform } from "./platforms";

/** The games of a console in a folder, of those its emulator plays. */
export function gamesOf(folder: DumpFolder, platform: Platform): number {
  switch (platform) {
    case "N64":
      return folder.n64_roms;
    case "SNES":
      return folder.snes_roms ?? 0;
    case "NES":
      return folder.nes_roms ?? 0;
    case "GameCube":
      return folder.gamecube ?? 0;
    case "Wii":
      return folder.wii ?? 0;
    case "Wii U":
      return folder.wiiu ?? 0;
    case "Switch":
      return (folder.packages ?? 0) + (folder.extracted ?? 0);
    case "Switch 2":
      return (folder.nup ?? 0) + (folder.packages ?? 0) + (folder.extracted ?? 0);
    default:
      return 0;
  }
}

/** What a dump folder holds: "263 ROM N64 · 1810 ROM SNES · 4 .nup · prod.keys". */
export function dumpsOf(lang: Lang, f: DumpFolder): string {
  const parts = [
    f.n64_roms > 0 ? tCount(lang, "setup.n64Roms", f.n64_roms) : "",
    (f.snes_roms ?? 0) > 0 ? tCount(lang, "setup.snesRoms", f.snes_roms ?? 0) : "",
    (f.nes_roms ?? 0) > 0 ? tCount(lang, "setup.nesRoms", f.nes_roms ?? 0) : "",
    (f.gamecube ?? 0) > 0 ? tCount(lang, "setup.gamecube", f.gamecube ?? 0) : "",
    (f.wii ?? 0) > 0 ? tCount(lang, "setup.wii", f.wii ?? 0) : "",
    (f.wiiu ?? 0) > 0 ? tCount(lang, "setup.wiiu", f.wiiu ?? 0) : "",
    (f.wiiu_locked ?? 0) > 0 ? tCount(lang, "setup.wiiuLocked", f.wiiu_locked ?? 0) : "",
    f.nup > 0 ? t(lang, "setup.nup", { count: f.nup }) : "",
    f.packages > 0 ? t(lang, "setup.packages", { count: f.packages }) : "",
    f.iso > 0 ? t(lang, "setup.iso", { count: f.iso }) : "",
    f.extracted > 0 ? tCount(lang, "setup.extracted", f.extracted) : "",
    f.keys ? "prod.keys" : "",
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : t(lang, "setup.noDump");
}
