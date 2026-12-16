// gopher64's settings (N64), as the emulators page and a game's sheet show them.

import type { EmuSettingGroup } from "./options";
import { GLOBAL_ON_OFF } from "./options";
import { LINUX } from "../system";

export const GOPHER64_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
      { key: "fullscreen", labelKey: "emu.fullscreen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "upscale",
        labelKey: "emu.resolutionScale",
        kind: "pills",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "1x", raw: "1×" },
          { value: "2x", raw: "2×" },
          { value: "4x", raw: "4×" },
          { value: "8x", raw: "8×" },
        ],
      },
      { key: "widescreen", labelKey: "emu.widescreenHack", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      { key: "vsync", labelKey: "gfx.vsync", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      { key: "ssaa", labelKey: "emu.ssaa", kind: "toggle", perGame: true },
      { key: "integer_scaling", labelKey: "emu.integerScaling", kind: "toggle", perGame: true },
      { key: "crt", labelKey: "emu.crtFilter", kind: "toggle", perGame: true },
      {
        key: "dlss5",
        labelKey: "emu.dlss5",
        helpKey: "emu.dlss5Help",
        kind: "toggle",
        perGame: true,
        visibleWhen: () => !LINUX,
      },
    ],
  },
  {
    id: "system",
    titleKey: "emu.groupPerf",
    fields: [
      { key: "overclock", labelKey: "emu.cpuOverclock", kind: "toggle", perGame: true },
      { key: "disable_expansion_pak", labelKey: "emu.disableExpansionPak", kind: "toggle", perGame: true },
      { key: "rewind", labelKey: "emu.rewind", kind: "toggle" },
      { key: "deadzone", labelKey: "emu.deadzone", kind: "range", min: 0, max: 30, step: 1, unit: "%" },
    ],
  },
];
