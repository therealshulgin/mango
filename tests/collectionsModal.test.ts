import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { CollectionsModal } from "../src/components/CollectionsModal";
import type { GameCollection } from "../src/types/mango";
import { cleanup, later, pad, render } from "./support/render";

const groups = (): GameCollection[] =>
  ["Zelda", "Mario", "Coop"].map((name) => ({
    id: `col-${name.toLowerCase()}`,
    name,
    color: "#10B981",
    game_ids: ["a", "b", "c"],
  }));

/** The groups window, saving what it is given as Mango does, and what it saved. */
async function openGroups() {
  const saved: { now: GameCollection[] } = { now: groups() };
  function Host() {
    const [collections, setCollections] = React.useState(saved.now);
    return React.createElement(CollectionsModal, {
      lang: "fr",
      collections,
      onSave: (next: GameCollection[]) => {
        saved.now = next;
        setCollections(next);
      },
      onClose: () => {},
    });
  }
  await render(React.createElement(Host));
  return saved;
}

/** The group of the line the player is on, and what the control there says. */
function where(): string {
  const el = document.activeElement as HTMLElement;
  const row = el.closest("[data-collection-row]")?.getAttribute("data-collection-row") ?? "-";
  return `${row} ${el.getAttribute("aria-label") ?? el.textContent}`;
}

describe("groups window with the controller", () => {
  after(cleanup);

  it("asks before a group goes, and the next press does not take the next group with it", async () => {
    const saved = await openGroups();
    // Down to the bin of the first group
    for (let i = 0; i < 30 && where() !== "col-zelda Supprimer le groupe"; i++) await pad("down");
    assert.equal(where(), "col-zelda Supprimer le groupe");

    await pad("confirm");
    assert.deepEqual(
      saved.now.map((c) => c.name),
      ["Zelda", "Mario", "Coop"],
      "one press on the bin deleted the group"
    );

    // The second press, once it can be told from a double click, deletes it
    await later(700);
    await pad("confirm");
    assert.deepEqual(saved.now.map((c) => c.name), ["Mario", "Coop"]);

    // Down, then A: the player is on the bin of the group that took its place, which stays
    await pad("down");
    await pad("confirm");
    assert.deepEqual(
      saved.now.map((c) => c.name),
      ["Mario", "Coop"],
      `down then A deleted the next group too (${where()})`
    );
  });
});
