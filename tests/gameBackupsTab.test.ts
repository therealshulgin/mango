import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { GameBackupsTab } from "../src/components/GameBackupsTab";
import type { GameEntry, SaveSyncStatus } from "../src/types/mango";
import { button, cleanup, click, later, render, useBackend } from "./support/render";

const game: GameEntry = {
  id: "g1",
  name: "Game 1",
  platform: "Switch 2",
  adapter: "recomp_manifest",
  install_dir: "/games/g1",
  data_dir: "/games/g1",
  exe_path: "/games/g1/game.exe",
  saves_dir: "/games/g1/saves",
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
};

/** The saves tab of a game whose shared copy is `remoteNewer` or not; how many times it was sent. */
async function openSaves(remoteNewer: boolean) {
  const sent = { count: 0 };
  const status: SaveSyncStatus = {
    configured: true,
    remote_exists: true,
    remote_updated_at: "2026-12-17T20:00:00+00:00",
    remote_size_bytes: 2048,
    local_updated_at: "2026-12-16T20:00:00+00:00",
    remote_newer: remoteNewer,
    local_newer: !remoteNewer,
  };
  useBackend((cmd) => {
    if (cmd === "list_save_backups") return [];
    if (cmd === "get_save_sync_status") return status;
    if (cmd === "push_save_sync") {
      sent.count++;
      return { ...status, remote_newer: false, local_newer: false };
    }
    throw new Error(`unexpected command ${cmd}`);
  });
  await render(React.createElement(GameBackupsTab, { game, lang: "fr", onToast: () => {} }));
  return sent;
}

describe("sending the saves to the shared folder", () => {
  after(cleanup);

  it("asks before it replaces a newer copy of another PC", async () => {
    const sent = await openSaves(true);
    await click(button("Envoyer"));
    assert.equal(sent.count, 0, "one press replaced the newer copy of the shared folder");
    await later(700);
    await click(button("Confirmer ?"));
    assert.equal(sent.count, 1);
  });

  it("sends at once when the copy of this PC is the newer one", async () => {
    const sent = await openSaves(false);
    await click(button("Envoyer"));
    assert.equal(sent.count, 1);
  });
});
