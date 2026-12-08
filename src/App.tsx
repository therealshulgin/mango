import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowUpCircle,
  FolderOpen,
  Hammer,
  Image as ImageIcon,
  MonitorUp,
  Play,
  Plus,
  Settings,
  SlidersHorizontal,
  Square,
} from "lucide-react";
import mangoLogo from "./assets/mango-logo.png";
import { AddGameModal } from "./components/AddGameModal";
import { ArtworkPickerModal } from "./components/ArtworkPickerModal";
import { CatalogView } from "./components/CatalogView";
import { GameDetailDrawer } from "./components/GameDetailDrawer";
import { GameTile } from "./components/GameTile";
import {
  countActiveGraphicsOverrides,
  DEFAULT_GLOBAL_GRAPHICS,
} from "./components/GraphicsView";
import { PrepareWizardModal } from "./components/PrepareWizardModal";
import { SettingsModal, type SettingsTab } from "./components/SettingsModal";
import { TopBar, type MainTab } from "./components/TopBar";
import { UpdateBanner } from "./components/UpdateBanner";
import { UpdatesModal } from "./components/UpdatesModal";
import { api, formatPlaytime } from "./lib/api";
import { useGamepad, type PadAction } from "./lib/gamepad";
import { formatBackendError, resolveLang, t, type Lang } from "./lib/i18n";
import { sounds } from "./lib/sounds";
import type {
  AddManualGameRequest,
  CatalogItem,
  CatalogResponse,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
  ProgressEvent,
  UpdateInfo,
} from "./types/mango";

const DEFAULT_CONFIG: MangoConfig = {
  scan_dirs: [],
  default_install_dir: "",
  theme: "dark",
  sounds_enabled: true,
  controller_layout: "nintendo",
  steamgriddb_api_key: "",
  minimize_on_launch: false,
  view_mode: "carousel",
  language: "fr",
  global_graphics: { ...DEFAULT_GLOBAL_GRAPHICS },
  catalog_url: "",
};

const TAB_ORDER: MainTab[] = ["library", "catalog"];

