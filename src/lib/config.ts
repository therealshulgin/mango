import type { MangoConfig } from "../types/mango";
import { DEFAULT_EMULATOR_SETTINGS } from "./emulators";
import { STARTING_GLOBAL_GRAPHICS } from "./graphics";

/** Mango settings before config.json is read, and the values of the fields it lacks. */
export const DEFAULT_CONFIG: MangoConfig = {
  scan_dirs: [],
  default_install_dir: "",
  theme: "dark",
  sounds_enabled: true,
  controller_layout: "auto",
  controller_glyphs: "auto",
  steamgriddb_api_key: "",
  minimize_on_launch: false,
  view_mode: "carousel",
  library_sort: "default",
  language: "fr",
  global_graphics: { ...STARTING_GLOBAL_GRAPHICS },
  emulator_settings: { ...DEFAULT_EMULATOR_SETTINGS },
  catalog_url: "",
  show_unprepared: true,
  direct_play: true,
  dump_dirs: [],
  recomp_consoles: ["Switch", "Switch 2"],
  emulated_consoles: [],
  mango_auto_update: true,
  collections: [],
  save_sync_dir: null,
  save_sync_auto: false,
  custom_graphics_presets: [],
  offline_mode: false,
  // Only config.json can tell a first launch
  setup_done: true,
};

/** The settings as Mango answers them, completed with the fields an older config.json lacks. */
export function completeConfig(cfg: MangoConfig): MangoConfig {
  return {
    ...DEFAULT_CONFIG,
    ...cfg,
    global_graphics: {
      ...STARTING_GLOBAL_GRAPHICS,
      ...(cfg.global_graphics || {}),
    },
    catalog_url: cfg.catalog_url || "",
    show_unprepared: cfg.show_unprepared ?? true,
  };
}
