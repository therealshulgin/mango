import React, { useCallback, useEffect, useRef } from "react";
import type { MainTab } from "../components/TopBar";
import { api } from "../lib/api";
import { completeConfig } from "../lib/config";
import { formatBackendError, resolveLang, t, type Lang } from "../lib/i18n";
import { countActiveGraphicsOverrides } from "../lib/graphics";
import { isConsoleShown } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import type { AskForRuntime } from "./useRuntime";
import type {
  CatalogItemStatus,
  CatalogResponse,
  EmulatorSettingsConfig,
  GameEntry,
  GlobalGraphicsConfig,
  MangoConfig,
} from "../types/mango";
import type { Platform } from "../lib/platforms";

/** Saves the settings and applies what they change; false when they were refused. */
export type PersistConfig = (
  next: MangoConfig,
  rescan?: boolean,
  fetchArtwork?: boolean
) => Promise<boolean>;

interface UseSettingsActionsParams {
  configLoadedRef: React.RefObject<boolean>;
  configRef: React.RefObject<MangoConfig>;
  setConfig: React.Dispatch<React.SetStateAction<MangoConfig>>;
  showToast: (msg: string) => void;
  setRefreshingCatalog: React.Dispatch<React.SetStateAction<boolean>>;
  catalogSeqRef: React.RefObject<number>;
  setCatalogMeta: React.Dispatch<React.SetStateAction<CatalogResponse | null>>;
  setScanning: React.Dispatch<React.SetStateAction<boolean>>;
  updateLib: (next: GameEntry[]) => void;
  runAutoFetchArtwork: (force: boolean, activeLang: Lang, silentIfZero?: boolean, provider?: "auto" | "nintendo" | "steamgriddb") => Promise<void>;
  setCheckingCatalogStatus: React.Dispatch<React.SetStateAction<boolean>>;
  setCatalogStatus: React.Dispatch<React.SetStateAction<Record<string, CatalogItemStatus>>>;
  activeTab: MainTab;
  catalogStatusRequestedRef: React.RefObject<boolean>;
  lang: Lang;
  askForRuntime: AskForRuntime;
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
}: UseSettingsActionsParams) {
  const statusSeqRef = useRef(0);

  /** Flags catalog projects whose repository vanished or that have no release (cached 12 h). */
  const refreshCatalogStatus = useCallback(async (force: boolean) => {
    const seq = ++statusSeqRef.current;
    const isLast = () => seq === statusSeqRef.current;
    setCheckingCatalogStatus(true);
    try {
      const status = await api.checkCatalogStatus(force);
      if (isLast()) setCatalogStatus(status);
    } catch {
      // Offline or rate limited: items simply show no availability badge
    } finally {
      if (isLast()) setCheckingCatalogStatus(false);
    }
  }, [setCatalogStatus, setCheckingCatalogStatus]);

  /**
   * Reads the catalog again where it is published, and says so, or why it could not. False when
   * another address was asked for meanwhile: what became of this one is no news any more (CAT-11).
   */
  const refreshCatalog = useCallback(
    async (activeLang: Lang): Promise<boolean> => {
      const seq = ++catalogSeqRef.current;
      const isLast = () => seq === catalogSeqRef.current;
      setRefreshingCatalog(true);
      try {
        const catalog = await api.fetchCatalog(true);
        if (!isLast()) return false;
        setCatalogMeta(catalog);
        showToast(
          catalog.warning
            ? formatBackendError(activeLang, catalog.warning)
            : t(activeLang, "cat.refreshed", { count: catalog.items.length })
        );
      } catch (e) {
        if (isLast()) showToast(formatBackendError(activeLang, e));
      } finally {
        if (isLast()) setRefreshingCatalog(false);
      }
      return isLast();
    },
    [catalogSeqRef, setCatalogMeta, setRefreshingCatalog, showToast]
  );

  const scanAgain = useCallback(
    async (config: MangoConfig, activeLang: Lang, firstLaunch: boolean) => {
      try {
        // Nothing to show yet: the recomps at once, then the ROMs, which a large collection takes a
        // minute to read on a hard disk
        if (firstLaunch && config.emulated_consoles.length > 0) {
          const recomps = await api.scanLibrary(true).catch(() => []);
          if (recomps.length > 0) updateLib(recomps);
        }
        const refreshed = await api.scanLibrary();
        updateLib(refreshed);
        const shown = refreshed.filter((g) => !g.hidden && isConsoleShown(config, g));
        showToast(t(activeLang, "toast.detectedGames", { count: shown.length }));
      } catch (e) {
        showToast(formatBackendError(activeLang, e));
        return;
      } finally {
        setScanning(false);
      }
      await runAutoFetchArtwork(false, activeLang, true, "auto");
    },
    [runAutoFetchArtwork, setScanning, showToast, updateLib]
  );

  // Serializes every config/emulator save in strict FIFO order and guards rollback against
  // clobbering newer optimistic updates when rapid clicks overlap.
  const saveQueueRef = useRef<Promise<void>>(Promise.resolve());
  const saveSeqRef = useRef(0);

  const enqueueConfigSave = useCallback(
    (
      next: MangoConfig,
      prev: MangoConfig,
      errLang: Lang,
      run: () => Promise<unknown>,
      onRollback?: () => void
    ): Promise<boolean> => {
      configRef.current = next;
      setConfig(next);
      const seq = ++saveSeqRef.current;

      const task = saveQueueRef.current.then(async () => {
        try {
          await run();
          return true;
        } catch (e) {
          const show = (cfg: MangoConfig) => {
            if (seq !== saveSeqRef.current) return;
            configRef.current = cfg;
            setConfig(cfg);
          };
          show(prev);
          if (seq === saveSeqRef.current) onRollback?.();
          showToast(formatBackendError(errLang, e));
          // The settings may be kept and an emulator's file alone refused: what Mango has is shown as soon as it
          // answers, and nothing waits for it (I-11)
          void api
            .getConfig()
            .then((kept) => show(completeConfig(kept)))
            .catch(() => {});
          return false;
        }
      });
      saveQueueRef.current = task.then(
        () => undefined,
        () => undefined
      );
      return task;
    },
    [configRef, setConfig, showToast]
  );

  const persistConfig = useCallback<PersistConfig>(
    async (next, rescan = false, fetchArtwork = false) => {
      if (!configLoadedRef.current) return false;
      const prev = configRef.current;
      const nextLang = resolveLang(next.language);
      const catalogUrlChanged =
        (next.catalog_url || "").trim() !== (prev.catalog_url || "").trim();
      // Emulated games come from the dump folders: they follow both settings
      const turnedOn = next.emulated_consoles.filter((c) => !prev.emulated_consoles.includes(c));
      const romsChanged =
        JSON.stringify(next.emulated_consoles) !== JSON.stringify(prev.emulated_consoles) ||
        (next.emulated_consoles.length > 0 &&
          JSON.stringify(next.dump_dirs) !== JSON.stringify(prev.dump_dirs));
      const scans = rescan || romsChanged;
      if (scans) setScanning(true);
      const ok = await enqueueConfigSave(
        next,
        prev,
        nextLang,
        () => api.saveConfig(next),
        () => {
          if (scans) setScanning(false);
        }
      );
      if (!ok) return false;

      // Saved: what follows goes on behind, each on its own
      if (catalogUrlChanged) {
        refreshCatalog(nextLang).then((isLast) => {
          if (isLast && catalogStatusRequestedRef.current) refreshCatalogStatus(false);
        });
      }
      // Installed now, so the first game starts at once; its progress panel shows the download
      for (const console of turnedOn) {
        api
          .installEmulationEngine(console)
          .catch((e) => askForRuntime(e) || showToast(formatBackendError(nextLang, e)));
      }

      if (scans) scanAgain(next, nextLang, next.setup_done && !prev.setup_done);
      else if (fetchArtwork) runAutoFetchArtwork(false, nextLang, false, "auto");
      return true;
    },
    [
      askForRuntime,
      catalogStatusRequestedRef,
      configLoadedRef,
      configRef,
      enqueueConfigSave,
      refreshCatalog,
      refreshCatalogStatus,
      runAutoFetchArtwork,
      scanAgain,
      setScanning,
      showToast,
    ]
  );

  useEffect(() => {
    if (activeTab === "catalog" && !catalogStatusRequestedRef.current) {
      catalogStatusRequestedRef.current = true;
      refreshCatalogStatus(false);
    }
  }, [activeTab, catalogStatusRequestedRef, refreshCatalogStatus]);

  const handleRefreshCatalog = useCallback(async () => {
    sounds.tick();
    if (await refreshCatalog(lang)) refreshCatalogStatus(true);
  }, [lang, refreshCatalog, refreshCatalogStatus]);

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
        const ok = await enqueueConfigSave(withKey, prev, nextLang, () =>
          api.saveConfig(withKey)
        );
        if (!ok) return;
      }
      await runAutoFetchArtwork(force, nextLang, false, provider);
    },
    [configLoadedRef, configRef, enqueueConfigSave, runAutoFetchArtwork]
  );

  const handleGlobalGraphicsChange = useCallback(
    async (nextGfx: GlobalGraphicsConfig) => {
      if (!configLoadedRef.current) return;
      const prev = configRef.current;
      const nextCfg = { ...prev, global_graphics: nextGfx };
      await enqueueConfigSave(nextCfg, prev, lang, () => api.saveConfig(nextCfg));
    },
    [configLoadedRef, configRef, enqueueConfigSave, lang]
  );

  const handleApplyGlobalGraphicsAll = useCallback(
    async (gfxCfg: GlobalGraphicsConfig) => {
      try {
        const res = await api.applyGlobalGraphicsAll(gfxCfg);
        if (res.errors.length > 0) {
          const names = res.errors.map((failed) => failed.name).join(", ");
          const detail = formatBackendError(lang, res.errors[0].error);
          showToast(t(lang, "toast.gfxFailed", { names, detail }));
        } else if (res.applied_games > 0) {
          const applied = countActiveGraphicsOverrides(gfxCfg) > 0 ? "toast.gfxApplied" : "toast.gfxRestored";
          showToast(t(lang, applied, { count: res.applied_games }));
        } else {
          showToast(t(lang, "toast.gfxNothingToApply"));
        }
      } catch (e) {
        showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast]
  );

  const handleSaveEmulatorSettings = useCallback(
    async (nextEmu: EmulatorSettingsConfig, console?: Platform): Promise<boolean> => {
      if (!configLoadedRef.current) return false;
      const prev = configRef.current;
      const nextCfg: MangoConfig = { ...prev, emulator_settings: nextEmu };
      return enqueueConfigSave(nextCfg, prev, lang, () =>
        api.saveEmulatorSettings(nextEmu, console ?? null)
      );
    },
    [configLoadedRef, configRef, enqueueConfigSave, lang]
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
    handleToggleGameGlobalGraphics,
    handleFetchArtworkFromSettings,
    handleGlobalGraphicsChange,
    handleApplyGlobalGraphicsAll,
    handleSaveEmulatorSettings,
  };
}
