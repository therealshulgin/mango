import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { act, useRef, useState } from "react";
import { useSettingsActions } from "../src/hooks/useSettingsActions";
import { DEFAULT_CONFIG } from "../src/lib/config";
import { DEFAULT_EMULATOR_SETTINGS } from "../src/lib/emulators";
import type { EmulatorSettingsConfig, MangoConfig } from "../src/types/mango";
import { cleanup, render, settle, useBackend } from "./support/render";

const nothing = () => {};
const noFetch = async () => {};
const noRuntime = () => false;

type Save = ReturnType<typeof useSettingsActions>["handleSaveEmulatorSettings"];
const page: { save: Save; shown: MangoConfig } = { save: async () => true, shown: DEFAULT_CONFIG };

/** The page's settings and what saves them, as App.tsx wires it. */
function Settings({ toasts }: { toasts: string[] }) {
  const [config, setConfig] = useState<MangoConfig>(DEFAULT_CONFIG);
  const configRef = useRef<MangoConfig>(config);
  const { handleSaveEmulatorSettings } = useSettingsActions({
    configLoadedRef: useRef(true),
    configRef,
    setConfig,
    showToast: (msg: string) => toasts.push(msg),
    setRefreshingCatalog: nothing,
    catalogSeqRef: useRef(0),
    setCatalogMeta: nothing,
    setScanning: nothing,
    updateLib: nothing,
    runAutoFetchArtwork: noFetch,
    setCheckingCatalogStatus: nothing,
    setCatalogStatus: nothing,
    activeTab: "library",
    catalogStatusRequestedRef: useRef(true),
    lang: "fr",
    askForRuntime: noRuntime,
  });
  page.save = handleSaveEmulatorSettings;
  page.shown = config;
  return null;
}

const shownEden = () => page.shown.emulator_settings!.eden;

const eden = (changes: Partial<EmulatorSettingsConfig["eden"]>): EmulatorSettingsConfig => ({
  ...DEFAULT_EMULATOR_SETTINGS,
  eden: { ...DEFAULT_EMULATOR_SETTINGS.eden, ...changes },
});

describe("settings Mango refuses to save", () => {
  after(cleanup);

  it("are said at once, then shown as Mango keeps them", async () => {
    let answer: (cfg: MangoConfig) => void = nothing;
    let refuse = true;
    useBackend((cmd) => {
      if (cmd === "save_emulator_settings") {
        if (refuse) throw "CONFIG_FILE_LOCKED: qt-config.ini";
        return null;
      }
      // Slow to answer, as a disk that wakes up
      if (cmd === "get_config") return new Promise((resolve) => (answer = resolve));
      throw new Error(`unexpected command ${cmd}`);
    });
    const toasts: string[] = [];
    await render(React.createElement(Settings, { toasts }));
    const before = shownEden().dlss5;

    let kept: boolean | null = null;
    await act(async () => {
      kept = await page.save(eden({ dlss5: !before }), "Switch");
    });
    assert.equal(kept, false, "told to who asked, without waiting for what Mango has");
    assert.equal(toasts.length, 1, "and to the player");
    assert.equal(shownEden().dlss5, before);

    // Mango had kept them, its emulator's own file alone was refused
    const { show_unprepared: _older, ...fromAnOlderFile } = DEFAULT_CONFIG;
    await act(async () => {
      answer({ ...fromAnOlderFile, emulator_settings: eden({ dlss5: !before }) } as MangoConfig);
    });
    await settle();
    assert.equal(shownEden().dlss5, !before);
    assert.equal(page.shown.show_unprepared, true, "completed, as at the start");

    // An answer that comes after another change leaves that one alone
    await act(async () => {
      await page.save(eden({ dlss5: before }), "Switch");
    });
    refuse = false;
    await act(async () => {
      await page.save(eden({ dlss5: before, use_reactive_flushing: !DEFAULT_EMULATOR_SETTINGS.eden.use_reactive_flushing }), "Switch");
    });
    await act(async () => {
      answer({ ...DEFAULT_CONFIG, emulator_settings: eden({ dlss5: !before }) });
    });
    await settle();
    assert.equal(shownEden().use_reactive_flushing, !DEFAULT_EMULATOR_SETTINGS.eden.use_reactive_flushing);
    assert.equal(shownEden().dlss5, before);
  });
});
