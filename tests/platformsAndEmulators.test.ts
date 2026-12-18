import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { dumpsOf, gamesOf } from "../src/lib/dumps";
import {
  DEFAULT_EMULATOR_SETTINGS,
  EMULATOR_SCHEMA,
  hasLichiiDlss5Conflict,
  isVulkanBackendForPlatform,
  mergeEmulatorSettings,
  PLATFORM_ACCENT,
  PLATFORM_TO_EMULATOR_KEY,
} from "../src/lib/emulators";
import { DEFAULT_GLOBAL_GRAPHICS } from "../src/lib/graphics";
import { en } from "../src/lib/i18n/en";
import { fr } from "../src/lib/i18n/fr";
import {
  cartridgeId,
  countByPlatform,
  EMULATION_ENGINES,
  isConsoleShown,
  isExperimental,
  PLATFORMS,
  PLATFORM_TITLES,
  shownPlatforms,
  withConsole,
} from "../src/lib/platforms";

describe("platforms, Wii support, and emulator schemas", () => {
  it("registers every supported console including Wii across all lookup tables", () => {
    assert.ok(PLATFORMS.includes("Wii"));
    assert.equal(isExperimental("Wii"), true);
    assert.equal(isExperimental("Switch 2"), false);
    // The NES, played by ares as the SNES is, is new: only the player turns it on
    assert.ok(PLATFORMS.includes("NES"));
    assert.equal(isExperimental("NES"), true);
    assert.equal(PLATFORM_TO_EMULATOR_KEY.NES, PLATFORM_TO_EMULATOR_KEY.SNES);

    for (const platform of PLATFORMS) {
      assert.ok(PLATFORM_TITLES[platform], `Missing title for ${platform}`);
      assert.ok(PLATFORM_ACCENT[platform], `Missing accent for ${platform}`);
      assert.ok(EMULATION_ENGINES[platform], `Missing engine for ${platform}`);
      const emuKey = PLATFORM_TO_EMULATOR_KEY[platform];
      assert.ok(emuKey, `Missing emulator key for ${platform}`);
      assert.ok(EMULATOR_SCHEMA[platform].length > 0, `Empty schema for ${platform}`);
    }
  });

  it("ensures every emulator schema label and option exists in both FR and EN", () => {
    for (const [platform, sections] of Object.entries(EMULATOR_SCHEMA)) {
      for (const section of sections) {
        assert.ok(section.titleKey in fr && section.titleKey in en, `${platform}: ${section.titleKey}`);
        for (const field of section.fields) {
          assert.ok(field.labelKey in fr && field.labelKey in en, `${platform}: ${field.labelKey}`);
          if (field.helpKey) {
            assert.ok(field.helpKey in fr && field.helpKey in en, `${platform}: ${field.helpKey}`);
          }
          if (field.zeroLabelKey) {
            assert.ok(
              field.zeroLabelKey in fr && field.zeroLabelKey in en,
              `${platform}: ${field.zeroLabelKey}`
            );
          }
          for (const opt of field.options ?? []) {
            if (opt.labelKey) {
              assert.ok(opt.labelKey in fr && opt.labelKey in en, `${platform}: ${opt.labelKey}`);
            } else {
              assert.ok(opt.raw && opt.raw.length > 0, `${platform}: option ${opt.value} needs labelKey or raw`);
            }
          }
        }
      }
    }
  });

  it("merges partial emulator settings safely with defaults", () => {
    const merged = mergeEmulatorSettings({
      dolphin: {
        ...DEFAULT_EMULATOR_SETTINGS.dolphin,
        wiimote_profile: "classic",
      },
    });
    assert.equal(merged.dolphin.wiimote_profile, "classic");
    assert.equal(merged.lichii.gpu_accuracy, DEFAULT_EMULATOR_SETTINGS.lichii.gpu_accuracy);
    assert.equal(merged.eden.backend, DEFAULT_EMULATOR_SETTINGS.eden.backend);
  });

  it("computes console visibility, counts, cartridge IDs, and Wii dump labels", () => {
    const cfg = { recomp_consoles: ["Switch", "Switch 2"], emulated_consoles: ["Wii", "N64"] };
    assert.deepEqual(shownPlatforms(cfg), ["Switch 2", "Switch", "Wii", "N64"]);
    assert.equal(isConsoleShown(cfg, { platform: "Wii", adapter: "emulated" }), true);
    assert.equal(isConsoleShown(cfg, { platform: "Wii", adapter: "recomp_manifest" }), false);
    assert.deepEqual(withConsole(["N64"], "Wii", true), ["Wii", "N64"]);
    assert.equal(cartridgeId("NSMP"), "SM");

    const counts = countByPlatform([
      { platform: "Wii" },
      { platform: "Wii" },
      { platform: "Switch 2" },
    ]);
    assert.equal(counts.all, 3);
    assert.equal(counts.Wii, 2);
    assert.equal(counts["Switch 2"], 1);

    const summary = dumpsOf("en", {
      path: "/dumps",
      n64_roms: 0,
      snes_roms: 0,
      gamecube: 1,
      wii: 3,
      wiiu: 0,
      wiiu_locked: 0,
      nup: 0,
      packages: 0,
      iso: 0,
      extracted: 0,
      keys: true,
    });
    assert.equal(summary, "1 GameCube game · 3 Wii games · prod.keys");

    // BLUE-CI-05 & RED-FE-08: gamesOf counts playable dumps for all 8 platforms, including
    // .nsp/.xci packages for Switch 2 (Lichii).
    const fullFolder = {
      path: "/dumps",
      n64_roms: 12,
      snes_roms: 8,
      nes_roms: 6,
      gamecube: 4,
      wii: 3,
      wiiu: 2,
      wiiu_locked: 1,
      nup: 1,
      packages: 5,
      iso: 0,
      extracted: 2,
      keys: true,
    };
    const expected: Record<string, number> = {
      N64: 12,
      SNES: 8,
      NES: 6,
      GameCube: 4,
      Wii: 3,
      "Wii U": 2,
      Switch: 7,
      "Switch 2": 8,
    };
    for (const platform of PLATFORMS) {
      assert.equal(gamesOf(fullFolder, platform), expected[platform], `gamesOf mismatch for ${platform}`);
    }
    assert.equal(dumpsOf("en", { ...fullFolder, n64_roms: 0, snes_roms: 0, gamecube: 0, wii: 0, wiiu: 0, wiiu_locked: 0, nup: 0, packages: 0, extracted: 0, keys: false }), "6 NES ROMs");
  });

  it("exposes the single DLSS 5 toggle strictly on Vulkan emulators and hides it on non-Vulkan backends", () => {
    const findDlss5 = (platform: (typeof PLATFORMS)[number]) =>
      EMULATOR_SCHEMA[platform]
        .flatMap((g) => g.fields)
        .find((f) => f.key === "dlss5");

    for (const platform of ["Switch 2", "Switch", "Wii U", "Wii", "GameCube", "N64"] as const) {
      const field = findDlss5(platform);
      assert.ok(field, `Expected dlss5 toggle on ${platform}`);
      assert.equal(field.kind, "toggle");
      assert.equal(field.perGame, true);
    }
    // SNES (ares) is OpenGL / D3D9 only: must never expose Vulkan DLSS 5
    assert.equal(findDlss5("SNES"), undefined);

    // Backend guards hide DLSS 5 when switched away from Vulkan
    const edenField = findDlss5("Switch")!;
    assert.equal(edenField.visibleWhen?.({ backend: "vulkan" }), true);
    assert.equal(edenField.visibleWhen?.({ backend: "opengl" }), false);

    const cemuField = findDlss5("Wii U")!;
    assert.equal(cemuField.visibleWhen?.({ graphics_api: "vulkan" }), true);
    assert.equal(cemuField.visibleWhen?.({ graphics_api: "opengl" }), false);

    const dolphinField = findDlss5("GameCube")!;
    assert.equal(dolphinField.visibleWhen?.({ backend: "vulkan" }), true);
    assert.equal(dolphinField.visibleWhen?.({ backend: "d3d12" }), false);
    assert.equal(dolphinField.visibleWhen?.({ backend: "opengl" }), false);

    assert.equal(isVulkanBackendForPlatform("Switch 2", {}), true);
    assert.equal(isVulkanBackendForPlatform("SNES", {}), false);
    assert.equal(isVulkanBackendForPlatform("Wii U", { graphics_api: "opengl" }), false);
    assert.equal(isVulkanBackendForPlatform("Switch", { backend: "opengl" }), false);
    assert.equal(isVulkanBackendForPlatform("GameCube", { backend: "d3d12" }), false);

    assert.equal(
      hasLichiiDlss5Conflict({ upscaler: "fsr3", frame_gen: "off" }, DEFAULT_GLOBAL_GRAPHICS),
      false
    );
    assert.equal(
      hasLichiiDlss5Conflict({ upscaler: "nvidia_dlss", frame_gen: "off" }, DEFAULT_GLOBAL_GRAPHICS),
      true
    );
    assert.equal(
      hasLichiiDlss5Conflict(
        { upscaler: "global", frame_gen: "off" },
        { ...DEFAULT_GLOBAL_GRAPHICS, upscaler: "dlss" },
        true
      ),
      true
    );
    assert.equal(
      hasLichiiDlss5Conflict(
        { upscaler: "global", frame_gen: "off" },
        { ...DEFAULT_GLOBAL_GRAPHICS, upscaler: "dlss" },
        false
      ),
      false
    );
    assert.equal(
      hasLichiiDlss5Conflict(
        { upscaler: "fsr3", frame_gen: "global", frame_gen_type: "dlss_g" },
        { ...DEFAULT_GLOBAL_GRAPHICS, frame_gen: "2x" },
        true
      ),
      true
    );
    assert.equal(
      hasLichiiDlss5Conflict(
        { upscaler: "fsr3", frame_gen: "on", frame_gen_type: "flyhigh" },
        DEFAULT_GLOBAL_GRAPHICS,
        true
      ),
      false
    );
  });
});
