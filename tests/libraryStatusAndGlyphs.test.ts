import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { isNintendoPad, isPlayStationPad, padLetters, resolveGlyphStyle } from "../src/lib/gamepad";
import {
  nextStatusFilter,
  normalizeCompletionStatus,
  pickRandomIndex,
} from "../src/lib/libraryStatus";

describe("controller button glyphs", () => {
  it("auto-detects Nintendo, PlayStation, and Xbox controllers and honors explicit overrides", () => {
    assert.equal(isNintendoPad("Pro Controller (Vendor: 057e Product: 2009)"), true);
    assert.equal(isPlayStationPad("DualSense Wireless Controller (054c)"), true);
    assert.equal(resolveGlyphStyle("auto", "Pro Controller (057e)"), "nintendo");
    assert.equal(resolveGlyphStyle("auto", "DualSense (054c)"), "playstation");
    assert.equal(resolveGlyphStyle("auto", "Xbox Wireless Controller"), "xbox");
    assert.equal(resolveGlyphStyle("playstation", "Pro Controller (057e)"), "playstation");

    const psBottom = padLetters("auto", null, "playstation");
    assert.deepEqual(
      [psBottom.confirm, psBottom.back, psBottom.details, psBottom.update, psBottom.prevTab, psBottom.nextTab],
      ["✕", "○", "□", "△", "L1", "R1"]
    );

    const nintendoRight = padLetters("nintendo", null, "nintendo");
    assert.deepEqual(
      [
        nintendoRight.confirm,
        nintendoRight.back,
        nintendoRight.details,
        nintendoRight.update,
        nintendoRight.prevTab,
        nintendoRight.nextTab,
      ],
      ["A", "B", "X", "Y", "L", "R"]
    );

    const xboxBottom = padLetters("auto", null, "xbox");
    assert.deepEqual(
      [xboxBottom.confirm, xboxBottom.back, xboxBottom.prevTab, xboxBottom.nextTab],
      ["A", "B", "LB", "RB"]
    );
  });
});

describe("completion status & random game picker", () => {
  it("normalizes completion statuses and cycles filter values cleanly", () => {
    assert.equal(normalizeCompletionStatus("Playing"), "playing");
    assert.equal(normalizeCompletionStatus("MASTERED"), "mastered");
    assert.equal(normalizeCompletionStatus("unknown"), null);
    assert.equal(normalizeCompletionStatus(null), null);

    let cur = nextStatusFilter("all");
    const seen = [cur];
    while (cur !== "all") {
      cur = nextStatusFilter(cur);
      seen.push(cur);
    }
    assert.deepEqual(seen, ["backlog", "playing", "completed", "mastered", "all"]);
  });

  it("picks a random visible game distinct from the current selection", () => {
    assert.equal(pickRandomIndex(0, 0), -1);
    assert.equal(pickRandomIndex(1, 0), 0);
    for (let current = 0; current < 4; current++) {
      for (const sample of [0, 0.34, 0.67, 0.99]) {
        const picked = pickRandomIndex(4, current, () => sample);
        assert.ok(picked >= 0 && picked < 4);
        assert.notEqual(picked, current);
      }
    }
  });
});
