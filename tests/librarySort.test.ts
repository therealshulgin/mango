import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  nextSortMode,
  normalizeSortMode,
  sortVisibleGames,
  type SortableGame,
} from "../src/lib/librarySort";

const SAMPLE: (SortableGame & { id: string })[] = [
  {
    id: "mario-10",
    name: "Mario Party 10",
    platform: "Wii U",
    favorite: false,
    last_played: "2026-12-01T10:00:00Z",
    playtime_seconds: 600,
  },
  {
    id: "zelda-totk",
    name: "The Legend of Zelda: Tears of the Kingdom",
    platform: "Switch",
    favorite: true,
    last_played: "2026-12-05T12:00:00Z",
    playtime_seconds: 3600,
  },
  {
    id: "mario-2",
    name: "Mario Party 2",
    platform: "N64",
    favorite: false,
    last_played: null,
    playtime_seconds: 0,
  },
  {
    id: "dkb",
    name: "Donkey Kong Bananza",
    platform: "Switch 2",
    favorite: true,
    last_played: "2026-12-10T18:00:00Z",
    playtime_seconds: 1800,
  },
];

describe("library sorting and favorites", () => {
  it("normalizes unknown sort modes and cycles all modes in order", () => {
    assert.equal(normalizeSortMode(undefined), "default");
    assert.equal(normalizeSortMode("invalid"), "default");
    assert.equal(normalizeSortMode("playtime"), "playtime");

    assert.equal(nextSortMode("default"), "recent");
    assert.equal(nextSortMode("recent"), "playtime");
    assert.equal(nextSortMode("playtime"), "title");
    assert.equal(nextSortMode("title"), "default");
  });

  it("pins favorites first in default mode while preserving relative order", () => {
    const sorted = sortVisibleGames(SAMPLE, "default");
    assert.deepEqual(
      sorted.map((g) => g.id),
      ["zelda-totk", "dkb", "mario-10", "mario-2"]
    );
  });

  it("sorts by recent, playtime, and natural alphabetical title", () => {
    assert.deepEqual(
      sortVisibleGames(SAMPLE, "recent").map((g) => g.id),
      ["dkb", "zelda-totk", "mario-10", "mario-2"]
    );
    assert.deepEqual(
      sortVisibleGames(SAMPLE, "playtime").map((g) => g.id),
      ["zelda-totk", "dkb", "mario-10", "mario-2"]
    );
    assert.deepEqual(
      sortVisibleGames(SAMPLE, "title").map((g) => g.id),
      ["dkb", "mario-2", "mario-10", "zelda-totk"]
    );
  });
});