export default function App() {
  const [config, setConfig] = useState<MangoConfig>(DEFAULT_CONFIG);
  const [library, setLibrary] = useState<GameEntry[]>([]);
  const [libraryVersion, setLibraryVersion] = useState(0);
  const [catalog, setCatalog] = useState<CatalogItem[]>([]);
  const [catalogMeta, setCatalogMeta] = useState<CatalogResponse | null>(null);
  const [refreshingCatalog, setRefreshingCatalog] = useState(false);
  const [runningIds, setRunningIds] = useState<Set<string>>(new Set());
  const [updates, setUpdates] = useState<Record<string, UpdateInfo>>({});

  const [activeTab, setActiveTab] = useState<MainTab>("library");
  const [search, setSearch] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  const [scanning, setScanning] = useState(false);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [fetchingArtwork, setFetchingArtwork] = useState(false);
  const [updatingGameId, setUpdatingGameId] = useState<string | null>(null);
  const [installingCatalogId, setInstallingCatalogId] = useState<string | null>(
    null
  );

  const [detailOpen, setDetailOpen] = useState(false);
  const [artworkOpen, setArtworkOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<SettingsTab>("general");
  const [updatesOpen, setUpdatesOpen] = useState(false);
  const [addOpen, setAddOpen] = useState(false);
  const [prepareGame, setPrepareGame] = useState<GameEntry | null>(null);

  const [progressEv, setProgressEv] = useState<ProgressEvent | null>(null);
  const [progressLogs, setProgressLogs] = useState<string[]>([]);
  const [toast, setToast] = useState<string | null>(null);

  const carouselRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);

  const lang: Lang = resolveLang(config.language);

  const updateLib = useCallback((next: GameEntry[]) => {
    setLibrary(next);
    setLibraryVersion((v) => v + 1);
  }, []);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3600);
  }, []);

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

  // Apply dark / light Switch 2 theme attribute + sync sounds
  useEffect(() => {
    document.documentElement.setAttribute(
      "data-theme",
      config.theme === "light" ? "light" : "dark"
    );
    sounds.enabled = config.sounds_enabled;
  }, [config.theme, config.sounds_enabled]);

  // Initial load + Tauri event listeners
  useEffect(() => {
    let unlistenProg: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;

    (async () => {
      try {
        const [cfg, lib, catResp, running] = await Promise.all([
          api.getConfig(),
          api.getLibrary(),
          api.fetchCatalog(false),
          api.getRunningGames(),
        ]);
        const normalizedCfg: MangoConfig = {
          ...DEFAULT_CONFIG,
          ...cfg,
          global_graphics: {
            ...DEFAULT_GLOBAL_GRAPHICS,
            ...(cfg.global_graphics || {}),
          },
          catalog_url: cfg.catalog_url || "",
        };
        const initialLang = resolveLang(normalizedCfg.language);
        setConfig(normalizedCfg);
        updateLib(lib);
        setCatalog(catResp.items);
        setCatalogMeta(catResp);
        setRunningIds(new Set(running));

        // Silently check updates in the background on startup
        setCheckingUpdates(true);
        api
          .checkAllUpdates()
          .then((res) => setUpdates(res))
          .catch(() => {})
          .finally(() => setCheckingUpdates(false));

        // Automatically fetch any missing/unreadable covers using built-in keyless Nintendo eShop (+ SteamGridDB fallback)
        runAutoFetchArtwork(false, initialLang, true, "auto");
      } catch (e) {
        showToast(t("fr", "toast.initError", { err: String(e) }));
      }
    })();

    api
      .onUpdateProgress((ev) => {
        setProgressEv(ev);
        if (ev.log_line) {
          setProgressLogs((prev) => [...prev.slice(-120), ev.log_line!]);
        }
      })
      .then((fn) => (unlistenProg = fn));

    api
      .onGameStatus((ev) => {
        setRunningIds((prev) => {
          const next = new Set(prev);
          if (ev.running) next.add(ev.game_id);
          else next.delete(ev.game_id);
          return next;
        });
        setLibrary((prev) =>
          prev.map((g) =>
            g.id === ev.game_id
              ? {
                  ...g,
                  playtime_seconds: ev.playtime_seconds,
                  last_played: ev.last_played ?? g.last_played,
                }
              : g
          )
        );
      })
      .then((fn) => (unlistenStatus = fn));

    return () => {
      unlistenProg?.();
      unlistenStatus?.();
    };
  }, [showToast, runAutoFetchArtwork, updateLib]);

  const visibleGames = useMemo(() => {
    const q = search.trim().toLowerCase();
    return library.filter((g) => {
      if (g.hidden) return false;
      if (!q) return true;
      return (
        g.name.toLowerCase().includes(q) ||
        g.platform.toLowerCase().includes(q) ||
        (g.repo?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [library, search]);

  // Clamp selectedIdx when list changes
  useEffect(() => {
    if (selectedIdx >= visibleGames.length && visibleGames.length > 0) {
      setSelectedIdx(visibleGames.length - 1);
    }
  }, [visibleGames.length, selectedIdx]);

  const focusedGame = visibleGames[selectedIdx] ?? null;

  // Smoothly scroll focused Switch tile into center of carousel
  useEffect(() => {
    if (activeTab !== "library" || config.view_mode !== "carousel") return;
    const node = tileRefs.current[selectedIdx];
    if (node) {
      node.scrollIntoView({
        behavior: "smooth",
        inline: "center",
        block: "nearest",
      });
    }
  }, [selectedIdx, activeTab, config.view_mode]);

  const persistConfig = useCallback(
    async (next: MangoConfig, rescan = false, fetchArtwork = false) => {
      const nextLang = resolveLang(next.language);
      const catalogUrlChanged =
        (next.catalog_url || "").trim() !== (config.catalog_url || "").trim();
      setConfig(next);
      try {
        await api.saveConfig(next);
        if (catalogUrlChanged) {
          setRefreshingCatalog(true);
          const catResp = await api.fetchCatalog(true);
          setCatalog(catResp.items);
          setCatalogMeta(catResp);
          setRefreshingCatalog(false);
        }
        if (rescan) {
          setScanning(true);
          const refreshed = await api.scanLibrary();
          updateLib(refreshed);
          setScanning(false);
          showToast(
            t(nextLang, "toast.detectedGames", { count: refreshed.length })
          );
          await runAutoFetchArtwork(false, nextLang, true, "auto");
        } else if (fetchArtwork) {
          await runAutoFetchArtwork(false, nextLang, false, "auto");
        }
      } catch (e) {
        showToast(formatBackendError(nextLang, e));
      }
    },
    [config.catalog_url, showToast, runAutoFetchArtwork, updateLib]
  );

  const handleRefreshCatalog = useCallback(async () => {
    sounds.tick();
    setRefreshingCatalog(true);
    try {
      const catResp = await api.fetchCatalog(true);
      setCatalog(catResp.items);
      setCatalogMeta(catResp);
      showToast(t(lang, "cat.refreshed", { count: catResp.items.length }));
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setRefreshingCatalog(false);
    }
  }, [lang, showToast]);

  const handleSaveCatalogUrl = useCallback(
    async (url: string) => {
      const next = { ...config, catalog_url: url };
      setConfig(next);
      setRefreshingCatalog(true);
      try {
        await api.saveConfig(next);
        const catResp = await api.fetchCatalog(true);
        setCatalog(catResp.items);
        setCatalogMeta(catResp);
        showToast(t(lang, "cat.refreshed", { count: catResp.items.length }));
      } catch (e) {
        showToast(formatBackendError(lang, e));
      } finally {
        setRefreshingCatalog(false);
      }
    },
    [config, lang, showToast]
  );

  const handleFetchArtworkFromSettings = useCallback(
    async (
      draftCfg: MangoConfig,
      force: boolean,
      provider: "auto" | "nintendo" | "steamgriddb"
    ) => {
      const nextLang = resolveLang(draftCfg.language);
      setConfig(draftCfg);
      try {
        await api.saveConfig(draftCfg);
        await runAutoFetchArtwork(force, nextLang, false, provider);
      } catch (e) {
        showToast(formatBackendError(nextLang, e));
      }
    },
    [runAutoFetchArtwork, showToast]
  );

  const handleGlobalGraphicsChange = useCallback(
    async (nextGfx: GlobalGraphicsConfig) => {
      const nextCfg = { ...config, global_graphics: nextGfx };
      setConfig(nextCfg);
      try {
        await api.saveConfig(nextCfg);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [config, lang, showToast]
  );

  const handleApplyGlobalGraphicsAll = useCallback(
    async (gfxCfg: GlobalGraphicsConfig) => {
      try {
        const res = await api.applyGlobalGraphicsAll(gfxCfg);
        if (res.errors.length > 0) {
          showToast(res.errors[0]);
        } else if (res.applied_games > 0) {
          showToast(t(lang, "toast.gfxApplied", { count: res.applied_games }));
        } else {
          showToast(t(lang, "toast.gfxNothingToApply"));
        }
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleToggleGameGlobalGraphics = useCallback(
    async (gameId: string, enabled: boolean) => {
      try {
        const refreshed = await api.setGameUseGlobalGraphics(gameId, enabled);
        updateLib(refreshed);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast, updateLib]
  );

  const handleScan = useCallback(async () => {
    sounds.tick();
    setScanning(true);
    try {
      const lib = await api.scanLibrary();
      updateLib(lib);
      showToast(t(lang, "toast.scanDone", { count: lib.length }));
      runAutoFetchArtwork(false, lang, true, "auto");
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setScanning(false);
    }
  }, [lang, showToast, runAutoFetchArtwork, updateLib]);

  const handleCheckUpdates = useCallback(async () => {
    sounds.tick();
    setCheckingUpdates(true);
    try {
      const map = await api.checkAllUpdates();
      setUpdates(map);
      const count = Object.values(map).filter((u) => u.has_update).length;
      showToast(
        count > 0
          ? t(lang, "toast.updatesAvailable", { count })
          : t(lang, "toast.allUpToDate")
      );
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setCheckingUpdates(false);
    }
  }, [lang, showToast]);

  const handleLaunch = useCallback(
    async (game: GameEntry) => {
      if (game.needs_prepare && game.prepare_program) {
        sounds.confirm();
        setPrepareGame(game);
        return;
      }
      sounds.launch();
      try {
        await api.launchGame(game.id);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleStartPrepare = useCallback(
    async (
      game: GameEntry,
      inputs: Record<string, string>,
      optionIds: string[]
    ) => {
      if (updatingGameId) return;
      setPrepareGame(null);
      setDetailOpen(false);
      setUpdatingGameId(game.id);
      setProgressLogs([]);
      setProgressEv({
        game_id: game.id,
        title: game.name,
        stage: "build",
        progress: 0.03,
        message: game.prepare_label || t(lang, "prep.starting"),
        done: false,
      });
      try {
        const updated = await api.runPrepareWizard(game.id, inputs, optionIds);
        setLibrary((prev) =>
          prev.map((g) => (g.id === updated.id ? updated : g))
        );
        setLibraryVersion((v) => v + 1);
        sounds.confirm();
        showToast(t(lang, "prep.finished", { name: game.name }));
      } catch (e) {
        setProgressEv({
          game_id: game.id,
          title: game.name,
          stage: "error",
          progress: 1,
          message: t(lang, "prep.failed"),
          done: true,
          error: formatBackendError(lang, e),
        });
      } finally {
        setUpdatingGameId(null);
      }
    },
    [updatingGameId, lang, showToast]
  );

  const handleStop = useCallback(
    async (game: GameEntry) => {
      sounds.back();
      try {
        await api.stopGame(game.id);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleRunUpdate = useCallback(
    async (game: GameEntry) => {
      if (updatingGameId) return;
      sounds.confirm();
      setUpdatingGameId(game.id);
      setProgressLogs([]);
      setProgressEv({
        game_id: game.id,
        title: game.name,
        stage: "check",
        progress: 0.02,
        message: t(lang, "toast.updateStart"),
        done: false,
      });
      try {
        const updated = await api.runUpdatePipeline(game.id);
        setLibrary((prev) =>
          prev.map((g) => (g.id === updated.id ? updated : g))
        );
        setLibraryVersion((v) => v + 1);
        setUpdates((prev) => {
          const copy = { ...prev };
          if (copy[game.id]) {
            copy[game.id] = { ...copy[game.id], has_update: false };
          }
          return copy;
        });
        showToast(t(lang, "toast.updated", { name: game.name }));
      } catch (e) {
        setProgressEv({
          game_id: game.id,
          title: game.name,
          stage: "error",
          progress: 1,
          message: t(lang, "toast.updateFailed"),
          done: true,
          error: formatBackendError(lang, e),
        });
      } finally {
        setUpdatingGameId(null);
      }
    },
    [updatingGameId, lang, showToast]
  );

  const handleInstallCatalog = useCallback(
    async (item: CatalogItem, customDir?: string) => {
      if (installingCatalogId) return;
      sounds.confirm();
      setInstallingCatalogId(item.id);
      setProgressLogs([]);
      setProgressEv({
        game_id: item.id,
        title: item.name,
        stage: "check",
        progress: 0.03,
        message: t(lang, "toast.installPrep"),
        done: false,
      });
      try {
        const entry = await api.installFromCatalog(item.id, customDir);
        setLibrary((prev) => {
          const exists = prev.some((g) => g.id === entry.id);
          return exists
            ? prev.map((g) => (g.id === entry.id ? entry : g))
            : [entry, ...prev];
        });
        setLibraryVersion((v) => v + 1);
        showToast(t(lang, "toast.installed", { name: item.name }));
        runAutoFetchArtwork(false, lang, true, "auto");
      } catch (e) {
        setProgressEv({
          game_id: item.id,
          title: item.name,
          stage: "error",
          progress: 1,
          message: t(lang, "toast.installFailed"),
          done: true,
          error: formatBackendError(lang, e),
        });
      } finally {
        setInstallingCatalogId(null);
      }
    },
    [installingCatalogId, lang, showToast, runAutoFetchArtwork]
  );

  const handleCreateShortcut = useCallback(
    async (game: GameEntry) => {
      try {
        const p = await api.createShortcut(game.id, true);
        sounds.confirm();
        showToast(
          t(lang, "toast.shortcutCreated", {
            file: p.split("\\").pop() || p,
          })
        );
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleAddManual = useCallback(
    async (req: AddManualGameRequest) => {
      try {
        const lib = await api.addManualGame(req);
        updateLib(lib);
        showToast(t(lang, "toast.addedToMango", { name: req.name }));
        runAutoFetchArtwork(false, lang, true, "auto");
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast, runAutoFetchArtwork, updateLib]
  );

  const handleUpdateAll = useCallback(
    async (gamesToUpdate: GameEntry[]) => {
      for (const g of gamesToUpdate) {
        await handleRunUpdate(g);
      }
    },
    [handleRunUpdate]
  );

  const anyModalOpen =
    detailOpen ||
    artworkOpen ||
    settingsOpen ||
    updatesOpen ||
    addOpen ||
    Boolean(prepareGame);

  // Unified Nintendo Switch 2 navigation handler (Keyboard + Gamepad)
  const handleNavAction = useCallback(
    (action: PadAction) => {
      if (action === "back") {
        if (prepareGame) {
          sounds.back();
          setPrepareGame(null);
        } else if (artworkOpen) {
          sounds.back();
          setArtworkOpen(false);
        } else if (detailOpen) {
          sounds.back();
          setDetailOpen(false);
        } else if (updatesOpen) {
          sounds.back();
          setUpdatesOpen(false);
        } else if (settingsOpen) {
          sounds.back();
          setSettingsOpen(false);
        } else if (addOpen) {
          sounds.back();
          setAddOpen(false);
        }
        return;
      }

      if (anyModalOpen) return;

      if (action === "prevTab" || action === "nextTab") {
        sounds.tick();
        setActiveTab((prev) => {
          const idx = TAB_ORDER.indexOf(prev);
          const nextIdx =
            action === "nextTab"
              ? (idx + 1) % TAB_ORDER.length
              : (idx - 1 + TAB_ORDER.length) % TAB_ORDER.length;
          return TAB_ORDER[nextIdx];
        });
        return;
      }

      if (activeTab !== "library" || visibleGames.length === 0) return;

      if (action === "left") {
        sounds.tick();
        setSelectedIdx((i) => Math.max(0, i - 1));
      } else if (action === "right") {
        sounds.tick();
        setSelectedIdx((i) => Math.min(visibleGames.length - 1, i + 1));
      } else if (action === "confirm" && focusedGame) {
        if (runningIds.has(focusedGame.id)) {
          setDetailOpen(true);
        } else {
          handleLaunch(focusedGame);
        }
      } else if (action === "details" && focusedGame) {
        sounds.confirm();
        setDetailOpen(true);
      } else if (action === "update") {
        sounds.confirm();
        setUpdatesOpen(true);
      }
    },
    [
      prepareGame,
      artworkOpen,
      detailOpen,
      updatesOpen,
      settingsOpen,
      addOpen,
      anyModalOpen,
      activeTab,
      visibleGames.length,
      focusedGame,
      runningIds,
      handleLaunch,
    ]
  );

  const { padName } = useGamepad({
    layout: config.controller_layout,
    onAction: handleNavAction,
    enabled: true,
  });

  // Keyboard shortcuts mirroring controller actions
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        if (e.key === "Escape") target.blur();
        return;
      }
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        handleNavAction("left");
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        handleNavAction("right");
      } else if (e.key === "Enter") {
        e.preventDefault();
        handleNavAction("confirm");
      } else if (e.key === "Escape") {
        e.preventDefault();
        handleNavAction("back");
      } else if (e.key.toLowerCase() === "x" || e.key === " ") {
        if (!anyModalOpen && activeTab === "library") {
          e.preventDefault();
          handleNavAction("details");
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleNavAction, anyModalOpen, activeTab]);

  const updateCount = useMemo(
    () => Object.values(updates).filter((u) => u.has_update).length,
    [updates]
  );

  const activeGraphicsCount = useMemo(
    () => countActiveGraphicsOverrides(config.global_graphics),
    [config.global_graphics]
  );

  const ambientAccent = focusedGame?.accent_color || "#FF6B4A";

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
        onToggleLang={() => {
          sounds.tick();
          const nextLang = lang === "fr" ? "en" : "fr";
          persistConfig({ ...config, language: nextLang });
        }}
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
      />

      {/* Main Content Area */}
      {activeTab === "catalog" ? (
        <CatalogView
          lang={lang}
          catalog={catalog}
          catalogMeta={catalogMeta}
          catalogUrl={config.catalog_url}
          refreshingCatalog={refreshingCatalog}
          library={library}
          search={search}
          defaultInstallDir={config.default_install_dir}
          installingId={installingCatalogId}
          onInstall={handleInstallCatalog}
          onRefreshCatalog={handleRefreshCatalog}
          onSaveCatalogUrl={handleSaveCatalogUrl}
          onToast={showToast}
          onChangeDefaultInstallDir={async () => {
            const dir = await api.pickFolder(t(lang, "set.pickDefaultInstall"));
            if (dir) {
              persistConfig({ ...config, default_install_dir: dir });
              showToast(t(lang, "toast.defaultInstallDir", { dir }));
            }
          }}
        />
      ) : visibleGames.length === 0 ? (
        <main className="flex-1 flex flex-col items-center justify-center p-8 text-center gap-4">
          <img
            src={mangoLogo}
            alt="Mango"
            draggable={false}
            className="w-20 h-20 object-contain drop-shadow-2xl select-none"
          />
          <div className="space-y-1 max-w-md">
            <h2 className="text-xl font-extrabold">
              {search
                ? t(lang, "home.emptySearchTitle")
                : t(lang, "home.emptyTitle")}
            </h2>
            <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
              {search
                ? t(lang, "home.emptySearchDesc")
                : t(lang, "home.emptyDesc")}
            </p>
          </div>
          <div className="flex gap-3 mt-2">
            <button
              onClick={() => setSettingsOpen(true)}
              className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
              style={{
                background:
                  "linear-gradient(135deg, var(--accent-primary), #FF8E3C)",
              }}
            >
              {t(lang, "home.configureFolders")}
            </button>
            <button
              onClick={() => setActiveTab("catalog")}
              className="px-5 py-2.5 rounded-2xl text-sm font-bold cursor-pointer"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-strong)",
              }}
            >
              {t(lang, "home.openCatalog")}
            </button>
          </div>
        </main>
      ) : config.view_mode === "carousel" ? (
        <main className="flex-1 flex flex-col justify-center overflow-hidden relative z-10">
          {/* Switch 2 Horizontal Carousel */}
          <div
            ref={carouselRef}
            onWheel={(e) => {
              if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
                carouselRef.current?.scrollBy({
                  left: e.deltaY * 1.4,
                  behavior: "smooth",
                });
              }
            }}
            className="flex items-center gap-5 overflow-x-auto no-scrollbar px-16 pb-4"
          >
            {visibleGames.map((game, idx) => (
              <div
                key={game.id}
                ref={(el) => {
                  tileRefs.current[idx] = el;
                }}
              >
                <GameTile
                  game={game}
                  lang={lang}
                  focused={idx === selectedIdx}
                  running={runningIds.has(game.id)}
                  updateInfo={updates[game.id]}
                  size="carousel"
                  onFocus={() => {
                    if (idx !== selectedIdx) {
                      sounds.tick();
                      setSelectedIdx(idx);
                    }
                  }}
                  onLaunch={() => handleLaunch(game)}
                  onOpenDetails={() => {
                    sounds.confirm();
                    setDetailOpen(true);
                  }}
                />
              </div>
            ))}

            {/* Switch-style end-of-row "Add Recomp" tile */}
            <div className="flex flex-col items-center shrink-0 pt-10 pb-4 px-1">
              <div className="h-8 mb-2.5" />
              <button
                onClick={() => {
                  sounds.confirm();
                  setAddOpen(true);
                }}
                className="w-[180px] h-[180px] rounded-[26px] flex flex-col items-center justify-center gap-2.5 cursor-pointer transition-all hover:scale-105"
                style={{
                  background: "var(--bg-surface)",
                  border: "2px dashed var(--border-strong)",
                  color: "var(--text-secondary)",
                }}
              >
                <Plus className="w-8 h-8" />
                <span className="text-xs font-bold">
                  {t(lang, "home.addTile")}
                </span>
              </button>
            </div>
          </div>

          {/* Signature Switch 2 Circular Action Dock for focused game */}
          {focusedGame && (
            <div className="flex flex-col items-center mt-5 gap-3 animate-fade-up">
              <div className="flex items-center gap-3.5">
                {/* Play / Prepare / Stop hero pill */}
                {runningIds.has(focusedGame.id) ? (
                  <button
                    onClick={() => handleStop(focusedGame)}
                    className="h-12 px-7 rounded-full text-sm font-extrabold text-white bg-red-500 hover:bg-red-600 flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105"
                  >
                    <Square className="w-4 h-4 fill-current" />
                    <span>{t(lang, "home.stop")}</span>
                  </button>
                ) : focusedGame.needs_prepare && focusedGame.prepare_program ? (
                  <button
                    onClick={() => {
                      sounds.confirm();
                      setPrepareGame(focusedGame);
                    }}
                    className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                    style={{
                      background: "linear-gradient(135deg, #F59E0B, #FF5442)",
                    }}
                  >
                    <Hammer className="w-4 h-4" />
                    <span>{t(lang, "drawer.prepare")}</span>
                  </button>
                ) : (
                  <button
                    onClick={() => handleLaunch(focusedGame)}
                    className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                    style={{
                      background: `linear-gradient(135deg, ${focusedGame.accent_color}, #FF6B4A)`,
                    }}
                  >
                    <Play className="w-4 h-4 fill-current" />
                    <span>{t(lang, "home.play")}</span>
                  </button>
                )}

                {/* Switch circular icon buttons */}
                {[
                  {
                    icon: SlidersHorizontal,
                    label: t(lang, "home.dockOptions"),
                    color: "#38BDF8",
                    onClick: () => {
                      sounds.confirm();
                      setDetailOpen(true);
                    },
                  },
                  {
                    icon: ArrowUpCircle,
                    label: updates[focusedGame.id]?.has_update
                      ? t(lang, "home.dockUpdateVer", {
                          ver: updates[focusedGame.id].latest_version,
                        })
                      : t(lang, "home.dockUpdates"),
                    color: updates[focusedGame.id]?.has_update
                      ? "#FF5442"
                      : "#22C58B",
                    badge: updates[focusedGame.id]?.has_update,
                    onClick: () => {
                      if (updates[focusedGame.id]?.has_update) {
                        handleRunUpdate(focusedGame);
                      } else {
                        sounds.confirm();
                        setDetailOpen(true);
                      }
                    },
                  },
                  {
                    icon: ImageIcon,
                    label: t(lang, "home.dockArtwork"),
                    color: "#F59E0B",
                    onClick: () => {
                      sounds.confirm();
                      setArtworkOpen(true);
                    },
                  },
                  {
                    icon: MonitorUp,
                    label: t(lang, "home.dockShortcut"),
                    color: "#A78BFA",
                    onClick: () => handleCreateShortcut(focusedGame),
                  },
                  {
                    icon: FolderOpen,
                    label: t(lang, "home.dockFolder"),
                    color: "#94A3B8",
                    onClick: () => api.openFolder(focusedGame.install_dir),
                  },
                  {
                    icon: Settings,
                    label: t(lang, "home.dockSettings"),
                    color: "#94A3B8",
                    onClick: () => {
                      sounds.confirm();
                      setSettingsTab("general");
                      setSettingsOpen(true);
                    },
                  },
                ].map((btn) => {
                  const Icon = btn.icon;
                  return (
                    <button
                      key={btn.label}
                      onClick={btn.onClick}
                      title={btn.label}
                      className="relative w-12 h-12 rounded-full flex items-center justify-center cursor-pointer transition-all hover:scale-110 hover:-translate-y-0.5 shadow-md"
                      style={{
                        background: "var(--bg-surface)",
                        border: "1px solid var(--border-strong)",
                        color: btn.color,
                      }}
                    >
                      <Icon className="w-5 h-5" />
                      {btn.badge && (
                        <span className="absolute -top-0.5 -right-0.5 w-3.5 h-3.5 rounded-full bg-[#FF5442] border-2 border-[var(--bg-canvas)]" />
                      )}
                    </button>
                  );
                })}
              </div>

              <div
                className="text-xs font-medium flex items-center gap-2"
                style={{ color: "var(--text-muted)" }}
              >
                <span>{focusedGame.platform}</span>
                {focusedGame.installed_version && (
                  <>
                    <span>·</span>
                    <span className="tabular-nums">
                      v{focusedGame.installed_version.replace(/^v/i, "")}
                    </span>
                  </>
                )}
                <span>·</span>
                <span className="tabular-nums">
                  {formatPlaytime(focusedGame.playtime_seconds, lang)}
                </span>
              </div>
            </div>
          )}
        </main>
      ) : (
        /* "All Software" Grid View */
        <main className="flex-1 overflow-y-auto mango-scroll px-8 py-6 relative z-10">
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-5 pb-10">
            {visibleGames.map((game, idx) => (
              <GameTile
                key={game.id}
                game={game}
                lang={lang}
                focused={idx === selectedIdx}
                running={runningIds.has(game.id)}
                updateInfo={updates[game.id]}
                size="grid"
                onFocus={() => {
                  sounds.tick();
                  setSelectedIdx(idx);
                }}
                onLaunch={() => handleLaunch(game)}
                onOpenDetails={() => {
                  setSelectedIdx(idx);
                  sounds.confirm();
                  setDetailOpen(true);
                }}
              />
            ))}
          </div>
        </main>
      )}

      {/* Authentic Switch 2 Bottom Hint Strip */}
      <footer
        className="px-7 py-2.5 flex items-center justify-between text-xs shrink-0 z-20"
        style={{
          background: "var(--bg-glass)",
          borderTop: "1px solid var(--border-subtle)",
          color: "var(--text-secondary)",
        }}
      >
        <div className="flex items-center gap-4 font-semibold">
          <span>
            {t(lang, "footer.summary", {
              games: visibleGames.length,
              dirs: config.scan_dirs.length,
            })}
          </span>
        </div>

        <div className="flex items-center gap-4 text-[11px] font-semibold">
          <span className="flex items-center gap-1.5">
            <kbd className="px-1.5 py-0.5 rounded-full bg-white/10 font-bold">
              {t(lang, "footer.keyEnter")}
            </kbd>
            {t(lang, "footer.launch")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd className="px-1.5 py-0.5 rounded-full bg-white/10 font-bold">
              {t(lang, "footer.keyOptions")}
            </kbd>
            {t(lang, "footer.options")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd className="px-1.5 py-0.5 rounded-full bg-white/10 font-bold">
              L / R
            </kbd>
            {t(lang, "footer.catalog")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd className="px-1.5 py-0.5 rounded-full bg-white/10 font-bold">
              ← →
            </kbd>
            {t(lang, "footer.navigate")}
          </span>
        </div>
      </footer>

      {/* Toast Notification */}
      {toast && (
        <div
          className="fixed top-20 left-1/2 -translate-x-1/2 z-50 px-5 py-2.5 rounded-full text-xs font-bold shadow-2xl animate-fade-up"
          style={{
            background: "var(--text-primary)",
            color: "var(--bg-canvas)",
          }}
        >
          {toast}
        </div>
      )}

      {/* Live Update / Install Progress Banner */}
      {progressEv && (
        <UpdateBanner
          lang={lang}
          event={progressEv}
          logs={progressLogs}
          onDismiss={() => setProgressEv(null)}
        />
      )}

      {/* Drawers & Modals */}
      {detailOpen && focusedGame && (
        <GameDetailDrawer
          game={focusedGame}
          lang={lang}
          running={runningIds.has(focusedGame.id)}
          updateInfo={updates[focusedGame.id]}
          updating={updatingGameId === focusedGame.id}
          onClose={() => {
            sounds.back();
            setDetailOpen(false);
          }}
          onLaunch={() => handleLaunch(focusedGame)}
          onStop={() => handleStop(focusedGame)}
          onCheckUpdate={async () => {
            try {
              const info = await api.checkGameUpdate(focusedGame.id);
              setUpdates((prev) => ({ ...prev, [focusedGame.id]: info }));
              showToast(
                info.has_update
                  ? t(lang, "toast.newVersion", { ver: info.latest_version })
                  : t(lang, "toast.alreadyUpToDate", {
                      ver: info.latest_version,
                    })
              );
            } catch (e) {
              showToast(formatBackendError(lang, e));
            }
          }}
          onRunUpdate={() => handleRunUpdate(focusedGame)}
          onOpenArtwork={() => {
            sounds.confirm();
            setArtworkOpen(true);
          }}
          onOpenPrepare={() => {
            sounds.confirm();
            setPrepareGame(focusedGame);
          }}
          onCreateShortcut={() => handleCreateShortcut(focusedGame)}
          onRemove={async () => {
            sounds.back();
            const lib = await api.removeGame(focusedGame.id);
            updateLib(lib);
            setDetailOpen(false);
            showToast(t(lang, "toast.removed", { name: focusedGame.name }));
          }}
          onSaveMeta={async (updated) => {
            const lib = await api.updateGameMetadata(updated);
            updateLib(lib);
            showToast(t(lang, "toast.changesSaved"));
          }}
          onToggleGlobalGraphics={(enabled) =>
            handleToggleGameGlobalGraphics(focusedGame.id, enabled)
          }
          onOpenGlobalGraphics={() => {
            setSettingsTab("graphics");
            setSettingsOpen(true);
          }}
          onToast={showToast}
        />
      )}

      {artworkOpen && focusedGame && (
        <ArtworkPickerModal
          game={focusedGame}
          lang={lang}
          hasApiKey={Boolean(config.steamgriddb_api_key.trim())}
          onClose={() => {
            sounds.back();
            setArtworkOpen(false);
          }}
          onGameUpdated={(updated) => {
            setLibrary((prev) =>
              prev.map((g) => (g.id === updated.id ? updated : g))
            );
            setLibraryVersion((v) => v + 1);
            showToast(t(lang, "toast.artworkUpdated"));
          }}
          onOpenSettings={() => setSettingsOpen(true)}
        />
      )}

      {updatesOpen && (
        <UpdatesModal
          lang={lang}
          library={library}
          updates={updates}
          checking={checkingUpdates}
          updatingGameId={updatingGameId}
          onClose={() => {
            sounds.back();
            setUpdatesOpen(false);
          }}
          onCheckAll={handleCheckUpdates}
          onRunUpdate={(g) => {
            setUpdatesOpen(false);
            handleRunUpdate(g);
          }}
          onUpdateAll={(list) => {
            setUpdatesOpen(false);
            handleUpdateAll(list);
          }}
        />
      )}

      {settingsOpen && (
        <SettingsModal
          config={config}
          initialTab={settingsTab}
          library={library}
          libraryVersion={libraryVersion}
          fetchingArtwork={fetchingArtwork}
          onClose={() => {
            sounds.back();
            setSettingsOpen(false);
          }}
          onSave={persistConfig}
          onFetchArtworkNow={handleFetchArtworkFromSettings}
          onChangeGlobalGraphics={handleGlobalGraphicsChange}
          onApplyGlobalGraphicsAll={handleApplyGlobalGraphicsAll}
          onToggleGameGlobalGraphics={handleToggleGameGlobalGraphics}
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

      {prepareGame && (
        <PrepareWizardModal
          game={prepareGame}
          lang={lang}
          onClose={() => {
            sounds.back();
            setPrepareGame(null);
          }}
          onStartPrepare={handleStartPrepare}
        />
      )}
    </div>
  );
}
