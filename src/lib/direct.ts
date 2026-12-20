import type { CatalogItem, GameEntry } from "../types/mango";

/**
 * Setups whose own screen Mango skips without a command in the catalog (`recomp_setup`): with a variable, or
 * by starting the game they built.
 */
const SKIPPED = ["dkc", "fzerorecomp", "wind-waker-hd", "nsmbu", "dkr-r", "nesrecomp"];

/**
 * True when Mango starts `game` past its project's own screen (`launcher::direct_args`):
 * LASRecomp, or a project whose catalog entry has the command for it or the disc it starts on, or a
 * setup Mango knows. Its sheet then offers to open that screen, for its menu or its settings.
 */
export function skipsProjectScreen(game: GameEntry, catalog: CatalogItem[]): boolean {
  if (game.adapter === "las_recomp") return true;
  const repo = game.repo?.toLowerCase();
  const item = repo ? catalog.find((entry) => entry.repo.toLowerCase() === repo) : undefined;
  return Boolean(item?.play_args?.length || item?.disc || (item?.setup && SKIPPED.includes(item.setup)));
}
