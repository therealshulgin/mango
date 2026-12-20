import React, { useCallback, useEffect, useMemo } from "react";
import type { GameKind } from "../components/KindFilter";
import { baseName } from "../lib/api";
import { gameKey, projectOf } from "../lib/catalogGroups";
import { sortVisibleGames, type LibrarySortMode } from "../lib/librarySort";
import {
  hasAnyCompletionStatus,
  normalizeCompletionStatus,
  type StatusFilterValue,
} from "../lib/libraryStatus";
import {
  PLATFORMS,
  countByPlatform,
  isConsoleShown,
  recompConsoles,
  shownPlatforms,
  type PlatformFilterValue,
} from "../lib/platforms";
import { fold } from "../lib/text";
import type { CatalogItem, GameEntry, MangoConfig } from "../types/mango";

/**
 * Installed but never prepared: hidden unless the player shows them. A game that only needs to be
 * prepared again for a new release stays in the library, with its "To prepare" badge.
 */
const neverPrepared = (g: GameEntry) => g.needs_prepare && !g.prepared_version;

interface UseShownGamesParams {
  library: GameEntry[];
  config: MangoConfig;
  catalog: CatalogItem[];
  search: string;
  libraryPlatform: PlatformFilterValue;
  setLibraryPlatform: React.Dispatch<React.SetStateAction<PlatformFilterValue>>;
  libraryKind: GameKind;
  favoritesOnly: boolean;
  statusFilter: StatusFilterValue;
  activeCollectionId: string | null;
  setActiveCollectionId: React.Dispatch<React.SetStateAction<string | null>>;
  sortMode: LibrarySortMode;
  catalogPlatform: PlatformFilterValue;
  setCatalogPlatform: React.Dispatch<React.SetStateAction<PlatformFilterValue>>;
}

