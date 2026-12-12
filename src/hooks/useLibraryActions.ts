import React, { useCallback } from "react";
import { api, baseName } from "../lib/api";
import { formatBackendError, t, tCount, type Lang } from "../lib/i18n";
import { isConsoleShown } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import { sortByUpdate } from "../lib/updates";
import type {
  AddManualGameRequest,
  CatalogItem,
  GameEntry,
  MangoConfig,
  ProgressEvent,
  UpdateInfo,
} from "../types/mango";
import type { PersistConfig } from "./useSettingsActions";

interface UseLibraryActionsParams {
  setScanning: React.Dispatch<React.SetStateAction<boolean>>;
  /** Every change of the library goes through it: the game the player is on stays chosen. */
  updateLib: React.Dispatch<React.SetStateAction<GameEntry[]>>;
  showToast: (msg: string) => void;
  lang: Lang;
  runAutoFetchArtwork: (force: boolean, activeLang: Lang, silentIfZero?: boolean, provider?: "auto" | "nintendo" | "steamgriddb") => Promise<void>;
  setCheckingUpdates: React.Dispatch<React.SetStateAction<boolean>>;
  setUpdates: React.Dispatch<React.SetStateAction<Record<string, UpdateInfo>>>;
  setPrepareGameId: React.Dispatch<React.SetStateAction<string | null>>;
  runningIds: Set<string>;
  launchingRef: React.RefObject<Set<string>>;
  launchTimersRef: React.RefObject<number[]>;
  opLockRef: React.RefObject<string | null>;
  progressTargetRef: React.RefObject<string | null>;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
  setUpdatingGameId: React.Dispatch<React.SetStateAction<string | null>>;
  setProgressLogs: React.Dispatch<React.SetStateAction<string[]>>;
  setProgressEv: React.Dispatch<React.SetStateAction<ProgressEvent | null>>;
  setInstallingCatalogId: React.Dispatch<React.SetStateAction<string | null>>;
  configRef: React.RefObject<MangoConfig>;
  persistConfig: PersistConfig;
}

/**
 * Game actions: scan, update checks, launch, prepare, stop, update (one or all), install from the
 * catalog, shortcuts, manual add and dump folders.
 */
