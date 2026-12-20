import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useCallback, useMemo, useRef, useState } from "react";
import { useAppBootstrap } from "../src/hooks/useAppBootstrap";
import { useLibrarySelection } from "../src/hooks/useLibrarySelection";
import { DEFAULT_CONFIG } from "../src/lib/config";
import type { Lang } from "../src/lib/i18n";
import { sortVisibleGames, type LibrarySortMode } from "../src/lib/librarySort";
import type { GameEntry, MangoConfig } from "../src/types/mango";
import { cleanup, emit, render, useBackend } from "./support/render";

function game(id: string, lastPlayed: string, playtime: number): GameEntry {
  return {
    id,
    name: id.toUpperCase(),
    platform: "Switch 2",
    adapter: "recomp_manifest",
    install_dir: `/games/${id}`,
    data_dir: `/games/${id}`,
    exe_path: `/games/${id}/game.exe`,
    launch_args: [],
    launch_env: {},
    accent_color: "#FF6B4A",
    playtime_seconds: playtime,
    last_played: lastPlayed,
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
}

// Played last and longest: a, then b, c, d
const library = [
  game("a", "2026-12-16T20:00:00+00:00", 40_000),
  game("b", "2026-12-15T20:00:00+00:00", 30_000),
  game("c", "2026-12-14T20:00:00+00:00", 20_000),
  game("d", "2026-12-13T20:00:00+00:00", 10_000),
];

const nothing = () => {};
const noFetch = async () => {};
const seen: { focused: string | null; choose: (idx: number) => void } = {
  focused: null,
  choose: nothing,
};

/** The library as App.tsx wires it: its selection, and the startup that follows the games. */
function Library({ sort }: { sort: LibrarySortMode }) {
  const [games, setLibrary] = useState<GameEntry[]>([]);
  const [config, setConfig] = useState<MangoConfig>(DEFAULT_CONFIG);
  const configRef = useRef(config);
  configRef.current = config;
  const configLoadedRef = useRef(false);
  const catalogSeqRef = useRef(0);
  const progressTargetRef = useRef<string | null>(null);
  const langRef = useRef<Lang>("fr");
  const [, setRunningIds] = useState<Set<string>>(new Set());

  const visibleGames = useMemo(() => sortVisibleGames(games, sort), [games, sort]);
  const { setSelectedIdx, focusedGame, rememberFocus } = useLibrarySelection({
    visibleGames,
    listKey: sort,
    activeTab: "library",
    viewMode: "grid",
  });
  const updateLib = useCallback(
    (next: React.SetStateAction<GameEntry[]>) => {
      rememberFocus();
      setLibrary(next);
    },
    [rememberFocus]
  );
  useAppBootstrap({
    catalogSeqRef,
    setCatalogMeta: nothing,
    configRef,
    configLoadedRef,
    setConfig,
    setConfigLoaded: nothing,
    updateLib,
    setScanning: nothing,
    setRunningIds,
    setCheckingUpdates: nothing,
    setUpdates: nothing,
    runAutoFetchArtwork: noFetch,
    showToast: nothing,
    progressTargetRef,
    setProgressEv: nothing,
    langRef,
    setProgressLogs: nothing,
    setLibrary,
    rememberFocus,
  });
  seen.focused = focusedGame?.id ?? null;
  seen.choose = setSelectedIdx;
  return null;
}

async function openLibrary(sort: LibrarySortMode) {
  useBackend((cmd) => {
    switch (cmd) {
      case "get_config":
        return { ...DEFAULT_CONFIG, offline_mode: true, library_sort: sort };
      case "get_library":
      case "scan_library":
        return library;
      case "get_running_games":
        return [];
      case "get_catalog":
        return { items: [], source: "builtin" };
      default:
        throw new Error(`unexpected command ${cmd}`);
    }
  });
  await render(React.createElement(Library, { sort }));
  // The player goes to the third game, c
  await act(async () => seen.choose(2));
  assert.equal(seen.focused, "c");
}

describe("the game chosen in the library", () => {
  after(cleanup);

  it("stays chosen when it starts, sorted by the last played", async () => {
    await openLibrary("recent");
    // launcher/mod.rs: the game started, played now
    await emit("game-status", {
      game_id: "c",
      running: true,
      playtime_seconds: 20_000,
      last_played: "2026-12-17T21:00:00+00:00",
    });
    assert.equal(seen.focused, "c", "A would now start another game");
  });

  it("stays chosen when it stops, sorted by playtime", async () => {
    await openLibrary("playtime");
    await emit("game-status", {
      game_id: "c",
      running: false,
      playtime_seconds: 35_000,
      last_played: "2026-12-14T20:00:00+00:00",
    });
    assert.equal(seen.focused, "c", "A would now start another game");
  });
});
