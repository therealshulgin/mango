import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { formatBackendError } from "../src/lib/i18n";
import { failedEvent } from "../src/lib/updates";
import type { ProgressEvent } from "../src/types/mango";

const failure = (game_id: string, reportable?: boolean): ProgressEvent => ({
  game_id,
  title: "HeyListen",
  stage: "error",
  progress: 1,
  message: "failed",
  done: true,
  error: "boom",
  reportable,
});

describe("what the window says of failures", () => {
  it("offers a failure's report only when Mango kept one (RU-04)", () => {
    // Mango told of the failure first: its report is there
    assert.equal(failedEvent(failure("heylisten", true), failure("heylisten")).reportable, true);
    // An error the window was given alone, the game running, another operation under way
    const started: ProgressEvent = { game_id: "heylisten", title: "HeyListen", stage: "check", progress: 0.03, message: "", done: false };
    assert.equal(failedEvent(started, failure("heylisten")).reportable, false);
    assert.equal(failedEvent(null, failure("heylisten")).reportable, false);
    // Another game's failure is not this one's
    assert.equal(failedEvent(failure("longshot", true), failure("heylisten")).reportable, false);
  });

  it("says a full disk with its disk last, whatever its name holds (RP-09)", () => {
    assert.equal(
      formatBackendError("fr", "LOW_SPACE|31|1|/run/media/deck/Jeux|Deck"),
      "Pas assez de place : environ 31 Go nécessaires sur /run/media/deck/Jeux|Deck, 1 Go libres. Rien n'a été lancé."
    );
    assert.equal(formatBackendError("en", "DISK_FULL|12|I:"), "Disk full (I:, 12 GB free).");
  });

  it("words Dolphin's failures in the player's language (RU-05, RW-09)", () => {
    assert.ok(!formatBackendError("fr", "WII_EXTRACT_NO_DOLPHIN").includes("WII_"));
    assert.ok(!formatBackendError("fr", "WII_EXTRACT_TIMEOUT").includes("timeout"));
    assert.ok(formatBackendError("fr", "WII_EXTRACT_DAMAGED|SB4E01.wbfs").includes("SB4E01.wbfs"));
    assert.ok(formatBackendError("en", "PREPARE_WRONG_DISC|SB4P01|Super Mario Galaxy 2 (USA)").includes("SB4P01"));
  });
});
