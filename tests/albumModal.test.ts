import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { AlbumModal } from "../src/components/AlbumModal";
import type { ScreenshotItem } from "../src/types/mango";
import { buttons, cleanup, focusedLabel, pad, render, useBackend } from "./support/render";

/** Eight captures of two games, as the backend lists them. */
const shots: ScreenshotItem[] = Array.from({ length: 8 }, (_, i) => ({
  path: `C:\\Shots\\shot${i + 1}.png`,
  file_name: `shot${i + 1}.png`,
  source: "Eden",
  game_name: i < 5 ? "Zelda" : "Mario",
  platform: "Switch",
  size_bytes: 1000,
  modified_at: "2026-12-01T20:00:00+00:00",
  modified_unix: 1796155200 - i,
}));

async function openAlbum(deleted: string[]) {
  useBackend((cmd, args) => {
    if (cmd === "list_screenshots") return shots;
    if (cmd === "read_image_data_url") return "data:image/png;base64,iVBORw0KGgo=";
    if (cmd === "delete_screenshot") {
      deleted.push(String(args.path));
      return null;
    }
    throw new Error(`unexpected command ${cmd}`);
  });
  await render(React.createElement(AlbumModal, { lang: "fr", onClose: () => {}, onToast: () => {} }));
}

const onCapture = () => (document.activeElement as HTMLElement).hasAttribute("data-album-shot");

describe("album with the controller", () => {
  after(cleanup);

  for (const direction of ["down", "up"] as const) {
    it(`a capture opened, the first ${direction} goes back to the gallery's button, never to the bin`, async () => {
      const deleted: string[] = [];
      await openAlbum(deleted);
      // Down to the fourth capture, and A opens it
      let captures = 0;
      for (let i = 0; i < 20 && captures < 4; i++) {
        await pad("down");
        if (onCapture()) captures++;
      }
      assert.ok(onCapture(), "the controller never reached a capture");
      await pad("confirm");
      assert.equal(buttons("Retour à la galerie").length, 1, "the capture did not open");

      await pad(direction);
      assert.equal(focusedLabel(), "Retour à la galerie");
      assert.deepEqual(deleted, []);
    });
  }
});
