import React, { useCallback } from "react";
import { api, baseName, samePath } from "../lib/api";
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
import { usePreparation, wasStopped, type Preparation } from "./usePreparation";
import type { AskForRuntime } from "./useRuntime";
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
  askForRuntime: AskForRuntime;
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
  askForRuntime,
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
      // As the updates window counts them: a console turned off has none
      const shown = (await api.getLibrary()).filter((g) => isConsoleShown(configRef.current, g));
      const { tracked, pending, unchecked } = sortByUpdate(shown, map);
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
        // Once what its emulator lacks is installed, the game starts
        if (!askForRuntime(e, () => void handleLaunch(game, projectScreen))) {
          showToast(formatBackendError(lang, e));
        }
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
    [lang, runningIds, showToast, askForRuntime]
  );

  const { handleStartPrepare, prepareAgain } = usePreparation({
    lang,
    showToast,
    updateLib,
    opLockRef,
    progressTargetRef,
    setUpdatingGameId,
    setProgressLogs,
    setProgressEv,
    setPrepareGameId,
    setDetailGameId,
  });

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

  // The wizard, on top of what was just done. The banner's "done" would sit over its buttons, and a
  // wizard the player is already filling in for another game stays open
  const askToPrepare = useCallback(
    (game: GameEntry, message: string) => {
      sounds.confirm();
      setProgressEv(null);
      showToast(message);
      setPrepareGameId((current) => current ?? game.id);
    },
    [showToast]
  );

  // A recomp just put in place (installed, reinstalled, updated): into the library, then prepared
  // when it has to be, as it was the last time or by the wizard, which looks for the player's dumps
  // itself. To call once the operation has let go of `opLockRef`
  const welcomeInstalled = useCallback(
    async (entry: GameEntry, words: { done: string; again: string; prepare: string }) => {
      updateLib((prev) => {
        const exists = prev.some((g) => g.id === entry.id);
        return exists
          ? prev.map((g) => (g.id === entry.id ? entry : g))
          : [entry, ...prev];
      });
      if (!entry.needs_prepare || !entry.prepare_program) {
        showToast(words.done);
        return;
      }
      if (entry.prepare_choice) showToast(words.again);
      if ((await prepareAgain(entry)) === "ask") askToPrepare(entry, words.prepare);
    },
    [showToast, updateLib, prepareAgain, askToPrepare]
  );

  // One update, its progress in the banner: the updated game, or how it did not go through
  const runUpdate = useCallback(
    async (game: GameEntry): Promise<GameEntry | "failed" | "stopped"> => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return "failed";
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
        // TotK and DKB are built by the update itself: stopped, the previous release is back
        if (wasStopped(e)) {
          setProgressEv(null);
          showToast(t(lang, "prep.stopped", { name: game.name }));
          return "stopped";
        }
        setProgressEv({
          game_id: game.id,
          title: game.name,
          stage: "error",
          progress: 1,
          message: t(lang, "toast.updateFailed"),
          done: true,
          error: formatBackendError(lang, e),
        });
        return "failed";
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [lang, showToast]
  );

  const handleRunUpdate = useCallback(
    async (game: GameEntry): Promise<boolean> => {
      const updated = await runUpdate(game);
      if (typeof updated === "string") return false;
      // Not waited for: a preparation may take an hour
      void welcomeInstalled(updated, {
        done: t(lang, "toast.updated", { name: game.name }),
        again: t(lang, "toast.updatedAgain", { name: game.name }),
        prepare: t(lang, "toast.updatedPrepare", { name: game.name }),
      });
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
      let entry: GameEntry | null = null;
      try {
        entry = await api.installFromCatalog(item.id, customDir);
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
      if (!entry) return;
      const name = item.name;
      void welcomeInstalled(entry, {
        done: t(lang, "toast.installed", { name }),
        again: t(lang, "toast.installed", { name }),
        prepare: t(lang, "toast.installedPrepare", { name }),
      });
      runAutoFetchArtwork(false, lang, true, "auto");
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
      let entry: GameEntry | null = null;
      try {
        entry = await api.reinstallGame(game.id);
        // The latest release is what got installed
        setUpdates((prev) =>
          prev[game.id] ? { ...prev, [game.id]: { ...prev[game.id], has_update: false } } : prev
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
      if (!entry) return;
      const name = entry.name;
      void welcomeInstalled(entry, {
        done: t(lang, "toast.reinstalled", { name }),
        again: t(lang, "toast.reinstalledAgain", { name }),
        prepare: t(lang, "toast.reinstalledPrepare", { name }),
      });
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
        // Its emulator may lack what it needs: the shortcut is made once it is there
        if (!askForRuntime(e, () => void handleCreateShortcut(game))) showToast(formatBackendError(lang, e));
      }
    },
    [lang, showToast, askForRuntime]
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
      // Prepared once they are all updated: a preparation may take an hour
      const toPrepare: GameEntry[] = [];
      for (const g of gamesToUpdate) {
        const updated = await runUpdate(g);
        // Stopped by the player: the others stay as they are
        if (updated === "stopped") return;
        lastFailed = updated === "failed";
        if (updated === "failed") {
          failed += 1;
          continue;
        }
        ok += 1;
        if (updated.needs_prepare && updated.prepare_program) toPrepare.push(updated);
        updateLib((prev) => prev.map((x) => (x.id === updated.id ? updated : x)));
        showToast(t(lang, "toast.updated", { name: g.name }));
      }
      if (gamesToUpdate.length > 1 && failed > 0) {
        showToast(t(lang, "toast.updateAllSummary", { ok, failed }));
      }
      const ended: Preparation[] = [];
      let toAsk: GameEntry | null = null;
      for (const game of toPrepare) {
        const how = await prepareAgain(game);
        if (how === "ask") toAsk ??= game;
        else ended.push(how);
        // Stopped by the player: the others stay to prepare
        if (how === "stopped") return;
      }
      const failures = ended.filter((how) => how === "failed").length;
      if (ended.length > 1 && failures > 0) {
        showToast(t(lang, "prep.summary", { ok: ended.length - failures, failed: failures }));
      }
      if (!toAsk) return;
      // The wizard comes last. An error it would hide stays in the banner
      const errorShown = ended.length > 0 ? ended.at(-1) === "failed" : lastFailed;
      if (errorShown) {
        const { id } = toAsk;
        setPrepareGameId((current) => current ?? id);
      } else {
        askToPrepare(toAsk, t(lang, "toast.updatedPrepare", { name: toAsk.name }));
      }
    },
    [runUpdate, prepareAgain, askToPrepare, lang, showToast]
  );

  // Adds a dump folder from the prepare wizard, which then looks through it
  const handleAddDumpDir = useCallback(async () => {
    const dir = await api.pickFolder(t(lang, "set.pickDumpDir"));
    if (!dir) return;
    const current = configRef.current;
    const dirs = current.dump_dirs ?? [];
    if (dirs.some((d) => samePath(d, dir))) {
      showToast(t(lang, "set.alreadyAdded"));
      return;
    }
    sounds.confirm();
    persistConfig({ ...current, dump_dirs: [...dirs, dir] });
  }, [lang, persistConfig, showToast]);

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
