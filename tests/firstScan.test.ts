import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef, useState } from "react";
import { useSettingsActions, type PersistConfig } from "../src/hooks/useSettingsActions";
import { DEFAULT_CONFIG } from "../src/lib/config";
import type { GameEntry, MangoConfig } from "../src/types/mango";
import { cleanup, render, settle, useBackend } from "./support/render";

const nothing = () => {};
const page: { persist: PersistConfig } = { persist: async () => true };
const game = (id: string) => ({ id, name: id, platform: "N64", adapter: "recomp_manifest", hidden: false }) as GameEntry;

/** What saves the page's settings, as App.tsx wires it: `shown` gets each library it is given. */
function Settings({ first, shown }: { first: MangoConfig; shown: string[][] }) {
  const [config, setConfig] = useState<MangoConfig>(first);
  const { persistConfig } = useSettingsActions({
    configLoadedRef: useRef(true),
    configRef: useRef<MangoConfig>(config),
    setConfig,
    showToast: nothing,
    setRefreshingCatalog: nothing,
    catalogSeqRef: useRef(0),
    setCatalogMeta: nothing,
    setScanning: nothing,
    updateLib: (games) => shown.push(games.map((g) => g.id)),
    runAutoFetchArtwork: async () => {},
    setCheckingCatalogStatus: nothing,
    setCatalogStatus: nothing,
    activeTab: "library",
    catalogStatusRequestedRef: useRef(true),
    lang: "fr",
    askForRuntime: () => false,
  });
  page.persist = persistConfig;
  return null;
}

describe("the first library", () => {
  after(cleanup);

  it("shows its recomps before the ROMs are read", async () => {
    let romsRead: (games: GameEntry[]) => void = nothing;
    const scans: unknown[] = [];
    useBackend((cmd, args) => {
      if (cmd !== "scan_library") return null;
      scans.push(args.recompsOnly);
      if (args.recompsOnly) return [game("banjo")];
      return new Promise((resolve) => (romsRead = resolve));
    });
    const shown: string[][] = [];
    const before = { ...DEFAULT_CONFIG, setup_done: false };
    await render(React.createElement(Settings, { first: before, shown }));

    const chosen = { ...before, setup_done: true, scan_dirs: ["D:\\\\Recomps"], emulated_consoles: ["NES"] };
    await act(async () => void (await page.persist(chosen, true)));
    await settle();
    assert.deepEqual(shown, [["banjo"]], "shown while the ROMs are still being read");
    await act(async () => romsRead([game("banjo"), game("mario")]));
    await settle();
    assert.deepEqual(shown.at(-1), ["banjo", "mario"]);
    assert.deepEqual(scans, [true, false]);

    // Later on, the library has its games: one scan, for all of them
    await act(async () => void (await page.persist({ ...chosen, emulated_consoles: ["NES", "SNES"] })));
    await settle();
    assert.deepEqual(scans, [true, false, false]);
  });
});
