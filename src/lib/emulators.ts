import type {
  AresSettings,
  CemuSettings,
  DolphinSettings,
  EdenSettings,
  EmulatorSettingsConfig,
  GlobalGraphicsConfig,
  Gopher64Settings,
  LichiiSettings,
} from "../types/mango";
import type { TranslationKey } from "./i18n";
import type { Platform } from "./platforms";
import { LINUX } from "./system";

export type EmulatorKey = keyof EmulatorSettingsConfig;

export const PLATFORM_TO_EMULATOR_KEY: Record<Platform, EmulatorKey> = {
  "Switch 2": "lichii",
  Switch: "eden",
  "Wii U": "cemu",
  Wii: "dolphin",
  GameCube: "dolphin",
  N64: "gopher64",
  SNES: "ares",
};

export const PLATFORM_ACCENT: Record<Platform, string> = {
  "Switch 2": "#FF5733",
  Switch: "#E60012",
  "Wii U": "#0099C6",
  Wii: "#00A9E0",
  GameCube: "#5650A8",
  N64: "#E4000F",
  SNES: "#7C3AED",
};

export const DEFAULT_LICHII_SETTINGS: LichiiSettings = {
  fullscreen_mode: "global",
  fullscreen: "global",
  resolution_setup: "global",
  aspect_ratio: "global",
  scaling_filter: "fsr3",
  fsr_sharpness: 88,
  anti_aliasing: "fxaa",
  vsync: "global",
  fps_limit: 0,
  nx2_frame_rate_limit: 60,
  hdr_mode: "global",
  hdr_swapchain: "hdr10",
  upscaler: "global",
  nvidia_dlss_quality: "global",
  nvidia_dlss_preset: "global",
  frame_gen: "global",
  frame_gen_type: "flyhigh",
  frame_gen_multiplier: 2,
  frame_gen_flyhigh_protect_hud: true,
  frame_gen_flyhigh_precise_motion: false,
  frame_gen_flyhigh_gpu_priority: false,
  perf_overlay: "global",
  gpu_accuracy: "low",
  dma_accuracy: "default",
  max_anisotropy: "global",
  accelerate_astc: "gpu",
  astc_recompression: "bc3",
  vram_usage_mode: "conservative",
  nvdec_emulation: "gpu",
  frame_pacing_mode: "auto",
  use_disk_shader_cache: true,
  use_asynchronous_shaders: true,
  async_presentation: true,
  use_reactive_flushing: true,
  render_thread: true,
  precache_shaders: "off",
  native_async_draws: "bounded",
  mesh_shaders: "auto",
  dyna_state: "eds2",
  force_max_clock: false,
  nx2_split: "2",
  nx2_fence_batch: true,
  nx2_frames_ahead: "auto",
  docked_mode: true,
  language: "global",
  region: "europe",
  cpu_accuracy: "auto",
  cpu_clock: "normal",
  gpu_clock: "boost",
  memory_layout: "4gb",
  use_speed_limit: true,
  speed_limit: 100,
  audio_engine: "auto",
  audio_mode: "global",
  volume: 100,
  vibration_enabled: true,
  motion_enabled: true,
  dlss5: false,
};

export const DEFAULT_EDEN_SETTINGS: EdenSettings = {
  backend: "vulkan",
  fullscreen_mode: "global",
  fullscreen: "global",
  resolution_setup: "global",
  aspect_ratio: "global",
  scaling_filter: "fsr",
  fsr_sharpness: 88,
  anti_aliasing: "none",
  vsync: "global",
  gpu_accuracy: "medium",
  dma_accuracy: "default",
  max_anisotropy: "global",
  accelerate_astc: "gpu",
  astc_recompression: "uncompressed",
  vram_usage_mode: "conservative",
  nvdec_emulation: "gpu",
  frame_pacing_mode: "auto",
  use_disk_shader_cache: true,
  use_asynchronous_shaders: false,
  async_presentation: false,
  use_reactive_flushing: true,
  dyna_state: "eds2",
  force_max_clock: false,
  gpu_overclock: "medium",
  docked_mode: true,
  language: "global",
  region: "europe",
  cpu_accuracy: "auto",
  cpu_clock: "off",
  memory_layout: "4gb",
  use_speed_limit: true,
  speed_limit: 100,
  audio_engine: "auto",
  audio_mode: "global",
  volume: 100,
  vibration_enabled: true,
  motion_enabled: true,
  dlss5: false,
};

