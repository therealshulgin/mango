import React, { useCallback, useEffect } from "react";
import type { MainTab } from "../components/TopBar";
import { api } from "../lib/api";
import { formatBackendError, resolveLang, t, type Lang } from "../lib/i18n";
import { sounds } from "../lib/sounds";
import type {
  CatalogItem,
  CatalogItemStatus,
  CatalogResponse,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
} from "../types/mango";

interface UseSettingsActionsParams {
  configLoadedRef: React.RefObject<boolean>;
  configRef: React.RefObject<MangoConfig>;
  setConfig: React.Dispatch<React.SetStateAction<MangoConfig>>;
  showToast: (msg: string) => void;
  setRefreshingCatalog: React.Dispatch<React.SetStateAction<boolean>>;
  catalogSeqRef: React.RefObject<number>;
  setCatalog: React.Dispatch<React.SetStateAction<CatalogItem[]>>;
  setCatalogMeta: React.Dispatch<React.SetStateAction<CatalogResponse | null>>;
  setScanning: React.Dispatch<React.SetStateAction<boolean>>;
  updateLib: (next: GameEntry[]) => void;
  runAutoFetchArtwork: (force: boolean, activeLang: Lang, silentIfZero?: boolean, provider?: "auto" | "nintendo" | "steamgriddb") => Promise<void>;
  setCheckingCatalogStatus: React.Dispatch<React.SetStateAction<boolean>>;
  setCatalogStatus: React.Dispatch<React.SetStateAction<Record<string, CatalogItemStatus>>>;
  activeTab: MainTab;
  catalogStatusRequestedRef: React.RefObject<boolean>;
  lang: Lang;
}

/**
 * Settings actions: saving the config and what it drives (catalog source and install statuses,
 * covers, global graphics), plus the catalog status request the first time the catalog opens.
 */
export function useSettingsActions({
  configLoadedRef,
  configRef,
  setConfig,
  showToast,
  setRefreshingCatalog,
  catalogSeqRef,
  setCatalog,
  setCatalogMeta,
  setScanning,
  updateLib,
  runAutoFetchArtwork,
  setCheckingCatalogStatus,
  setCatalogStatus,
  activeTab,
  catalogStatusRequestedRef,
  lang,
}: UseSettingsActionsParams) {
  const persistConfig = useCallback(
    async (next: MangoConfig, rescan = false, fetchArtwork = false) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const nextLang = resolveLang(next.language);
      const catalogUrlChanged =
        (next.catalog_url || "").trim() !== (prev.catalog_url || "").trim();
      // Emulated games come from the dump folders: they follow both settings
      const emulationTurnedOn = next.n64_emulation && !prev.n64_emulation;
      const romsChanged =
        next.n64_emulation !== prev.n64_emulation ||
        (next.n64_emulation &&
          JSON.stringify(next.dump_dirs) !== JSON.stringify(prev.dump_dirs));
      const scans = rescan || romsChanged;
      setConfig(next);
      if (scans) setScanning(true);
      try {
        await api.saveConfig(next);
      } catch (e) {
        setConfig(prev);
        if (scans) setScanning(false);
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

      // Installed now, so the first game starts at once; its progress panel shows the download,
      // and the library does not wait for it
      if (emulationTurnedOn) {
        api
          .installEmulationEngine()
          .catch((e) => showToast(formatBackendError(nextLang, e)));
      }

      if (scans) {
        try {
          const refreshed = await api.scanLibrary();
          updateLib(refreshed);
          const shown = refreshed.filter(
            (g) => next.n64_emulation || g.adapter !== "emulated"
          );
          showToast(
            t(nextLang, "toast.detectedGames", { count: shown.length })
          );
        } catch (e) {
          showToast(formatBackendError(nextLang, e));
          return;
        } finally {
          setScanning(false);
        }
        await runAutoFetchArtwork(false, nextLang, true, "auto");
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
      const next = { ...configRef.current, catalog_url: url };
      setRefreshingCatalog(true);
      try {
        await api.saveConfig(next);
        // Only once saved: a refused address stays in its field, to be corrected
        setConfig(next);
      } catch (e) {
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
      // The window's own language for its messages
      const nextLang = resolveLang(draftCfg.language);
      // Only what the covers need, a new SteamGridDB key: the rest of the draft waits for
      // "Save", which then sees what changed (folders to scan, catalog address), or "Cancel"
      const key = draftCfg.steamgriddb_api_key;
      if (key !== prev.steamgriddb_api_key) {
        const withKey: MangoConfig = { ...prev, steamgriddb_api_key: key };
        setConfig(withKey);
        try {
          await api.saveConfig(withKey);
        } catch (e) {
          setConfig(prev);
          showToast(formatBackendError(nextLang, e));
          return;
        }
      }
      await runAutoFetchArtwork(force, nextLang, false, provider);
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

  return {
    persistConfig,
    handleRefreshCatalog,
    handleSaveCatalogUrl,
    handleToggleGameGlobalGraphics,
    handleFetchArtworkFromSettings,
    handleGlobalGraphicsChange,
    handleApplyGlobalGraphicsAll,
  };
}
