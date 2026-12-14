import { cartridgeId } from "./platforms";
import type { CatalogItem, CatalogItemStatus, GameEntry } from "../types/mango";

/** Every catalog project of one game on one console. */
export interface CatalogGroup {
  key: string;
  platform: string;
  /** The game's name, without a project name some entries carry in parentheses. */
  name: string;
  /** Recommended project first. */
  items: CatalogItem[];
}

/** Projects Mango drives with a dedicated adapter (settings, mods, updates). */
const DEDICATED_ADAPTERS = new Set([
  "totk_recomp",
  "dkb_recomp",
  "mkw_recomp",
  "odyssey_recomp",
  "longshot",
  "las_recomp",
]);

/**
 * What tells a game's title apart: its letters and digits in every script ("スーパーマリオ64" and
 * "マリオカート64" are two games), without Latin accents, case or a project name in parentheses.
 * Keeping Latin letters only reduced such titles to "64", or to nothing, and merged distinct
 * games into one tile. A title with no letter or digit at all keeps its raw form.
 */
export function normalizedTitle(name: string): string {
  const key = name
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .normalize("NFC")
    .toLowerCase()
    .replace(/\([^)]*\)/g, " ")
    .replace(/[^\p{L}\p{M}\p{N}]+/gu, "");
  return key || name.trim().toLowerCase();
}

/** Same game on the same console, whatever the project ("(HeyListen)" suffixes ignored). */
export function gameKey(item: { platform: string; name: string }): string {
  return `${item.platform}|${normalizedTitle(item.name)}`;
}

/**
 * The project a game of the library comes from, as the catalog names it, else as its repository
 * does: three Ocarina of Time on a Switch 2 are told apart by it. None when it is the game's own name.
 */
export function projectOf(game: GameEntry, catalog: CatalogItem[]): string | null {
  const repo = game.repo?.toLowerCase();
  if (!repo) return null;
  const project =
    catalog.find((item) => item.repo.toLowerCase() === repo)?.project_name ||
    game.repo?.split("/").pop() ||
    null;
  return project && normalizedTitle(project) !== normalizedTitle(game.name) ? project : null;
}

/**
 * The recomp of an emulated game, as the player has it: the same cartridge on the N64, whatever its
 * region, a project that starts on this very disc of theirs on the GameCube, the same game on the
 * Wii U.
 */
export function recompOf(game: GameEntry, catalog: CatalogItem[]): CatalogItem | undefined {
  const code = game.rom?.game_code?.toUpperCase();
  if (game.adapter !== "emulated" || !code) return undefined;
  if (game.platform === "Wii U") return catalog.find((item) => gameKey(item) === gameKey(game));
  if (game.platform === "GameCube") {
    return catalog.find((item) => item.disc?.ids.some((id) => id.split("@")[0] === code));
  }
  const cart = game.platform === "N64" ? cartridgeId(code) : "";
  return cart ? catalog.find((item) => item.n64_ids?.includes(cart)) : undefined;
}

/** The project's author: owner of its repository. */
export function projectAuthor(item: CatalogItem): string {
  const parts = item.repo.replace(/^forgejo:/, "").split("/");
  return parts.length >= 2 ? parts[parts.length - 2] : item.repo;
}

/** The library's game of a project, if it is installed: "Reinstall" goes over its own folder. */
export function installedGame(library: GameEntry[], item: CatalogItem): GameEntry | undefined {
  const repo = item.repo.toLowerCase();
  return library.find((g) => !g.hidden && g.repo?.toLowerCase() === repo);
}

export function isUnavailableStatus(status?: CatalogItemStatus): boolean {
  return status?.state === "not_found" || status?.state === "no_release";
}

/**
 * Groups catalog items by game. Groups keep the order of their first item in `items`
 * (already sorted by availability and popularity); inside a group the recommended project
 * comes first: installable, then the one the catalog puts forward, then Mango's own catalog
 * before the player's, then dedicated Mango support, then a stable release, then popularity
 * (catalog order).
 */
export function groupCatalog(
  items: CatalogItem[],
  status: Record<string, CatalogItemStatus>
): CatalogGroup[] {
  const order = new Map(items.map((item, i) => [item.id, i]));
  const rank = (item: CatalogItem): number[] => [
    isUnavailableStatus(status[item.id]) ? 1 : 0,
    item.recommended ? 0 : 1,
    item.added ? 1 : 0,
    DEDICATED_ADAPTERS.has(item.adapter) ? 0 : 1,
    status[item.id]?.prerelease ? 1 : 0,
    order.get(item.id) ?? 0,
  ];
  const compare = (a: CatalogItem, b: CatalogItem) => {
    const ra = rank(a);
    const rb = rank(b);
    for (let i = 0; i < ra.length; i++) {
      if (ra[i] !== rb[i]) return ra[i] - rb[i];
    }
    return 0;
  };

  const groups = new Map<string, CatalogItem[]>();
  for (const item of items) {
    const key = gameKey(item);
    const list = groups.get(key);
    if (list) list.push(item);
    else groups.set(key, [item]);
  }
  return [...groups.entries()].map(([key, list]) => ({
    key,
    platform: list[0].platform,
    // The shortest name is the plain title ("… Ocarina of Time", not "… (HeyListen)")
    name: list.reduce((a, b) => (b.name.length < a.name.length ? b : a)).name,
    items: [...list].sort(compare),
  }));
}
