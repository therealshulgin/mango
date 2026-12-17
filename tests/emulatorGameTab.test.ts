import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React, { useState } from "react";
import { EmulatorGameTab } from "../src/components/drawer/EmulatorGameTab";
import { api } from "../src/lib/api";
import { DEFAULT_EMULATOR_SETTINGS } from "../src/lib/emulators";
import type { GameEntry } from "../src/types/mango";
import { cleanup, click, render, settle, useBackend } from "./support/render";

const game: GameEntry = {
  id: "mario64",
  name: "Super Mario 64",
  platform: "N64",
  adapter: "emulated",
  install_dir: "/roms",
  data_dir: "/roms",
  exe_path: "/engines/gopher64.exe",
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
  use_global_graphics: false,
  offline: false,
  missing_files: false,
};

const nothing = () => {};

/** The game's emulator tab, its game refreshed by what the backend saved, as App.tsx does. */
function Sheet() {
  const [shown, setShown] = useState(game);
  return React.createElement(EmulatorGameTab, {
    game: shown,
    lang: "fr",
    emulatorSettings: DEFAULT_EMULATOR_SETTINGS,
    onToggleGlobalGraphics: nothing,
    onSaveOverrides: async (overrides: Record<string, unknown> | null) => {
      const library = await api.setGameEmulatorOverrides(shown.id, overrides);
      setShown(library[0]);
    },
    onOpenEmulatorSettings: nothing,
    onOpenGlobalGraphics: nothing,
    onClose: nothing,
  });
}

const toggle = (label: string) => {
  const found = [...document.querySelectorAll('[role="switch"]')].find((b) =>
    b.textContent?.includes(label)
  );
  if (!found) throw new Error(`no switch « ${label} »`);
  return found;
};

describe("a game's own emulator settings", () => {
  after(cleanup);

  it("keeps every change made while the backend was still saving the previous ones", async () => {
    // The backend answers in order, when the test lets it: library.json written on a slow disk
    let saved: Record<string, unknown> | null = null;
    const answers: (() => void)[] = [];
    useBackend((cmd, args) => {
      if (cmd === "set_game_emulator_overrides") {
        return new Promise((resolve) =>
          answers.push(() => {
            saved = (args.overrides as Record<string, unknown> | null) ?? null;
            resolve([{ ...game, emulator_overrides: saved }]);
          })
        );
      }
      if (cmd === "inspect_dlss5") return null;
      throw new Error(`unexpected command ${cmd}`);
    });
    await render(React.createElement(Sheet));

    await click(toggle("Super-échantillonnage"));
    await click(toggle("Mise à l'échelle entière"));
    // The first change saved, the second still on its way
    answers.shift()?.();
    await settle();
    await click(toggle("Filtre CRT"));
    while (answers.length > 0) {
      answers.shift()?.();
      await settle();
    }
    assert.deepEqual(saved, { ssaa: true, integer_scaling: true, crt: true });
  });
});
