import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { ActivityModal } from "../src/components/ActivityModal";
import type { GameEntry, PlaySession } from "../src/types/mango";
import { button, cleanup, click, render, useBackend } from "./support/render";

const game: GameEntry = {
  id: "a",
  name: "Game A",
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: "/games/a",
  data_dir: "/games/a",
  exe_path: "/games/a/game.exe",
  launch_args: [],
  launch_env: {},
  accent_color: "#FF6B4A",
  playtime_seconds: 36_000,
  last_played: new Date(Date.now() - 45 * 86_400_000).toISOString(),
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

// One evening of play a month and a half ago: none in the last seven days
const ended = Date.now() - 45 * 86_400_000;
const sessions: PlaySession[] = [
  {
    game_id: "a",
    game_name: "Game A",
    platform: "Switch 2",
    started_at: new Date(ended - 3_600_000).toISOString(),
    ended_at: new Date(ended).toISOString(),
    duration_seconds: 3600,
  },
];

async function openActivity() {
  useBackend((cmd) => {
    if (cmd === "list_play_sessions") return sessions;
    throw new Error(`unexpected command ${cmd}`);
  });
  await render(
    React.createElement(ActivityModal, {
      lang: "fr",
      library: [game],
      onClose: () => {},
      onSelectGame: () => {},
    })
  );
}

/** The card of the activity log titled `label`: its whole text. */
function card(label: string): string {
  const title = [...document.querySelectorAll("span")].find((s) => s.textContent === label);
  return title?.closest(".rounded-2xl")?.textContent ?? "(no such card)";
}

describe("activity log texts", () => {
  after(cleanup);

  it("titles the six monthly bars of « Tout » by month", async () => {
    await openActivity();
    const chart = document.querySelector("[data-activity-chart]")?.textContent ?? "";
    assert.ok(chart.includes("Temps de jeu par mois"), chart);
    assert.ok(!chart.includes("par jour"), chart);
  });

  it("gives a week without play 0 min, not « Nouveau »", async () => {
    await openActivity();
    await click(button("7 jours"));
    assert.equal(card("Temps total"), "Temps total0 min");
    const chart = document.querySelector("[data-activity-chart]")?.textContent ?? "";
    assert.ok(chart.includes("Temps de jeu par jour"), chart);
  });
});
