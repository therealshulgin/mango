import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef } from "react";
import { GridView } from "../src/components/library/GridView";
import type { GameEntry } from "../src/types/mango";
import { cleanup, render, rerender } from "./support/render";

const games: GameEntry[] = Array.from({ length: 100 }, (_, i) => ({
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
}));

const nothing = () => {};
const noLaunch = async () => {};

/** The grid as App.tsx draws it while the player is on the page's controls: no ring. */
function Grid({ chosen }: { chosen: number }) {
  const gridRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);
  return React.createElement(GridView, {
    gridRef,
    visibleGames: games,
    tileRefs,
    lang: "fr",
    selectedIdx: -1,
    chosenIdx: chosen,
    runningIds: new Set<string>(),
    updates: {},
    projectLabels: new Map<string, string>(),
    setSelectedIdx: nothing,
    handleLaunch: noLaunch,
    setDetailGameId: nothing,
  });
}

const drawn = (name: string) =>
  [...document.querySelectorAll("[data-game-tile]")].some(
    (tile) => tile.getAttribute("aria-label") === name
  );

describe("library grid of more than 60 games", () => {
  after(cleanup);

  it("brings the game drawn « Au hasard » into view, with the player still on the button", async () => {
    await render(React.createElement(Grid, { chosen: 0 }));
    assert.ok(drawn("Game 0") && !drawn("Game 50"), "the grid should draw its first rows only");
    await rerender(React.createElement(Grid, { chosen: 50 }));
    assert.ok(drawn("Game 50"), "the game drawn is nowhere on the page");

    // The wheel back to the top keeps its place: the grid does not run after the game chosen
    const page = document.querySelector("main") as HTMLElement;
    await act(async () => page.scrollTo({ top: 0 }));
    await rerender(React.createElement(Grid, { chosen: 50 }));
    assert.equal(page.scrollTop, 0);
    assert.ok(drawn("Game 0"));
  });
});
