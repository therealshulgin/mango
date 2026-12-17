import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef } from "react";
import { useAppNavigation } from "../src/hooks/useAppNavigation";
import { DEFAULT_CONFIG } from "../src/lib/config";
import type { GameEntry } from "../src/types/mango";
import { button, cleanup, key, render, settle } from "./support/render";

const game: GameEntry = {
  id: "a",
  name: "Game A",
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: "/games/a",
  data_dir: "/games/a",
  exe_path: "/games/a/game.exe",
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

// An Xbox controller, as the browser shows it: Y is its top button
const pad = {
  id: "Xbox Wireless Controller (STANDARD GAMEPAD Vendor: 045e Product: 0b13)",
  index: 0,
  connected: true,
  mapping: "standard",
  timestamp: 0,
  axes: [0, 0, 0, 0],
  buttons: Array.from({ length: 17 }, () => ({ pressed: false, touched: false, value: 0 })),
};
Object.defineProperty(navigator, "getGamepads", { value: () => [pad], configurable: true });
(document as unknown as { hasFocus: () => boolean }).hasFocus = () => true;

const done = { favorites: [] as string[], updatesOpened: 0 };
const nothing = () => {};
const noLaunch = async () => {};
const openUpdates = () => {
  done.updatesOpened++;
};
const toggleFavorite = (g: GameEntry) => {
  done.favorites.push(g.id);
};

/** The library's navigation, as App.tsx wires it, with one control of the page above the games. */
function Library() {
  const gridRef = useRef<HTMLDivElement | null>(null);
  const catalogContainerRef = useRef<HTMLDivElement | null>(null);
  useAppNavigation({
    setupOpen: false,
    onSetupBack: nothing,
    runtimeOpen: false,
    closeRuntime: nothing,
    syncPromptOpen: false,
    onCloseSyncPrompt: nothing,
    gridRef,
    openGroup: null,
    setOpenGameKey: nothing,
    prepareGame: null,
    setPrepareGameId: nothing,
    artworkGame: null,
    setArtworkGameId: nothing,
    detailGame: null,
    setDetailGameId: nothing,
    updatesOpen: false,
    setUpdatesOpen: openUpdates,
    settingsOpen: false,
    closeSettings: nothing,
    addOpen: false,
    setAddOpen: nothing,
    albumOpen: false,
    setAlbumOpen: nothing,
    activityOpen: false,
    setActivityOpen: nothing,
    collectionsOpen: false,
    setCollectionsOpen: nothing,
    anyModalOpen: false,
    setActiveTab: nothing,
    activeTab: "library",
    catalogContainerRef,
    visibleGames: [game],
    selectedIdx: 0,
    selectedTile: () => null,
    setSelectedIdx: nothing,
    config: DEFAULT_CONFIG,
    focusedGame: game,
    runningIds: new Set<string>(),
    handleLaunch: noLaunch,
    onToggleFavorite: toggleFavorite,
    onOpenSettingsForGame: nothing,
  });
  return React.createElement(
    "div",
    { "data-nav-menu": "page" },
    React.createElement("button", { type: "button" }, "Tri")
  );
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 30));

/** Y pressed and let go on the controller. */
async function pressY() {
  await act(async () => {
    pad.buttons[3].pressed = true;
    await pause();
    pad.buttons[3].pressed = false;
    await pause();
  });
  await settle();
}

describe("the hint bar's Y / F, on the controls above the games", () => {
  after(cleanup);

  it("Y and F do what the hint bar says: the game chosen's favorite", async () => {
    await render(React.createElement(Library));
    await act(async () => button("Tri").focus());

    await pressY();
    assert.deepEqual(done, { favorites: ["a"], updatesOpened: 0 }, "Y on a control");

    await key("f");
    assert.deepEqual(done, { favorites: ["a", "a"], updatesOpened: 0 }, "F on a control");
  });
});
