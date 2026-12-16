import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { SettingsTab, SettingsWindow } from "../components/SettingsModal";
import { gameKey, groupCatalog, recompOf } from "../lib/catalogGroups";
import { localizeCatalogItem, type Lang } from "../lib/i18n";
import { recompConsoles, type Platform } from "../lib/platforms";
import type { CatalogItem, CatalogItemStatus, GameEntry, MangoConfig } from "../types/mango";

interface UseAppModalsParams {
  library: GameEntry[];
  catalog: CatalogItem[];
  catalogStatus: Record<string, CatalogItemStatus>;
  config: MangoConfig;
  configLoaded: boolean;
  lang: Lang;
}

/**
 * Manages open drawer/modal targets by stable game ID (never array index) so concurrent
 * library re-sorts or scans never retarget an open sheet.
 */
export function useAppModals({
  library,
  catalog,
  catalogStatus,
  config,
  configLoaded,
  lang,
}: UseAppModalsParams) {
  const [detailGameId, setDetailGameId] = useState<string | null>(null);
  const [artworkGameId, setArtworkGameId] = useState<string | null>(null);
  const [prepareGameId, setPrepareGameId] = useState<string | null>(null);
  const [openGameKey, setOpenGameKey] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const [settingsEmulatorPlatform, setSettingsEmulatorPlatform] = useState<
    Platform | undefined
  >(undefined);
  const [addOpen, setAddOpen] = useState(false);
  const [albumOpen, setAlbumOpen] = useState(false);
  const [activityOpen, setActivityOpen] = useState(false);
  const [collectionsOpen, setCollectionsOpen] = useState(false);
  const settingsRef = useRef<SettingsWindow | null>(null);
  const closeSettings = useCallback(() => settingsRef.current?.close(), []);

  const detailGame = useMemo(
    () => (detailGameId ? library.find((g) => g.id === detailGameId) ?? null : null),
    [library, detailGameId]
  );

  /** An emulated game's recomp, when the recomps of its console are on: installed, it shows. */
  const detailRecomp = useMemo(
    () =>
      detailGame && recompConsoles(config).includes(detailGame.platform)
        ? recompOf(detailGame, catalog)
        : undefined,
    [detailGame, catalog, config]
  );

  const artworkGame = useMemo(
    () => (artworkGameId ? library.find((g) => g.id === artworkGameId) ?? null : null),
    [library, artworkGameId]
  );

  const prepareGame = useMemo(
    () => (prepareGameId ? library.find((g) => g.id === prepareGameId) ?? null : null),
    [library, prepareGameId]
  );

  /** A Wii U project downloads a compiler and builds the game: its wizard says so before. */
  const prepareNote = useMemo(() => {
    const repo =
      prepareGame?.platform === "Wii U" ? prepareGame.repo?.toLowerCase() : undefined;
    const item = repo
      ? catalog.find((entry) => entry.repo.toLowerCase() === repo)
      : undefined;
    return item ? localizeCatalogItem(lang, item).description : undefined;
  }, [prepareGame, catalog, lang]);

  const openGroup = useMemo(() => {
    if (!openGameKey) return null;
    const items = catalog.filter((item) => gameKey(item) === openGameKey);
    return items.length > 0 ? groupCatalog(items, catalogStatus)[0] : null;
  }, [openGameKey, catalog, catalogStatus]);

  // Close game-targeted modals if the entry disappears from the library
  useEffect(() => {
    if (detailGameId && !detailGame) setDetailGameId(null);
    if (artworkGameId && !artworkGame) setArtworkGameId(null);
    if (prepareGameId && !prepareGame) setPrepareGameId(null);
  }, [
    detailGameId,
    detailGame,
    artworkGameId,
    artworkGame,
    prepareGameId,
    prepareGame,
  ]);

  // Opened before the settings are read, or when they cannot be: there is no window yet, and
  // nothing for the keyboard and the controller to be held by
  const settingsShown = settingsOpen && configLoaded;

  return {
    detailGameId,
    setDetailGameId,
    detailGame,
    detailRecomp,
    artworkGameId,
    setArtworkGameId,
    artworkGame,
    prepareGameId,
    setPrepareGameId,
    prepareGame,
    prepareNote,
    openGameKey,
    setOpenGameKey,
    openGroup,
    settingsOpen,
    setSettingsOpen,
    settingsShown,
    settingsTab,
    setSettingsTab,
    settingsEmulatorPlatform,
    setSettingsEmulatorPlatform,
    settingsRef,
    closeSettings,
    addOpen,
    setAddOpen,
    albumOpen,
    setAlbumOpen,
    activityOpen,
    setActivityOpen,
    collectionsOpen,
    setCollectionsOpen,
  };
}
