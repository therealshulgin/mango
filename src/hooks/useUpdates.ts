import React, { useCallback, useMemo, useState } from "react";
import { api } from "../lib/api";
import { formatBackendError, t, tCount, type Lang } from "../lib/i18n";
import { isConsoleShown } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import { sortByUpdate } from "../lib/updates";
import type { GameEntry, MangoConfig, UpdateInfo } from "../types/mango";

interface UseUpdatesParams {
  configRef: React.RefObject<MangoConfig>;
  consoleGames: GameEntry[];
  lang: Lang;
  showToast: (msg: string) => void;
}

/**
 * Update state for installed games: results by game id, pending count for the active consoles,
 * the updates window open state, and single/all update checks.
 */
export function useUpdates({
  configRef,
  consoleGames,
  lang,
  showToast,
}: UseUpdatesParams) {
  const [updates, setUpdates] = useState<Record<string, UpdateInfo>>({});
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updatesOpen, setUpdatesOpen] = useState(false);

  // As the updates window counts them: a game taken out of the library, or of a console turned
  // off, is no longer one
  const updateCount = useMemo(
    () => sortByUpdate(consoleGames, updates).pending.length,
    [consoleGames, updates]
  );

  const handleCheckUpdates = useCallback(async () => {
    sounds.tick();
    setCheckingUpdates(true);
    try {
      const map = await api.checkAllUpdates();
      setUpdates(map);
      // As the updates window counts them: a console turned off has none
      const shown = (await api.getLibrary()).filter((g) => isConsoleShown(configRef.current, g));
      const { tracked, pending, unchecked } = sortByUpdate(shown, map);
      showToast(
        pending.length > 0
          ? t(lang, "toast.updatesAvailable", { count: pending.length })
          : unchecked.length > 0
            ? tCount(lang, "toast.notChecked", unchecked.length)
            : t(lang, tracked.length > 0 ? "toast.allUpToDate" : "upd.noTrackedGames")
      );
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setCheckingUpdates(false);
    }
  }, [configRef, lang, showToast]);

  const handleCheckOneUpdate = useCallback(
    async (gameId: string) => {
      try {
        const info = await api.checkGameUpdate(gameId);
        setUpdates((prev) => ({ ...prev, [gameId]: info }));
        showToast(
          info.has_update
            ? t(lang, "toast.newVersion", { ver: info.latest_version })
            : t(lang, "toast.alreadyUpToDate", { ver: info.latest_version })
        );
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const markUpToDate = useCallback((gameId: string) => {
    setUpdates((prev) =>
      prev[gameId] ? { ...prev, [gameId]: { ...prev[gameId], has_update: false } } : prev
    );
  }, []);

  return {
    updates,
    setUpdates,
    checkingUpdates,
    setCheckingUpdates,
    updatesOpen,
    setUpdatesOpen,
    updateCount,
    handleCheckUpdates,
    handleCheckOneUpdate,
    markUpToDate,
  };
}
