import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { computeActivityStats } from "../src/lib/activityStats";
import {
  COLLECTION_COLORS,
  collectionsOfGame,
  createCollection,
  deleteCollection,
  renameCollection,
  sanitizeCollectionColor,
  toggleGameInCollection,
} from "../src/lib/collections";
import type { GameEntry } from "../src/types/mango";

function fakeGame(overrides: Partial<GameEntry>): GameEntry {
  return {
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
    ...overrides,
  };
}

describe("Switch-style collections", () => {
  it("creates, deduplicates IDs, renames, assigns games, and deletes cleanly", () => {
    let cols = createCollection([], "Zelda", "#10B981");
    cols = createCollection(cols, "Zelda", "not-a-color");
    assert.equal(cols.length, 2);
    assert.equal(cols[0].id, "col-zelda");
    assert.equal(cols[1].id, "col-zelda-2");
    assert.equal(cols[1].color, COLLECTION_COLORS[0]);

    cols = renameCollection(cols, "col-zelda-2", "Mario", "#E60012");
    assert.equal(cols[1].name, "Mario");
    assert.equal(cols[1].color, "#E60012");

    cols = toggleGameInCollection(cols, "col-zelda", "totk");
    cols = toggleGameInCollection(cols, "col-zelda", "oot");
    assert.deepEqual(
      collectionsOfGame(cols, "totk").map((c) => c.id),
      ["col-zelda"]
    );

    cols = toggleGameInCollection(cols, "col-zelda", "totk");
    assert.deepEqual(collectionsOfGame(cols, "totk"), []);

    cols = deleteCollection(cols, "col-zelda");
    assert.deepEqual(
      cols.map((c) => c.id),
      ["col-zelda-2"]
    );
  });

  it("sanitizes untrusted collection and accent colors to strict #RRGGBB", () => {
    assert.equal(sanitizeCollectionColor("#10B981"), "#10B981");
    assert.equal(sanitizeCollectionColor("#aabbcc"), "#aabbcc");
    assert.equal(
      sanitizeCollectionColor("url(http://thumb.localhost/https%3A%2F%2Fevil.example)"),
      COLLECTION_COLORS[0]
    );
    assert.equal(sanitizeCollectionColor("#fff"), COLLECTION_COLORS[0]);
    assert.equal(sanitizeCollectionColor("#12345678"), COLLECTION_COLORS[0]);
    assert.equal(sanitizeCollectionColor(""), COLLECTION_COLORS[0]);
    assert.equal(sanitizeCollectionColor(null), COLLECTION_COLORS[0]);
    assert.equal(sanitizeCollectionColor(undefined), COLLECTION_COLORS[0]);
  });
});

describe("local activity log stats", () => {
  it("computes totals, console shares, top games, and recent sessions while ignoring hidden entries", () => {
    const games: GameEntry[] = [
      fakeGame({
        id: "dkb",
        name: "Donkey Kong Bananza",
        platform: "Switch 2",
        playtime_seconds: 7200,
        last_played: "2026-12-10T20:00:00Z",
        favorite: true,
      }),
      fakeGame({
        id: "galaxy",
        name: "Super Mario Galaxy",
        platform: "Wii",
        adapter: "emulated",
        playtime_seconds: 3600,
        last_played: "2026-12-12T18:00:00Z",
      }),
      fakeGame({
        id: "unplayed",
        name: "Unplayed Title",
        platform: "N64",
        adapter: "emulated",
        playtime_seconds: 0,
      }),
      fakeGame({
        id: "hidden-one",
        name: "Hidden",
        platform: "Switch",
        playtime_seconds: 99999,
        hidden: true,
      }),
    ];

    const stats = computeActivityStats(games);
    assert.equal(stats.totalGames, 3);
    assert.equal(stats.playedGames, 2);
    assert.equal(stats.totalSeconds, 10800);
    assert.equal(stats.favoriteCount, 1);
    assert.equal(stats.recompCount, 1);
    assert.equal(stats.emulatedCount, 2);
    assert.deepEqual(
      stats.topGames.map((g) => g.id),
      ["dkb", "galaxy"]
    );
    assert.deepEqual(
      stats.recentGames.map((g) => g.id),
      ["galaxy", "dkb"]
    );
    assert.equal(stats.byPlatform[0].platform, "Switch 2");
    assert.ok(Math.abs(stats.byPlatform[0].share - 2 / 3) < 0.001);
  });
});
