import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef } from "react";
import { GameBackupsTab } from "../src/components/GameBackupsTab";
import { useLibraryActions } from "../src/hooks/useLibraryActions";
import { DEFAULT_CONFIG } from "../src/lib/config";
import type { GameEntry, MangoConfig } from "../src/types/mango";
import { cleanup, render, useBackend } from "./support/render";

const game: GameEntry = {
  id: "g1",
  name: "Game 1",
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: "/games/g1",
  data_dir: "/games/g1",
  exe_path: "/games/g1/game.exe",
  saves_dir: "/games/g1/saves",
  launch_args: [],
  launch_env: {},
  accent_color: "#FF6B4A",
  playtime_seconds: 0,
  settings_schema: [],
  prepare_args: [],
  prepare_done: [],
  prepare_inputs: [],
  prepare_options: [],
  prepare_env: {},
  needs_prepare: false,
  manual: false,
  hidden: false,
  favorite: false,
  use_global_graphics: true,
  offline: false,
  missing_files: false,
};
describe("the saves tab with a shared folder that does not answer", () => {
  after(cleanup);

  it("lists this PC's backups without waiting for it", async () => {
    // A NAS turned off: Windows takes some 20 s to say a file of it is not there
    useBackend((cmd) => {
      if (cmd === "list_save_backups") {
        return [
          {
            id: "b1",
            filename: "backup-1.zip",
            path: "/backups/g1/backup-1.zip",
            label: "Before the boss",
            created_at: "2026-12-01T20:00:00+00:00",
            size_bytes: 1000,
            auto_created: false,
          },
        ];
      }
      if (cmd === "get_save_sync_status") return new Promise(() => {});
      throw new Error(`unexpected command ${cmd}`);
    });
    await render(React.createElement(GameBackupsTab, { game, lang: "fr", onToast: () => {} }));
    assert.ok(
      document.body.textContent?.includes("Before the boss"),
      "the backups of this PC wait for the shared folder"
    );
  });
});

const nothing = () => {};
const noFetch = async () => {};
const saved = async () => true;
const noRuntime = () => false;
const launch: { now: (g: GameEntry) => Promise<void> } = { now: async () => {} };

/** The library's launch, as App.tsx wires it, with a shared folder set in the settings. */
function Launcher({ toasts }: { toasts: string[] }) {
  const configRef = useRef<MangoConfig>({ ...DEFAULT_CONFIG, save_sync_dir: "\\\\nas\\saves" });
  const launchingRef = useRef(new Set<string>());
  const launchTimersRef = useRef(new Set<number>());
  const opLockRef = useRef<string | null>(null);
  const progressTargetRef = useRef<string | null>(null);
  const { handleLaunch } = useLibraryActions({
    setScanning: nothing,
    updateLib: nothing,
    showToast: (msg: string) => toasts.push(msg),
    lang: "fr",
    runAutoFetchArtwork: noFetch,
    markUpToDate: nothing,
    setPrepareGameId: nothing,
    runningIds: new Set<string>(),
    launchingRef,
    launchTimersRef,
    opLockRef,
    progressTargetRef,
    setDetailGameId: nothing,
    setUpdatingGameId: nothing,
    setProgressLogs: nothing,
    setProgressEv: nothing,
    setInstallingCatalogId: nothing,
    configRef,
    persistConfig: saved,
    askForRuntime: noRuntime,
    onSyncPrompt: nothing,
  });
  launch.now = handleLaunch;
  return null;
}

describe("a launch with a shared folder that does not answer", () => {
  after(cleanup);

  it("says why the game does not start at once", async () => {
    const launched: string[] = [];
    useBackend((cmd, args) => {
      if (cmd === "get_save_sync_status") return new Promise(() => {});
      if (cmd === "launch_game") {
        launched.push(String(args.gameId));
        return null;
      }
      throw new Error(`unexpected command ${cmd}`);
    });
    const toasts: string[] = [];
    await render(React.createElement(Launcher, { toasts }));
    void launch.now(game);
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 1700));
    });
    assert.deepEqual(launched, []);
    assert.deepEqual(toasts, ["Dossier partagé lent à répondre. Le jeu démarre ensuite."]);
  });
});
