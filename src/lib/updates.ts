import type { GameEntry, UpdateInfo } from "../types/mango";

/**
 * What a check of the updates tells of each game. Its message and the updates window both go by
 * this: a game that got no answer is not up to date, nobody knows.
 */
export function sortByUpdate(library: GameEntry[], updates: Record<string, UpdateInfo>) {
  // Neither a game taken out of the library nor one whose drive is unplugged is asked for
  const tracked = library.filter((g) => !g.hidden && !g.offline && Boolean(g.repo));
  return {
    tracked,
    pending: tracked.filter((g) => updates[g.id]?.has_update),
    upToDate: tracked.filter((g) => updates[g.id]?.has_update === false),
    unchecked: tracked.filter((g) => !updates[g.id]),
  };
}
