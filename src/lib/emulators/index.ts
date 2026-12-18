import type {
  AresSettings,
  CemuSettings,
  DolphinSettings,
  EdenSettings,
  EmulatorSettingsConfig,
  GlobalGraphicsConfig,
  Gopher64Settings,
  LichiiSettings,
} from "../../types/mango";
import type { Platform } from "../platforms";
import type { EmuSettingGroup } from "./options";
import { LICHII_GROUPS } from "./lichii";
import { EDEN_GROUPS } from "./eden";
import { CEMU_GROUPS } from "./cemu";
import { DOLPHIN_GROUPS } from "./dolphin";
import { GOPHER64_GROUPS } from "./gopher64";
import { ARES_GROUPS } from "./ares";

export type { EmuOptionChoice, EmuSettingField, EmuSettingGroup } from "./options";

export type EmulatorKey = keyof EmulatorSettingsConfig;

export const PLATFORM_TO_EMULATOR_KEY: Record<Platform, EmulatorKey> = {
  "Switch 2": "lichii",
  Switch: "eden",
  "Wii U": "cemu",
  Wii: "dolphin",
  GameCube: "dolphin",
  N64: "gopher64",
  SNES: "ares",
  NES: "ares",
};

export const PLATFORM_ACCENT: Record<Platform, string> = {
  "Switch 2": "#FF5733",
  Switch: "#E60012",
  "Wii U": "#0099C6",
  Wii: "#00A9E0",
  GameCube: "#5650A8",
  N64: "#E4000F",
  SNES: "#7C3AED",
  NES: "#D7202F",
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
  precache_shaders: "always",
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

export const EMULATOR_SCHEMA: Record<Platform, EmuSettingGroup[]> = {
  "Switch 2": LICHII_GROUPS,
  Switch: EDEN_GROUPS,
  "Wii U": CEMU_GROUPS,
  Wii: DOLPHIN_GROUPS,
  GameCube: DOLPHIN_GROUPS,
  N64: GOPHER64_GROUPS,
  SNES: ARES_GROUPS,
  NES: ARES_GROUPS,
};

/** True when `platform` is currently configured to render with Vulkan (required by DLSS 5). */
export function isVulkanBackendForPlatform(
  platform: Platform,
  values: Record<string, unknown>
): boolean {
  if (platform === "Switch 2" || platform === "N64") return true;
  if (platform === "SNES" || platform === "NES") return false;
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
