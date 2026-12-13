import type { CatalogItem, GameEntry } from "../types/mango";

/** Setups whose launcher Mango skips with a variable rather than a command (`recomp_setup`). */
const SKIPPED_BY_VARIABLE = ["dkc", "fzerorecomp"];

/**
 * True when Mango starts `game` past its project's own screen (`launcher::direct_args`):
 * LASRecomp, or a project whose catalog entry has the command for it or the disc it starts on, or a
 * setup Mango knows. Its sheet then offers to open that screen, for its menu or its settings.
 */
export function skipsProjectScreen(game: GameEntry, catalog: CatalogItem[]): boolean {
  if (game.adapter === "las_recomp") return true;
  const repo = game.repo?.toLowerCase();
  const item = repo ? catalog.find((entry) => entry.repo.toLowerCase() === repo) : undefined;
  return Boolean(item?.play_args?.length || item?.disc || (item?.setup && SKIPPED_BY_VARIABLE.includes(item.setup)));
}
