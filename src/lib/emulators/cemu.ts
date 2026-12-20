// Cemu's settings (Wii U), as the emulators page and a game's sheet show them.

import type { EmuOptionChoice, EmuSettingGroup } from "./options";
import { GLOBAL_ON_OFF, SWITCH_AUDIO_MODES } from "./options";
import { LINUX } from "../system";

export const CEMU_FILTERS: EmuOptionChoice[] = [
  { value: "bilinear", raw: "Bilinear" },
  { value: "bicubic", raw: "Bicubic" },
  { value: "hermite", raw: "Hermite" },
  { value: "nearest", raw: "Nearest" },
];

export const CEMU_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
      { key: "fullscreen", labelKey: "emu.fullscreen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "graphics_api",
        labelKey: "emu.graphicsApi",
        kind: "pills",
        perGame: true,
        options: [
          { value: "vulkan", raw: "Vulkan" },
          { value: "opengl", raw: "OpenGL" },
        ],
      },
      {
        key: "vsync",
        labelKey: "gfx.vsync",
        kind: "select",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "off", labelKey: "gfx.off" },
          { value: "double", raw: "Double" },
          { value: "triple", raw: "Triple" },
          { value: "match", labelKey: "emu.optMatchDisplay" },
        ],
      },
      { key: "upscale_filter", labelKey: "emu.upscaleFilter", kind: "pills", options: CEMU_FILTERS, perGame: true },
      { key: "downscale_filter", labelKey: "emu.downscaleFilter", kind: "pills", options: CEMU_FILTERS },
      {
        key: "fullscreen_scaling",
        labelKey: "emu.fullscreenScaling",
        kind: "pills",
        options: [
          { value: "keep_aspect", labelKey: "emu.optKeepAspect" },
          { value: "stretch", labelKey: "emu.optStretch" },
        ],
      },
      {
        key: "fps_overlay",
        labelKey: "gfx.perfOverlay",
        kind: "select",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "off", labelKey: "gfx.off" },
          { value: "top_left", labelKey: "emu.optTopLeft" },
          { value: "top_right", labelKey: "emu.optTopRight" },
          { value: "bottom_left", labelKey: "emu.optBottomLeft" },
          { value: "bottom_right", labelKey: "emu.optBottomRight" },
        ],
      },
      {
        key: "dlss5",
        labelKey: "emu.dlss5",
        helpKey: "emu.dlss5Help",
        kind: "toggle",
        perGame: true,
        visibleWhen: (v) => !LINUX && v.graphics_api === "vulkan",
      },
    ],
  },
  {
    id: "performance",
    titleKey: "emu.groupPerf",
    fields: [
      { key: "async_compile", labelKey: "emu.asyncShaders", kind: "toggle", perGame: true },
      { key: "accurate_barriers", labelKey: "emu.vkBarriers", kind: "toggle", perGame: true },
      { key: "gx2_drawdone_sync", labelKey: "emu.gx2Drawdone", kind: "toggle", perGame: true },
    ],
  },
  {
    id: "system",
    titleKey: "emu.groupSystemAudio",
    fields: [
      {
        key: "audio_api",
        labelKey: "emu.audioEngine",
        kind: "pills",
        // Only Cubeb outside Windows
        visibleWhen: () => !LINUX,
        options: [
          { value: "directsound", raw: "DirectSound" },
          { value: "xaudio2", raw: "XAudio2" },
          { value: "cubeb", raw: "Cubeb" },
        ],
      },
      { key: "audio_channels", labelKey: "gfx.audioChannels", kind: "pills", options: SWITCH_AUDIO_MODES },
      { key: "volume", labelKey: "emu.volume", kind: "range", min: 0, max: 100, step: 5, unit: "%" },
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
          { value: "ja", raw: "日本語" },
          { value: "nl", raw: "Nederlands" },
          { value: "pt", raw: "Português" },
          { value: "ru", raw: "Русский" },
        ],
      },
    ],
  },
];
