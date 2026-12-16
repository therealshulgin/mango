import { useCallback, useEffect, useMemo, useRef, useState, type SetStateAction } from "react";
import { AddGameModal } from "./components/AddGameModal";
import { ArtworkPickerModal } from "./components/ArtworkPickerModal";
import { CatalogGameSheet } from "./components/CatalogGameSheet";
import { CatalogView } from "./components/CatalogView";
import { GameDetailDrawer } from "./components/GameDetailDrawer";
import { HintBar } from "./components/HintBar";
import { CarouselView } from "./components/library/CarouselView";
import { EmptyLibrary } from "./components/library/EmptyLibrary";
import { GridView } from "./components/library/GridView";
import { PlatformEmpty } from "./components/library/PlatformEmpty";
import { KindFilter, type GameKind } from "./components/KindFilter";
import { LibraryToolbar } from "./components/LibraryToolbar";
import { PlatformFilter } from "./components/PlatformFilter";
import { PrepareWizardModal } from "./components/PrepareWizardModal";
import { RuntimeModal } from "./components/RuntimeModal";
import { SetupGuide } from "./components/setup/SetupGuide";
import {
  SettingsModal,
  type SettingsTab,
  type SettingsWindow,
} from "./components/SettingsModal";
import { TopBar, type MainTab } from "./components/TopBar";
import { UpdateBanner } from "./components/UpdateBanner";
import { UpdatesModal } from "./components/UpdatesModal";
import { WindowBoundary } from "./components/WindowBoundary";
import { useAppBootstrap } from "./hooks/useAppBootstrap";
import { useAppNavigation } from "./hooks/useAppNavigation";
import { useLibraryActions } from "./hooks/useLibraryActions";
import { useMangoUpdate } from "./hooks/useMangoUpdate";
import { useRuntime } from "./hooks/useRuntime";
import { useSettingsActions } from "./hooks/useSettingsActions";
import { useSetup } from "./hooks/useSetup";
import { useShownGames } from "./hooks/useShownGames";
import { useUpdates } from "./hooks/useUpdates";
import { useWaiting } from "./hooks/useWaiting";
import { api, isWebUrl, onPickerAwaited } from "./lib/api";
import { gameKey, groupCatalog, installedGame, recompOf } from "./lib/catalogGroups";
import { DEFAULT_CONFIG } from "./lib/config";
import { mergeEmulatorSettings } from "./lib/emulators";
import { follow } from "./lib/follow";
import { skipsProjectScreen } from "./lib/direct";
import { isNintendoPad } from "./lib/gamepad";
import { countActiveGraphicsOverrides } from "./lib/graphics";
import { formatBackendError, localizeCatalogItem, resolveLang, t, type Lang } from "./lib/i18n";
import { normalizeSortMode, type LibrarySortMode } from "./lib/librarySort";
import {
  isConsoleShown,
  playHints,
  recompConsoles,
  type Platform,
  type PlatformFilterValue,
} from "./lib/platforms";
import { sounds } from "./lib/sounds";
import type {
  CatalogItemStatus,
  CatalogResponse,
  GameEntry,
  MangoConfig,
  ProgressEvent,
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
  const [catalogPlatform, setCatalogPlatform] = useState<PlatformFilterValue>("all");
  /** Game whose "choose a version" sheet is open (see catalogGroups.gameKey). */
  const [openGameKey, setOpenGameKey] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  // From the start: the first scan begins as soon as the settings are read
  const [scanning, setScanning] = useState(true);
  const [fetchingArtwork, setFetchingArtwork] = useState(false);
  const [updatingGameId, setUpdatingGameId] = useState<string | null>(null);
  const [installingCatalogId, setInstallingCatalogId] = useState<string | null>(
    null
  );

  // Target game IDs (never indices) so concurrent library re-sorts cannot retarget an open drawer/modal
  const [detailGameId, setDetailGameId] = useState<string | null>(null);
  const [artworkGameId, setArtworkGameId] = useState<string | null>(null);
  const [prepareGameId, setPrepareGameId] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const [settingsEmulatorPlatform, setSettingsEmulatorPlatform] = useState<
    Platform | undefined
  >(undefined);
  const settingsRef = useRef<SettingsWindow | null>(null);
  const closeSettings = useCallback(() => settingsRef.current?.close(), []);
  const [addOpen, setAddOpen] = useState(false);

  const [progressEv, setProgressEv] = useState<ProgressEvent | null>(null);
  const [progressLogs, setProgressLogs] = useState<string[]>([]);
  const [toast, setToast] = useState<string | null>(null);

  const carouselRef = useRef<HTMLDivElement | null>(null);
  const gridRef = useRef<HTMLDivElement | null>(null);
  const catalogContainerRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);
  const toastTimerRef = useRef<number | null>(null);
  const opLockRef = useRef<string | null>(null);
  const progressTargetRef = useRef<string | null>(null);
  const launchingRef = useRef<Set<string>>(new Set());
  const launchTimersRef = useRef<Set<number>>(new Set());

  const lang: Lang = resolveLang(config.language);
  const langRef = useRef<Lang>(lang);
  langRef.current = lang;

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
    const repo = prepareGame?.platform === "Wii U" ? prepareGame.repo?.toLowerCase() : undefined;
    const item = repo ? catalog.find((entry) => entry.repo.toLowerCase() === repo) : undefined;
    return item ? localizeCatalogItem(lang, item).description : undefined;
  }, [prepareGame, catalog, lang]);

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

  useEffect(() => {
    const launchTimers = launchTimersRef.current;
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      for (const id of launchTimers) {
        window.clearTimeout(id);
      }
      launchTimers.clear();
    };
  }, []);

  // The game the player is on, kept when the library changes around it: a scan or an install may
  // end while they choose one, and A would start another
  const focusedIdRef = useRef<string | null>(null);
  const keepFocusRef = useRef<string | null>(null);

  const updateLib = useCallback((next: SetStateAction<GameEntry[]>) => {
    keepFocusRef.current = focusedIdRef.current;
    setLibrary(next);
    setLibraryVersion((v) => v + 1);
  }, []);

  const showToast = useCallback((msg: string) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToast(msg);
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 3600);
  }, []);

  useEffect(() => {
    onPickerAwaited(() => showToast(t(lang, "toast.pickerAwaited")));
  }, [lang, showToast]);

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
    sortMode,
    catalogPlatform,
    setCatalogPlatform,
  });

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

  const openGroup = useMemo(() => {
    if (!openGameKey) return null;
    const items = catalog.filter((item) => gameKey(item) === openGameKey);
    return items.length > 0 ? groupCatalog(items, catalogStatus)[0] : null;
  }, [openGameKey, catalog, catalogStatus]);

  useEffect(() => {
    const kept = visibleGames.findIndex((g) => g.id === keepFocusRef.current);
    keepFocusRef.current = null;
    if (kept >= 0) setSelectedIdx(kept);
  }, [visibleGames]);

  // Clamp selectedIdx when list changes
  useEffect(() => {
    tileRefs.current.length = visibleGames.length;
    if (selectedIdx >= visibleGames.length && visibleGames.length > 0) {
      setSelectedIdx(visibleGames.length - 1);
    }
  }, [visibleGames.length, selectedIdx]);

  const focusedGame = visibleGames[selectedIdx] ?? null;
  focusedIdRef.current = focusedGame?.id ?? null;

  // The page follows the focused tile, kept in the middle of the carousel
  useEffect(() => {
    if (activeTab !== "library") return;
    const node = tileRefs.current[selectedIdx];
    if (node) follow(node, config.view_mode === "carousel");
  }, [selectedIdx, activeTab, config.view_mode]);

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

  // Opened before the settings are read, or when they cannot be: there is no window yet, and
  // nothing for the keyboard and the controller to be held by
  const settingsShown = settingsOpen && configLoaded;
  const anyModalOpen =
    setup.open ||
    Boolean(runtimeEngine) ||
    Boolean(openGroup) ||
    Boolean(detailGame) ||
    Boolean(artworkGame) ||
    Boolean(prepareGame) ||
    settingsShown ||
    updatesOpen ||
    addOpen;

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

  const handleChangeSortMode = useCallback(
    (mode: LibrarySortMode) => {
      setSelectedIdx(0);
      void persistConfig({ ...configRef.current, library_sort: mode });
    },
    [persistConfig]
  );

  const { padName, onPageControls } = useAppNavigation({
    setupOpen: setup.open,
    onSetupBack: setup.back,
    runtimeOpen: Boolean(runtimeEngine),
    closeRuntime,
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
    anyModalOpen,
    setActiveTab,
    activeTab,
    catalogContainerRef,
    visibleGames,
    selectedIdx,
    selectedTile: () => tileRefs.current[selectedIdx] ?? null,
    setSelectedIdx,
    config,
    focusedGame,
    runningIds,
    handleLaunch,
    onToggleFavorite: handleToggleFavorite,
  });

  const mangoUpdate = useMangoUpdate(configLoaded, config.mango_auto_update ?? true, lang, showToast);

  const activeGraphicsCount = useMemo(
    () => countActiveGraphicsOverrides(config.global_graphics),
    [config.global_graphics]
  );

  const ambientAccent = focusedGame?.accent_color || "#FF6B4A";

  const handleToggleLang = () => {
    sounds.tick();
    persistConfig({ ...config, language: lang === "fr" ? "en" : "fr" });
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
        onSearchChange={setSearch}
        theme={config.theme}
        onToggleTheme={() => {
          sounds.tick();
          persistConfig({
            ...config,
            theme: config.theme === "dark" ? "light" : "dark",
          });
        }}
        soundsEnabled={config.sounds_enabled}
        onToggleSounds={() => {
          const next = !config.sounds_enabled;
          sounds.enabled = next;
          if (next) sounds.tick();
          persistConfig({ ...config, sounds_enabled: next });
        }}
        viewMode={config.view_mode}
        onToggleViewMode={() => {
          sounds.tick();
          persistConfig({
            ...config,
            view_mode: config.view_mode === "carousel" ? "grid" : "carousel",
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
        onOpenSettings={() => {
          sounds.confirm();
          setSettingsTab("general");
          setSettingsOpen(true);
        }}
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
            />
          </div>
        </div>
      )}

      {/* Main Content Area */}
      {activeTab === "catalog" ? (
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
      ) : visibleGames.length === 0 && libraryPlatform !== "all" && !search && !favoritesOnly ? (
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
            void persistConfig({ ...now, dump_dirs: [...now.dump_dirs, ...dirs] });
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
          onClearFavoritesOnly={() => {
            setFavoritesOnly(false);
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
          setDetailGameId={setDetailGameId}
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
          setDetailGameId={setDetailGameId}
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
        persistConfig={persistConfig}
      />

      {/* First launch, over everything but the progress banner and the toasts */}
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
            onToggleFavorite={() => handleToggleFavorite(detailGame)}
            onRemove={async () => {
              try {
                sounds.back();
                const removedName = detailGame.name;
                const lib = await api.removeGame(detailGame.id);
                updateLib(lib);
                setDetailGameId(null);
                showToast(t(lang, "toast.removed", { name: removedName }));
              } catch (e) {
                showToast(formatBackendError(lang, e));
              }
            }}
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
            onSaveEmulatorOverrides={async (overrides) => {
              try {
                const refreshed = await api.setGameEmulatorOverrides(
                  detailGame.id,
                  overrides
                );
                updateLib(refreshed);
                showToast(t(lang, "toast.changesSaved"));
              } catch (e) {
                showToast(formatBackendError(lang, e));
              }
            }}
            onOpenEmulatorSettings={() => {
              setSettingsEmulatorPlatform(detailGame.platform as Platform);
              setSettingsTab("emulators");
              setSettingsOpen(true);
            }}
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
