import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef } from "react";
import { GridView } from "../src/components/library/GridView";
import { computeVirtualWindow } from "../src/hooks/useVirtualGrid";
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
function Grid({ chosen, list = games, filter = "all" }: { chosen: number; list?: GameEntry[]; filter?: string }) {
  const gridRef = useRef<HTMLDivElement | null>(null);
  const tileRefs = useRef<(HTMLDivElement | null)[]>([]);
  return React.createElement(GridView, {
    gridRef,
    visibleGames: list,
    listKey: filter,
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

  it("reads a filtered library from its first game, whatever the place the page was at", async () => {
    await render(React.createElement(Grid, { chosen: 0 }));
    const page = document.querySelector("main") as HTMLElement;
    const toTheEnd = () =>
      act(async () => {
        page.scrollTop = 40_000;
        page.dispatchEvent(new Event("scroll"));
        await new Promise((r) => setTimeout(r, 40));
      });
    await toTheEnd();
    assert.ok(drawn("Game 99") && !drawn("Game 0"), "the page should be at its end");

    // JAQ-03: the chosen game stays the first one, and nothing was drawn at all
    const fewer = games.slice(0, 70);
    await rerender(React.createElement(Grid, { chosen: 0, list: fewer, filter: "SNES" }));
    assert.equal(page.scrollTop, 0);

    // A game that leaves the library is no filter: the page shows the end of what is left
    await toTheEnd();
    await rerender(React.createElement(Grid, { chosen: 0, list: games.slice(0, 65), filter: "SNES" }));
    assert.ok(drawn("Game 64"), "nothing is drawn below a list that became shorter");
  });

  it("never draws a part that is not in the list, nor a page longer than it", () => {
    // CAT-02, JAQ-03
    for (const itemCount of [61, 100, 303, 2121]) {
      for (const scrollTop of [0, 900, 15_000, 92_218, 1_000_000]) {
        for (const columns of [1, 5, 6]) {
          const grid = { itemCount, columns, rowHeight: 300, scrollTop, viewportHeight: 700 };
          const shown = computeVirtualWindow(grid);
          const rows = Math.ceil(itemCount / columns);
          assert.ok(shown.endIndex > shown.startIndex, JSON.stringify(grid));
          const drawnRows = Math.ceil((shown.endIndex - shown.startIndex) / columns);
          assert.equal(shown.topSpacerPx + drawnRows * 300 + shown.bottomSpacerPx, rows * 300, JSON.stringify(grid));
        }
      }
    }
  });
});
