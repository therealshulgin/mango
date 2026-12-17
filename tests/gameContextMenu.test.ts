import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { GameContextMenu } from "../src/components/GameContextMenu";
import type { GameEntry } from "../src/types/mango";
import { cleanup, key, render, useBackend } from "./support/render";

const game: GameEntry = {
  id: "g1",
  name: "Game 1",
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: "/games/g1",
  data_dir: "/games/g1",
  exe_path: "/games/g1/game.exe",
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

const nothing = () => {};

async function openMenu() {
  useBackend((cmd) => {
    if (cmd === "get_game_storage_info") {
      return { game_bytes: 0, saves_bytes: 0, mods_bytes: 0, shader_cache_bytes: 0, shader_cache_paths: [] };
    }
    throw new Error(`unexpected command ${cmd}`);
  });
  await render(
    React.createElement(GameContextMenu, {
      game,
      x: 100,
      y: 100,
      lang: "fr",
      running: false,
      canOpenProjectScreen: false,
      switchDockedDefault: true,
      mangohudEnabled: false,
      collections: [],
      onClose: nothing,
      onLaunch: nothing,
      onStop: nothing,
      onOpenDetails: nothing,
      onToggleFavorite: nothing,
      onCreateShortcut: nothing,
      onAddToSteam: nothing,
      onToggleCollection: nothing,
      onRemove: nothing,
      onToast: nothing,
    })
  );
}

const entry = () => {
  const el = document.activeElement as HTMLElement;
  return el.getAttribute("data-ctx-action") ?? el.getAttribute("data-ctx-submenu") ?? el.tagName;
};

describe("right-click menu with the keyboard", () => {
  after(cleanup);

  it("goes from the menu just opened to its last entry with up, and to its first with down", async () => {
    await openMenu();
    await key("ArrowUp");
    assert.equal(entry(), "data", "up went past the last entry");

    await openMenu();
    await key("ArrowDown");
    assert.equal(entry(), "play");
  });
});
