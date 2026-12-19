import "./support/dom";
import assert from "node:assert/strict";
import { after, describe, it } from "node:test";
import React from "react";
import { Dlss5VaultCard } from "../src/components/graphics/Dlss5VaultCard";
import { dlss5Lines, dlss5StateLine, shortGpu, withDlss5 } from "../src/lib/dlss5";
import { DEFAULT_EMULATOR_SETTINGS } from "../src/lib/emulators";
import type { Dlss5Status, EmulatorSettingsConfig } from "../src/types/mango";
import { cleanup, click, render, settle, useBackend } from "./support/render";

const part = (present: boolean, version?: string, nvidia_signed?: boolean) => ({
  present,
  version,
  nvidia_signed,
  file_count: present ? 1 : 0,
});

/** The vault of the player's own files, on their RTX 4090: ready. */
const ready: Dlss5Status = {
  supported: true,
  ready: true,
  has_vault_files: true,
  vault_dir: "C:/Mango/dlss5",
  reshade: part(true, "6.8.0.2155"),
  dfc: { ...part(true, "7.0.1"), file_count: 41 },
  feeder: part(false),
  shaders: part(false),
  ngx_dlss: part(true, "310.8.0.0", true),
  ngx_dlssnr: part(true, "310.8.0.0", false),
  ngx_dlssd: part(false),
  ngx_dlssg: part(true, "310.8.0.0", true),
  missing_components: [],
  gpu: "NVIDIA GeForce RTX 4090",
  gpu_rtx50: false,
  dlssnr_fits: true,
  dlssnr_known: true,
  feeder_needed: false,
  dfc_altered: [],
  dfc_missing: [],
  addons: [
    { id: "renodx-dlss5", kind: "neural", bits: 64, enabled: false },
    { id: "dlss5-feed", kind: "feeder", bits: 64, enabled: false },
  ],
};

const nothing = () => {};

const switchNamed = (label: string) => {
  const found = [...document.querySelectorAll('[role="switch"]')].find((b) => b.textContent?.includes(label));
  if (!found) throw new Error(`no switch « ${label} »`);
  return found;
};

