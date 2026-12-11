/**
 * Two-step confirmations (delete a save backup or a mod, restore, remove or reinstall a game): the second
 * press only counts once this delay has passed since the first one. The second click of a
 * double-click (500 ms at most on Windows) or a held key's repeat comes sooner, and used to
 * confirm on its own.
 */
export const CONFIRM_DELAY_MS = 600;

/** True when a confirmation armed at `armedAt` (ms) may be confirmed at `now`. */
export function isDeliberateConfirm(armedAt: number, now: number = Date.now()): boolean {
  return now - armedAt >= CONFIRM_DELAY_MS;
}
