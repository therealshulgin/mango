import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { GameDetailDrawer } from "../src/components/GameDetailDrawer";
import { DEFAULT_EMULATOR_SETTINGS } from "../src/lib/emulators";
import type { GameEntry, SaveBackupInfo } from "../src/types/mango";
import { cleanup, focusedLabel, pad, render, useBackend } from "./support/render";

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

const backups: SaveBackupInfo[] = [1, 2, 3, 4].map((n) => ({
  id: `b${n}`,
  filename: `backup-${n}.zip`,
  path: `/backups/g1/backup-${n}.zip`,
  label: `Backup ${n}`,
  created_at: "2026-12-01T20:00:00+00:00",
  size_bytes: 1000,
  auto_created: false,
}));

const nothing = () => {};
const nothingLater = async () => {};

async function openSheet() {
  useBackend((cmd) => {
    switch (cmd) {
      case "get_game_storage_info":
        return { game_bytes: 0, saves_bytes: 0, mods_bytes: 0, shader_cache_bytes: 0, shader_cache_paths: [] };
      case "list_save_backups":
        return backups;
      case "get_save_sync_status":
        return { configured: false, remote_exists: false, remote_size_bytes: 0, remote_newer: false, local_newer: false };
      default:
        return null;
    }
  });
  await render(
    React.createElement(GameDetailDrawer, {
      game,
      lang: "fr",
      running: false,
      updating: false,
      onClose: nothing,
      onLaunch: nothing,
      onStop: nothing,
      onCheckUpdate: nothing,
      onRunUpdate: nothing,
      onOpenArtwork: nothing,
      onOpenPrepare: nothing,
      onReinstall: nothing,
      playHints: [],
      onCreateShortcut: nothing,
      onToggleFavorite: nothing,
      onRemove: nothing,
      onSaveMeta: nothing,
      onToggleGlobalGraphics: nothing,
      onOpenGlobalGraphics: nothing,
      emulatorSettings: DEFAULT_EMULATOR_SETTINGS,
      onSaveEmulatorOverrides: nothingLater,
      onOpenEmulatorSettings: nothing,
      onToast: nothing,
    })
  );
}

describe("game sheet with the controller", () => {
  after(cleanup);

  it("a shortcut of the overview opens its tab, and the next press starts from that tab", async () => {
    await openSheet();
    for (let i = 0; i < 40 && focusedLabel() !== "Sauvegardes"; i++) await pad("down");
    assert.equal(focusedLabel(), "Sauvegardes", "the controller never reached the shortcut");
    await pad("confirm");
    assert.ok(document.querySelector('[data-drawer-tab="saves"]'), "no saves tab");

    await pad("down");
    const tab = (document.activeElement as HTMLElement).getAttribute("data-drawer-tab");
    assert.equal(tab, "saves", `the first press after the shortcut went to « ${focusedLabel()} »`);
  });
});