export const DEFAULT_CEMU_SETTINGS: CemuSettings = {
  fullscreen: "global",
  graphics_api: "vulkan",
  vsync: "global",
  upscale_filter: "bilinear",
  downscale_filter: "bilinear",
  fullscreen_scaling: "keep_aspect",
  async_compile: true,
  accurate_barriers: true,
  gx2_drawdone_sync: true,
  fps_overlay: "global",
  audio_api: "directsound",
  audio_channels: "global",
  volume: 100,
  console_language: "global",
  wiimote_profile: "nunchuk",
  dlss5: false,
};

export const DEFAULT_DOLPHIN_SETTINGS: DolphinSettings = {
  fullscreen: "global",
  backend: "vulkan",
  internal_resolution: "global",
  msaa: "1x",
  ssaa: false,
  max_anisotropy: "global",
  vsync: "global",
  aspect_ratio: "global",
  widescreen_hack: "global",
  shader_compilation_mode: "hybrid",
  wait_for_shaders: false,
  show_fps: "global",
  hires_textures: false,
  force_true_color: true,
  dual_core: true,
  fast_disc_speed: false,
  enable_cheats: false,
  overclock_enable: false,
  overclock_percent: 100,
  audio_stretch: false,
  volume: 100,
  console_language: "global",
  wiimote_profile: "nunchuk",
  dlss5: false,
};

export const DEFAULT_GOPHER64_SETTINGS: Gopher64Settings = {
  fullscreen: "global",
  upscale: "global",
  widescreen: "global",
  vsync: "global",
  ssaa: false,
  integer_scaling: false,
  crt: false,
  overclock: false,
  disable_expansion_pak: false,
  rewind: false,
  deadzone: 5,
  dlss5: false,
};

export const DEFAULT_ARES_SETTINGS: AresSettings = {
  fullscreen: "global",
  video_driver: "OpenGL 3.2",
  vsync: "global",
  output: "Scale",
  aspect_correction: "Standard",
  color_emulation: true,
  interframe_blending: true,
  overscan: true,
  color_bleed: false,
  deep_black_boost: false,
  pixel_accuracy: false,
  luminance: 100,
  saturation: 100,
  gamma: 100,
  run_ahead: false,
  rewind: false,
  audio_driver: "WASAPI",
  audio_volume: 100,
  audio_latency: 0,
  region_prefer: "NTSC-U",
};

export const DEFAULT_EMULATOR_SETTINGS: EmulatorSettingsConfig = {
  lichii: { ...DEFAULT_LICHII_SETTINGS },
  eden: { ...DEFAULT_EDEN_SETTINGS },
  cemu: { ...DEFAULT_CEMU_SETTINGS },
  dolphin: { ...DEFAULT_DOLPHIN_SETTINGS },
  gopher64: { ...DEFAULT_GOPHER64_SETTINGS },
  ares: { ...DEFAULT_ARES_SETTINGS },
};

export function mergeEmulatorSettings(
  raw?: Partial<EmulatorSettingsConfig> | null
): EmulatorSettingsConfig {
  return {
    lichii: { ...DEFAULT_LICHII_SETTINGS, ...(raw?.lichii ?? {}) },
    eden: { ...DEFAULT_EDEN_SETTINGS, ...(raw?.eden ?? {}) },
    cemu: { ...DEFAULT_CEMU_SETTINGS, ...(raw?.cemu ?? {}) },
    dolphin: { ...DEFAULT_DOLPHIN_SETTINGS, ...(raw?.dolphin ?? {}) },
    gopher64: { ...DEFAULT_GOPHER64_SETTINGS, ...(raw?.gopher64 ?? {}) },
    ares: { ...DEFAULT_ARES_SETTINGS, ...(raw?.ares ?? {}) },
  };
}

