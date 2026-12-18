import React, { useCallback } from "react";
import { api } from "../lib/api";
import { formatBackendError, t, type Lang } from "../lib/i18n";
import { failedEvent } from "../lib/updates";
import { sounds } from "../lib/sounds";
import type { GameEntry, ProgressEvent } from "../types/mango";

/** How a preparation ended. `ask`: nothing was started, the wizard has to ask the player. */
export type Preparation = "done" | "failed" | "stopped" | "ask";

/**
 * What the wizard was filled in with, per game, when its preparation was refused (a path mistyped)
 * or failed: the window closes as it starts, and opens again as the player left it.
 */
export const lastTries = new Map<string, { inputs: Record<string, string>; options: string[] }>();

/** The player stopped the prepare program: there is nothing to explain. */
export const wasStopped = (e: unknown): boolean =>
  (e instanceof Error ? e.message : String(e)).includes("PREPARE_CANCELLED");

interface UsePreparationParams {
  lang: Lang;
  showToast: (msg: string) => void;
  updateLib: React.Dispatch<React.SetStateAction<GameEntry[]>>;
  opLockRef: React.RefObject<string | null>;
  progressTargetRef: React.RefObject<string | null>;
  setUpdatingGameId: React.Dispatch<React.SetStateAction<string | null>>;
  setProgressLogs: React.Dispatch<React.SetStateAction<string[]>>;
  setProgressEv: React.Dispatch<React.SetStateAction<ProgressEvent | null>>;
  setPrepareGameId: React.Dispatch<React.SetStateAction<string | null>>;
  setDetailGameId: React.Dispatch<React.SetStateAction<string | null>>;
}

/** Preparations, with their progress in the banner: the wizard's, and those made again by themselves. */
export function usePreparation({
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
}: UsePreparationParams) {
  // A build stopped or failed leaves its game to prepare: what it wrote may make it look built
  const showToPrepare = useCallback(
    async (gameId: string) => {
      try {
        const fresh = (await api.getLibrary()).find((g) => g.id === gameId);
        if (fresh) updateLib((prev) => prev.map((g) => (g.id === fresh.id ? fresh : g)));
      } catch {
        // The next scan shows it
      }
    },
    [updateLib]
  );

  const run = useCallback(
    async (game: GameEntry, prepare: () => Promise<GameEntry | null>): Promise<Preparation> => {
      if (opLockRef.current) {
        showToast(t(lang, "toast.opBusy"));
        return "failed";
      }
      opLockRef.current = game.id;
      progressTargetRef.current = game.id;
      setUpdatingGameId(game.id);
      setProgressLogs([]);
      setProgressEv({
        game_id: game.id,
        title: game.name,
        stage: "check",
        progress: 0.03,
        message: game.prepare_label || t(lang, "prep.starting"),
        done: false,
      });
      try {
        const prepared = await prepare();
        if (!prepared) {
          setProgressEv(null);
          return "ask";
        }
        lastTries.delete(game.id);
        updateLib((prev) => prev.map((g) => (g.id === prepared.id ? prepared : g)));
        sounds.confirm();
        showToast(t(lang, "prep.finished", { name: game.name }));
        return "done";
      } catch (e) {
        void showToPrepare(game.id);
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
            message: t(lang, "prep.failed"),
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
      opLockRef,
      progressTargetRef,
      setProgressEv,
      setProgressLogs,
      setUpdatingGameId,
      showToPrepare,
      showToast,
      updateLib,
    ]
  );

  // From the wizard: what was filled in is kept until it goes through
  const handleStartPrepare = useCallback(
    (game: GameEntry, inputs: Record<string, string>, optionIds: string[]) => {
      if (!opLockRef.current) {
        setPrepareGameId(null);
        setDetailGameId(null);
      }
      lastTries.set(game.id, { inputs, options: optionIds });
      void run(game, () => api.runPrepareWizard(game.id, inputs, optionIds));
    },
    [opLockRef, run, setDetailGameId, setPrepareGameId]
  );

  // After an update or a reinstall, with the files and options of the last preparation
  const prepareAgain = useCallback(
    async (game: GameEntry): Promise<Preparation> =>
      game.prepare_choice ? run(game, () => api.prepareAgain(game.id)) : "ask",
    [run]
  );

  return { handleStartPrepare, prepareAgain };
}