/** What the library and the catalog show: the consoles of the settings, the filters, the search. */
export function useShownGames({
  library,
  config,
  catalog,
  search,
  libraryPlatform,
  setLibraryPlatform,
  libraryKind,
  favoritesOnly,
  statusFilter,
  activeCollectionId,
  setActiveCollectionId,
  sortMode,
  catalogPlatform,
  setCatalogPlatform,
}: UseShownGamesParams) {
  const isShown = useCallback(
    (g: GameEntry) => !g.hidden && (config.show_unprepared || !neverPrepared(g)),
    [config.show_unprepared]
  );

  // The consoles the settings show, and their games
  const consoles = useMemo(() => shownPlatforms(config), [config]);
  const consoleGames = useMemo(() => library.filter((g) => isConsoleShown(config, g)), [library, config]);
  const unpreparedCount = useMemo(
    () => consoleGames.filter((g) => !g.hidden && neverPrepared(g)).length,
    [consoleGames]
  );
  // Games the library can show at all (hidden and, if asked, unprepared ones left out). An emulated
  // game stays beside its recomp: it used to vanish when one was installed, though the player had
  // turned emulation on. Its pill and the console tab's filter tell them apart
  const shownGames = useMemo(() => consoleGames.filter(isShown), [consoleGames, isShown]);
  const libraryPlatformCounts = useMemo(() => countByPlatform(shownGames), [shownGames]);
  const favoriteCount = useMemo(
    () =>
      shownGames.filter(
        (g) => (libraryPlatform === "all" || g.platform === libraryPlatform) && Boolean(g.favorite)
      ).length,
    [shownGames, libraryPlatform]
  );
  const collectionCounts = useMemo(() => {
    const visibleIds = new Set(
      shownGames
        .filter((g) => libraryPlatform === "all" || g.platform === libraryPlatform)
        .map((g) => g.id)
    );
    const counts: Record<string, number> = {};
    for (const col of config.collections ?? []) {
      let n = 0;
      for (const id of col.game_ids) {
        if (visibleIds.has(id)) n++;
      }
      counts[col.id] = n;
    }
    return counts;
  }, [shownGames, libraryPlatform, config.collections]);
  const hasAnyStatus = useMemo(
    () => hasAnyCompletionStatus(shownGames),
    [shownGames]
  );
  const libraryKindCounts = useMemo(() => {
    const ofConsole = shownGames.filter((g) => g.platform === libraryPlatform);
    const emulated = ofConsole.filter((g) => g.adapter === "emulated").length;
    return { all: ofConsole.length, recomp: ofConsole.length - emulated, emulated };
  }, [shownGames, libraryPlatform]);
  const kindFilterShown = libraryPlatform !== "all" && libraryKindCounts.emulated > 0;
  // The catalog of the consoles shown, and of those Mango does not know yet
  const shownCatalog = useMemo(
    () =>
      catalog.filter(
        (item) =>
          !(PLATFORMS as readonly string[]).includes(item.platform) ||
          recompConsoles(config).includes(item.platform)
      ),
    [catalog, config]
  );
  const catalogConsoles = useMemo(
    () => PLATFORMS.filter((p) => recompConsoles(config).includes(p)),
    [config]
  );
  // A console turned off takes its tab with it; a deleted collection clears its filter
  useEffect(() => {
    if (libraryPlatform !== "all" && !consoles.includes(libraryPlatform)) setLibraryPlatform("all");
    if (catalogPlatform !== "all" && !catalogConsoles.includes(catalogPlatform)) setCatalogPlatform("all");
    if (
      activeCollectionId &&
      !(config.collections ?? []).some((c) => c.id === activeCollectionId)
    ) {
      setActiveCollectionId(null);
    }
  }, [
    consoles,
    catalogConsoles,
    libraryPlatform,
    catalogPlatform,
    setLibraryPlatform,
    setCatalogPlatform,
    activeCollectionId,
    config.collections,
    setActiveCollectionId,
  ]);

  const activeCollectionIds = useMemo(() => {
    if (!activeCollectionId) return null;
    const col = (config.collections ?? []).find((c) => c.id === activeCollectionId);
    return col ? new Set(col.game_ids) : null;
  }, [activeCollectionId, config.collections]);

  const visibleGames = useMemo(() => {
    const q = fold(search.trim());
    const filtered = shownGames.filter((g) => {
      if (libraryPlatform !== "all" && g.platform !== libraryPlatform) return false;
      if (kindFilterShown && libraryKind !== "all") {
        if ((g.adapter === "emulated") !== (libraryKind === "emulated")) return false;
      }
      if (favoritesOnly && !g.favorite) return false;
      if (statusFilter !== "all" && normalizeCompletionStatus(g.completion_status) !== statusFilter) {
        return false;
      }
      if (activeCollectionIds && !activeCollectionIds.has(g.id)) return false;
      if (!q) return true;
      return (
        fold(g.name).includes(q) ||
        fold(g.platform).includes(q) ||
        (g.repo ? fold(g.repo).includes(q) : false)
      );
    });
    return sortVisibleGames(filtered, sortMode);
  }, [
    shownGames,
    search,
    libraryPlatform,
    kindFilterShown,
    libraryKind,
    favoritesOnly,
    statusFilter,
    activeCollectionIds,
    sortMode,
  ]);

  // What the player asked to see, whatever the library holds then: another is read from its beginning
  const listKey = JSON.stringify([
    search.trim(),
    libraryPlatform,
    libraryKind,
    favoritesOnly,
    statusFilter,
    activeCollectionId,
    sortMode,
  ]);

  // Two installed projects of the same game look alike: label each tile with its project. An
  // emulated game has its pill instead
  const projectLabels = useMemo(() => {
    const recomps = shownGames.filter((g) => g.adapter !== "emulated");
    const counts = new Map<string, number>();
    for (const g of recomps) counts.set(gameKey(g), (counts.get(gameKey(g)) ?? 0) + 1);
    const labels = new Map<string, string>();
    for (const g of recomps) {
      if ((counts.get(gameKey(g)) ?? 0) < 2) continue;
      labels.set(g.id, projectOf(g, catalog) || baseName(g.install_dir));
    }
    return labels;
  }, [shownGames, catalog]);

  return {
    consoles,
    consoleGames,
    unpreparedCount,
    shownGames,
    favoriteCount,
    collectionCounts,
    hasAnyStatus,
    libraryPlatformCounts,
    libraryKindCounts,
    kindFilterShown,
    shownCatalog,
    catalogConsoles,
    visibleGames,
    listKey,
    projectLabels,
  };
}