export interface EmuOptionChoice {
  value: string;
  labelKey?: TranslationKey;
  raw?: string;
}

export interface EmuSettingField {
  key: string;
  labelKey: TranslationKey;
  helpKey?: TranslationKey;
  kind: "pills" | "select" | "toggle" | "range";
  options?: EmuOptionChoice[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  zeroLabelKey?: TranslationKey;
  perGame?: boolean;
  visibleWhen?: (values: Record<string, unknown>) => boolean;
}

export interface EmuSettingGroup {
  id: string;
  titleKey: TranslationKey;
  fields: EmuSettingField[];
}

const GLOBAL_ON_OFF: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "on", labelKey: "gfx.on" },
  { value: "off", labelKey: "gfx.off" },
];

const SWITCH_RESOLUTIONS: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "0.5x", raw: "0.5× (360p/540p)" },
  { value: "0.75x", raw: "0.75× (540p/810p)" },
  { value: "1x", raw: "1× (720p/1080p)" },
  { value: "1.25x", raw: "1.25×" },
  { value: "1.5x", raw: "1.5× (1080p/1620p)" },
  { value: "2x", raw: "2× (1440p/2160p)" },
  { value: "3x", raw: "3× (2160p/3240p)" },
  { value: "4x", raw: "4× (2880p/4320p)" },
];

const SWITCH_ASPECT: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "16:9", raw: "16:9" },
  { value: "16:10", raw: "16:10" },
  { value: "21:9", raw: "21:9" },
  { value: "4:3", raw: "4:3" },
  { value: "stretch", labelKey: "emu.optStretch" },
];

const SWITCH_VSYNC: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "off", labelKey: "gfx.off" },
  { value: "mailbox", raw: "Mailbox" },
  { value: "fifo", raw: "FIFO" },
  { value: "fifo_relaxed", raw: "FIFO Relaxed" },
];

const SWITCH_ANISO: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "auto", labelKey: "gfx.auto" },
  { value: "default", labelKey: "emu.optDefault" },
  { value: "2x", raw: "2×" },
  { value: "4x", raw: "4×" },
  { value: "8x", raw: "8×" },
  { value: "16x", raw: "16×" },
];

const SWITCH_LANGUAGES: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "fr", raw: "Français" },
  { value: "en-US", raw: "English (US)" },
  { value: "en-GB", raw: "English (UK)" },
  { value: "de", raw: "Deutsch" },
  { value: "es", raw: "Español" },
  { value: "it", raw: "Italiano" },
  { value: "ja", raw: "日本語" },
  { value: "ko", raw: "한국어" },
  { value: "zh", raw: "中文" },
];

const SWITCH_REGIONS: EmuOptionChoice[] = [
  { value: "europe", raw: "Europe" },
  { value: "usa", raw: "USA" },
  { value: "japan", raw: "Japan" },
  { value: "australia", raw: "Australia" },
];

const SWITCH_AUDIO_MODES: EmuOptionChoice[] = [
  { value: "global", labelKey: "emu.optGlobal" },
  { value: "mono", raw: "Mono" },
  { value: "stereo", labelKey: "emu.optStereo" },
  { value: "surround", raw: "Surround" },
];

const SWITCH_MEMORY: EmuOptionChoice[] = [
  { value: "4gb", raw: "4 GB" },
  { value: "6gb", raw: "6 GB" },
  { value: "8gb", raw: "8 GB" },
  { value: "10gb", raw: "10 GB" },
  { value: "12gb", raw: "12 GB" },
];

const SWITCH_FRAME_PACING: EmuOptionChoice[] = [
  { value: "auto", labelKey: "gfx.auto" },
  { value: "30", raw: "30 FPS" },
  { value: "60", raw: "60 FPS" },
  { value: "90", raw: "90 FPS" },
  { value: "120", raw: "120 FPS" },
];

const SWITCH_DYNA: EmuOptionChoice[] = [
  { value: "disabled", labelKey: "gfx.off" },
  { value: "eds1", raw: "EDS1" },
  { value: "eds2", raw: "EDS2" },
  { value: "eds3", raw: "EDS3" },
];

