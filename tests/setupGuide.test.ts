import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { SetupGuide, type SetupChoices } from "../src/components/setup/SetupGuide";
import { DEFAULT_CONFIG } from "../src/lib/config";
import { EMULATED_PLATFORMS, PLATFORM_TITLES } from "../src/lib/platforms";
import type { DumpFolder } from "../src/types/mango";
import { cleanup, click, render, rerender, useBackend } from "./support/render";

const empty: DumpFolder = {
  path: "",
  n64_roms: 0,
  snes_roms: 0,
  nes_roms: 0,
  gamecube: 0,
  wii: 0,
  wiiu: 0,
  wiiu_locked: 0,
  nup: 0,
  packages: 0,
  iso: 0,
  extracted: 0,
  keys: false,
};

/** One folder a console, as most players keep them. */
const everyConsole: DumpFolder[] = [
  { ...empty, path: "D:\\NES", nes_roms: 12 },
  { ...empty, path: "D:\\SNES", snes_roms: 3 },
  { ...empty, path: "D:\\N64", n64_roms: 20 },
  { ...empty, path: "D:\\GameCube", gamecube: 4 },
  { ...empty, path: "D:\\Wii", wii: 2 },
  { ...empty, path: "D:\\Wii U", wiiu: 1 },
  { ...empty, path: "D:\\Switch", nup: 1, packages: 6, keys: true },
];

const rows = () => [...document.querySelectorAll("[role=checkbox]")] as HTMLElement[];
const titles = () => rows().map((r) => r.querySelector("[title]")?.textContent);
const row = (title: string) => rows().find((r) => r.querySelector("[title]")?.textContent === title);
const on = (title: string) => row(title)?.getAttribute("aria-checked") === "true";
const main = () => [...document.querySelectorAll("footer button")].at(-1) as HTMLElement;
const DUMPS = 1;
const RECOMPS = 2;
const EMULATION = 3;

/** The guide on the dump folders, where `found` is all the disks hold; `go` shows another screen. */
async function dumpScreen(found: DumpFolder[], lang: "fr" | "en" = "fr") {
  const nothing = { path: "", game_count: 0, sample_games: [] };
  useBackend((cmd) =>
    cmd === "discover_dump_folders" ? found : cmd === "inspect_recomp_folder" ? nothing : []
  );
  const settled: SetupChoices[] = [];
  const at = (step: number) =>
    React.createElement(SetupGuide, {
      lang,
      config: { ...DEFAULT_CONFIG, default_install_dir: "D:\\Mango" },
      step,
      onStep: () => {},
      onBack: () => {},
      onToggleLang: () => {},
      onFinish: (choices: SetupChoices) => settled.push(choices),
      onToast: () => {},
    });
  await render(at(DUMPS));
  return { settled, go: (step: number) => rerender(at(step)) };
}

describe("the first launch", () => {
  after(cleanup);

  it("offers the emulation of every console whose games are found, all off", async () => {
    const { settled, go } = await dumpScreen(everyConsole);
    assert.equal(rows().length, everyConsole.length, "the folders have their screen to themselves");
    await go(RECOMPS);
    assert.equal(main().textContent, "Suivant");
    await go(EMULATION);
    assert.deepEqual(titles(), EMULATED_PLATFORMS.map((p) => PLATFORM_TITLES[p]));
    assert.ok(rows().every((r) => r.getAttribute("aria-checked") === "false"), "off until the player asks");
    // Young on the Switch 2 alone, and said so there
    const young = rows().filter((r) => r.textContent?.includes("Expérimental"));
    assert.deepEqual(young, [row("Nintendo Switch 2")]);

    await click(row("Nintendo GameCube")!);
    await click(row("Nintendo Entertainment System")!);
    await click(row("Nintendo Wii")!);
    await click(row("Nintendo Wii")!);
    assert.ok(on("Nintendo GameCube") && on("Nintendo Entertainment System") && !on("Nintendo Wii"));

    assert.equal(main().textContent, "Terminer");
    await click(main());
    assert.deepEqual(settled[0].emulated_consoles, ["GameCube", "NES"]);
    assert.deepEqual(settled[0].recomp_consoles, ["Switch 2", "Switch"], "no other console's recomps appear");
    assert.equal(settled[0].dump_dirs.length, everyConsole.length);
  });

  it("forgets a console once its folder is turned down", async () => {
    const { settled, go } = await dumpScreen(everyConsole, "en");
    await go(EMULATION);
    await click(row("Nintendo 64")!);
    await go(DUMPS);
    await click(row("D:\\N64")!);
    await go(EMULATION);
    assert.equal(row("Nintendo 64"), undefined);
    await click(main());
    assert.deepEqual(settled[0].emulated_consoles, []);
  });

  it("ends on the recomps where there is nothing to play", async () => {
    const { settled, go } = await dumpScreen([{ ...empty, path: "D:\\ISO", iso: 3, wiiu_locked: 2 }]);
    assert.deepEqual(titles(), ["D:\\ISO"]);
    await go(RECOMPS);
    assert.equal(main().textContent, "Terminer");
    await click(main());
    assert.deepEqual(settled[0].emulated_consoles, []);
  });
});