describe("the DLSS 5 card", () => {
  after(cleanup);

  it("says the pack in one line and four, as the player's own files give it", () => {
    assert.equal(dlss5StateLine("fr", ready), "Prêt");
    const lines = dlss5Lines("fr", ready).map((l) => `${l.label}: ${l.value}`);
    assert.deepEqual(lines, [
      "ReShade: 6.8.0",
      "Deep Fried Chicken: 7.0.1 (41/41)",
      "DLSS 5: 310.8.0, modifié, pour la RTX 4090",
      "DLSS: 310.8.0",
    ]);
    assert.equal(shortGpu("NVIDIA GeForce RTX 3080 Laptop GPU"), "RTX 3080 Laptop GPU");

    const empty: Dlss5Status = {
      ...ready,
      ready: false,
      reshade: part(false),
      ngx_dlssnr: part(false),
      missing_components: ["reshade", "ngx_dlssnr"],
    };
    assert.equal(dlss5StateLine("fr", empty), "Il manque : ReShade Add-on, DLL DLSS 5");
    assert.equal(dlss5StateLine("en", { ...empty, missing_components: ["gpu", "reshade"] }), "Needs an NVIDIA RTX graphics card");

    // NVIDIA's own on an RTX 40: said on its line, with what to do
    const nvidiaOnly: Dlss5Status = {
      ...ready,
      ready: false,
      ngx_dlssnr: part(true, "310.8.0.0", true),
      dlssnr_fits: false,
      missing_components: ["ngx_dlssnr_modified"],
      dfc_altered: ["DeepFriedChicken/LUTs/identity_33.cube"],
    };
    const [, dfc, dlss5] = dlss5Lines("fr", nvidiaOnly);
    assert.equal(dlss5.value, "310.8.0, NVIDIA : RTX 50 seulement");
    assert.equal(dlss5.ok, false);
    assert.ok(dlss5.note?.includes("version modifiée"));
    assert.equal(dfc.note, "1 fichier modifié : identity_33.cube");
    assert.equal(dlss5StateLine("fr", nvidiaOnly), "Il manque : DLL DLSS 5 modifiée");
  });

  it("says which files are gone, and nothing of cards nobody named", () => {
    // D-7: one Mango 0.8.1 kept three files of, and one the antivirus cut short
    const partial: Dlss5Status = {
      ...ready,
      ready: false,
      dfc: { ...part(true, "7.0.1"), file_count: 3 },
      dfc_missing: ["deep-fried-chicken-present-support.dll"],
      missing_components: ["dfc_partial"],
    };
    const line = (status: Dlss5Status, key: string) => dlss5Lines("fr", status).find((l) => l.key === key);
    assert.equal(dlss5StateLine("fr", partial), "Il manque : le reste de Deep Fried Chicken (à importer de nouveau)");
    assert.deepEqual([line(partial, "dfc")?.ok, line(partial, "dfc")?.note], [false, "1 fichier manquant : deep-fried-chicken-present-support.dll"]);
    const cut: Dlss5Status = { ...partial, dfc: part(false), dfc_missing: ["a/one.dll", "two.cfg", "three.dll"], missing_components: ["dfc"] };
    assert.deepEqual([line(cut, "dfc")?.value, line(cut, "dfc")?.note], ["Manquant", "3 fichiers manquants"]);
    assert.ok(dlss5StateLine("fr", { ...ready, ready: false, missing_components: ["feeder_off"] }).includes("éteint dans les add-ons"));

    // D-14: Windows did not answer: NVIDIA's own DLL is not said to need an RTX 50; nor is it on a Radeon
    const signed = part(true, "310.8.0.0", true);
    for (const cards of [{ gpu_known: false, dlssnr_fits: true }, { gpu_known: true, dlssnr_fits: false, missing_components: ["gpu"] }]) {
      const nr = line({ ...ready, gpu: null, ngx_dlssnr: signed, ...cards }, "dlss5");
      assert.deepEqual([nr?.value, nr?.note], ["310.8.0, NVIDIA", undefined]);
    }
  });

  it("switches DLSS 5 for an emulator as its own page does, on Vulkan", () => {
    const opengl: EmulatorSettingsConfig = {
      ...DEFAULT_EMULATOR_SETTINGS,
      eden: { ...DEFAULT_EMULATOR_SETTINGS.eden, backend: "opengl" },
    };
    const { next, toVulkan } = withDlss5(opengl, "eden", true);
    assert.equal(toVulkan, true);
    assert.equal(next.eden.dlss5, true);
    assert.equal(next.eden.backend, "vulkan");
    const off = withDlss5(next, "eden", false);
    assert.equal(off.toVulkan, false);
    assert.equal(off.next.eden.dlss5, false);
    assert.equal(off.next.eden.backend, "vulkan", "the renderer stays");
    assert.equal(withDlss5(DEFAULT_EMULATOR_SETTINGS, "lichii", true).toVulkan, false);
  });

  it("saves an emulator's switch, says Vulkan once, and switches an add-on in the vault", async () => {
    const asked: { id: unknown; enabled: unknown }[] = [];
    useBackend((cmd, args) => {
      if (cmd === "set_dlss5_addon") {
        asked.push({ id: args.id, enabled: args.enabled });
        return { ...ready, addons: ready.addons?.map((a) => (a.id === args.id ? { ...a, enabled: Boolean(args.enabled) } : a)) };
      }
      throw new Error(`unexpected command ${cmd}`);
    });
    let settings: EmulatorSettingsConfig = {
      ...DEFAULT_EMULATOR_SETTINGS,
      eden: { ...DEFAULT_EMULATOR_SETTINGS.eden, backend: "opengl" },
      lichii: { ...DEFAULT_EMULATOR_SETTINGS.lichii, dlss5: true },
    };
    const said: string[] = [];
    let status = ready;
    const card = () =>
      React.createElement(Dlss5VaultCard, {
        lang: "fr",
        status,
        busyAction: null,
        emulatorSettings: settings,
        emulatedConsoles: ["Switch", "Switch 2"],
        onSaveEmulatorSettings: async (next: EmulatorSettingsConfig) => {
          settings = next;
          return true;
        },
        onStatus: (next: Dlss5Status) => {
          status = next;
        },
        onImportFile: nothing,
        onImportFolder: nothing,
        onClear: nothing,
        onToast: (msg: string) => said.push(msg),
      });
    await render(card());

    // Only the consoles shown: Eden and Lichii, not Dolphin nor Cemu
    const names = [...document.querySelectorAll('[role="switch"]')].map((b) => b.textContent ?? "");
    assert.ok(names.some((n) => n.startsWith("Eden")) && names.some((n) => n.startsWith("Lichii")));
    assert.ok(!names.some((n) => n.startsWith("Dolphin") || n.startsWith("Cemu")));
    assert.ok(switchNamed("Lichii").textContent?.includes("génération d'images est coupée"));

    await click(switchNamed("Eden"));
    await settle();
    assert.equal(settings.eden.dlss5, true);
    assert.equal(settings.eden.backend, "vulkan");
    assert.deepEqual(said, ["Eden passe en Vulkan pour le DLSS 5."]);

    // The add-ons, folded with their number, each with DFC 7's note
    const folded = [...document.querySelectorAll("button")].find((b) => b.textContent?.includes("Autres add-ons (2)"));
    assert.ok(folded);
    await click(folded);
    assert.ok(switchNamed("renodx-dlss5").textContent?.includes("Deep Fried Chicken 7 travaille seul"));
    await click(switchNamed("renodx-dlss5"));
    await settle();
    assert.deepEqual(asked, [{ id: "renodx-dlss5", enabled: true }]);
    assert.equal(status.addons?.find((a) => a.id === "renodx-dlss5")?.enabled, true);
  });

  it("keeps the keyboard's place, says what was not saved, and what an import left out", async () => {
    let answer: (saved: boolean) => void = nothing;
    const said: string[] = [];
    const opengl = { ...DEFAULT_EMULATOR_SETTINGS, eden: { ...DEFAULT_EMULATOR_SETTINGS.eden, backend: "opengl" as const } };
    const saves: unknown[] = [];
    await render(
      React.createElement(Dlss5VaultCard, {
        lang: "fr",
        status: ready,
        busyAction: null,
        emulatorSettings: opengl,
        emulatedConsoles: ["Switch"],
        onSaveEmulatorSettings: (next: EmulatorSettingsConfig) => {
          saves.push(next);
          return new Promise<boolean>((resolve) => (answer = resolve));
        },
        notes: ["Pack.zip est illisible"],
        onImportFile: nothing,
        onImportFolder: nothing,
        onClear: nothing,
        onToast: (msg: string) => said.push(msg),
      })
    );
    assert.equal(document.querySelector("[data-dlss5-notes]")?.textContent, "Pack.zip est illisible");
    const eden = switchNamed("Eden") as HTMLButtonElement;
    eden.focus();
    await click(eden);
    await settle();
    // I-17: off while it saves, but still where the focus is, and deaf to a second press
    assert.equal(eden.getAttribute("aria-disabled"), "true");
    assert.ok(!eden.disabled && document.activeElement === eden);
    await click(eden);
    assert.equal(saves.length, 1);
    // I-11: refused: the player was told why, never that Eden goes to Vulkan
    answer(false);
    await settle();
    assert.deepEqual(said, []);
    assert.notEqual(eden.getAttribute("aria-disabled"), "true");
  });

  it("sets how strongly DLSS 5 changes the picture, and says what the strong one costs", async () => {
    const asked: unknown[] = [];
    useBackend((cmd, args) => {
      if (cmd !== "set_dlss5_level") throw new Error(`unexpected command ${cmd}`);
      asked.push(args.level);
      if (args.level === "light") throw "GAME_RUNNING";
      return { ...ready, level: args.level };
    });
    const said: string[] = [];
    let status: Dlss5Status = { ...ready, level: "custom" };
    const card = () =>
      React.createElement(Dlss5VaultCard, {
        lang: "fr",
        status,
        busyAction: null,
        onStatus: (next: Dlss5Status) => {
          status = next;
        },
        onImportFile: nothing,
        onImportFolder: nothing,
        onClear: nothing,
        onToast: (msg: string) => said.push(msg),
      });
    const group = () => document.querySelector('[role="group"][aria-label="Intensité"]');
    const choices = () => [...(group()?.querySelectorAll("button") ?? [])];
    const chosen = () => choices().filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.textContent);
    await render(card());
    assert.deepEqual(choices().map((b) => b.textContent), ["Légère", "Normale", "Forte"]);
    assert.deepEqual(chosen(), [], "set in game: none of the three");
    assert.ok(document.body.textContent?.includes("Réglée en jeu."));

    await click(choices()[2]);
    await settle();
    await render(card());
    assert.deepEqual([asked, chosen()], [["strong"], ["Forte"]]);
    assert.ok(document.body.textContent?.includes("Deux passes"));

    // A game runs: said, and nothing changes
    await click(choices()[0]);
    await settle();
    await render(card());
    assert.equal(said.length, 1);
    assert.deepEqual(chosen(), ["Forte"]);

    // Nothing to set before Deep Fried Chicken is there
    status = { ...ready, level: null };
    await render(card());
    assert.equal(group(), null);
  });
});
