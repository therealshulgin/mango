import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type SetStateAction } from "react";
import { HintBar } from "./components/HintBar";
import { GameContextMenu } from "./components/GameContextMenu";
import { SaveSyncPromptModal } from "./components/SaveSyncPromptModal";
import type { DrawerTab } from "./components/drawer/DrawerTabs";
import { CarouselView } from "./components/library/CarouselView";
import { EmptyLibrary } from "./components/library/EmptyLibrary";
import { GridView } from "./components/library/GridView";
import { PlatformEmpty } from "./components/library/PlatformEmpty";
import { KindFilter, type GameKind } from "./components/KindFilter";
import { LibraryToolbar } from "./components/LibraryToolbar";
import { PlatformFilter } from "./components/PlatformFilter";
import { TopBar, type MainTab } from "./components/TopBar";
import { UpdateBanner } from "./components/UpdateBanner";
import { WindowBoundary } from "./components/WindowBoundary";

const ActivityModal = lazy(() =>
  import("./components/ActivityModal").then((m) => ({ default: m.ActivityModal }))
);
const AddGameModal = lazy(() =>
  import("./components/AddGameModal").then((m) => ({ default: m.AddGameModal }))
);
const AlbumModal = lazy(() =>
  import("./components/AlbumModal").then((m) => ({ default: m.AlbumModal }))
);
const ArtworkPickerModal = lazy(() =>
  import("./components/ArtworkPickerModal").then((m) => ({ default: m.ArtworkPickerModal }))
);
const CatalogGameSheet = lazy(() =>
  import("./components/CatalogGameSheet").then((m) => ({ default: m.CatalogGameSheet }))
);
const CatalogView = lazy(() =>
  import("./components/CatalogView").then((m) => ({ default: m.CatalogView }))
);
const CollectionsModal = lazy(() =>
  import("./components/CollectionsModal").then((m) => ({ default: m.CollectionsModal }))
);
const GameDetailDrawer = lazy(() =>
  import("./components/GameDetailDrawer").then((m) => ({ default: m.GameDetailDrawer }))
);
const PrepareWizardModal = lazy(() =>
  import("./components/PrepareWizardModal").then((m) => ({ default: m.PrepareWizardModal }))
);
const RuntimeModal = lazy(() =>
  import("./components/RuntimeModal").then((m) => ({ default: m.RuntimeModal }))
);
const SettingsModal = lazy(() =>
  import("./components/SettingsModal").then((m) => ({ default: m.SettingsModal }))
);
const SetupGuide = lazy(() =>
  import("./components/setup/SetupGuide").then((m) => ({ default: m.SetupGuide }))
);
const UpdatesModal = lazy(() =>
  import("./components/UpdatesModal").then((m) => ({ default: m.UpdatesModal }))
);
import { useAppBootstrap } from "./hooks/useAppBootstrap";
import { useAppModals } from "./hooks/useAppModals";
import { useAppNavigation } from "./hooks/useAppNavigation";
import { useLibraryActions } from "./hooks/useLibraryActions";
import { useLibrarySelection } from "./hooks/useLibrarySelection";
import { useMangoUpdate } from "./hooks/useMangoUpdate";
import { useRuntime } from "./hooks/useRuntime";
import { useSettingsActions } from "./hooks/useSettingsActions";
import { useSetup } from "./hooks/useSetup";
import { useShownGames } from "./hooks/useShownGames";
import { useToast } from "./hooks/useToast";
import { useUpdates } from "./hooks/useUpdates";
import { useWaiting } from "./hooks/useWaiting";
import { api, isWebUrl, samePath } from "./lib/api";
import { gameKey, installedGame } from "./lib/catalogGroups";
import { sanitizeCollectionColor, toggleGameInCollection } from "./lib/collections";
import { DEFAULT_CONFIG } from "./lib/config";
import { mergeEmulatorSettings } from "./lib/emulators";
import { skipsProjectScreen } from "./lib/direct";
import { isNintendoPad } from "./lib/gamepad";
import { countActiveGraphicsOverrides } from "./lib/graphics";
import { formatBackendError, resolveLang, t, type Lang } from "./lib/i18n";
import { normalizeSortMode, type LibrarySortMode } from "./lib/librarySort";
import { pickRandomIndex, type StatusFilterValue } from "./lib/libraryStatus";
import {
  isConsoleShown,
  playHints,
  type Platform,
  type PlatformFilterValue,
} from "./lib/platforms";
import { sounds } from "./lib/sounds";
import type {
  CatalogItemStatus,
  CatalogResponse,
  CompletionStatus,
  GameCollection,
  GameEntry,
  LaunchSessionOptions,
  LinuxGameOptions,
  MangoConfig,
  ProgressEvent,
  SaveSyncStatus,
} from "./types/mango";

