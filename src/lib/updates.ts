import type { GameEntry, ProgressEvent, UpdateInfo } from "../types/mango";

/**
 * The end of an operation the window saw fail. Its report can be copied only when Mango kept one: the
 * failure Mango told of itself, never an error the window was given alone (another operation under way,
 * the game running), which the report of an older failure would not be about.
 */
export function failedEvent(prev: ProgressEvent | null, failed: ProgressEvent): ProgressEvent {
  return { ...failed, reportable: prev?.game_id === failed.game_id && prev?.reportable === true };
}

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
