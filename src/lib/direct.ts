import type { CatalogItem, GameEntry } from "../types/mango";

/**
 * True when Mango starts `game` past its project's own screen (`launcher::direct_args`):
 * LASRecomp, or a project whose catalog entry has the command for it. Its sheet then offers to
 * open that screen, for its menu or its settings.
 */
export function skipsProjectScreen(game: GameEntry, catalog: CatalogItem[]): boolean {
  if (game.adapter === "las_recomp") return true;
  const repo = game.repo?.toLowerCase();
  return Boolean(repo && catalog.find((item) => item.repo.toLowerCase() === repo)?.play_args?.length);
}
