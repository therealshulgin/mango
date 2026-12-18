import type { TranslationKey } from "./i18n";
import type { GlobalGraphicsConfig } from "../types/mango";

export const DEFAULT_GLOBAL_GRAPHICS: GlobalGraphicsConfig = {
  display_mode: "game",
  resolution: "game",
  aspect_ratio: "game",
  fps_limit: "game",
  vsync: "game",
  upscaler: "game",
  upscaler_quality: "game",
  dlss_preset: "game",
  frame_gen: "game",
  hdr: "game",
  low_latency: "game",
  perf_overlay: "game",
  aniso: "game",
  game_language: "game",
  button_prompts: "game",
  audio_channels: "game",
};

// What a new player starts with: every game on the whole screen, without exclusive mode; the rest left to each
// game. Leaving everything to the games (gfx.resetAll) still goes back to DEFAULT_GLOBAL_GRAPHICS.
export const STARTING_GLOBAL_GRAPHICS: GlobalGraphicsConfig = {
  ...DEFAULT_GLOBAL_GRAPHICS,
  display_mode: "borderless",
};

export interface GraphicsPreset {
  id: string;
  labelKey: TranslationKey;
  accent: string;
  patch: Partial<GlobalGraphicsConfig>;
}

export const GRAPHICS_PRESETS: GraphicsPreset[] = [
  {
    id: "game",
    labelKey: "gfx.presetGame",
    accent: "#94A3B8",
    patch: {},
  },
  {
    id: "4k_dlss",
    labelKey: "gfx.preset4k",
    accent: "#FF6B4A",
    patch: {
      display_mode: "borderless",
      resolution: "2160p",
      fps_limit: "60",
      vsync: "fast",
      upscaler: "dlss",
      upscaler_quality: "quality",
      dlss_preset: "k",
      low_latency: "on",
      aniso: "16",
    },
  },
  {
    id: "1440_120",
    labelKey: "gfx.preset1440",
    accent: "#38BDF8",
    patch: {
      display_mode: "borderless",
      resolution: "1440p",
      fps_limit: "120",
      vsync: "fast",
      upscaler: "dlss",
      upscaler_quality: "balanced",
      dlss_preset: "k",
      frame_gen: "2x",
      low_latency: "on",
      aniso: "16",
    },
  },
  {
    id: "handheld_40",
    labelKey: "gfx.presetHandheld",
    accent: "#2DD4BF",
    patch: {
      display_mode: "fullscreen",
      resolution: "720p",
      aspect_ratio: "16:10",
      fps_limit: "40",
      vsync: "on",
      upscaler: "fsr3",
      upscaler_quality: "quality",
    },
  },
];

export function countActiveGraphicsOverrides(
  gfx: GlobalGraphicsConfig | undefined
): number {
  if (!gfx) return 0;
  return Object.values(gfx).filter((v) => v && v !== "game").length;
}
