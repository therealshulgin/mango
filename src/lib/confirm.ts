/**
 * Two-step confirmations (delete a save backup or a mod, restore, remove or reinstall a game): the second
 * press only counts once this delay has passed since the first one. The second click of a
 * double-click (500 ms at most on Windows) comes sooner, and used to confirm on its own.
 */
export const CONFIRM_DELAY_MS = 600;

/** True when a confirmation armed at `armedAt` (ms) may be confirmed at `now`. */
export function isDeliberateConfirm(armedAt: number, now: number = Date.now()): boolean {
  return now - armedAt >= CONFIRM_DELAY_MS;
}

/**
 * Enter held down presses a button once. The key repeats thirty times a second, and the browser makes a
 * click of each: once the delay above had passed, they confirmed by themselves, and a save backup was
 * gone. In a field, Enter is left alone.
 */
export function pressEnterOnce(): void {
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key !== "Enter" || !e.repeat) return;
      const field = e.target instanceof Element && e.target.closest("input, textarea, select");
      if (!field) e.preventDefault();
    },
    true
  );
}