export default function App() {
  const [config, setConfig] = useState<MangoConfig>(DEFAULT_CONFIG);
  const configRef = useRef<MangoConfig>(config);
  configRef.current = config;
  // Until config.json is read, `config` holds DEFAULT_CONFIG: it must never be saved
  const configLoadedRef = useRef(false);
  const [configLoaded, setConfigLoaded] = useState(false);
  // Only the newest catalog request may fill the catalog
  const catalogSeqRef = useRef(0);

  const [library, setLibrary] = useState<GameEntry[]>([]);
  const [libraryVersion, setLibraryVersion] = useState(0);
  const [catalogMeta, setCatalogMeta] = useState<CatalogResponse | null>(null);
  const catalog = useMemo(() => catalogMeta?.items ?? [], [catalogMeta]);
  const [refreshingCatalog, setRefreshingCatalog] = useState(false);
  const [catalogStatus, setCatalogStatus] = useState<
    Record<string, CatalogItemStatus>
  >({});
  const [checkingCatalogStatus, setCheckingCatalogStatus] = useState(false);
  const catalogStatusRequestedRef = useRef(false);
  const [runningIds, setRunningIds] = useState<Set<string>>(new Set());

  const [activeTab, setActiveTab] = useState<MainTab>("library");
  const [libraryPlatform, setLibraryPlatform] = useState<PlatformFilterValue>("all");
  /** Under the N64 filter: recomps, emulated games, or both. */
  const [libraryKind, setLibraryKind] = useState<GameKind>("all");
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [statusFilter, setStatusFilter] = useState<StatusFilterValue>("all");
  const [activeCollectionId, setActiveCollectionId] = useState<string | null>(null);
  const [catalogPlatform, setCatalogPlatform] = useState<PlatformFilterValue>("all");
  const [search, setSearch] = useState("");

  // From the start: the first scan begins as soon as the settings are read
  const [scanning, setScanning] = useState(true);
  const [fetchingArtwork, setFetchingArtwork] = useState(false);
  const [updatingGameId, setUpdatingGameId] = useState<string | null>(null);
  const [installingCatalogId, setInstallingCatalogId] = useState<string | null>(
    null
  );

  const [progressEv, setProgressEv] = useState<ProgressEvent | null>(null);
  const [progressLogs, setProgressLogs] = useState<string[]>([]);
  const [syncPrompt, setSyncPrompt] = useState<{
    game: GameEntry;
    projectScreen: boolean;
    session?: LaunchSessionOptions;
    status: SaveSyncStatus;
  } | null>(null);
  const [syncPromptBusy, setSyncPromptBusy] = useState(false);
  const syncPromptBusyRef = useRef(false);
  const [detailInitialTab, setDetailInitialTab] = useState<DrawerTab>("overview");
  const [contextMenu, setContextMenu] = useState<{
    gameId: string;
    x: number;
    y: number;
  } | null>(null);

  const carouselRef = useRef<HTMLDivElement | null>(null);
  const gridRef = useRef<HTMLDivElement | null>(null);
  const catalogContainerRef = useRef<HTMLDivElement | null>(null);
  const opLockRef = useRef<string | null>(null);
  const progressTargetRef = useRef<string | null>(null);
  const launchingRef = useRef<Set<string>>(new Set());
  const launchTimersRef = useRef<Set<number>>(new Set());

  const lang: Lang = resolveLang(config.language);
  const langRef = useRef<Lang>(lang);
  langRef.current = lang;

  const { toast, showToast } = useToast(lang);

  const {
    setDetailGameId,
    detailGame,
    detailRecomp,
    setArtworkGameId,
    artworkGame,
    setPrepareGameId,
    prepareGame,
    prepareNote,
    setOpenGameKey,
    openGroup,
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
  } = useAppModals({
    library,
    catalog,
    catalogStatus,
    config,
    configLoaded,
    lang,
  });

  useEffect(() => {
    const launchTimers = launchTimersRef.current;
    return () => {
      for (const id of launchTimers) {
        window.clearTimeout(id);
      }
      launchTimers.clear();
    };
  }, []);

  // Apply dark / light Switch 2 theme attribute, document language + sync sounds
  useEffect(() => {
    document.documentElement.setAttribute(
      "data-theme",
      config.theme === "light" ? "light" : "dark"
    );
    document.documentElement.lang = lang;
    sounds.enabled = config.sounds_enabled;
  }, [config.theme, config.sounds_enabled, lang]);

  const sortMode: LibrarySortMode = normalizeSortMode(config.library_sort);

  const {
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
    projectLabels,
  } = useShownGames({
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
  });

  const {
    selectedIdx,
    setSelectedIdx,
    tileRefs,
    focusedGame,
    rememberFocus,
  } = useLibrarySelection({
    visibleGames,
    activeTab,
    viewMode: config.view_mode,
  });

  const updateLib = useCallback(
    (next: SetStateAction<GameEntry[]>) => {
      rememberFocus();
      setLibrary(next);
      setLibraryVersion((v) => v + 1);
    },
    [rememberFocus]
  );

  const runAutoFetchArtwork = useCallback(
    async (
      force: boolean,
      activeLang: Lang,
      silentIfZero = false,
      provider: "auto" | "nintendo" | "steamgriddb" = "auto"
    ) => {
      setFetchingArtwork(true);
      if (!silentIfZero) {
        showToast(t(activeLang, "toast.fetchingArtwork"));
      }
      try {
        const res = await api.autoFetchMissingArtwork(force, provider);
        updateLib(res.library);
        if (res.updated_count > 0) {
          showToast(
            t(activeLang, "toast.artworkFetchedCount", {
              count: res.updated_count,
            })
          );
        } else if (!silentIfZero) {
          if (res.failed.length > 0) {
            showToast(t(activeLang, "toast.artworkNoneFound"));
          } else {
            showToast(t(activeLang, "toast.artworkAlreadyComplete"));
          }
        }
      } catch (e) {
        if (!silentIfZero) {
          showToast(formatBackendError(activeLang, e));
        }
      } finally {
        setFetchingArtwork(false);
      }
    },
    [showToast, updateLib]
  );

  const {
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
  } = useUpdates({ configRef, consoleGames, lang, showToast });

  useAppBootstrap({
    catalogSeqRef,
    setCatalogMeta,
    configRef,
    configLoadedRef,
    setConfig,
    setConfigLoaded,
    updateLib,
    setScanning,
    setRunningIds,
    setCheckingUpdates,
    setUpdates,
    runAutoFetchArtwork,
    showToast,
    progressTargetRef,
    setProgressEv,
    langRef,
    setProgressLogs,
    setLibrary,
  });

  const installedRepos = useMemo(
    () =>
      new Set(
        library
          .filter((g) => !g.hidden)
          .map((g) => g.repo?.toLowerCase())
          .filter((r): r is string => Boolean(r))
      ),
    [library]
  );

  const libraryGameIds = useMemo(
    () => new Set(library.filter((g) => !g.hidden).map((g) => g.id)),
    [library]
  );

  const { runtimeEngine, askForRuntime, closeRuntime, installRuntime } = useRuntime(lang, showToast);

  const {
    persistConfig,
    handleRefreshCatalog,
    handleToggleGameGlobalGraphics,
    handleFetchArtworkFromSettings,
    handleGlobalGraphicsChange,
    handleApplyGlobalGraphicsAll,
    handleSaveEmulatorSettings,
  } = useSettingsActions({
    configLoadedRef,
    configRef,
    setConfig,
    showToast,
    setRefreshingCatalog,
    catalogSeqRef,
    setCatalogMeta,
    setScanning,
    updateLib,
    runAutoFetchArtwork,
    setCheckingCatalogStatus,
    setCatalogStatus,
    activeTab,
    catalogStatusRequestedRef,
    lang,
    askForRuntime,
  });

  const {
    handleLaunch,
    launchNow,
    handleScan,
    handleInstallCatalog,
    handleReinstall,
    handleStop,
    handleRunUpdate,
    handleCreateShortcut,
    handleUpdateAll,
    handleAddManual,
    handleAddDumpDir,
    handleStartPrepare,
  } = useLibraryActions({
    setScanning,
    updateLib,
    showToast,
    lang,
    runAutoFetchArtwork,
    markUpToDate,
    setPrepareGameId,
    runningIds,
    launchingRef,
    launchTimersRef,
    opLockRef,
    progressTargetRef,
    setDetailGameId,
    setUpdatingGameId,
    setProgressLogs,
    setProgressEv,
    setInstallingCatalogId,
    configRef,
    persistConfig,
    askForRuntime,
    onSyncPrompt: setSyncPrompt,
  });

  useWaiting({ configLoaded, library, handleLaunch, showToast, lang });

  const setup = useSetup({
    config,
    configLoaded,
    configRef,
    library,
    persistConfig,
    setActiveTab,
  });

  const contextMenuGame = useMemo(() => {
    if (!contextMenu) return null;
    return library.find((g) => g.id === contextMenu.gameId && !g.hidden) ?? null;
  }, [contextMenu, library]);

  const anyDialogOpen =
    setup.open ||
    Boolean(runtimeEngine) ||
    Boolean(syncPrompt) ||
    Boolean(openGroup) ||
    Boolean(detailGame) ||
    Boolean(artworkGame) ||
    Boolean(prepareGame) ||
    settingsShown ||
    updatesOpen ||
    addOpen ||
    albumOpen ||
    activityOpen ||
    collectionsOpen;

  useEffect(() => {
    if (contextMenu && (anyDialogOpen || !contextMenuGame)) {
      setContextMenu(null);
    }
  }, [contextMenu, anyDialogOpen, contextMenuGame]);

  const anyModalOpen = anyDialogOpen || Boolean(contextMenuGame);

  const pipelineBusy = Boolean(updatingGameId || installingCatalogId);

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
    [persistConfig, setSelectedIdx]
  );

  const handleSaveCollections = useCallback(
    (next: GameCollection[]) => {
      void persistConfig({ ...configRef.current, collections: next });
    },
    [persistConfig]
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
    [persistConfig]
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
    [persistConfig]
  );

  const openDetailForGame = useCallback(
    (gameId: string, tab: DrawerTab = "overview") => {
      setDetailInitialTab(tab);
      setDetailGameId(gameId);
    },
    [setDetailGameId]
  );

  useEffect(() => {
    if (!detailGame) {
      setDetailInitialTab("overview");
    }
  }, [detailGame]);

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

  const { padName, onPageControls } = useAppNavigation({
    setupOpen: setup.open,
    onSetupBack: setup.back,
    runtimeOpen: Boolean(runtimeEngine),
    closeRuntime,
    syncPromptOpen: Boolean(syncPrompt),
    onCloseSyncPrompt: () => {
      if (!syncPromptBusyRef.current) {
        sounds.back();
        setSyncPrompt(null);
      }
    },
    gridRef,
    openGroup,
    setOpenGameKey,
    prepareGame,
    setPrepareGameId,
    artworkGame,
    setArtworkGameId,
    detailGame,
    setDetailGameId,
    updatesOpen,
    setUpdatesOpen,
    settingsOpen: settingsShown,
    closeSettings,
    addOpen,
    setAddOpen,
    albumOpen,
    setAlbumOpen,
    activityOpen,
    setActivityOpen,
    collectionsOpen,
    setCollectionsOpen,
    anyModalOpen,
    setActiveTab,
    activeTab,
    catalogContainerRef,
    visibleGames,
    selectedIdx,
    selectedTile: () =>
      tileRefs.current[selectedIdx] ??
      gridRef.current?.querySelector<HTMLElement>("[data-game-tile]") ??
      (gridRef.current?.firstElementChild as HTMLElement | null) ??
      null,
    setSelectedIdx,
    config,
    focusedGame,
    runningIds,
    handleLaunch,
    onToggleFavorite: handleToggleFavorite,
    onOpenSettingsForGame: (game) => openDetailForGame(game.id, "ini"),
  });

  const mangoUpdate = useMangoUpdate(
    configLoaded,
    config.mango_auto_update ?? true,
    Boolean(config.offline_mode),
    lang,
    showToast
  );

  const activeGraphicsCount = useMemo(
    () => countActiveGraphicsOverrides(config.global_graphics),
    [config.global_graphics]
  );

  const ambientAccent = sanitizeCollectionColor(focusedGame?.accent_color);

  const handleToggleLang = () => {
    sounds.tick();
    const now = configRef.current;
    persistConfig({
      ...now,
      language: resolveLang(now.language) === "fr" ? "en" : "fr",
    });
  };

  return (
    <div
      className="h-full w-full flex flex-col relative overflow-hidden transition-colors duration-300"
      style={{ background: "var(--bg-canvas)", color: "var(--text-primary)" }}
    >
      {/* Subtle Nintendo Switch 2 dynamic ambient glow behind home carousel */}
      <div
        className="pointer-events-none absolute inset-x-0 top-0 h-[420px] transition-all duration-700 opacity-20 blur-3xl"
        style={{
          background: `radial-gradient(ellipse 65% 55% at 50% 10%, ${ambientAccent}, transparent 75%)`,
        }}
      />

      <TopBar
        lang={lang}
        onToggleLang={handleToggleLang}
        activeTab={activeTab}
        onTabChange={(tab) => {
          sounds.tick();
          setActiveTab(tab);
        }}
        activeGraphicsCount={activeGraphicsCount}
        search={search}
        onSearchChange={(q) => {
          setSearch(q);
          setSelectedIdx(0);
        }}
        theme={config.theme}
        onToggleTheme={() => {
          sounds.tick();
          const now = configRef.current;
          persistConfig({
            ...now,
            theme: now.theme === "dark" ? "light" : "dark",
          });
        }}
        soundsEnabled={config.sounds_enabled}
        onToggleSounds={() => {
          const now = configRef.current;
          const next = !now.sounds_enabled;
          sounds.enabled = next;
          if (next) sounds.tick();
          persistConfig({ ...now, sounds_enabled: next });
        }}
        viewMode={config.view_mode}
        onToggleViewMode={() => {
          sounds.tick();
          const now = configRef.current;
          persistConfig({
            ...now,
            view_mode: now.view_mode === "carousel" ? "grid" : "carousel",
          });
        }}
        scanning={scanning}
        onScan={handleScan}
        onOpenUpdates={() => {
          sounds.confirm();
          setUpdatesOpen(true);
        }}
        checkingUpdates={checkingUpdates}
        updateCount={updateCount}
        onOpenAdd={() => {
          sounds.confirm();
          setAddOpen(true);
        }}
        onOpenAlbum={() => {
          sounds.confirm();
          setAlbumOpen(true);
        }}
        onOpenActivity={() => {
          sounds.confirm();
          setActivityOpen(true);
        }}
        onOpenSettings={() => {
          sounds.confirm();
          setSettingsTab("general");
          setSettingsOpen(true);
        }}
        offlineMode={Boolean(config.offline_mode)}
        padName={padName}
        mangoUpdate={mangoUpdate.update}
        mangoUpdateBusy={mangoUpdate.busy}
        onMangoUpdate={() => {
          sounds.confirm();
          mangoUpdate.onClick();
        }}
      />

      {/* Library: one part per console */}
      {activeTab === "library" && shownGames.length > 0 && (
        <div
          data-nav-menu="page"
          className="flex flex-col items-center gap-2 pt-4 shrink-0 relative z-10"
        >
          {consoles.length > 1 && (
            <PlatformFilter
              lang={lang}
              value={libraryPlatform}
              onChange={(value) => {
                setLibraryPlatform(value);
                // Chosen for the other console: this one may have none of that kind
                setLibraryKind("all");
                setSelectedIdx(0);
              }}
              platforms={consoles}
              counts={libraryPlatformCounts}
            />
          )}
          <div className="flex flex-wrap items-center justify-center gap-2">
            {kindFilterShown && (
              <KindFilter
                lang={lang}
                value={libraryKind}
                onChange={(value) => {
                  setLibraryKind(value);
                  setSelectedIdx(0);
                }}
                counts={libraryKindCounts}
              />
            )}
            <LibraryToolbar
              lang={lang}
              favoritesOnly={favoritesOnly}
              favoriteCount={favoriteCount}
              onToggleFavoritesOnly={() => {
                setFavoritesOnly((prev) => !prev);
                setSelectedIdx(0);
              }}
              sortMode={sortMode}
              onChangeSortMode={handleChangeSortMode}
              statusFilter={statusFilter}
              showStatusFilter={hasAnyStatus}
              onChangeStatusFilter={(next) => {
                setStatusFilter(next);
                setSelectedIdx(0);
              }}
              collections={config.collections ?? []}
              collectionCounts={collectionCounts}
              activeCollectionId={activeCollectionId}
              onSelectCollection={(id) => {
                setActiveCollectionId(id);
                setSelectedIdx(0);
              }}
              onOpenCollections={() => setCollectionsOpen(true)}
              canPickRandom={visibleGames.length > 1}
              onPickRandom={handlePickRandomGame}
            />
          </div>
        </div>
      )}

      {/* Main Content Area */}
      {activeTab === "catalog" ? (
        <Suspense fallback={null}>
          <CatalogView
            lang={lang}
            catalog={shownCatalog}
            catalogMeta={catalogMeta}
            catalogStatus={catalogStatus}
            platformFilter={catalogPlatform}
            onPlatformFilterChange={setCatalogPlatform}
            platforms={catalogConsoles}
            refreshingCatalog={refreshingCatalog || checkingCatalogStatus}
            library={library}
            search={search}
            defaultInstallDir={config.default_install_dir}
            installingId={installingCatalogId}
            busy={pipelineBusy}
            containerRef={catalogContainerRef}
            onInstall={handleInstallCatalog}
            onOpenGame={(key) => {
              sounds.confirm();
              setOpenGameKey(key);
            }}
            onRefreshCatalog={handleRefreshCatalog}
            onToast={showToast}
            onChangeDefaultInstallDir={async () => {
              const dir = await api.pickFolder(t(lang, "set.pickDefaultInstall"));
              if (dir) {
                persistConfig({ ...configRef.current, default_install_dir: dir });
                showToast(t(lang, "toast.defaultInstallDir", { dir }));
              }
            }}
          />
        </Suspense>
      ) : visibleGames.length === 0 && libraryPlatform !== "all" && !search && !favoritesOnly && !activeCollectionId && statusFilter === "all" ? (
        // A console part of the library without any game yet: point to its catalog part
        <PlatformEmpty
          key={libraryPlatform}
          lang={lang}
          libraryPlatform={libraryPlatform}
          inCatalog={catalogConsoles.includes(libraryPlatform)}
          emulated={isConsoleShown(config, { platform: libraryPlatform, adapter: "emulated" })}
          dumpDirs={config.dump_dirs}
          onAddDumpDirs={(dirs) => {
            const now = configRef.current;
            const fresh = dirs.filter(
              (d, i) =>
                !now.dump_dirs.some((existing) => samePath(existing, d)) &&
                !dirs.slice(0, i).some((prev) => samePath(prev, d))
            );
            if (fresh.length === 0) return;
            void persistConfig({ ...now, dump_dirs: [...now.dump_dirs, ...fresh] });
          }}
          setCatalogPlatform={setCatalogPlatform}
          setActiveTab={setActiveTab}
          onOpenSettings={() => {
            sounds.confirm();
            setSettingsTab("general");
            setSettingsOpen(true);
          }}
        />
      ) : visibleGames.length === 0 ? (
        <EmptyLibrary
          search={search}
          favoritesOnly={favoritesOnly}
          collectionFiltered={Boolean(activeCollectionId)}
          statusFiltered={statusFilter !== "all"}
          onClearFilters={() => {
            setFavoritesOnly(false);
            setActiveCollectionId(null);
            setStatusFilter("all");
            setSelectedIdx(0);
          }}
          scanning={scanning}
          lang={lang}
          setSettingsTab={setSettingsTab}
          setSettingsOpen={setSettingsOpen}
          setActiveTab={setActiveTab}
        />
      ) : config.view_mode === "carousel" ? (
        <CarouselView
          carouselRef={carouselRef}
          visibleGames={visibleGames}
          tileRefs={tileRefs}
          lang={lang}
          selectedIdx={onPageControls ? -1 : selectedIdx}
          runningIds={runningIds}
          updates={updates}
          projectLabels={projectLabels}
          setSelectedIdx={setSelectedIdx}
          handleLaunch={handleLaunch}
          setDetailGameId={(id) => {
            if (typeof id === "string") openDetailForGame(id, "overview");
            else setDetailGameId(id);
          }}
          onOpenContextMenu={(game, x, y) => setContextMenu({ gameId: game.id, x, y })}
          setAddOpen={setAddOpen}
          focusedGame={focusedGame}
          handleStop={handleStop}
          setPrepareGameId={setPrepareGameId}
          handleRunUpdate={handleRunUpdate}
          handleReinstall={handleReinstall}
          setArtworkGameId={setArtworkGameId}
          handleCreateShortcut={handleCreateShortcut}
          handleToggleFavorite={handleToggleFavorite}
          showToast={showToast}
          setSettingsTab={setSettingsTab}
          setSettingsOpen={setSettingsOpen}
        />
      ) : (
        /* "All Software" Grid View */
        <GridView
          gridRef={gridRef}
          visibleGames={visibleGames}
          tileRefs={tileRefs}
          lang={lang}
          selectedIdx={onPageControls ? -1 : selectedIdx}
          runningIds={runningIds}
          updates={updates}
          projectLabels={projectLabels}
          setSelectedIdx={setSelectedIdx}
          handleLaunch={handleLaunch}
          setDetailGameId={(id) => {
            if (typeof id === "string") openDetailForGame(id, "overview");
            else setDetailGameId(id);
          }}
          onOpenContextMenu={(game, x, y) => setContextMenu({ gameId: game.id, x, y })}
        />
      )}

      {/* Authentic Switch 2 Bottom Hint Strip */}
      <HintBar
        lang={lang}
        activeTab={activeTab}
        shownGames={shownGames}
        config={config}
        padName={padName}
        unpreparedCount={unpreparedCount}
        onToggleUnprepared={() => {
          const now = configRef.current;
          void persistConfig({ ...now, show_unprepared: !now.show_unprepared });
        }}
      />

      {/* First launch, drawers & lazy modals */}
      <Suspense fallback={null}>
      {setup.open && (
        <SetupGuide
          lang={lang}
          config={config}
          step={setup.step}
          onStep={setup.setStep}
          onBack={setup.back}
          onToggleLang={handleToggleLang}
          onFinish={setup.finish}
          onToast={showToast}
        />
      )}

      {/* Drawers & Modals */}
      {detailGame && (
        <WindowBoundary
          key={`drawer:${detailGame.id}`}
          onError={() => {
            setDetailGameId(null);
            showToast(t(lang, "toast.windowError"));
          }}
        >
          <GameDetailDrawer
            game={detailGame}
            lang={lang}
            running={runningIds.has(detailGame.id)}
            initialTab={detailInitialTab}
            updateInfo={updates[detailGame.id]}
            updating={updatingGameId === detailGame.id}
            onClose={() => {
              sounds.back();
              setDetailGameId(null);
            }}
            onLaunch={() => handleLaunch(detailGame)}
            onOpenProjectScreen={
              config.direct_play && skipsProjectScreen(detailGame, catalog)
                ? () => handleLaunch(detailGame, true)
                : undefined
            }
            onStop={() => handleStop(detailGame)}
            onCheckUpdate={() => handleCheckOneUpdate(detailGame.id)}
            onRunUpdate={() => handleRunUpdate(detailGame)}
            onOpenArtwork={() => {
              sounds.confirm();
              setArtworkGameId(detailGame.id);
            }}
            onOpenPrepare={() => {
              sounds.confirm();
              setPrepareGameId(detailGame.id);
            }}
            onReinstall={() => handleReinstall(detailGame)}
            recompName={detailRecomp?.name}
            playHints={playHints(detailGame, isNintendoPad(padName)).map((key) => t(lang, key))}
            onOpenRecomp={
              detailRecomp
                ? () => {
                    sounds.confirm();
                    setDetailGameId(null);
                    setOpenGameKey(gameKey(detailRecomp));
                  }
                : undefined
            }
            onCreateShortcut={() => handleCreateShortcut(detailGame)}
            onAddToSteam={() => void handleAddGameToSteam(detailGame)}
            onToggleFavorite={() => handleToggleFavorite(detailGame)}
            onSetCompletionStatus={(status) =>
              handleSetCompletionStatus(detailGame.id, status)
            }
            collections={config.collections ?? []}
            onToggleCollection={(colId) => handleToggleGameCollection(colId, detailGame.id)}
            onManageCollections={() => setCollectionsOpen(true)}
            onRemove={() => handleRemoveGame(detailGame)}
            onSaveMeta={async (updated) => {
              try {
                const lib = await api.updateGameMetadata(updated);
                updateLib(lib);
                showToast(t(lang, "toast.changesSaved"));
              } catch (e) {
                showToast(formatBackendError(lang, e));
              }
            }}
            onToggleGlobalGraphics={(enabled) =>
              handleToggleGameGlobalGraphics(detailGame.id, enabled)
            }
            onOpenGlobalGraphics={() => {
              setSettingsTab("graphics");
              setSettingsOpen(true);
            }}
            emulatorSettings={mergeEmulatorSettings(config.emulator_settings)}
            globalGraphics={config.global_graphics}
            onSaveEmulatorOverrides={async (overrides) => {
              try {
                const refreshed = await api.setGameEmulatorOverrides(
                  detailGame.id,
                  overrides
                );
                updateLib(refreshed);
              } catch (e) {
                showToast(formatBackendError(lang, e));
              }
            }}
            onOpenEmulatorSettings={() => {
              setSettingsEmulatorPlatform(detailGame.platform as Platform);
              setSettingsTab("emulators");
              setSettingsOpen(true);
            }}
            linuxOptions={config.linux_game_options?.[detailGame.id]}
            onChangeLinuxOptions={(opts) => handleChangeLinuxGameOptions(detailGame.id, opts)}
            onToast={showToast}
          />
        </WindowBoundary>
      )}

      {artworkGame && (
        <ArtworkPickerModal
          key={`artwork:${artworkGame.id}`}
          game={artworkGame}
          lang={lang}
          hasApiKey={Boolean(config.steamgriddb_api_key.trim())}
          onClose={() => {
            sounds.back();
            setArtworkGameId(null);
          }}
          onGameUpdated={(updated) => {
            setLibrary((prev) =>
              prev.map((g) => (g.id === updated.id ? updated : g))
            );
            setLibraryVersion((v) => v + 1);
            showToast(t(lang, "toast.artworkUpdated"));
          }}
          onOpenSettings={() => {
            // The drawer under it would otherwise take the next Escape / B
            setDetailGameId(null);
            setSettingsTab("general");
            setSettingsOpen(true);
          }}
        />
      )}

      {updatesOpen && (
        <UpdatesModal
          lang={lang}
          library={consoleGames}
          catalog={catalog}
          updates={updates}
          checking={checkingUpdates}
          updatingGameId={updatingGameId}
          busy={pipelineBusy}
          onClose={() => {
            sounds.back();
            setUpdatesOpen(false);
          }}
          onCheckAll={handleCheckUpdates}
          // The window stays open: its line says how the update goes, then moves the game to the
          // up-to-date ones. The prepare wizard, if needed, opens over it
          onRunUpdate={(g) => handleRunUpdate(g)}
          onUpdateAll={(list) => handleUpdateAll(list)}
          onToast={showToast}
        />
      )}

      {settingsShown && (
        <SettingsModal
          ref={settingsRef}
          config={config}
          initialTab={settingsTab}
          initialEmulatorPlatform={settingsEmulatorPlatform}
          library={library}
          libraryVersion={libraryVersion}
          fetchingArtwork={fetchingArtwork}
          onClose={() => {
            sounds.back();
            setSettingsOpen(false);
          }}
          onSave={persistConfig}
          onLater={(how) => {
            const now = configRef.current;
            const next = how(now);
            persistConfig(next, next.scan_dirs !== now.scan_dirs);
          }}
          onFetchArtworkNow={handleFetchArtworkFromSettings}
          onChangeGlobalGraphics={handleGlobalGraphicsChange}
          onApplyGlobalGraphicsAll={handleApplyGlobalGraphicsAll}
          onSaveEmulatorSettings={handleSaveEmulatorSettings}
          onToggleGameGlobalGraphics={handleToggleGameGlobalGraphics}
          onRestoreRemoved={async () => {
            try {
              updateLib(await api.restoreRemovedGames());
              sounds.confirm();
            } catch (e) {
              showToast(formatBackendError(lang, e));
            }
          }}
          onProfileImported={(res) => {
            const prev = configRef.current;
            const consolesChanged =
              JSON.stringify(prev.emulated_consoles) !== JSON.stringify(res.config.emulated_consoles) ||
              JSON.stringify(prev.recomp_consoles) !== JSON.stringify(res.config.recomp_consoles);
            configRef.current = res.config;
            setConfig(res.config);
            updateLib(res.library);
            if (consolesChanged) void handleScan();
          }}
          onToast={showToast}
        />
      )}

      {addOpen && (
        <AddGameModal
          lang={lang}
          onClose={() => {
            sounds.back();
            setAddOpen(false);
          }}
          onAdd={handleAddManual}
        />
      )}

      {albumOpen && (
        <AlbumModal
          lang={lang}
          onClose={() => {
            sounds.back();
            setAlbumOpen(false);
          }}
          onToast={showToast}
        />
      )}

      {activityOpen && (
        <ActivityModal
          lang={lang}
          library={consoleGames}
          onClose={() => {
            sounds.back();
            setActivityOpen(false);
          }}
          onSelectGame={(gameId) => {
            setActivityOpen(false);
            setDetailGameId(gameId);
          }}
        />
      )}

      {collectionsOpen && (
        <CollectionsModal
          lang={lang}
          collections={config.collections ?? []}
          libraryGameIds={libraryGameIds}
          onSave={handleSaveCollections}
          onClose={() => {
            sounds.back();
            setCollectionsOpen(false);
          }}
        />
      )}

      {openGroup && (
        <CatalogGameSheet
          lang={lang}
          group={openGroup}
          status={catalogStatus}
          installedRepos={installedRepos}
          installingId={installingCatalogId}
          blocked={pipelineBusy}
          onClose={() => {
            sounds.back();
            setOpenGameKey(null);
          }}
          onInstall={async (item, pickFolder) => {
            let dir = pickFolder ? undefined : installedGame(library, item)?.install_dir;
            if (!dir && (pickFolder || !config.default_install_dir.trim())) {
              const picked = await api.pickFolder(
                t(lang, "cat.pickFolderFor", { name: item.name })
              );
              if (!picked) return;
              dir = picked;
            }
            setOpenGameKey(null);
            handleInstallCatalog(item, dir);
          }}
          onOpenWebsite={(url) => {
            if (!isWebUrl(url)) {
              showToast(t(lang, "cat.invalidUrl"));
              return;
            }
            api.openExternalUrl(url).catch((e) => showToast(formatBackendError(lang, e)));
          }}
        />
      )}

      {prepareGame && (
        <WindowBoundary
          key={`prepare:${prepareGame.id}`}
          onError={() => {
            setPrepareGameId(null);
            showToast(t(lang, "toast.windowError"));
          }}
        >
          <PrepareWizardModal
            game={prepareGame}
            note={prepareNote}
            lang={lang}
            busy={pipelineBusy}
            dumpDirs={config.dump_dirs ?? []}
            onAddDumpDir={handleAddDumpDir}
            onClose={() => {
              sounds.back();
              setPrepareGameId(null);
            }}
            onStartPrepare={handleStartPrepare}
          />
        </WindowBoundary>
      )}

      {runtimeEngine && (
        <RuntimeModal lang={lang} engine={runtimeEngine} onInstall={installRuntime} onClose={closeRuntime} />
      )}
      </Suspense>

      {syncPrompt && (
        <SaveSyncPromptModal
          lang={lang}
          game={syncPrompt.game}
          status={syncPrompt.status}
          busy={syncPromptBusy}
          onPullAndLaunch={async () => {
            if (syncPromptBusyRef.current) return;
            const target = syncPrompt;
            syncPromptBusyRef.current = true;
            setSyncPromptBusy(true);
            try {
              await api.pullSaveSync(target.game.id);
              showToast(t(lang, "saves.syncPulled"));
              setSyncPrompt(null);
              await launchNow(target.game, target.projectScreen, target.session);
            } catch (e) {
              showToast(formatBackendError(lang, e));
            } finally {
              syncPromptBusyRef.current = false;
              setSyncPromptBusy(false);
            }
          }}
          onLaunchLocal={() => {
            if (syncPromptBusyRef.current) return;
            const target = syncPrompt;
            setSyncPrompt(null);
            void launchNow(target.game, target.projectScreen, target.session);
          }}
          onCancel={() => {
            if (!syncPromptBusyRef.current) setSyncPrompt(null);
          }}
        />
      )}

      {contextMenu && contextMenuGame && (
        <GameContextMenu
          game={contextMenuGame}
          x={contextMenu.x}
          y={contextMenu.y}
          lang={lang}
          running={runningIds.has(contextMenuGame.id)}
          canOpenProjectScreen={
            config.direct_play && skipsProjectScreen(contextMenuGame, catalog)
          }
          switchDockedDefault={
            typeof contextMenuGame.emulator_overrides?.docked_mode === "boolean"
              ? contextMenuGame.emulator_overrides.docked_mode
              : contextMenuGame.platform === "Switch 2"
                ? mergeEmulatorSettings(config.emulator_settings).lichii.docked_mode
                : mergeEmulatorSettings(config.emulator_settings).eden.docked_mode
          }
          mangohudEnabled={Boolean(
            config.linux_game_options?.[contextMenuGame.id]?.mangohud
          )}
          collections={config.collections ?? []}
          onClose={() => setContextMenu(null)}
          onLaunch={(session) =>
            void handleLaunch(
              contextMenuGame,
              Boolean(session?.project_screen),
              session
            )
          }
          onStop={() => void handleStop(contextMenuGame)}
          onOpenDetails={(tab) => {
            sounds.confirm();
            openDetailForGame(contextMenuGame.id, tab ?? "overview");
          }}
          onToggleFavorite={() => void handleToggleFavorite(contextMenuGame)}
          onCreateShortcut={() => void handleCreateShortcut(contextMenuGame)}
          onAddToSteam={() => void handleAddGameToSteam(contextMenuGame)}
          onToggleCollection={(colId) =>
            handleToggleGameCollection(colId, contextMenuGame.id)
          }
          onRemove={() => void handleRemoveGame(contextMenuGame)}
          onToast={showToast}
        />
      )}

      {/* Live Update / Install Progress Banner (above modals) */}
      {progressEv && (
        <UpdateBanner
          lang={lang}
          event={progressEv}
          logs={progressLogs}
          onDismiss={() => setProgressEv(null)}
          onStop={async () => {
            sounds.back();
            try {
              await api.stopPrepare(progressEv.game_id);
              return true;
            } catch (e) {
              showToast(formatBackendError(lang, e));
              return false;
            }
          }}
        />
      )}

      {/* Toast Notification (above modals) */}
      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed top-20 left-1/2 -translate-x-1/2 z-[60] px-5 py-2.5 rounded-full text-xs font-bold shadow-2xl animate-fade-up max-w-[90vw] truncate pointer-events-none"
          style={{
            background: "var(--text-primary)",
            color: "var(--bg-canvas)",
          }}
        >
          {toast}
        </div>
      )}
    </div>
  );
}
