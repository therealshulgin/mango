import React, { useEffect } from "react";
import { api } from "../lib/api";
import { completeConfig } from "../lib/config";
import { formatBackendError, resolveLang, t, type Lang } from "../lib/i18n";
import type {
  CatalogResponse,
  GameEntry,
  MangoConfig,
  ProgressEvent,
  UpdateInfo,
} from "../types/mango";

interface UseAppBootstrapParams {
  catalogSeqRef: React.RefObject<number>;
  setCatalogMeta: React.Dispatch<React.SetStateAction<CatalogResponse | null>>;
  configRef: React.RefObject<MangoConfig>;
  configLoadedRef: React.RefObject<boolean>;
  setConfig: React.Dispatch<React.SetStateAction<MangoConfig>>;
  setConfigLoaded: React.Dispatch<React.SetStateAction<boolean>>;
  updateLib: (next: GameEntry[]) => void;
  setScanning: React.Dispatch<React.SetStateAction<boolean>>;
  setRunningIds: React.Dispatch<React.SetStateAction<Set<string>>>;
  setCheckingUpdates: React.Dispatch<React.SetStateAction<boolean>>;
  setUpdates: React.Dispatch<React.SetStateAction<Record<string, UpdateInfo>>>;
  runAutoFetchArtwork: (force: boolean, activeLang: Lang, silentIfZero?: boolean, provider?: "auto" | "nintendo" | "steamgriddb") => Promise<void>;
  showToast: (msg: string) => void;
  progressTargetRef: React.RefObject<string | null>;
  setProgressEv: React.Dispatch<React.SetStateAction<ProgressEvent | null>>;
  langRef: React.RefObject<Lang>;
  setProgressLogs: React.Dispatch<React.SetStateAction<string[]>>;
  setLibrary: React.Dispatch<React.SetStateAction<GameEntry[]>>;
  /** Keeps the game the player is on chosen through the next change of the library. */
  rememberFocus: () => void;
}

/**
 * Startup: reads the config, the library and the catalog as they were left, and the running games,
 * then scans the disks, reads the catalog published since, checks updates and missing covers in the
 * background, and follows the backend progress and running-game events until Mango closes.
 */
export function useAppBootstrap({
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
  rememberFocus,
}: UseAppBootstrapParams) {
  // Initial load + Tauri event listeners (StrictMode-safe)
  useEffect(() => {
    let disposed = false;
    let unlistenProg: (() => void) | undefined;
    let unlistenStatus: (() => void) | undefined;
    let unlistenArtwork: (() => void) | undefined;
    let unlistenFollowed: (() => void) | undefined;

    (async () => {
      try {
        // The catalog as it was left, at once, then what was published since: the network may
        // keep it waiting, and nothing else with it
        const catalogSeq = ++catalogSeqRef.current;
        const showCatalog = (catalog: CatalogResponse) => {
          if (!disposed && catalogSeq === catalogSeqRef.current) setCatalogMeta(catalog);
        };
        const [cfg, lib, running] = await Promise.all([
          api.getConfig(),
          api.getLibrary(),
          api.getRunningGames(),
        ]);
        if (disposed) return;
        const offline = Boolean(cfg.offline_mode);
        api
          .getCatalog()
          .then(showCatalog)
          .then(() => (offline ? null : api.fetchCatalog(false)))
          .then((res) => {
            if (res) showCatalog(res);
          })
          .catch(() => {});
        const normalizedCfg = completeConfig(cfg);
        const initialLang = resolveLang(normalizedCfg.language);
        configRef.current = normalizedCfg;
        configLoadedRef.current = true;
        setConfig(normalizedCfg);
        setConfigLoaded(true);
        updateLib(lib);
        setRunningIds(new Set(running));

        // What changed on the disks since, before anything is looked for online
        const scanned = await api.scanLibrary().catch(() => null);
        if (disposed) return;
        if (scanned) updateLib(scanned);
        setScanning(false);
        // Older settings settle their consoles with this first scan: only those are taken back
        if (scanned && normalizedCfg.recomp_consoles == null) {
          const settled = await api.getConfig().catch(() => null);
          if (!disposed && settled?.recomp_consoles) {
            const next: MangoConfig = {
              ...configRef.current,
              recomp_consoles: settled.recomp_consoles,
              emulated_consoles: settled.emulated_consoles,
            };
            configRef.current = next;
            setConfig(next);
          }
        }

        if (!offline) {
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
        }
      } catch (e) {
        if (!disposed) {
          setScanning(false);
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
                reportable: true,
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
        if (ev.error) showToast(formatBackendError(langRef.current, ev.error));
        if (ev.note) showToast(formatBackendError(langRef.current, ev.note));
        setRunningIds((prev) => {
          const next = new Set(prev);
          if (ev.running) next.add(ev.game_id);
          else next.delete(ev.game_id);
          return next;
        });
        // Sorted by the last played or by playtime, the game moves: the player stays on it
        rememberFocus();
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

    // Covers show up one by one while the automatic search runs
    api
      .onArtworkUpdated((ev) => {
        if (disposed) return;
        setLibrary((prev) =>
          prev.map((g) =>
            g.id === ev.game_id
              ? { ...g, cover_path: ev.cover_path, icon_path: ev.icon_path }
              : g
          )
        );
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenArtwork = fn;
      })
      .catch(() => {});

    // Its folder renamed, a game has another id: the groups saved from here must not bring the old one back
    api
      .onSettingsFollowed(({ collections, linux_game_options }) => {
        if (disposed) return;
        const next: MangoConfig = {
          ...configRef.current,
          collections: collections ?? [],
          linux_game_options: linux_game_options ?? {},
        };
        configRef.current = next;
        setConfig(next);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenFollowed = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlistenFollowed?.();
      unlistenProg?.();
      unlistenStatus?.();
      unlistenArtwork?.();
    };
  }, [
    catalogSeqRef,
    configLoadedRef,
    configRef,
    langRef,
    progressTargetRef,
    rememberFocus,
    runAutoFetchArtwork,
    setCatalogMeta,
    setCheckingUpdates,
    setConfig,
    setConfigLoaded,
    setLibrary,
    setProgressEv,
    setProgressLogs,
    setRunningIds,
    setScanning,
    setUpdates,
    showToast,
    updateLib,
  ]);
}
