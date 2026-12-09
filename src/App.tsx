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
import { CatalogGameSheet } from "./components/CatalogGameSheet";
import { CatalogView } from "./components/CatalogView";
import { GameDetailDrawer } from "./components/GameDetailDrawer";
import { GameTile } from "./components/GameTile";
import {
  countActiveGraphicsOverrides,
  DEFAULT_GLOBAL_GRAPHICS,
} from "./components/GraphicsView";
import { PlatformFilter } from "./components/PlatformFilter";
import { PrepareWizardModal } from "./components/PrepareWizardModal";
import { SettingsModal, type SettingsTab } from "./components/SettingsModal";
import { TopBar, type MainTab } from "./components/TopBar";
import { UpdateBanner } from "./components/UpdateBanner";
import { UpdatesModal } from "./components/UpdatesModal";
import { api, baseName, formatPlaytime, isWebUrl } from "./lib/api";
import { gameKey, groupCatalog } from "./lib/catalogGroups";
import { activateFocused, moveFocus, topDialog } from "./lib/dialog";
import { useGamepad, type PadAction } from "./lib/gamepad";
import { formatBackendError, resolveLang, t, type Lang } from "./lib/i18n";
import {
  PLATFORM_TITLES,
  countByPlatform,
  type PlatformFilterValue,
} from "./lib/platforms";
import { sounds } from "./lib/sounds";
import type {
  AddManualGameRequest,
  CatalogItem,
  CatalogItemStatus,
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
  show_unprepared: true,
  dump_dirs: [],
};

const TAB_ORDER: MainTab[] = ["library", "catalog"];

/**
 * Installed but never prepared: hidden unless the player shows them. A game that only needs to be
 * prepared again for a new release stays in the library, with its "To prepare" badge.
 */
const neverPrepared = (g: GameEntry) => g.needs_prepare && !g.prepared_version;

/** Keeps a render error inside one window: that window closes, the rest of Mango stays usable. */
class WindowBoundary extends React.Component<
  { onError: (error: unknown) => void; children: React.ReactNode },
  { failed: boolean }
> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  componentDidCatch(error: unknown) {
    this.props.onError(error);
  }
  render() {
    return this.state.failed ? null : this.props.children;
  }
}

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
  const [catalog, setCatalog] = useState<CatalogItem[]>([]);
  const [catalogMeta, setCatalogMeta] = useState<CatalogResponse | null>(null);
  const [refreshingCatalog, setRefreshingCatalog] = useState(false);
  const [catalogStatus, setCatalogStatus] = useState<
    Record<string, CatalogItemStatus>
  >({});
  const [checkingCatalogStatus, setCheckingCatalogStatus] = useState(false);
  const catalogStatusRequestedRef = useRef(false);
  const [runningIds, setRunningIds] = useState<Set<string>>(new Set());
  const [updates, setUpdates] = useState<Record<string, UpdateInfo>>({});

  const [activeTab, setActiveTab] = useState<MainTab>("library");
  const [libraryPlatform, setLibraryPlatform] = useState<PlatformFilterValue>("all");
  const [catalogPlatform, setCatalogPlatform] = useState<PlatformFilterValue>("all");
  /** Game whose "choose a version" sheet is open (see catalogGroups.gameKey). */
  const [openGameKey, setOpenGameKey] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);

  const [scanning, setScanning] = useState(false);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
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
  const [updatesOpen, setUpdatesOpen] = useState(false);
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
  const launchTimersRef = useRef<number[]>([]);

  const lang: Lang = resolveLang(config.language);
  const langRef = useRef<Lang>(lang);
  langRef.current = lang;

  const detailGame = useMemo(
    () => (detailGameId ? library.find((g) => g.id === detailGameId) ?? null : null),
    [library, detailGameId]
  );
  const artworkGame = useMemo(
    () => (artworkGameId ? library.find((g) => g.id === artworkGameId) ?? null : null),
    [library, artworkGameId]
  );
  const prepareGame = useMemo(
    () => (prepareGameId ? library.find((g) => g.id === prepareGameId) ?? null : null),
    [library, prepareGameId]
  );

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
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
      for (const id of launchTimersRef.current) {
        window.clearTimeout(id);
      }
    };
  }, []);

  const updateLib = useCallback((next: GameEntry[]) => {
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

  // Initial load + Tauri event listeners (StrictMode-safe)
  useEffect(() => {
    let disposed = false;
    let unlistenProg: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;

    (async () => {
      try {
        // The catalog may wait on the network (remote URL): never hold the config back for it
        const catalogSeq = ++catalogSeqRef.current;
        api
          .fetchCatalog(false)
          .then((catResp) => {
            if (disposed || catalogSeq !== catalogSeqRef.current) return;
            setCatalog(catResp.items);
            setCatalogMeta(catResp);
          })
          .catch(() => {});
        const [cfg, lib, running] = await Promise.all([
          api.getConfig(),
          api.getLibrary(),
          api.getRunningGames(),
        ]);
        if (disposed) return;
        const normalizedCfg: MangoConfig = {
          ...DEFAULT_CONFIG,
          ...cfg,
          global_graphics: {
            ...DEFAULT_GLOBAL_GRAPHICS,
            ...(cfg.global_graphics || {}),
          },
          catalog_url: cfg.catalog_url || "",
          show_unprepared: cfg.show_unprepared ?? true,
        };
        const initialLang = resolveLang(normalizedCfg.language);
        configRef.current = normalizedCfg;
        configLoadedRef.current = true;
        setConfig(normalizedCfg);
        setConfigLoaded(true);
        updateLib(lib);
        setRunningIds(new Set(running));

        // Silently check updates in the background on startup
        setCheckingUpdates(true);
        api
          .checkAllUpdates()
          .then((res) => {
            if (!disposed) setUpdates(res);
          })
          .catch(() => {})
          .finally(() => {
            if (!disposed) setCheckingUpdates(false);
          });

        // Automatically fetch any missing/unreadable covers using built-in keyless Nintendo eShop (+ SteamGridDB fallback)
        runAutoFetchArtwork(false, initialLang, true, "auto");
      } catch (e) {
        if (!disposed) {
          const fallbackLang = resolveLang(
            typeof navigator !== "undefined" ? navigator.language : "fr"
          );
          showToast(
            t(fallbackLang, "toast.initError", {
              err: formatBackendError(fallbackLang, e),
            })
          );
        }
      }
    })();

    api
      .onUpdateProgress((ev) => {
        if (disposed) return;
        if (
          progressTargetRef.current &&
          ev.game_id !== progressTargetRef.current
        ) {
          return;
        }
        // Error events carry the raw backend error (sometimes a `CODE|value` string)
        setProgressEv(
          ev.error
            ? {
                ...ev,
                message: formatBackendError(langRef.current, ev.message),
                error: formatBackendError(langRef.current, ev.error),
              }
            : ev
        );
        if (ev.log_line) {
          setProgressLogs((prev) => [...prev.slice(-120), ev.log_line!]);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenProg = fn;
      })
      .catch(() => {});

    api
      .onGameStatus((ev) => {
        if (disposed) return;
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
      .then((fn) => {
        if (disposed) fn();
        else unlistenStatus = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlistenProg?.();
      unlistenStatus?.();
    };
  }, [showToast, runAutoFetchArtwork, updateLib]);

  const unpreparedCount = useMemo(
    () => library.filter((g) => !g.hidden && neverPrepared(g)).length,
    [library]
  );

  // Games the library can show at all (hidden and, if asked, unprepared ones left out)
  const shownGames = useMemo(
    () =>
      library.filter(
        (g) => !g.hidden && (config.show_unprepared || !neverPrepared(g))
      ),
    [library, config.show_unprepared]
  );
  const libraryPlatformCounts = useMemo(() => countByPlatform(shownGames), [shownGames]);

  const visibleGames = useMemo(() => {
    const q = search.trim().toLowerCase();
    return shownGames.filter((g) => {
      if (libraryPlatform !== "all" && g.platform !== libraryPlatform) return false;
      if (!q) return true;
      return (
        g.name.toLowerCase().includes(q) ||
        g.platform.toLowerCase().includes(q) ||
        (g.repo?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [shownGames, search, libraryPlatform]);

  const installedRepos = useMemo(
    () =>
      new Set(
        library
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

  // Two installed projects of the same game look alike: label each tile with its project
  const projectLabels = useMemo(() => {
    const counts = new Map<string, number>();
    for (const g of shownGames) counts.set(gameKey(g), (counts.get(gameKey(g)) ?? 0) + 1);
    const labels = new Map<string, string>();
    for (const g of shownGames) {
      if ((counts.get(gameKey(g)) ?? 0) < 2) continue;
      const repo = g.repo?.toLowerCase();
      const fromCatalog = repo
        ? catalog.find((item) => item.repo.toLowerCase() === repo)?.project_name
        : undefined;
      labels.set(g.id, fromCatalog || g.repo?.split("/").pop() || baseName(g.install_dir));
    }
    return labels;
  }, [shownGames, catalog]);

  // Clamp selectedIdx when list changes
  useEffect(() => {
    tileRefs.current.length = visibleGames.length;
    if (selectedIdx >= visibleGames.length && visibleGames.length > 0) {
      setSelectedIdx(visibleGames.length - 1);
    }
  }, [visibleGames.length, selectedIdx]);

  const focusedGame = visibleGames[selectedIdx] ?? null;

  // Smoothly scroll focused Switch tile into view in both carousel and grid views
  useEffect(() => {
    if (activeTab !== "library") return;
    const node = tileRefs.current[selectedIdx];
    if (!node) return;
    if (config.view_mode === "carousel") {
      node.scrollIntoView({
        behavior: "smooth",
        inline: "center",
        block: "nearest",
      });
    } else {
      node.scrollIntoView({
        behavior: "smooth",
        block: "nearest",
        inline: "nearest",
      });
    }
  }, [selectedIdx, activeTab, config.view_mode]);

  const persistConfig = useCallback(
    async (next: MangoConfig, rescan = false, fetchArtwork = false) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const nextLang = resolveLang(next.language);
      const catalogUrlChanged =
        (next.catalog_url || "").trim() !== (prev.catalog_url || "").trim();
      setConfig(next);
      try {
        await api.saveConfig(next);
      } catch (e) {
        setConfig(prev);
        showToast(formatBackendError(nextLang, e));
        return;
      }

      if (catalogUrlChanged) {
        setRefreshingCatalog(true);
        try {
          ++catalogSeqRef.current;
          const catResp = await api.fetchCatalog(true);
          setCatalog(catResp.items);
          setCatalogMeta(catResp);
        } catch (e) {
          showToast(formatBackendError(nextLang, e));
        } finally {
          setRefreshingCatalog(false);
        }
      }

      if (rescan) {
        setScanning(true);
        try {
          const refreshed = await api.scanLibrary();
          updateLib(refreshed);
          showToast(
            t(nextLang, "toast.detectedGames", { count: refreshed.length })
          );
          await runAutoFetchArtwork(false, nextLang, true, "auto");
        } catch (e) {
          showToast(formatBackendError(nextLang, e));
        } finally {
          setScanning(false);
        }
      } else if (fetchArtwork) {
        await runAutoFetchArtwork(false, nextLang, false, "auto");
      }
    },
    [showToast, runAutoFetchArtwork, updateLib]
  );

  /** Flags catalog projects whose repository vanished or that have no release (cached 12 h). */
  const refreshCatalogStatus = useCallback(async (force: boolean) => {
    setCheckingCatalogStatus(true);
    try {
      setCatalogStatus(await api.checkCatalogStatus(force));
    } catch {
      // Offline or rate limited: items simply show no availability badge
    } finally {
      setCheckingCatalogStatus(false);
    }
  }, []);

  useEffect(() => {
    if (activeTab === "catalog" && !catalogStatusRequestedRef.current) {
      catalogStatusRequestedRef.current = true;
      refreshCatalogStatus(false);
    }
  }, [activeTab, refreshCatalogStatus]);

  const handleRefreshCatalog = useCallback(async () => {
    sounds.tick();
    setRefreshingCatalog(true);
    try {
      ++catalogSeqRef.current;
      const catResp = await api.fetchCatalog(true);
      setCatalog(catResp.items);
      setCatalogMeta(catResp);
      showToast(t(lang, "cat.refreshed", { count: catResp.items.length }));
      refreshCatalogStatus(true);
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setRefreshingCatalog(false);
    }
  }, [lang, showToast, refreshCatalogStatus]);

  const handleSaveCatalogUrl = useCallback(
    async (url: string) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const next = { ...prev, catalog_url: url };
      setConfig(next);
      setRefreshingCatalog(true);
      try {
        await api.saveConfig(next);
      } catch (e) {
        setConfig(prev);
        setRefreshingCatalog(false);
        showToast(formatBackendError(lang, e));
        return;
      }
      try {
        ++catalogSeqRef.current;
        const catResp = await api.fetchCatalog(true);
        setCatalog(catResp.items);
        setCatalogMeta(catResp);
        showToast(t(lang, "cat.refreshed", { count: catResp.items.length }));
        refreshCatalogStatus(false);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      } finally {
        setRefreshingCatalog(false);
      }
    },
    [lang, showToast, refreshCatalogStatus]
  );

  const handleFetchArtworkFromSettings = useCallback(
    async (
      draftCfg: MangoConfig,
      force: boolean,
      provider: "auto" | "nintendo" | "steamgriddb"
    ) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const merged: MangoConfig = {
        ...draftCfg,
        global_graphics: prev.global_graphics,
      };
      const nextLang = resolveLang(merged.language);
      setConfig(merged);
      try {
        await api.saveConfig(merged);
        await runAutoFetchArtwork(force, nextLang, false, provider);
      } catch (e) {
        setConfig(prev);
        showToast(formatBackendError(nextLang, e));
      }
    },
    [runAutoFetchArtwork, showToast]
  );

  const handleGlobalGraphicsChange = useCallback(
    async (nextGfx: GlobalGraphicsConfig) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const nextCfg = { ...prev, global_graphics: nextGfx };
      setConfig(nextCfg);
      try {
        await api.saveConfig(nextCfg);
      } catch (e) {
        setConfig(prev);
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleApplyGlobalGraphicsAll = useCallback(
    async (gfxCfg: GlobalGraphicsConfig) => {
      try {
        const res = await api.applyGlobalGraphicsAll(gfxCfg);
        if (res.errors.length > 0) {
          showToast(formatBackendError(lang, res.errors[0]));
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
        setPrepareGameId(game.id);
        return;
      }
      if (runningIds.has(game.id) || launchingRef.current.has(game.id)) {
        return;
      }
      launchingRef.current.add(game.id);
      sounds.launch();
      try {
        await api.launchGame(game.id);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      } finally {
        const timerId = window.setTimeout(() => {
          launchingRef.current.delete(game.id);
          launchTimersRef.current = launchTimersRef.current.filter(
            (id) => id !== timerId
          );
        }, 600);
        launchTimersRef.current.push(timerId);
      }
    },
    [lang, runningIds, showToast]
  );

  const handleStartPrepare = useCallback(
    async (
      game: GameEntry,
      inputs: Record<string, string>,
      optionIds: string[]
    ) => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return;
      }
      opLockRef.current = game.id;
      progressTargetRef.current = game.id;
      setPrepareGameId(null);
      setDetailGameId(null);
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
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast]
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
    async (game: GameEntry): Promise<boolean> => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return false;
      }
      opLockRef.current = game.id;
      progressTargetRef.current = game.id;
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
        return true;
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
        return false;
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast]
  );

  const handleInstallCatalog = useCallback(
    async (item: CatalogItem, customDir?: string) => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return;
      }
      opLockRef.current = item.id;
      progressTargetRef.current = item.id;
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
        opLockRef.current = null;
        progressTargetRef.current = null;
        setInstallingCatalogId(null);
      }
    },
    [lang, showToast, runAutoFetchArtwork]
  );

  const handleCreateShortcut = useCallback(
    async (game: GameEntry) => {
      try {
        const p = await api.createShortcut(game.id, true);
        sounds.confirm();
        showToast(
          t(lang, "toast.shortcutCreated", {
            file: baseName(p),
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
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return;
      }
      let ok = 0;
      let failed = 0;
      for (const g of gamesToUpdate) {
        const success = await handleRunUpdate(g);
        if (success) ok += 1;
        else failed += 1;
      }
      if (gamesToUpdate.length > 1 && failed > 0) {
        showToast(t(lang, "toast.updateAllSummary", { ok, failed }));
      }
    },
    [handleRunUpdate, lang, showToast]
  );

  // Adds a dump folder from the prepare wizard, which then looks through it
  const handleAddDumpDir = useCallback(async () => {
    const dir = await api.pickFolder(t(lang, "set.pickDumpDir"));
    if (!dir) return;
    const current = configRef.current;
    const dirs = current.dump_dirs ?? [];
    if (dirs.some((d) => d.toLowerCase() === dir.toLowerCase())) return;
    sounds.confirm();
    persistConfig({ ...current, dump_dirs: [...dirs, dir] });
  }, [lang, persistConfig]);

  const anyModalOpen =
    Boolean(openGroup) ||
    Boolean(detailGame) ||
    Boolean(artworkGame) ||
    Boolean(prepareGame) ||
    settingsOpen ||
    updatesOpen ||
    addOpen;

  const pipelineBusy = Boolean(updatingGameId || installingCatalogId);

  const getGridColumns = useCallback(() => {
    const el = gridRef.current;
    if (!el) return 1;
    const cols = window
      .getComputedStyle(el)
      .gridTemplateColumns.split(" ")
      .filter(Boolean).length;
    return Math.max(1, cols);
  }, []);

  // Unified Nintendo Switch 2 navigation handler (Keyboard + Gamepad)
  const handleNavAction = useCallback(
    (action: PadAction) => {
      if (action === "back") {
        if (openGroup) {
          sounds.back();
          setOpenGameKey(null);
        } else if (prepareGame) {
          sounds.back();
          setPrepareGameId(null);
        } else if (artworkGame) {
          sounds.back();
          setArtworkGameId(null);
        } else if (detailGame) {
          sounds.back();
          setDetailGameId(null);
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

      if (anyModalOpen) {
        const dlg = topDialog();
        if (!dlg) return;
        if (action === "left" || action === "up") {
          if (moveFocus(dlg, -1)) sounds.tick();
        } else if (action === "right" || action === "down") {
          if (moveFocus(dlg, 1)) sounds.tick();
        } else if (action === "confirm") {
          activateFocused(dlg);
        }
        return;
      }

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

      if (activeTab === "catalog") {
        const cat = catalogContainerRef.current;
        if (!cat) return;
        if (action === "left" || action === "up") {
          if (moveFocus(cat, -1)) sounds.tick();
        } else if (action === "right" || action === "down") {
          if (moveFocus(cat, 1)) sounds.tick();
        } else if (action === "confirm") {
          activateFocused(cat);
        }
        return;
      }

      if (activeTab !== "library" || visibleGames.length === 0) return;

      if (action === "left") {
        setSelectedIdx((i) => {
          const next = Math.max(0, i - 1);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "right") {
        setSelectedIdx((i) => {
          const next = Math.min(visibleGames.length - 1, i + 1);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "up" && config.view_mode === "grid") {
        const cols = getGridColumns();
        setSelectedIdx((i) => {
          const next = i - cols >= 0 ? i - cols : i;
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "down" && config.view_mode === "grid") {
        const cols = getGridColumns();
        setSelectedIdx((i) => {
          const next = Math.min(visibleGames.length - 1, i + cols);
          if (next !== i) sounds.tick();
          return next;
        });
      } else if (action === "confirm" && focusedGame) {
        if (runningIds.has(focusedGame.id)) {
          setDetailGameId(focusedGame.id);
        } else {
          handleLaunch(focusedGame);
        }
      } else if (action === "details" && focusedGame) {
        sounds.confirm();
        setDetailGameId(focusedGame.id);
      } else if (action === "update") {
        sounds.confirm();
        setUpdatesOpen(true);
      }
    },
    [
      openGroup,
      prepareGame,
      artworkGame,
      detailGame,
      updatesOpen,
      settingsOpen,
      addOpen,
      anyModalOpen,
      activeTab,
      visibleGames.length,
      config.view_mode,
      getGridColumns,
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

  // Keyboard shortcuts mirroring controller actions without hijacking native buttons or modal inputs
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;

      if (anyModalOpen) {
        if (e.key === "Escape" && !e.repeat) {
          e.preventDefault();
          handleNavAction("back");
        }
        return;
      }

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

      const onNativeInteractive = Boolean(
        target?.closest('button, a, [role="switch"]')
      );

      if (activeTab === "library") {
        if (e.key === "ArrowLeft") {
          e.preventDefault();
          handleNavAction("left");
        } else if (e.key === "ArrowRight") {
          e.preventDefault();
          handleNavAction("right");
        } else if (e.key === "ArrowUp" && config.view_mode === "grid") {
          e.preventDefault();
          handleNavAction("up");
        } else if (e.key === "ArrowDown" && config.view_mode === "grid") {
          e.preventDefault();
          handleNavAction("down");
        } else if (e.key === "Enter" && !e.repeat && !onNativeInteractive) {
          e.preventDefault();
          handleNavAction("confirm");
        } else if (
          !e.repeat &&
          (e.key.toLowerCase() === "x" ||
            (e.key === " " && !onNativeInteractive))
        ) {
          e.preventDefault();
          handleNavAction("details");
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [handleNavAction, anyModalOpen, activeTab, config.view_mode]);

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

      {/* Library: one part per console */}
      {activeTab === "library" && shownGames.length > 0 && (
        <div className="flex justify-center pt-4 shrink-0 relative z-10">
          <PlatformFilter
            lang={lang}
            value={libraryPlatform}
            onChange={(value) => {
              setLibraryPlatform(value);
              setSelectedIdx(0);
            }}
            counts={libraryPlatformCounts}
          />
        </div>
      )}

      {/* Main Content Area */}
      {activeTab === "catalog" ? (
        <CatalogView
          lang={lang}
          catalog={catalog}
          catalogMeta={catalogMeta}
          catalogStatus={catalogStatus}
          catalogUrl={config.catalog_url}
          platformFilter={catalogPlatform}
          onPlatformFilterChange={setCatalogPlatform}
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
      ) : visibleGames.length === 0 && libraryPlatform !== "all" && !search ? (
        // A console part of the library without any game yet: point to its catalog part
        <main className="flex-1 flex flex-col items-center justify-center p-8 text-center gap-4">
          <div className="space-y-1 max-w-md">
            <h2 className="text-xl font-extrabold">
              {t(lang, "lib.platformEmptyTitle", {
                platform: PLATFORM_TITLES[libraryPlatform],
              })}
            </h2>
            <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
              {t(lang, "lib.platformEmptyDesc")}
            </p>
          </div>
          <button
            type="button"
            onClick={() => {
              sounds.confirm();
              setCatalogPlatform(libraryPlatform);
              setActiveTab("catalog");
            }}
            className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer mt-2"
            style={{ background: "var(--accent-gradient)" }}
          >
            {t(lang, "lib.openPlatformCatalog", {
              platform: PLATFORM_TITLES[libraryPlatform],
            })}
          </button>
        </main>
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
              type="button"
              onClick={() => {
                sounds.confirm();
                setSettingsTab("general");
                setSettingsOpen(true);
              }}
              className="px-5 py-2.5 rounded-2xl text-sm font-bold text-white cursor-pointer"
              style={{
                background: "var(--accent-gradient)",
              }}
            >
              {t(lang, "home.configureFolders")}
            </button>
            <button
              type="button"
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
                  projectLabel={projectLabels.get(game.id)}
                  size="carousel"
                  onFocus={() => {
                    if (idx !== selectedIdx) {
                      sounds.tick();
                      setSelectedIdx(idx);
                    }
                  }}
                  onLaunch={() => handleLaunch(game)}
                  onOpenDetails={() => {
                    setSelectedIdx(idx);
                    sounds.confirm();
                    setDetailGameId(game.id);
                  }}
                />
              </div>
            ))}

            {/* Switch-style end-of-row "Add Recomp" tile */}
            <div className="flex flex-col items-center shrink-0 pt-10 pb-4 px-1">
              <div className="h-8 mb-2.5" />
              <button
                type="button"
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
                    type="button"
                    onClick={() => handleStop(focusedGame)}
                    className="h-12 px-7 rounded-full text-sm font-extrabold text-white bg-red-600 hover:bg-red-700 flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105"
                  >
                    <Square className="w-4 h-4 fill-current" />
                    <span>{t(lang, "home.stop")}</span>
                  </button>
                ) : focusedGame.needs_prepare && focusedGame.prepare_program ? (
                  <button
                    type="button"
                    onClick={() => {
                      sounds.confirm();
                      setPrepareGameId(focusedGame.id);
                    }}
                    className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                    style={{
                      background: "var(--warning-gradient)",
                    }}
                  >
                    <Hammer className="w-4 h-4" />
                    <span>{t(lang, "drawer.prepare")}</span>
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick={() => handleLaunch(focusedGame)}
                    className="h-12 px-8 rounded-full text-sm font-extrabold text-white flex items-center gap-2 shadow-lg cursor-pointer transition-all hover:scale-105 hover:brightness-110"
                    style={{
                      background: `linear-gradient(135deg, ${focusedGame.accent_color}, var(--accent-solid))`,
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
                    color: "var(--info)",
                    onClick: () => {
                      sounds.confirm();
                      setDetailGameId(focusedGame.id);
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
                      ? "var(--danger)"
                      : "var(--success)",
                    badge: updates[focusedGame.id]?.has_update,
                    onClick: () => {
                      if (updates[focusedGame.id]?.has_update) {
                        handleRunUpdate(focusedGame);
                      } else {
                        sounds.confirm();
                        setDetailGameId(focusedGame.id);
                      }
                    },
                  },
                  {
                    icon: ImageIcon,
                    label: t(lang, "home.dockArtwork"),
                    color: "var(--warning)",
                    onClick: () => {
                      sounds.confirm();
                      setArtworkGameId(focusedGame.id);
                    },
                  },
                  {
                    icon: MonitorUp,
                    label: t(lang, "home.dockShortcut"),
                    color: "var(--violet)",
                    onClick: () => handleCreateShortcut(focusedGame),
                  },
                  {
                    icon: FolderOpen,
                    label: t(lang, "home.dockFolder"),
                    color: "var(--text-secondary)",
                    onClick: () =>
                      api
                        .openFolder(focusedGame.install_dir)
                        .catch((e) => showToast(formatBackendError(lang, e))),
                  },
                  {
                    icon: Settings,
                    label: t(lang, "home.dockSettings"),
                    color: "var(--text-secondary)",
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
                      type="button"
                      key={btn.label}
                      onClick={btn.onClick}
                      title={btn.label}
                      aria-label={btn.label}
                      className="relative w-12 h-12 rounded-full flex items-center justify-center cursor-pointer transition-all hover:scale-110 hover:-translate-y-0.5 shadow-md"
                      style={{
                        background: "var(--bg-surface)",
                        border: "1px solid var(--border-strong)",
                        color: btn.color,
                      }}
                    >
                      <Icon className="w-5 h-5" />
                      {btn.badge && (
                        <span className="absolute -top-0.5 -right-0.5 w-3.5 h-3.5 rounded-full bg-[var(--danger-solid)] border-2 border-[var(--bg-canvas)]" />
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
          <div
            ref={gridRef}
            className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-5 pb-10"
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
                  projectLabel={projectLabels.get(game.id)}
                  size="grid"
                  onFocus={() => {
                    if (idx !== selectedIdx) {
                      sounds.tick();
                      setSelectedIdx(idx);
                    }
                  }}
                  onLaunch={() => handleLaunch(game)}
                  onOpenDetails={() => {
                    setSelectedIdx(idx);
                    sounds.confirm();
                    setDetailGameId(game.id);
                  }}
                />
              </div>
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
        <div className="flex items-center gap-3 font-semibold">
          <span>
            {t(lang, "footer.summary", {
              games: shownGames.length,
              dirs: config.scan_dirs.length,
            })}
          </span>
          {unpreparedCount > 0 && (
            <button
              type="button"
              onClick={() => {
                sounds.tick();
                persistConfig({
                  ...config,
                  show_unprepared: !config.show_unprepared,
                });
              }}
              className="px-2.5 py-0.5 rounded-full text-[11px] font-bold cursor-pointer transition-all hover:brightness-110"
              style={{
                background: "var(--bg-surface)",
                border: "1px solid var(--border-subtle)",
                color: config.show_unprepared
                  ? "var(--text-muted)"
                  : "var(--warning)",
              }}
            >
              {config.show_unprepared
                ? t(lang, "footer.hideUnpreparedToggle", {
                    count: unpreparedCount,
                  })
                : `${t(lang, "footer.unpreparedHidden", {
                    count: unpreparedCount,
                  })} · ${t(lang, "footer.showUnpreparedToggle")}`}
            </button>
          )}
        </div>

        <div className="flex items-center gap-4 text-[11px] font-semibold">
          <span className="flex items-center gap-1.5">
            <kbd
              className="px-1.5 py-0.5 rounded-full font-bold"
              style={{ background: "var(--kbd-bg)" }}
            >
              {t(lang, "footer.keyEnter")}
            </kbd>
            {t(lang, "footer.launch")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd
              className="px-1.5 py-0.5 rounded-full font-bold"
              style={{ background: "var(--kbd-bg)" }}
            >
              {t(lang, "footer.keyOptions")}
            </kbd>
            {t(lang, "footer.options")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd
              className="px-1.5 py-0.5 rounded-full font-bold"
              style={{ background: "var(--kbd-bg)" }}
            >
              L / R
            </kbd>
            {t(lang, "footer.catalog")}
          </span>
          <span className="flex items-center gap-1.5">
            <kbd
              className="px-1.5 py-0.5 rounded-full font-bold"
              style={{ background: "var(--kbd-bg)" }}
            >
              {config.view_mode === "grid" ? "← → ↑ ↓" : "← →"}
            </kbd>
            {t(lang, "footer.navigate")}
          </span>
        </div>
      </footer>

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
            onStop={() => handleStop(detailGame)}
            onCheckUpdate={async () => {
              try {
                const info = await api.checkGameUpdate(detailGame.id);
                setUpdates((prev) => ({ ...prev, [detailGame.id]: info }));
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
            onRunUpdate={() => handleRunUpdate(detailGame)}
            onOpenArtwork={() => {
              sounds.confirm();
              setArtworkGameId(detailGame.id);
            }}
            onOpenPrepare={() => {
              sounds.confirm();
              setPrepareGameId(detailGame.id);
            }}
            onCreateShortcut={() => handleCreateShortcut(detailGame)}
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
          library={library}
          updates={updates}
          checking={checkingUpdates}
          updatingGameId={updatingGameId}
          busy={pipelineBusy}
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
          onToast={showToast}
        />
      )}

      {settingsOpen && configLoaded && (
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
            const installed = installedRepos.has(item.repo.toLowerCase());
            let dir: string | undefined;
            if (pickFolder || installed || !config.default_install_dir.trim()) {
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
            if (!isWebUrl(url, true)) {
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

      {/* Live Update / Install Progress Banner (above modals) */}
      {progressEv && (
        <UpdateBanner
          lang={lang}
          event={progressEv}
          logs={progressLogs}
          onDismiss={() => setProgressEv(null)}
        />
      )}

      {/* Toast Notification (above modals) */}
      {toast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed top-20 left-1/2 -translate-x-1/2 z-[60] px-5 py-2.5 rounded-full text-xs font-bold shadow-2xl animate-fade-up max-w-[90vw] truncate"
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
