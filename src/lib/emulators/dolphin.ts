// Dolphin's settings (GameCube and Wii), as the emulators page and a game's sheet show them.

import type { EmuSettingGroup } from "./options";
import { GLOBAL_ON_OFF } from "./options";
import { LINUX } from "../system";

export const DOLPHIN_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
      { key: "fullscreen", labelKey: "emu.fullscreen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "backend",
        labelKey: "emu.graphicsApi",
        kind: "pills",
        perGame: true,
        options: [
          { value: "vulkan", raw: "Vulkan" },
          ...(LINUX
            ? []
            : [
                { value: "d3d12", raw: "D3D12" },
                { value: "d3d11", raw: "D3D11" },
              ]),
          { value: "opengl", raw: "OpenGL" },
        ],
      },
      {
        key: "internal_resolution",
        labelKey: "emu.resolutionScale",
        kind: "select",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "auto", labelKey: "gfx.auto" },
          { value: "1x", raw: "1× (480p)" },
          { value: "2x", raw: "2× (720p)" },
          { value: "3x", raw: "3× (1080p)" },
          { value: "4x", raw: "4× (1440p)" },
          { value: "5x", raw: "5× (1800p)" },
          { value: "6x", raw: "6× (4K)" },
        ],
      },
      {
        key: "msaa",
        labelKey: "emu.msaa",
        kind: "pills",
        perGame: true,
        options: [
          { value: "1x", labelKey: "gfx.off" },
          { value: "2x", raw: "2×" },
          { value: "4x", raw: "4×" },
          { value: "8x", raw: "8×" },
        ],
      },
      { key: "ssaa", labelKey: "emu.ssaa", kind: "toggle", perGame: true },
      {
        key: "max_anisotropy",
        labelKey: "gfx.aniso",
        kind: "select",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "1x", raw: "1×" },
          { value: "2x", raw: "2×" },
          { value: "4x", raw: "4×" },
          { value: "8x", raw: "8×" },
          { value: "16x", raw: "16×" },
        ],
      },
      { key: "vsync", labelKey: "gfx.vsync", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "aspect_ratio",
        labelKey: "gfx.aspectRatio",
        kind: "pills",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "auto", labelKey: "gfx.auto" },
          { value: "16:9", raw: "16:9" },
          { value: "4:3", raw: "4:3" },
          { value: "stretch", labelKey: "emu.optStretch" },
        ],
      },
      { key: "widescreen_hack", labelKey: "emu.widescreenHack", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      { key: "show_fps", labelKey: "gfx.perfOverlay", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "dlss5",
        labelKey: "emu.dlss5",
        helpKey: "emu.dlss5Help",
        kind: "toggle",
        perGame: true,
        visibleWhen: (v) => !LINUX && v.backend === "vulkan",
      },
    ],
  },
  {
    id: "performance",
    titleKey: "emu.groupPerf",
    fields: [
      {
        key: "shader_compilation_mode",
        labelKey: "emu.shaderMode",
        kind: "select",
        perGame: true,
        options: [
          { value: "hybrid", raw: "Hybrid Ubershaders" },
          { value: "uber", raw: "Exclusive Ubershaders" },
          { value: "sync", raw: "Synchronous" },
          { value: "skip", raw: "Skip Drawing" },
        ],
      },
      { key: "wait_for_shaders", labelKey: "emu.waitForShaders", kind: "toggle" },
      { key: "hires_textures", labelKey: "emu.hiresTextures", kind: "toggle" },
      { key: "force_true_color", labelKey: "emu.forceTrueColor", kind: "toggle" },
      { key: "dual_core", labelKey: "emu.dualCore", kind: "toggle", perGame: true },
      { key: "fast_disc_speed", labelKey: "emu.fastDiscSpeed", kind: "toggle" },
      { key: "enable_cheats", labelKey: "emu.enableCheats", kind: "toggle" },
      { key: "overclock_enable", labelKey: "emu.cpuOverclock", kind: "toggle", perGame: true },
      {
        key: "overclock_percent",
        labelKey: "emu.overclockPct",
        kind: "range",
        min: 50,
        max: 400,
        step: 25,
        unit: "%",
        visibleWhen: (v) => v.overclock_enable === true,
        perGame: true,
      },
    ],
  },
  {
    id: "system",
    titleKey: "emu.groupSystemAudio",
    fields: [
      { key: "volume", labelKey: "emu.volume", kind: "range", min: 0, max: 100, step: 5, unit: "%" },
      { key: "audio_stretch", labelKey: "emu.audioStretch", kind: "toggle" },
      {
        key: "console_language",
        labelKey: "gfx.gameLanguage",
        kind: "select",
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "fr", raw: "Français" },
          { value: "en", raw: "English" },
          { value: "de", raw: "Deutsch" },
          { value: "es", raw: "Español" },
          { value: "it", raw: "Italiano" },
          { value: "nl", raw: "Nederlands" },
        ],
      },
      {
        key: "wiimote_profile",
        labelKey: "emu.wiimoteProfile",
        kind: "pills",
        perGame: true,
        options: [
          { value: "nunchuk", labelKey: "emu.wiimoteNunchuk" },
          { value: "classic", labelKey: "emu.wiimoteClassic" },
          { value: "sideways", labelKey: "emu.wiimoteSideways" },
        ],
      },
    ],
  },
];
