import { useEffect, useRef } from "react";
import { api } from "../lib/api";
import { formatBackendError, type Lang } from "../lib/i18n";
import type { GameEntry } from "../types/mango";

interface UseWaitingParams {
  configLoaded: boolean;
  library: GameEntry[];
  handleLaunch: (game: GameEntry) => Promise<void>;
  showToast: (msg: string) => void;
  lang: Lang;
}

/**
 * What came while Mango had no page, there for a game alone: the game of a desktop shortcut that did not
 * start by itself, started from here as from the library (its preparation opens, what it lacks is
 * said), why a game ended as it started, or what was to be told as it did. And what became of the
 * player's own files, when one was damaged.
 */
export function useWaiting({ configLoaded, library, handleLaunch, showToast, lang }: UseWaitingParams) {
  const latest = useRef({ library, handleLaunch, showToast, lang });
  latest.current = { library, handleLaunch, showToast, lang };

  useEffect(() => {
    if (!configLoaded) return;
    let left = false;
    let stop: (() => void) | undefined;
    const take = async () => {
      const { game: id, error, note, files } = await api.takeWaiting();
      const { library, handleLaunch, showToast, lang } = latest.current;
      const game = id ? library.find((g) => g.id === id) : undefined;
      const told = [error ?? note, ...files].filter(Boolean);
      if (told.length > 0) showToast(told.map((word) => formatBackendError(lang, word)).join(" "));
      if (game) void handleLaunch(game);
      else if (id) showToast(formatBackendError(lang, "GAME_NOT_FOUND"));
    };
    api
      .onWaiting(() => void take().catch(() => {}))
      .then((fn) => {
        if (left) fn();
        else stop = fn;
      })
      .catch(() => {});
    take().catch(() => {});
    return () => {
      left = true;
      stop?.();
    };
  }, [configLoaded]);
}
