import type { GameEntry } from "../types/mango";

export type LibrarySortMode = "default" | "recent" | "playtime" | "title";

export const LIBRARY_SORT_MODES: readonly LibrarySortMode[] = [
  "default",
  "recent",
  "playtime",
  "title",
];

export function normalizeSortMode(raw?: string | null): LibrarySortMode {
  switch (raw) {
    case "recent":
    case "playtime":
    case "title":
      return raw;
    default:
      return "default";
  }
}

export function nextSortMode(current: LibrarySortMode): LibrarySortMode {
  const idx = LIBRARY_SORT_MODES.indexOf(current);
  return LIBRARY_SORT_MODES[(idx + 1) % LIBRARY_SORT_MODES.length];
}

export type SortableGame = Pick<
  GameEntry,
  "name" | "favorite" | "last_played" | "playtime_seconds" | "platform"
>;

function compareNames(a: SortableGame, b: SortableGame): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: "base", numeric: true });
}

function compareRecentDesc(a: SortableGame, b: SortableGame): number {
  const la = a.last_played ?? "";
  const lb = b.last_played ?? "";
  if (la === lb) return 0;
  if (!la) return 1;
  if (!lb) return -1;
  return lb.localeCompare(la);
}

function compareFavoriteFirst(a: SortableGame, b: SortableGame): number {
  const fa = a.favorite ? 1 : 0;
  const fb = b.favorite ? 1 : 0;
  return fb - fa;
}

/**
 * Sorts visible library entries according to `mode`.
 * - `default`: pins favorites first while preserving backend order inside each group.
 * - `recent`: most recently played first, unplayed last.
 * - `playtime`: highest playtime first.
 * - `title`: alphabetical by game title (A -> Z).
 */
export function sortVisibleGames<T extends SortableGame>(
  games: readonly T[],
  mode: LibrarySortMode
): T[] {
  const out = [...games];
  switch (mode) {
    case "default":
      out.sort((a, b) => compareFavoriteFirst(a, b));
      break;
    case "recent":
      out.sort(
        (a, b) =>
          compareRecentDesc(a, b) ||
          compareFavoriteFirst(a, b) ||
          compareNames(a, b)
      );
      break;
    case "playtime":
      out.sort(
        (a, b) =>
          b.playtime_seconds - a.playtime_seconds ||
          compareFavoriteFirst(a, b) ||
          compareRecentDesc(a, b) ||
          compareNames(a, b)
      );
      break;
    case "title":
      out.sort(
        (a, b) => compareNames(a, b) || a.platform.localeCompare(b.platform)
      );
      break;
  }
  return out;
}
