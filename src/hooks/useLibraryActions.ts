import React, { useCallback, useRef } from "react";
import { api, baseName, samePath } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { failedEvent } from "../lib/updates";
import { isConsoleShown } from "../lib/platforms";
import { sounds } from "../lib/sounds";
import type {
  AddManualGameRequest,
  CatalogItem,
  GameEntry,
  LaunchSessionOptions,
  MangoConfig,
  ProgressEvent,
  SaveSyncStatus,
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
  markUpToDate: (gameId: string) => void;
  setPrepareGameId: React.Dispatch<React.SetStateAction<string | null>>;
  runningIds: Set<string>;
  launchingRef: React.RefObject<Set<string>>;
  launchTimersRef: React.RefObject<Set<number>>;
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
  onSyncPrompt?: (pending: {
    game: GameEntry;
    projectScreen: boolean;
    session?: LaunchSessionOptions;
    status: SaveSyncStatus;
  }) => void;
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
  onSyncPrompt,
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
  }, [configRef, lang, showToast, runAutoFetchArtwork, setScanning, updateLib]);

  const launchNow = useCallback(
    async (game: GameEntry, projectScreen = false, session?: LaunchSessionOptions) => {
      if (runningIds.has(game.id) || launchingRef.current.has(game.id)) {
        return;
      }
      launchingRef.current.add(game.id);
      sounds.launch();
      try {
        await api.launchGame(game.id, projectScreen, session);
      } catch (e) {
        // Once what its emulator lacks is installed, the game starts
        if (!askForRuntime(e, () => void launchNow(game, projectScreen, session))) {
          showToast(formatBackendError(lang, e));
        }
      } finally {
        const timerId = window.setTimeout(() => {
          launchingRef.current.delete(game.id);
          launchTimersRef.current.delete(timerId);
        }, 600);
        launchTimersRef.current.add(timerId);
      }
    },
    [askForRuntime, lang, launchTimersRef, launchingRef, runningIds, showToast]
  );

  const syncCheckRef = useRef<Set<string>>(new Set());

  const handleLaunch = useCallback(
    async (game: GameEntry, projectScreen = false, session?: LaunchSessionOptions) => {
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
      if (
        runningIds.has(game.id) ||
        launchingRef.current.has(game.id) ||
        syncCheckRef.current.has(game.id)
      ) {
        return;
      }
      if (
        onSyncPrompt &&
        Boolean(configRef.current.save_sync_dir?.trim()) &&
        Boolean(game.saves_dir)
      ) {
        syncCheckRef.current.add(game.id);
        // A shared folder that cannot be reached (a NAS turned off) holds the launch some 20 s:
        // said, as for a game slow to close
        const slow = window.setTimeout(() => showToast(t(lang, "saves.syncWaiting")), 1500);
        try {
          const status = await api.getSaveSyncStatus(game.id).catch(() => null);
          if (status?.configured && status.remote_exists && status.remote_newer) {
            sounds.confirm();
            onSyncPrompt({ game, projectScreen, session, status });
            return;
          }
        } finally {
          window.clearTimeout(slow);
          syncCheckRef.current.delete(game.id);
        }
      }
      await launchNow(game, projectScreen, session);
    },
    [
      configRef,
      lang,
      launchNow,
      launchingRef,
      onSyncPrompt,
      runningIds,
      setDetailGameId,
      setPrepareGameId,
      showToast,
    ]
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
    [setPrepareGameId, setProgressEv, showToast]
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
        markUpToDate(game.id);
        return updated;
      } catch (e) {
        // TotK and DKB are built by the update itself: stopped, the previous release is back
        if (wasStopped(e)) {
          setProgressEv(null);
          showToast(t(lang, "prep.stopped", { name: game.name }));
          return "stopped";
        }
        setProgressEv((prev) =>
          failedEvent(prev, {
            game_id: game.id,
            title: game.name,
            stage: "error",
            progress: 1,
            message: t(lang, "toast.updateFailed"),
            done: true,
            error: formatBackendError(lang, e),
          })
        );
        return "failed";
      } finally {
        opLockRef.current = null;
        progressTargetRef.current = null;
        setUpdatingGameId(null);
      }
    },
    [
      lang,
      markUpToDate,
      opLockRef,
      progressTargetRef,
      setProgressEv,
      setProgressLogs,
      setUpdatingGameId,
      showToast,
    ]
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
        setProgressEv((prev) =>
          failedEvent(prev, {
            game_id: item.id,
            title: item.name,
            stage: "error",
            progress: 1,
            message: t(lang, "toast.installFailed"),
            done: true,
            error: formatBackendError(lang, e),
          })
        );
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
    [
      lang,
      opLockRef,
      progressTargetRef,
      runAutoFetchArtwork,
      setInstallingCatalogId,
      setProgressEv,
      setProgressLogs,
      showToast,
      welcomeInstalled,
    ]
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
        markUpToDate(game.id);
      } catch (e) {
        setProgressEv((prev) =>
          failedEvent(prev, {
            game_id: game.id,
            title: game.name,
            stage: "error",
            progress: 1,
            message: t(lang, "toast.reinstallFailed"),
            done: true,
            error: formatBackendError(lang, e),
          })
        );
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
    [
      lang,
      markUpToDate,
      opLockRef,
      progressTargetRef,
      setProgressEv,
      setProgressLogs,
      setUpdatingGameId,
      showToast,
      welcomeInstalled,
    ]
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
    [
      askToPrepare,
      lang,
      opLockRef,
      prepareAgain,
      runUpdate,
      setPrepareGameId,
      showToast,
      updateLib,
    ]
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
  }, [configRef, lang, persistConfig, showToast]);

  return {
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
  };
}
