import type { GameEntry, MangoConfig } from "../types/mango";
import type { TranslationKey } from "./i18n";
import { LINUX } from "./system";

/** Consoles Mango knows, newest first: catalog sections and filters follow this order. */
export const PLATFORMS = ["Switch 2", "Switch", "Wii U", "Wii", "GameCube", "N64", "SNES", "NES"] as const;

export type Platform = (typeof PLATFORMS)[number];
export type PlatformFilterValue = "all" | Platform;

/** Full console names, for section titles and messages. */
export const PLATFORM_TITLES: Record<Platform, string> = {
  "Switch 2": "Nintendo Switch 2",
  Switch: "Nintendo Switch",
  "Wii U": "Nintendo Wii U",
  Wii: "Nintendo Wii",
  GameCube: "Nintendo GameCube",
  N64: "Nintendo 64",
  SNES: "Super Nintendo",
  NES: "Nintendo Entertainment System",
};

/** The consoles a first launch shows; the others are turned on in the settings. */
export const FIRST_CONSOLES: Platform[] = ["Switch", "Switch 2"];

/** Consoles whose emulation is still young: said beside it, and on its games. Their recomps are not. */
const EXPERIMENTAL_EMULATION: string[] = ["Switch 2"];
export const isExperimentalEmulation = (platform: string) => EXPERIMENTAL_EMULATION.includes(platform);
export const isExperimentalGame = (game: Pick<GameEntry, "platform" | "adapter">) =>
  game.adapter === "emulated" && isExperimentalEmulation(game.platform);

/** Consoles whose ROMs Mango can play, through its own engine for each. On Linux, the SNES and
 * the NES (ares) stay Windows-only until upstream publishes official Linux builds. */
export const EMULATED_PLATFORMS: Platform[] = LINUX
  ? ["Switch 2", "Switch", "Wii U", "Wii", "GameCube", "N64"]
  : ["Switch 2", "Switch", "Wii U", "Wii", "GameCube", "N64", "SNES", "NES"];

/** The engine Mango installs for each console it emulates, credited in the settings. */
export const EMULATION_ENGINES: Partial<Record<Platform, string>> = {
  "Switch 2": "Lichii",
  Switch: "Eden",
  "Wii U": "Cemu",
  Wii: "Dolphin",
  GameCube: "Dolphin",
  N64: "gopher64",
  SNES: "ares",
  NES: "ares",
};

/** What a controller does in a game beyond the game's own buttons: the texts to show. */
export function playHints(game: GameEntry, nintendoPad: boolean): TranslationKey[] {
  if (game.adapter !== "emulated") {
    if (game.needs_prepare) return [];
    return [nintendoPad ? "drawer.holdNintendo" : "drawer.holdOther"];
  }
  const hints: TranslationKey[] = [nintendoPad ? "drawer.quitNintendo" : "drawer.quitOther"];
  // Some games keep a map or a bag on the GamePad's screen: Cemu shows it in the place of the TV's
  if (game.platform === "Wii U") {
    hints.push(nintendoPad ? "drawer.gamepadScreenNintendo" : "drawer.gamepadScreenOther");
  }
  return hints;
}

type ConsoleChoice = Pick<MangoConfig, "recomp_consoles" | "emulated_consoles">;

/** Consoles whose recomps the settings show: all of them for settings older than this choice,
 * until the first scan settles them. */
export function recompConsoles(config: ConsoleChoice): string[] {
  return config.recomp_consoles ?? [...PLATFORMS];
}

/** The consoles whose emulation is on, of those this system plays: settings brought from Windows name more. */
const emulatedConsoles = (config: ConsoleChoice): string[] =>
  config.emulated_consoles.filter((p) => (EMULATED_PLATFORMS as string[]).includes(p));

const isPlatform = (name: string): name is Platform =>
  (PLATFORMS as readonly string[]).includes(name);

/**
 * A game of a console the settings show: its recomps, or its emulation. A recomp of a console Mango
 * does not know, which an added catalog may bring, always shows: no setting could bring it back.
 */
export function isConsoleShown(
  config: ConsoleChoice,
  game: { platform: string; adapter?: string }
): boolean {
  return game.adapter === "emulated"
    ? emulatedConsoles(config).includes(game.platform)
    : !isPlatform(game.platform) || recompConsoles(config).includes(game.platform);
}

/** The consoles the settings show, recomps or emulation, in Mango's order. */
export function shownPlatforms(config: ConsoleChoice): Platform[] {
  return PLATFORMS.filter(
    (p) => recompConsoles(config).includes(p) || emulatedConsoles(config).includes(p)
  );
}

/** `list` with `console` in or out, in Mango's order. Those of a later Mango stay, for when it is back. */
export function withConsole(list: string[], console: string, on: boolean): string[] {
  const next = new Set(list);
  if (on) next.add(console);
  else next.delete(console);
  return [...PLATFORMS.filter((p) => next.has(p)), ...[...next].filter((p) => !isPlatform(p))];
}

/** Two-letter cartridge ID of an N64 game code ("NSMP" gives "SM"), the same in every region. */
export function cartridgeId(gameCode?: string | null): string {
  return gameCode && gameCode.length >= 3 ? gameCode.slice(1, 3) : "";
}

/** Counts per filter value ("all" included) for a list of items with a `platform`. */
export function countByPlatform(
  items: { platform: string }[]
): Record<PlatformFilterValue, number> {
  const counts: Record<PlatformFilterValue, number> = {
    all: items.length,
    "Switch 2": 0,
    Switch: 0,
    "Wii U": 0,
    Wii: 0,
    GameCube: 0,
    N64: 0,
    SNES: 0,
    NES: 0,
  };
  for (const item of items) {
    if ((PLATFORMS as readonly string[]).includes(item.platform)) {
      counts[item.platform as Platform] += 1;
    }
  }
  return counts;
}
