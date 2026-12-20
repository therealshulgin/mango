import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { formatArgs, parseArgs } from "../src/lib/args";
import { CONFIRM_DELAY_MS, isDeliberateConfirm } from "../src/lib/confirm";

describe("deliberate confirmation guard", () => {
  it("rejects rapid double-clicks below 600ms and accepts deliberate confirms >= 600ms", () => {
    const armedAt = 10_000;
    assert.equal(CONFIRM_DELAY_MS, 600);
    assert.equal(isDeliberateConfirm(armedAt, armedAt), false);
    assert.equal(isDeliberateConfirm(armedAt, armedAt + 350), false);
    assert.equal(isDeliberateConfirm(armedAt, armedAt + 599), false);
    assert.equal(isDeliberateConfirm(armedAt, armedAt + 600), true);
    assert.equal(isDeliberateConfirm(armedAt, armedAt + 2500), true);
  });
});

describe("launch argument parser & formatter", () => {
  it("parses and round-trips plain, quoted, spaced, and empty arguments", () => {
    assert.deepEqual(parseArgs(""), []);
    assert.deepEqual(parseArgs("   "), []);
    assert.deepEqual(parseArgs("--fullscreen --play"), ["--fullscreen", "--play"]);
    assert.deepEqual(
      parseArgs('--rom "C:\\My Games\\Mario Kart.nsp" --fps 60'),
      ["--rom", "C:\\My Games\\Mario Kart.nsp", "--fps", "60"]
    );
    assert.deepEqual(parseArgs('"" --flag'), ["", "--flag"]);

    const args = ["--rom", "/mnt/My ROMs/Zelda BotW.wua", "--fullscreen", ""];
    const formatted = formatArgs(args);
    assert.equal(formatted, '--rom "/mnt/My ROMs/Zelda BotW.wua" --fullscreen ""');
    assert.deepEqual(parseArgs(formatted), args);

    // One with quotes of its own lost them when the game's sheet was saved (REC-13)
    const quoted = ['--set=name="My game"', '--say "hi"', "C:\\My Games\\", '"'];
    assert.deepEqual(parseArgs(formatArgs(quoted)), quoted);
  });
});
