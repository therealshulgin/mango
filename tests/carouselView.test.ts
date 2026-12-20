import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef } from "react";
import { CarouselView } from "../src/components/library/CarouselView";
import { GameTile } from "../src/components/GameTile";
import type { GameEntry } from "../src/types/mango";
import { cleanup, render, rerender } from "./support/render";

const game = (i: number): GameEntry => ({
  id: `g${i}`,
  name: `Game ${i}`,
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: `/games/g${i}`,
  data_dir: `/games/g${i}`,
  exe_path: `/games/g${i}/game.exe`,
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
});
const games = Array.from({ length: 2121 }, (_, i) => game(i));
const nothing = () => {};
const later = async () => {};

function Carousel({ chosen, list = games, filter = "all" }: { chosen: number; list?: GameEntry[]; filter?: string }) {
  const carouselRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);
  return React.createElement(CarouselView, {
    carouselRef,
    visibleGames: list,
    listKey: filter,
    tileRefs,
    lang: "fr",
    selectedIdx: chosen,
    chosenIdx: chosen,
    runningIds: new Set<string>(),
    updates: {},
    projectLabels: new Map<string, string>(),
    setSelectedIdx: nothing,
    handleLaunch: later,
    setDetailGameId: nothing,
    setAddOpen: nothing,
    focusedGame: list[chosen],
    handleStop: later,
    setPrepareGameId: nothing,
    handleRunUpdate: async () => true,
    handleReinstall: later,
    setArtworkGameId: nothing,
    handleCreateShortcut: later,
    handleToggleFavorite: later,
    showToast: nothing,
    setSettingsTab: nothing,
    setSettingsOpen: nothing,
  });
}

const tiles = () => [...document.querySelectorAll("[data-game-tile]")].map((tile) => tile.getAttribute("aria-label"));
const frame = () => act(async () => new Promise((r) => setTimeout(r, 40)));

describe("the carousel of a large library", () => {
  after(cleanup);

  it("draws the games in sight only, and goes to the one chosen", async () => {
    // JAQ-02: two thousand covers at once
    await render(React.createElement(Carousel, { chosen: 0 }));
    assert.ok(tiles().includes("Game 0") && tiles().length < 60, `${tiles().length} tiles`);
    await rerender(React.createElement(Carousel, { chosen: 1500 }));
    await frame();
    assert.ok(tiles().includes("Game 1500") && !tiles().includes("Game 0") && tiles().length < 60, tiles().join(", "));
    // Another filter, the same place in it
    await rerender(React.createElement(Carousel, { chosen: 3, list: games.slice(100, 300), filter: "SNES" }));
    await frame();
    assert.ok(tiles().includes("Game 103"), tiles().join(", "));
  });

  it("draws a small library whole", async () => {
    await render(React.createElement(Carousel, { chosen: 2, list: games.slice(0, 40) }));
    assert.equal(tiles().length, 40);
  });
});

describe("a game's tile", () => {
  after(cleanup);

  it("shows the icon when the cover shows nothing", async () => {
    // JAQ-10: emptied or cut short, the cover hid an icon that was good
    const win = window as unknown as { __TAURI_INTERNALS__?: unknown };
    const before = win.__TAURI_INTERNALS__;
    const asked: string[] = [];
    win.__TAURI_INTERNALS__ = {
      convertFileSrc: (path: string, scheme = "asset") => `${scheme}:${path}`,
      invoke: async (command: string, args: { path?: string }) => {
        asked.push(`${command} ${args?.path ?? ""}`);
        if (args?.path === "/icon.ico") return "data:image/png;base64,icon";
        throw new Error("IMAGE_UNREADABLE");
      },
    };
    const picture = () => document.querySelector("[data-game-tile] img")?.getAttribute("src");
    const fail = () =>
      act(async () => {
        document.querySelector("[data-game-tile] img")!.dispatchEvent(new Event("error"));
        await new Promise((r) => setTimeout(r, 5));
      });
    try {
      const entry = { ...game(1), cover_path: "/cover.png", icon_path: "/icon.ico" };
      await render(
        React.createElement(GameTile, {
          game: entry,
          lang: "fr",
          focused: false,
          running: false,
          onFocus: nothing,
          onLaunch: nothing,
          onOpenDetails: nothing,
        })
      );
      assert.match(picture() ?? "", /^thumb:\/cover\.png\?side=/);
      await fail();
      assert.equal(picture(), "asset:/cover.png");
      await fail();
      assert.equal(picture(), "data:image/png;base64,icon");
      assert.deepEqual(asked, ["read_image_data_url /cover.png", "read_image_data_url /icon.ico"]);
      await fail();
      assert.equal(picture(), undefined, "its name is shown instead");
    } finally {
      win.__TAURI_INTERNALS__ = before;
    }
  });
});
