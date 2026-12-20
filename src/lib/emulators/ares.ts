// ares's settings (SNES and NES), as the emulators page and a game's sheet show them. The values are the names ares
// has for its choices: it takes any other for none.

import type { EmuSettingGroup } from "./options";
import { GLOBAL_ON_OFF } from "./options";

export const ARES_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
      { key: "fullscreen", labelKey: "emu.fullscreen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "video_driver",
        labelKey: "emu.graphicsApi",
        kind: "pills",
        options: [
          { value: "OpenGL 3.2", raw: "OpenGL 3.2" },
          { value: "OpenGL 4.6", raw: "OpenGL 4.6" },
          { value: "Direct3D 9.0", raw: "Direct3D 9" },
        ],
      },
      { key: "vsync", labelKey: "gfx.vsync", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "output",
        labelKey: "emu.outputScaling",
        kind: "pills",
        perGame: true,
        options: [
          { value: "Scale", labelKey: "emu.optScale" },
          { value: "Integer", labelKey: "emu.integerScaling" },
          { value: "Stretch", labelKey: "emu.optStretch" },
        ],
      },
      {
        key: "aspect_correction",
        labelKey: "gfx.aspectRatio",
        kind: "pills",
        perGame: true,
        options: [
          { value: "Standard", raw: "Standard (4:3)" },
          { value: "None", raw: "Pixel (8:7)" },
          { value: "Anamorphic", raw: "16:9" },
        ],
      },
      { key: "color_emulation", labelKey: "emu.colorEmulation", kind: "toggle", perGame: true },
      { key: "interframe_blending", labelKey: "emu.interframeBlending", kind: "toggle", perGame: true },
      { key: "overscan", labelKey: "emu.overscan", kind: "toggle", perGame: true },
      { key: "color_bleed", labelKey: "emu.colorBleed", kind: "toggle" },
      { key: "deep_black_boost", labelKey: "emu.deepBlackBoost", kind: "toggle" },
      { key: "pixel_accuracy", labelKey: "emu.pixelAccuracy", kind: "toggle" },
      { key: "luminance", labelKey: "emu.luminance", kind: "range", min: 50, max: 100, step: 5, unit: "%" },
      { key: "saturation", labelKey: "emu.saturation", kind: "range", min: 0, max: 200, step: 5, unit: "%" },
      { key: "gamma", labelKey: "emu.gamma", kind: "range", min: 100, max: 200, step: 5, unit: "%" },
    ],
  },
  {
    id: "system",
    titleKey: "emu.groupSystemAudio",
    fields: [
      { key: "run_ahead", labelKey: "emu.runAhead", kind: "toggle", perGame: true },
      { key: "rewind", labelKey: "emu.rewind", kind: "toggle" },
      {
        key: "audio_driver",
        labelKey: "emu.audioEngine",
        kind: "pills",
        options: [
          { value: "WASAPI", raw: "WASAPI" },
          { value: "XAudio 2.9", raw: "XAudio2" },
          { value: "DirectSound 7.0", raw: "DirectSound" },
        ],
      },
      { key: "audio_volume", labelKey: "emu.volume", kind: "range", min: 0, max: 200, step: 5, unit: "%" },
      { key: "audio_latency", labelKey: "emu.audioLatency", kind: "range", min: 0, max: 100, step: 20, unit: " ms" },
      {
        key: "region_prefer",
        labelKey: "emu.region",
        kind: "pills",
        options: [
          { value: "NTSC-U", raw: "NTSC-U" },
          { value: "NTSC-J", raw: "NTSC-J" },
          { value: "PAL", raw: "PAL" },
        ],
      },
    ],
  },
];