export function useLibraryActions({
  setScanning,
  updateLib,
  showToast,
  lang,
  runAutoFetchArtwork,
  setCheckingUpdates,
  setUpdates,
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
}: UseLibraryActionsParams) {
  const handleScan = useCallback(async () => {
    sounds.tick();
    setScanning(true);
    try {
      const lib = await api.scanLibrary();
      updateLib(lib);
      const shown = lib.filter((g) => !g.hidden && isConsoleShown(configRef.current, g));
      showToast(t(lang, "toast.scanDone", { count: shown.length }));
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
      const { tracked, pending, unchecked } = sortByUpdate(await api.getLibrary(), map);
      showToast(
        pending.length > 0
          ? t(lang, "toast.updatesAvailable", { count: pending.length })
          : unchecked.length > 0
            ? tCount(lang, "toast.notChecked", unchecked.length)
            : t(lang, tracked.length > 0 ? "toast.allUpToDate" : "upd.noTrackedGames")
      );
    } catch (e) {
      showToast(formatBackendError(lang, e));
    } finally {
      setCheckingUpdates(false);
    }
  }, [lang, showToast]);

  const handleLaunch = useCallback(
    async (game: GameEntry, projectScreen = false) => {
      if (game.missing_files) {
        // Its program is gone: its sheet says why and offers the reinstall
        sounds.confirm();
        setDetailGameId(game.id);
        return;
      }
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
        await api.launchGame(game.id, projectScreen);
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
    ): Promise<boolean> => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return false;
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
        updateLib((prev) => prev.map((g) => (g.id === updated.id ? updated : g)));
        sounds.confirm();
        showToast(t(lang, "prep.finished", { name: game.name }));
        return true;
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
        return false;
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast]
  );

  // A game writes its save before it closes, which can take a while: past 1.5 s (`FORCE_AFTER` in
  // launcher.rs), say so, and that stopping it again forces it
  const handleStop = useCallback(
    async (game: GameEntry) => {
      sounds.back();
      const slow = window.setTimeout(
        () => showToast(t(lang, "toast.gameClosing", { name: game.name })),
        1500
      );
      try {
        await api.stopGame(game.id);
      } catch (e) {
        showToast(formatBackendError(lang, e));
      } finally {
        window.clearTimeout(slow);
      }
    },
    [lang, showToast]
  );

  // A recomp just put in place (installed, reinstalled, updated): into the library, then on to
  // the prepare wizard when it needs one, which looks for the player's dumps itself. The banner's
  // "done" would sit over the wizard's buttons, and a wizard the player is already filling in for
  // another game stays open.
  const welcomeInstalled = useCallback(
    (entry: GameEntry, doneMessage: string, prepareMessage: string) => {
      updateLib((prev) => {
        const exists = prev.some((g) => g.id === entry.id);
        return exists
          ? prev.map((g) => (g.id === entry.id ? entry : g))
          : [entry, ...prev];
      });
      if (entry.needs_prepare && entry.prepare_program) {
        sounds.confirm();
        setProgressEv(null);
        showToast(prepareMessage);
        setPrepareGameId((current) => current ?? entry.id);
      } else {
        showToast(doneMessage);
      }
    },
    [showToast, updateLib]
  );

  // One update, its progress in the banner: the updated game, or null when it did not go through
  const runUpdate = useCallback(
    async (game: GameEntry): Promise<GameEntry | null> => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return null;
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
        setUpdates((prev) => {
          const copy = { ...prev };
          if (copy[game.id]) {
            copy[game.id] = { ...copy[game.id], has_update: false };
          }
          return copy;
        });
        return updated;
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
        return null;
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast]
  );

  // A new release of a recomp the player prepares is never prepared by the update itself: the
  // prepare wizard opens, as after an install
  const handleRunUpdate = useCallback(
    async (game: GameEntry): Promise<boolean> => {
      const updated = await runUpdate(game);
      if (!updated) return false;
      welcomeInstalled(
        updated,
        t(lang, "toast.updated", { name: game.name }),
        t(lang, "toast.updatedPrepare", { name: game.name })
      );
      return true;
    },
    [lang, runUpdate, welcomeInstalled]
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
        welcomeInstalled(
          entry,
          t(lang, "toast.installed", { name: item.name }),
          t(lang, "toast.installedPrepare", { name: item.name })
        );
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
    [lang, showToast, runAutoFetchArtwork, welcomeInstalled]
  );

  // A game whose files went missing: the same recomp put back into its own folder, with its id,
  // play time and artwork
  const handleReinstall = useCallback(
    async (game: GameEntry) => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return;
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
        message: t(lang, "toast.reinstallStart"),
        done: false,
      });
      try {
        const entry = await api.reinstallGame(game.id);
        // The latest release is what got installed
        setUpdates((prev) =>
          prev[game.id] ? { ...prev, [game.id]: { ...prev[game.id], has_update: false } } : prev
        );
        welcomeInstalled(
          entry,
          t(lang, "toast.reinstalled", { name: entry.name }),
          t(lang, "toast.reinstalledPrepare", { name: entry.name })
        );
      } catch (e) {
        setProgressEv({
          game_id: game.id,
          title: game.name,
          stage: "error",
          progress: 1,
          message: t(lang, "toast.reinstallFailed"),
          done: true,
          error: formatBackendError(lang, e),
        });
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast, welcomeInstalled]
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
    async (req: AddManualGameRequest): Promise<boolean> => {
      try {
        const lib = await api.addManualGame(req);
        updateLib(lib);
        showToast(t(lang, "toast.addedToMango", { name: req.name }));
        runAutoFetchArtwork(false, lang, true, "auto");
        return true;
      } catch (e) {
        showToast(formatBackendError(lang, e));
        return false;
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
      let lastFailed = false;
      // The prepare wizard waits for the last update: the banner of the next ones would cover it
      let toPrepare: GameEntry | null = null;
      for (const g of gamesToUpdate) {
        const updated = await runUpdate(g);
        lastFailed = !updated;
        if (!updated) {
          failed += 1;
          continue;
        }
        ok += 1;
        if (!toPrepare && updated.needs_prepare && updated.prepare_program) {
          toPrepare = updated;
        }
        updateLib((prev) => prev.map((x) => (x.id === updated.id ? updated : x)));
        showToast(t(lang, "toast.updated", { name: g.name }));
      }
      if (toPrepare) {
        const id = toPrepare.id;
        sounds.confirm();
        // A last error stays in its banner
        if (!lastFailed) setProgressEv(null);
        setPrepareGameId((current) => current ?? id);
      }
      if (gamesToUpdate.length > 1 && failed > 0) {
        showToast(t(lang, "toast.updateAllSummary", { ok, failed }));
      } else if (toPrepare) {
        showToast(t(lang, "toast.updatedPrepare", { name: toPrepare.name }));
      }
    },
    [runUpdate, lang, showToast]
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

  return {
    handleLaunch,
    handleScan,
    handleInstallCatalog,
    handleReinstall,
    handleStop,
    handleRunUpdate,
    handleCreateShortcut,
    handleCheckUpdates,
    handleUpdateAll,
    handleAddManual,
    handleAddDumpDir,
    handleStartPrepare,
  };
}
