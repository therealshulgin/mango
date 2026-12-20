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

  it("says why a game started without DLSS 5, and what an import could not open, in words", () => {
    assert.equal(
      formatBackendError("fr", "DLSS5_OTHER_ADDONS|renodx-dlss5.addon64, OptiScaler.addon64"),
      "Deep Fried Chicken demande de retirer du dossier de l'émulateur : renodx-dlss5.addon64, OptiScaler.addon64."
    );
    assert.ok(formatBackendError("fr", "DLSS5_HELD_OFF|Lichii").startsWith("DLSS 5 en pause dans Lichii"));
    assert.equal(formatBackendError("en", "DLSS5_ADMINISTRATOR"), "DLSS 5 not applied: the emulator runs as administrator.");
    for (const code of ["DLSS5_INCOMPLETE", "DLSS5_OTHER_DFC", "DLSS5_NOT_APPLIED"]) {
      const said = formatBackendError("fr", code);
      assert.ok(said.startsWith("DLSS 5 non appliqué"), `${code}: ${said}`);
    }
    assert.ok(formatBackendError("fr", "DLSS5_ARCHIVE_PASSWORD|DFC_7.0.1.7z").includes("DFC_7.0.1.7z"));
    assert.ok(formatBackendError("en", "DLSS5_RAR_NEEDS_7ZIP|RenoDX.rar").includes("7-Zip"));
  });
});
