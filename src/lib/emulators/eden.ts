// Eden's settings (Switch), as the emulators page and a game's sheet show them.

import type { EmuSettingGroup } from "./options";
import {
  GLOBAL_ON_OFF,
  SWITCH_RESOLUTIONS,
  SWITCH_ASPECT,
  SWITCH_VSYNC,
  SWITCH_ANISO,
  SWITCH_LANGUAGES,
  SWITCH_REGIONS,
  SWITCH_AUDIO_MODES,
  SWITCH_MEMORY,
  SWITCH_FRAME_PACING,
  SWITCH_DYNA,
} from "./options";
import { LINUX } from "../system";

export const EDEN_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
      {
        key: "backend",
        labelKey: "emu.graphicsApi",
        kind: "pills",
        perGame: true,
        options: [
          { value: "vulkan", raw: "Vulkan" },
          { value: "opengl", raw: "OpenGL" },
        ],
      },
      { key: "fullscreen", labelKey: "emu.fullscreen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "fullscreen_mode",
        labelKey: "emu.fullscreenMode",
        kind: "pills",
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "borderless", labelKey: "gfx.borderless" },
          { value: "exclusive", labelKey: "gfx.fullscreen" },
        ],
      },
      { key: "resolution_setup", labelKey: "emu.resolutionScale", kind: "select", options: SWITCH_RESOLUTIONS, perGame: true },
      { key: "aspect_ratio", labelKey: "gfx.aspectRatio", kind: "select", options: SWITCH_ASPECT, perGame: true },
      {
        key: "scaling_filter",
        labelKey: "emu.scalingFilter",
        kind: "select",
        perGame: true,
        options: [
          { value: "fsr", raw: "AMD FSR 1" },
          { value: "scaleforce", raw: "ScaleForce" },
          { value: "bilinear", raw: "Bilinear" },
          { value: "bicubic", raw: "Bicubic" },
          { value: "lanczos", raw: "Lanczos" },
          { value: "nearest", raw: "Nearest" },
          { value: "area", raw: "Area" },
        ],
      },
      { key: "fsr_sharpness", labelKey: "emu.fsrSharpness", kind: "range", min: 0, max: 100, step: 4, unit: "%" },
      {
        key: "anti_aliasing",
        labelKey: "emu.antiAliasing",
        kind: "pills",
        perGame: true,
        options: [
          { value: "none", labelKey: "gfx.off" },
          { value: "fxaa", raw: "FXAA" },
          { value: "smaa", raw: "SMAA" },
        ],
      },
      { key: "vsync", labelKey: "gfx.vsync", kind: "select", options: SWITCH_VSYNC, perGame: true },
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
        key: "gpu_accuracy",
        labelKey: "emu.gpuAccuracy",
        kind: "pills",
        perGame: true,
        options: [
          { value: "low", labelKey: "emu.optLow" },
          { value: "medium", labelKey: "emu.optNormal" },
          { value: "high", labelKey: "emu.optHigh" },
        ],
      },
      {
        key: "dma_accuracy",
        labelKey: "emu.dmaAccuracy",
        kind: "pills",
        options: [
          { value: "default", labelKey: "emu.optDefault" },
          { value: "unsafe", labelKey: "emu.optUnsafe" },
          { value: "safe", labelKey: "emu.optSafe" },
        ],
      },
      { key: "max_anisotropy", labelKey: "gfx.aniso", kind: "select", options: SWITCH_ANISO, perGame: true },
      {
        key: "accelerate_astc",
        labelKey: "emu.astcDecode",
        kind: "pills",
        options: [
          { value: "gpu", raw: "GPU" },
          { value: "cpu", raw: "CPU" },
          { value: "cpu_async", raw: "CPU Async" },
        ],
      },
      {
        key: "astc_recompression",
        labelKey: "emu.astcRecomp",
        kind: "pills",
        options: [
          { value: "uncompressed", labelKey: "emu.optUncompressed" },
          { value: "bc1", raw: "BC1" },
          { value: "bc3", raw: "BC3" },
        ],
      },
      {
        key: "vram_usage_mode",
        labelKey: "emu.vramMode",
        kind: "pills",
        options: [
          { value: "conservative", labelKey: "emu.optConservative" },
          { value: "aggressive", labelKey: "emu.optAggressive" },
        ],
      },
      {
        key: "nvdec_emulation",
        labelKey: "emu.nvdec",
        kind: "pills",
        options: [
          { value: "gpu", raw: "GPU" },
          { value: "cpu", raw: "CPU" },
          { value: "off", labelKey: "gfx.off" },
        ],
      },
      { key: "frame_pacing_mode", labelKey: "emu.framePacing", kind: "select", options: SWITCH_FRAME_PACING },
      { key: "dyna_state", labelKey: "emu.dynaState", kind: "pills", options: SWITCH_DYNA },
      {
        key: "gpu_overclock",
        labelKey: "emu.gpuClock",
        kind: "pills",
        options: [
          { value: "normal", labelKey: "emu.optNormal" },
          { value: "medium", labelKey: "emu.optMedium" },
          { value: "high", labelKey: "emu.optHigh" },
        ],
      },
      { key: "use_disk_shader_cache", labelKey: "emu.diskShaderCache", kind: "toggle" },
      { key: "use_asynchronous_shaders", labelKey: "emu.asyncShaders", kind: "toggle", perGame: true },
      { key: "async_presentation", labelKey: "emu.asyncPresentation", kind: "toggle" },
      { key: "use_reactive_flushing", labelKey: "emu.reactiveFlushing", kind: "toggle" },
      { key: "force_max_clock", labelKey: "emu.forceMaxClock", kind: "toggle" },
    ],
  },
  {
    id: "system",
    titleKey: "emu.groupSystemAudio",
    fields: [
      { key: "docked_mode", labelKey: "emu.dockedMode", kind: "toggle", perGame: true },
      { key: "language", labelKey: "gfx.gameLanguage", kind: "select", options: SWITCH_LANGUAGES },
      { key: "region", labelKey: "emu.region", kind: "pills", options: SWITCH_REGIONS },
      {
        key: "cpu_accuracy",
        labelKey: "emu.cpuAccuracy",
        kind: "pills",
        options: [
          { value: "auto", labelKey: "gfx.auto" },
          { value: "accurate", labelKey: "emu.optAccurate" },
          { value: "unsafe", labelKey: "emu.optUnsafe" },
          { value: "paranoid", raw: "Paranoid" },
        ],
      },
      {
        key: "cpu_clock",
        labelKey: "emu.cpuClock",
        kind: "pills",
        options: [
          { value: "off", labelKey: "gfx.off" },
          { value: "boost", raw: "Boost" },
          { value: "fast", labelKey: "emu.optFast" },
        ],
      },
      { key: "memory_layout", labelKey: "emu.memoryLayout", kind: "select", options: SWITCH_MEMORY },
      { key: "use_speed_limit", labelKey: "emu.speedLimitToggle", kind: "toggle" },
      {
        key: "speed_limit",
        labelKey: "emu.speedLimitPct",
        kind: "range",
        min: 25,
        max: 400,
        step: 25,
        unit: "%",
        visibleWhen: (v) => v.use_speed_limit === true,
      },
      {
        key: "audio_engine",
        labelKey: "emu.audioEngine",
        kind: "pills",
        options: [
          { value: "auto", labelKey: "gfx.auto" },
          { value: "cubeb", raw: "Cubeb" },
          { value: "sdl2", raw: "SDL2" },
          { value: "null", raw: "Null" },
        ],
      },
      { key: "audio_mode", labelKey: "gfx.audioChannels", kind: "pills", options: SWITCH_AUDIO_MODES },
      { key: "volume", labelKey: "emu.volume", kind: "range", min: 0, max: 200, step: 5, unit: "%" },
      { key: "vibration_enabled", labelKey: "emu.vibration", kind: "toggle" },
      { key: "motion_enabled", labelKey: "emu.motion", kind: "toggle" },
    ],
  },
];