const LICHII_GROUPS: EmuSettingGroup[] = [
  {
    id: "video",
    titleKey: "emu.groupVideo",
    fields: [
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
          { value: "fsr3", raw: "AMD FSR 3" },
          { value: "fsr", raw: "AMD FSR 1" },
          { value: "scaleforce", raw: "ScaleForce" },
          { value: "sgsr", raw: "SGSR" },
          { value: "bilinear", raw: "Bilinear" },
          { value: "bicubic", raw: "Bicubic" },
          { value: "lanczos", raw: "Lanczos" },
          { value: "nearest", raw: "Nearest" },
        ],
      },
      { key: "fsr_sharpness", labelKey: "emu.fsrSharpness", kind: "range", min: 0, max: 100, step: 5, unit: "%" },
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
        key: "fps_limit",
        labelKey: "gfx.fpsLimit",
        kind: "range",
        min: 0,
        max: 240,
        step: 10,
        unit: " FPS",
        zeroLabelKey: "gfx.auto",
        perGame: true,
      },
      {
        key: "nx2_frame_rate_limit",
        labelKey: "emu.nx2Refresh",
        kind: "range",
        min: 30,
        max: 240,
        step: 15,
        unit: " Hz",
        perGame: true,
      },
      { key: "perf_overlay", labelKey: "gfx.perfOverlay", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
    ],
  },
  {
    id: "upscaling",
    titleKey: "emu.groupUpscaling",
    fields: [
      {
        key: "upscaler",
        labelKey: "gfx.upscaler",
        kind: "select",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "fsr3", raw: "FSR 3.1 (défaut)" },
          { value: "nvidia_dlss", raw: "NVIDIA DLSS" },
          { value: "amd_fsr4", raw: "AMD FSR 4" },
          { value: "game_dlss", labelKey: "emu.optGameDlss" },
        ],
      },
      {
        key: "nvidia_dlss_quality",
        labelKey: "gfx.upscalerQuality",
        kind: "select",
        perGame: true,
        visibleWhen: (v) => v.upscaler === "nvidia_dlss" || v.upscaler === "global",
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "auto", labelKey: "gfx.auto" },
          { value: "native", raw: "DLAA" },
          { value: "quality", labelKey: "gfx.quality" },
          { value: "balanced", labelKey: "gfx.balanced" },
          { value: "performance", labelKey: "gfx.performance" },
          { value: "ultra_performance", labelKey: "gfx.ultraPerf" },
        ],
      },
      {
        key: "nvidia_dlss_preset",
        labelKey: "gfx.dlssPreset",
        kind: "select",
        visibleWhen: (v) => v.upscaler === "nvidia_dlss" || v.upscaler === "global",
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "m", raw: "M" },
          { value: "default", labelKey: "emu.optDefault" },
          { value: "k", raw: "K" },
          { value: "j", raw: "J" },
          { value: "l", raw: "L" },
          { value: "e", raw: "E" },
          { value: "f", raw: "F" },
        ],
      },
      {
        key: "hdr_mode",
        labelKey: "gfx.hdr",
        kind: "pills",
        perGame: true,
        options: [
          { value: "global", labelKey: "emu.optGlobal" },
          { value: "off", labelKey: "gfx.off" },
          { value: "on", labelKey: "gfx.on" },
          { value: "auto", labelKey: "gfx.auto" },
        ],
      },
      {
        key: "hdr_swapchain",
        labelKey: "emu.hdrSwapchain",
        kind: "pills",
        visibleWhen: (v) => v.hdr_mode !== "off",
        options: [
          { value: "hdr10", raw: "HDR10" },
          { value: "scrgb", raw: "scRGB" },
        ],
      },
      { key: "frame_gen", labelKey: "gfx.frameGen", kind: "pills", options: GLOBAL_ON_OFF, perGame: true },
      {
        key: "frame_gen_type",
        labelKey: "emu.frameGenType",
        kind: "select",
        visibleWhen: (v) => v.frame_gen !== "off",
        perGame: true,
        options: [
          { value: "flyhigh", raw: "FlyHigh" },
          { value: "dlss_g", raw: "NVIDIA DLSS-G" },
          { value: "optical_flow", raw: "Optical Flow" },
          { value: "lsfg", raw: "Lossless Scaling" },
        ],
      },
      {
        key: "frame_gen_multiplier",
        labelKey: "emu.frameGenMult",
        kind: "range",
        min: 2,
        max: 4,
        step: 1,
        unit: "×",
        visibleWhen: (v) => v.frame_gen !== "off",
      },
      {
        key: "frame_gen_flyhigh_protect_hud",
        labelKey: "emu.flyhighHud",
        kind: "toggle",
        visibleWhen: (v) => v.frame_gen !== "off" && v.frame_gen_type === "flyhigh",
      },
      {
        key: "frame_gen_flyhigh_precise_motion",
        labelKey: "emu.flyhighMotion",
        kind: "toggle",
        visibleWhen: (v) => v.frame_gen !== "off" && v.frame_gen_type === "flyhigh",
      },
      {
        key: "frame_gen_flyhigh_gpu_priority",
        labelKey: "emu.flyhighPriority",
        kind: "toggle",
        visibleWhen: (v) => v.frame_gen !== "off" && v.frame_gen_type === "flyhigh",
      },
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
    id: "performance",
    titleKey: "emu.groupPerf",
    fields: [
      {
        key: "gpu_accuracy",
        labelKey: "emu.gpuAccuracy",
        kind: "pills",
        perGame: true,
        options: [
          { value: "low", labelKey: "emu.optNormal" },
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
          { value: "bc3", raw: "BC3" },
          { value: "bc1", raw: "BC1" },
          { value: "uncompressed", labelKey: "emu.optUncompressed" },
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
        key: "mesh_shaders",
        labelKey: "emu.meshShaders",
        kind: "pills",
        options: [
          { value: "auto", labelKey: "gfx.auto" },
          { value: "native", labelKey: "emu.optNative" },
          { value: "compute", raw: "Compute" },
        ],
      },
      {
        key: "native_async_draws",
        labelKey: "emu.nativeAsyncDraws",
        kind: "pills",
        options: [
          { value: "bounded", labelKey: "emu.optBounded" },
          { value: "wait", labelKey: "emu.optWait" },
          { value: "skip", labelKey: "emu.optSkip" },
        ],
      },
      {
        key: "precache_shaders",
        labelKey: "emu.precacheShaders",
        kind: "pills",
        options: [
          { value: "off", labelKey: "gfx.off" },
          { value: "ask", labelKey: "emu.optAsk" },
          { value: "always", labelKey: "emu.optAlways" },
        ],
      },
      { key: "render_thread", labelKey: "emu.renderThread", kind: "toggle", perGame: true },
      { key: "use_disk_shader_cache", labelKey: "emu.diskShaderCache", kind: "toggle" },
      { key: "use_asynchronous_shaders", labelKey: "emu.asyncShaders", kind: "toggle" },
      { key: "async_presentation", labelKey: "emu.asyncPresentation", kind: "toggle" },
      { key: "use_reactive_flushing", labelKey: "emu.reactiveFlushing", kind: "toggle" },
      { key: "force_max_clock", labelKey: "emu.forceMaxClock", kind: "toggle" },
      {
        key: "nx2_split",
        labelKey: "emu.nx2Split",
        kind: "pills",
        perGame: true,
        options: [
          { value: "2", raw: "Split + Threads" },
          { value: "1", raw: "Split" },
          { value: "0", labelKey: "gfx.off" },
        ],
      },
      { key: "nx2_fence_batch", labelKey: "emu.nx2FenceBatch", kind: "toggle" },
      {
        key: "nx2_frames_ahead",
        labelKey: "emu.nx2FramesAhead",
        kind: "pills",
        options: [
          { value: "auto", labelKey: "gfx.auto" },
          { value: "0", raw: "0" },
          { value: "1", raw: "1" },
        ],
      },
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
          { value: "normal", labelKey: "emu.optNormal" },
          { value: "boost", raw: "Boost" },
          { value: "overclock", raw: "Overclock" },
        ],
      },
      {
        key: "gpu_clock",
        labelKey: "emu.gpuClock",
        kind: "pills",
        options: [
          { value: "normal", labelKey: "emu.optNormal" },
          { value: "boost", raw: "Boost" },
          { value: "overclock", raw: "Overclock" },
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
          { value: "sdl3", raw: "SDL3" },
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

const EDEN_GROUPS: EmuSettingGroup[] = [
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
      { key: "fsr_sharpness", labelKey: "emu.fsrSharpness", kind: "range", min: 0, max: 100, step: 5, unit: "%" },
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

const CEMU_FILTERS: EmuOptionChoice[] = [
  { value: "bilinear", raw: "Bilinear" },
  { value: "bicubic", raw: "Bicubic" },
  { value: "hermite", raw: "Hermite" },
  { value: "nearest", raw: "Nearest" },
];

const CEMU_GROUPS: EmuSettingGroup[] = [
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

const DOLPHIN_GROUPS: EmuSettingGroup[] = [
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
          { value: "d3d12", raw: "D3D12" },
          { value: "d3d11", raw: "D3D11" },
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

const GOPHER64_GROUPS: EmuSettingGroup[] = [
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

const ARES_GROUPS: EmuSettingGroup[] = [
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
          { value: "Direct3D 9.0", raw: "Direct3D 9" },
          { value: "GDI", raw: "GDI" },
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
          { value: "Center", labelKey: "emu.optCenter" },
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
          { value: "Pixel", raw: "Pixel (8:7)" },
          { value: "None", labelKey: "gfx.off" },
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
          { value: "XAudio2", raw: "XAudio2" },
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

export const EMULATOR_SCHEMA: Record<Platform, EmuSettingGroup[]> = {
  "Switch 2": LICHII_GROUPS,
  Switch: EDEN_GROUPS,
  "Wii U": CEMU_GROUPS,
  Wii: DOLPHIN_GROUPS,
  GameCube: DOLPHIN_GROUPS,
  N64: GOPHER64_GROUPS,
  SNES: ARES_GROUPS,
};

/** True when `platform` is currently configured to render with Vulkan (required by DLSS 5). */
export function isVulkanBackendForPlatform(
  platform: Platform,
  values: Record<string, unknown>
): boolean {
  if (platform === "Switch 2" || platform === "N64") return true;
  if (platform === "SNES") return false;
  if (platform === "Wii U") return (values.graphics_api ?? "vulkan") === "vulkan";
  return (values.backend ?? "vulkan") === "vulkan";
}

/**
 * Mirrors Rust `lichii::resolve_upscaler_flags` + `resolve_frame_gen` to detect whether Lichii's
 * native NVIDIA NGX pipeline (DLSS SR / Game DLSS / DLSS-G) is active alongside community DLSS 5.
 */
export function hasLichiiDlss5Conflict(
  values: Record<string, unknown>,
  globalGraphics?: GlobalGraphicsConfig | null,
  useGlobalGraphics = true
): boolean {
  const upscaler = String(values.upscaler ?? "global");
  const globalUpscaler = useGlobalGraphics ? (globalGraphics?.upscaler ?? "game") : "game";
  const nativeDlssOn =
    upscaler === "nvidia_dlss" ||
    upscaler === "game_dlss" ||
    (upscaler === "global" && globalUpscaler === "dlss");

  const frameGen = String(values.frame_gen ?? "global");
  const frameGenType = String(values.frame_gen_type ?? "flyhigh");
  const globalFg = useGlobalGraphics ? (globalGraphics?.frame_gen ?? "game") : "game";
  const fgOn =
    frameGen === "on" ||
    (frameGen === "global" &&
      (globalFg === "auto" || globalFg === "2x" || globalFg === "3x" || globalFg === "4x"));
  const nativeDlssGOn = fgOn && frameGenType === "dlss_g";

  return nativeDlssOn || nativeDlssGOn;
}
