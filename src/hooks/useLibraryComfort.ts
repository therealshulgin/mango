import React, { useCallback } from "react";
import { api } from "../lib/api";
import { toggleGameInCollection } from "../lib/collections";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import type { LibrarySortMode } from "../lib/librarySort";
import { pickRandomIndex } from "../lib/libraryStatus";
import { sounds } from "../lib/sounds";
import type { CompletionStatus, GameCollection, GameEntry, LinuxGameOptions, MangoConfig } from "../types/mango";
import type { PersistConfig } from "./useSettingsActions";

interface UseLibraryComfortParams {
  lang: Lang;
  showToast: (msg: string) => void;
  /** Every change of the library goes through it: the game the player is on stays chosen. */
  updateLib: React.Dispatch<React.SetStateAction<GameEntry[]>>;
  persistConfig: PersistConfig;
  configRef: React.RefObject<MangoConfig>;
  visibleGames: GameEntry[];
  selectedIdx: number;
  setSelectedIdx: React.Dispatch<React.SetStateAction<number>>;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
}

/** What the library's comfort asks of Mango: favorites, progress, a game at random, sorting, groups, Steam, removal. */
export function useLibraryComfort({
  lang,
  showToast,
  updateLib,
  persistConfig,
  configRef,
  visibleGames,
  selectedIdx,
  setSelectedIdx,
  setDetailGameId,
}: UseLibraryComfortParams) {
  const handleToggleFavorite = useCallback(
    async (game: GameEntry) => {
      sounds.tick();
      try {
        const lib = await api.toggleGameFavorite(game.id);
        updateLib(lib);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast, updateLib]
  );

  const handleSetCompletionStatus = useCallback(
    async (gameId: string, status: CompletionStatus | null) => {
      try {
        const lib = await api.setGameCompletionStatus(gameId, status);
        updateLib(lib);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast, updateLib]
  );

  const handlePickRandomGame = useCallback(() => {
    const nextIdx = pickRandomIndex(visibleGames.length, selectedIdx);
    if (nextIdx < 0) return;
    setSelectedIdx(nextIdx);
    const picked = visibleGames[nextIdx];
    if (picked) {
      showToast(t(lang, "toast.randomPicked", { name: picked.name }));
    }
  }, [visibleGames, selectedIdx, setSelectedIdx, showToast, lang]);

  const handleChangeSortMode = useCallback(
    (mode: LibrarySortMode) => {
      setSelectedIdx(0);
      void persistConfig({ ...configRef.current, library_sort: mode });
    },
    [configRef, persistConfig, setSelectedIdx]
  );

  const handleSaveCollections = useCallback(
    (next: GameCollection[]) => {
      void persistConfig({ ...configRef.current, collections: next });
    },
    [configRef, persistConfig]
  );

  const handleToggleGameCollection = useCallback(
    (collectionId: string, gameId: string) => {
      const next = toggleGameInCollection(
        configRef.current.collections ?? [],
        collectionId,
        gameId
      );
      void persistConfig({ ...configRef.current, collections: next });
    },
    [configRef, persistConfig]
  );

  const handleChangeLinuxGameOptions = useCallback(
    (gameId: string, opts: LinuxGameOptions) => {
      const now = configRef.current;
      const map = { ...(now.linux_game_options ?? {}) };
      if (!opts.mangohud && opts.gamescope_fps == null) {
        delete map[gameId];
      } else {
        map[gameId] = opts;
      }
      void persistConfig({ ...now, linux_game_options: map });
    },
    [configRef, persistConfig]
  );

  const handleAddGameToSteam = useCallback(
    async (game: GameEntry) => {
      sounds.confirm();
      try {
        const res = await api.addGameToSteam(game.id);
        showToast(
          t(
            lang,
            res.updated_profiles > 1
              ? "toast.gameAddedToSteamMany"
              : "toast.gameAddedToSteam",
            { name: game.name, count: res.updated_profiles }
          )
        );
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleRemoveGame = useCallback(
    async (game: GameEntry) => {
      try {
        sounds.back();
        const removedName = game.name;
        const lib = await api.removeGame(game.id);
        updateLib(lib);
        setDetailGameId(null);
        showToast(t(lang, "toast.removed", { name: removedName }));
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, setDetailGameId, showToast, updateLib]
  );

  return {
    handleToggleFavorite,
    handleSetCompletionStatus,
    handlePickRandomGame,
    handleChangeSortMode,
    handleSaveCollections,
    handleToggleGameCollection,
    handleChangeLinuxGameOptions,
    handleAddGameToSteam,
    handleRemoveGame,
  };
}
