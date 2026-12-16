import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { computeVirtualWindow } from "../src/hooks/useVirtualGrid";
import { computeActivityStats, computePeriodActivity } from "../src/lib/activityStats";
import {
  COLLECTION_COLORS,
  collectionsOfGame,
  createCollection,
  deleteCollection,
  moveCollection,
  renameCollection,
  sanitizeCollectionColor,
  toggleGameInCollection,
} from "../src/lib/collections";
import type { GameEntry, PlaySession } from "../src/types/mango";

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

  it("reorders collections cleanly and ignores out-of-bounds moves", () => {
    let cols = createCollection([], "Alpha", "#10B981");
    cols = createCollection(cols, "Beta", "#3B82F6");
    cols = createCollection(cols, "Gamma", "#FF6B4A");

    // Moving first up or last down is a no-op
    assert.deepEqual(
      moveCollection(cols, cols[0].id, -1).map((c) => c.name),
      ["Alpha", "Beta", "Gamma"]
    );
    assert.deepEqual(
      moveCollection(cols, cols[2].id, 1).map((c) => c.name),
      ["Alpha", "Beta", "Gamma"]
    );

    cols = moveCollection(cols, cols[2].id, -1);
    assert.deepEqual(
      cols.map((c) => c.name),
      ["Alpha", "Gamma", "Beta"]
    );
    cols = moveCollection(cols, cols[0].id, 1);
    assert.deepEqual(
      cols.map((c) => c.name),
      ["Gamma", "Alpha", "Beta"]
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

  it("aggregates daily play sessions for 7d and 30d activity views", () => {
    const now = new Date("2026-12-16T15:00:00Z");
    const games: GameEntry[] = [
      fakeGame({ id: "dkb", name: "Donkey Kong Bananza", platform: "Switch 2", playtime_seconds: 5000 }),
      fakeGame({ id: "galaxy", name: "Super Mario Galaxy", platform: "Wii", adapter: "emulated", playtime_seconds: 3000 }),
    ];
    const sessions: PlaySession[] = [
      {
        game_id: "dkb",
        game_name: "Donkey Kong Bananza",
        platform: "Switch 2",
        started_at: "2026-12-16T10:00:00Z",
        ended_at: "2026-12-16T10:30:00Z",
        duration_seconds: 1800,
      },
      {
        game_id: "galaxy",
        game_name: "Super Mario Galaxy",
        platform: "Wii",
        started_at: "2026-12-14T18:00:00Z",
        ended_at: "2026-12-14T18:20:00Z",
        duration_seconds: 1200,
      },
      {
        game_id: "dkb",
        game_name: "Donkey Kong Bananza",
        platform: "Switch 2",
        started_at: "2026-11-25T18:00:00Z",
        ended_at: "2026-11-25T19:00:00Z",
        duration_seconds: 3600,
      },
    ];

    const week = computePeriodActivity(games, sessions, "7d", "en", now);
    assert.equal(week.buckets.length, 7);
    assert.equal(week.sessionCount, 2);
    assert.equal(week.totalSeconds, 3000);
    assert.equal(week.topGames[0].id, "dkb");
    assert.equal(week.recentGames[0].id, "dkb");

    const month = computePeriodActivity(games, sessions, "30d", "en", now);
    assert.equal(month.buckets.length, 30);
    assert.equal(month.sessionCount, 3);
    assert.equal(month.totalSeconds, 6600);
  });

  it("stays DST-safe across spring/fall transitions, excludes future/hidden sessions, and keeps playedGames <= totalGames", () => {
    const games: GameEntry[] = [
      fakeGame({ id: "active-1", name: "Active Title", platform: "Switch 2", playtime_seconds: 1200 }),
      fakeGame({ id: "hidden-1", name: "Hidden Title", platform: "Switch", playtime_seconds: 9999, hidden: true }),
    ];

    // Spring-forward DST transition week (Europe/US March/April) and fall-back transition week (Oct/Nov)
    for (const anchor of [new Date(2026, 2, 31, 12, 0, 0), new Date(2026, 9, 28, 12, 0, 0), new Date(2026, 10, 4, 12, 0, 0)]) {
      const m30 = computePeriodActivity(games, [], "30d", "en", anchor);
      assert.equal(m30.buckets.length, 30);
      const uniqueKeys = new Set(m30.buckets.map((b) => b.key));
      assert.equal(uniqueKeys.size, 30, `duplicate/skipped DST day keys: ${m30.buckets.map((b) => b.key).join(",")}`);
    }

    const now = new Date(2026, 11, 16, 15, 0, 0);
    const sessions: PlaySession[] = [
      {
        game_id: "active-1",
        game_name: "Old Name",
        platform: "Switch 2",
        started_at: new Date(2026, 11, 16, 10, 0, 0).toISOString(),
        ended_at: new Date(2026, 11, 16, 10, 20, 0).toISOString(),
        duration_seconds: 1200,
      },
      // Hidden game session must be excluded so playedGames never exceeds totalGames
      {
        game_id: "hidden-1",
        game_name: "Hidden Title",
        platform: "Switch",
        started_at: new Date(2026, 11, 16, 9, 0, 0).toISOString(),
        ended_at: new Date(2026, 11, 16, 9, 30, 0).toISOString(),
        duration_seconds: 1800,
      },
      // Removed/unknown game session must also be excluded
      {
        game_id: "deleted-game",
        game_name: "Deleted",
        platform: "N64",
        started_at: new Date(2026, 11, 15, 9, 0, 0).toISOString(),
        ended_at: new Date(2026, 11, 15, 9, 30, 0).toISOString(),
        duration_seconds: 1800,
      },
      // Future clock-skewed session & zero-duration session must be excluded
      {
        game_id: "active-1",
        game_name: "Active Title",
        platform: "Switch 2",
        started_at: new Date(2027, 5, 1, 10, 0, 0).toISOString(),
        ended_at: new Date(2027, 5, 1, 11, 0, 0).toISOString(),
        duration_seconds: 3600,
      },
      {
        game_id: "active-1",
        game_name: "Active Title",
        platform: "Switch 2",
        started_at: new Date(2026, 11, 16, 11, 0, 0).toISOString(),
        ended_at: new Date(2026, 11, 16, 11, 0, 0).toISOString(),
        duration_seconds: 0,
      },
    ];

    const week = computePeriodActivity(games, sessions, "7d", "fr", now);
    assert.equal(week.totalGames, 1);
    assert.equal(week.playedGames, 1);
    assert.ok(week.playedGames <= week.totalGames);
    assert.equal(week.sessionCount, 1);
    assert.equal(week.totalSeconds, 1200);
    assert.equal(week.topGames[0].name, "Active Title", "uses current library display name");
  });
});

describe("virtual grid windowing", () => {
  it("keeps small lists unvirtualized and slices 2,000-item grids cleanly", () => {
    const small = computeVirtualWindow({
      itemCount: 42,
      columns: 6,
      rowHeight: 260,
      scrollTop: 500,
      viewportHeight: 800,
    });
    assert.equal(small.virtualized, false);
    assert.equal(small.startIndex, 0);
    assert.equal(small.endIndex, 42);
    assert.equal(small.topSpacerPx, 0);
    assert.equal(small.bottomSpacerPx, 0);

    // First-render seeded viewport (scrollTop=0, viewportHeight=900) stays bounded well below 2,000 items
    const firstFrame = computeVirtualWindow({
      itemCount: 2000,
      columns: 4,
      rowHeight: 260,
      scrollTop: 0,
      viewportHeight: 900,
      threshold: 60,
      overscanRows: 3,
    });
    assert.equal(firstFrame.virtualized, true);
    assert.equal(firstFrame.startIndex, 0);
    assert.ok(firstFrame.endIndex <= 40, `first render mounted too many tiles: ${firstFrame.endIndex}`);
    assert.ok(firstFrame.bottomSpacerPx > 0);

    const large = computeVirtualWindow({
      itemCount: 2000,
      columns: 5,
      rowHeight: 250,
      scrollTop: 5000, // row 20
      viewportHeight: 750, // 3 visible rows + 1
      threshold: 60,
      overscanRows: 2,
    });
    assert.equal(large.virtualized, true);
    // startRow = 20 - 2 = 18 -> startIndex = 90; endRow = 20 + 4 + 2 = 26 -> endIndex = 130
    assert.equal(large.startIndex, 90);
    assert.equal(large.endIndex, 130);
    assert.equal(large.topSpacerPx, 18 * 250);
    assert.equal(large.bottomSpacerPx, (400 - 26) * 250);
  });
});
