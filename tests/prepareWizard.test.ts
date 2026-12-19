import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { PrepareWizardModal } from "../src/components/PrepareWizardModal";
import type { GameEntry } from "../src/types/mango";
import { cleanup, click, render, useBackend } from "./support/render";

/** A recomp to prepare, as its release leaves it: its own program is there, nothing is built. */
const game: GameEntry = {
  id: "mkw",
  name: "Mario Kart World",
  platform: "Switch 2",
  adapter: "mkw_recomp",
  install_dir: "/games/mkw",
  data_dir: "/games/mkw",
  exe_path: "/games/mkw/mkw.exe",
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
  needs_prepare: true,
  manual: false,
  hidden: false,
  favorite: false,
  use_global_graphics: true,
  offline: false,
  missing_files: false,
};

const buttons = () => [...document.querySelectorAll("button")];
const named = (label: string) => buttons().find((b) => b.textContent?.trim() === label);

describe("the prepare wizard", () => {
  after(cleanup);

  it("offers to play a game as it is only when its build is there", async () => {
    useBackend(() => null);
    const played: string[] = [];
    const show = (over: Partial<GameEntry>) =>
      render(
        React.createElement(PrepareWizardModal, {
          game: { ...game, ...over },
          lang: "fr",
          dumpDirs: [],
          onAddDumpDir: () => {},
          onClose: () => {},
          onStartPrepare: () => {},
          onPlayAsItIs: (g: GameEntry) => played.push(g.id),
        })
      );

    await show({});
    assert.ok(named("Lancer la préparation"), "it can be prepared");
    assert.equal(named("Jouer quand même"), undefined, "just installed, there is nothing to play");

    // Prepared for this release once, its build gone since
    await show({ installed_version: "2", prepared_version: "2" });
    assert.equal(named("Jouer quand même"), undefined);

    await show({ looks_built: true });
    const play = named("Jouer quand même");
    assert.ok(play, "built, it may play");
    await click(play);
    assert.deepEqual(played, ["mkw"]);
  });
});
