//! Each emulator's settings as kept in config.json, and its state on the emulators page.

use super::*;

pub(super) fn default_global() -> String {
    "global".to_string()
}

pub(super) fn default_str(s: &str) -> String {
    s.to_string()
}

/// Complete settings for Lichii (Switch 2 emulator), mapped 1:1 to `qt-config.ini` & NX2 switches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LichiiSettings {
    /// "global" | "borderless" | "exclusive"
    pub fullscreen_mode: String,
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "0.5x" | "0.75x" | "1x" | "1.25x" | "1.5x" | "2x" | "3x" | "4x"
    pub resolution_setup: String,
    /// "global" | "16:9" | "4:3" | "21:9" | "16:10" | "stretch"
    pub aspect_ratio: String,
    /// "fsr3" | "fsr" | "scaleforce" | "bilinear" | "bicubic" | "lanczos" | "nearest" | "sgsr"
    pub scaling_filter: String,
    /// 0..=100 (UI sharpness percentage; converted to `200 - 2 * pct` for `fsr_sharpening_slider`)
    pub fsr_sharpness: u8,
    /// "none" | "fxaa" | "smaa"
    pub anti_aliasing: String,
    /// "global" | "off" | "mailbox" | "fifo" | "fifo_relaxed"
    pub vsync: String,
    /// 0 follows the global one, and above 240 there is none (EMU-11)
    pub fps_limit: u32,
    /// Switch 2 virtual display refresh rate: 30..=240
    pub nx2_frame_rate_limit: u16,
    /// "global" | "off" | "on" | "auto"
    pub hdr_mode: String,
    /// "hdr10" | "scrgb"
    pub hdr_swapchain: String,
    /// "global" | "fsr3" | "nvidia_dlss" | "amd_fsr4" | "game_dlss"
    pub upscaler: String,
    /// "global" | "auto" | "native" | "quality" | "balanced" | "performance" | "ultra_performance"
    pub nvidia_dlss_quality: String,
    /// "global" | "m" | "default" | "e" | "f" | "j" | "k" | "l"
    pub nvidia_dlss_preset: String,
    /// "global" | "off" | "on"
    pub frame_gen: String,
    /// "flyhigh" | "dlss_g" | "optical_flow" | "lsfg"
    pub frame_gen_type: String,
    /// 2..=4
    pub frame_gen_multiplier: u8,
    pub frame_gen_flyhigh_protect_hud: bool,
    pub frame_gen_flyhigh_precise_motion: bool,
    pub frame_gen_flyhigh_gpu_priority: bool,
    /// "global" | "off" | "on"
    pub perf_overlay: String,
    /// "low" | "high"
    pub gpu_accuracy: String,
    /// "default" | "unsafe" | "safe"
    pub dma_accuracy: String,
    /// "global" | "auto" | "default" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "gpu" | "cpu" | "cpu_async"
    pub accelerate_astc: String,
    /// "bc3" | "bc1" | "uncompressed"
    pub astc_recompression: String,
    /// "conservative" | "aggressive"
    pub vram_usage_mode: String,
    /// "gpu" | "cpu" | "off"
    pub nvdec_emulation: String,
    /// "auto" | "30" | "60" | "90" | "120"
    pub frame_pacing_mode: String,
    pub use_disk_shader_cache: bool,
    pub use_asynchronous_shaders: bool,
    pub async_presentation: bool,
    pub use_reactive_flushing: bool,
    pub render_thread: bool,
    /// "off" | "ask" | "always"
    pub precache_shaders: String,
    /// "bounded" | "wait" | "skip"
    pub native_async_draws: String,
    /// "auto" | "native" | "compute"
    pub mesh_shaders: String,
    /// "disabled" | "eds1" | "eds2" | "eds3"
    pub dyna_state: String,
    pub force_max_clock: bool,
    /// NX2 switches (env): "2" | "1" | "0"
    pub nx2_split: String,
    pub nx2_fence_batch: bool,
    /// "auto" | "0" | "1"
    pub nx2_frames_ahead: String,
    /// System / CPU / Audio / Controls
    pub docked_mode: bool,
    /// "global" | "en-US" | "fr" | "de" | "it" | "es" | "ja" | "en-GB" | "ko" | "zh"
    pub language: String,
    /// "usa" | "europe" | "japan" | "australia"
    pub region: String,
    /// "auto" | "accurate" | "unsafe" | "paranoid"
    pub cpu_accuracy: String,
    /// "normal" | "boost" | "overclock"
    pub cpu_clock: String,
    /// "normal" | "boost" | "overclock"
    pub gpu_clock: String,
    /// "4gb" | "6gb" | "8gb" | "10gb" | "12gb"
    pub memory_layout: String,
    pub use_speed_limit: bool,
    pub speed_limit: u16,
    /// "auto" | "cubeb" | "sdl3" | "null"
    pub audio_engine: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_mode: String,
    pub volume: u8,
    pub vibration_enabled: bool,
    pub motion_enabled: bool,
    /// Optional user-selected Lichii executable overriding Mango's managed build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for LichiiSettings {
    fn default() -> Self {
        Self {
            fullscreen_mode: default_global(),
            fullscreen: default_global(),
            resolution_setup: default_global(),
            aspect_ratio: default_global(),
            scaling_filter: default_str("fsr3"),
            fsr_sharpness: 88,
            anti_aliasing: default_str("fxaa"),
            vsync: default_global(),
            fps_limit: 0,
            nx2_frame_rate_limit: 60,
            hdr_mode: default_global(),
            hdr_swapchain: default_str("hdr10"),
            upscaler: default_global(),
            nvidia_dlss_quality: default_global(),
            nvidia_dlss_preset: default_global(),
            frame_gen: default_global(),
            frame_gen_type: default_str("flyhigh"),
            frame_gen_multiplier: 2,
            frame_gen_flyhigh_protect_hud: true,
            frame_gen_flyhigh_precise_motion: false,
            frame_gen_flyhigh_gpu_priority: false,
            perf_overlay: default_global(),
            gpu_accuracy: default_str("low"),
            dma_accuracy: default_str("default"),
            max_anisotropy: default_global(),
            accelerate_astc: default_str("gpu"),
            astc_recompression: default_str("bc3"),
            vram_usage_mode: default_str("conservative"),
            nvdec_emulation: default_str("gpu"),
            frame_pacing_mode: default_str("auto"),
            use_disk_shader_cache: true,
            use_asynchronous_shaders: true,
            async_presentation: true,
            use_reactive_flushing: true,
            render_thread: true,
            // A game's shaders translated before it starts, once: no freeze the first time a big place shows
            precache_shaders: default_str("always"),
            native_async_draws: default_str("bounded"),
            mesh_shaders: default_str("auto"),
            dyna_state: default_str("eds2"),
            force_max_clock: false,
            nx2_split: default_str("2"),
            nx2_fence_batch: true,
            nx2_frames_ahead: default_str("auto"),
            docked_mode: true,
            language: default_global(),
            region: default_str("europe"),
            cpu_accuracy: default_str("auto"),
            cpu_clock: default_str("normal"),
            gpu_clock: default_str("boost"),
            memory_layout: default_str("4gb"),
            use_speed_limit: true,
            speed_limit: 100,
            audio_engine: default_str("auto"),
            audio_mode: default_global(),
            volume: 100,
            vibration_enabled: true,
            motion_enabled: true,
            custom_exe: None,
            dlss5: false,
        }
    }
}

/// Complete settings for Eden (Switch 1 emulator), mapped 1:1 to Eden v0.2.1 `qt-config.ini`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EdenSettings {
    /// "vulkan" | "opengl"
    pub backend: String,
    /// "global" | "borderless" | "exclusive"
    pub fullscreen_mode: String,
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "0.5x" | "0.75x" | "1x" | "1.25x" | "1.5x" | "2x" | "3x" | "4x"
    pub resolution_setup: String,
    /// "global" | "16:9" | "4:3" | "21:9" | "16:10" | "stretch"
    pub aspect_ratio: String,
    /// "fsr" | "scaleforce" | "bilinear" | "bicubic" | "lanczos" | "nearest" | "area"
    pub scaling_filter: String,
    /// 0..=100 (UI sharpness percentage; converted to `200 - 2 * pct`)
    pub fsr_sharpness: u8,
    /// "none" | "fxaa" | "smaa"
    pub anti_aliasing: String,
    /// "global" | "off" | "mailbox" | "fifo" | "fifo_relaxed"
    pub vsync: String,
    /// "low" | "medium" | "high"
    pub gpu_accuracy: String,
    /// "default" | "unsafe" | "safe"
    pub dma_accuracy: String,
    /// "global" | "auto" | "default" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "gpu" | "cpu" | "cpu_async"
    pub accelerate_astc: String,
    /// "uncompressed" | "bc1" | "bc3"
    pub astc_recompression: String,
    /// "conservative" | "aggressive"
    pub vram_usage_mode: String,
    /// "gpu" | "cpu" | "off"
    pub nvdec_emulation: String,
    /// "auto" | "30" | "60" | "90" | "120"
    pub frame_pacing_mode: String,
    pub use_disk_shader_cache: bool,
    pub use_asynchronous_shaders: bool,
    pub async_presentation: bool,
    pub use_reactive_flushing: bool,
    /// "disabled" | "eds1" | "eds2" | "eds3"
    pub dyna_state: String,
    pub force_max_clock: bool,
    /// "normal" | "medium" | "high" (`[Renderer] fast_gpu_time`)
    pub gpu_overclock: String,
    /// System / CPU / Audio / Controls
    pub docked_mode: bool,
    /// "global" | "en-US" | "fr" | "de" | "it" | "es" | "ja" | "en-GB" | "ko" | "zh"
    pub language: String,
    /// "usa" | "europe" | "japan" | "australia"
    pub region: String,
    /// "auto" | "accurate" | "unsafe" | "paranoid"
    pub cpu_accuracy: String,
    /// "off" | "boost" | "fast" (`[Cpu] fast_cpu_time`)
    pub cpu_clock: String,
    /// "4gb" | "6gb" | "8gb" | "10gb" | "12gb"
    pub memory_layout: String,
    pub use_speed_limit: bool,
    pub speed_limit: u16,
    /// "auto" | "cubeb" | "sdl2" | "null"
    pub audio_engine: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_mode: String,
    pub volume: u8,
    pub vibration_enabled: bool,
    pub motion_enabled: bool,
    /// Optional user-selected Eden executable overriding Mango's managed build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for EdenSettings {
    fn default() -> Self {
        Self {
            backend: default_str("vulkan"),
            fullscreen_mode: default_global(),
            fullscreen: default_global(),
            resolution_setup: default_global(),
            aspect_ratio: default_global(),
            scaling_filter: default_str("fsr"),
            fsr_sharpness: 88,
            anti_aliasing: default_str("none"),
            vsync: default_global(),
            gpu_accuracy: default_str("medium"),
            dma_accuracy: default_str("default"),
            max_anisotropy: default_global(),
            accelerate_astc: default_str("gpu"),
            astc_recompression: default_str("uncompressed"),
            vram_usage_mode: default_str("conservative"),
            nvdec_emulation: default_str("gpu"),
            frame_pacing_mode: default_str("auto"),
            use_disk_shader_cache: true,
            use_asynchronous_shaders: false,
            async_presentation: false,
            use_reactive_flushing: true,
            dyna_state: default_str("eds2"),
            force_max_clock: false,
            gpu_overclock: default_str("medium"),
            docked_mode: true,
            language: default_global(),
            region: default_str("europe"),
            cpu_accuracy: default_str("auto"),
            cpu_clock: default_str("off"),
            memory_layout: default_str("4gb"),
            use_speed_limit: true,
            speed_limit: 100,
            audio_engine: default_str("auto"),
            audio_mode: default_global(),
            volume: 100,
            vibration_enabled: true,
            motion_enabled: true,
            custom_exe: None,
            dlss5: false,
        }
    }
}

/// Complete settings for Cemu 2.6 (Wii U emulator), mapped 1:1 to `portable/settings.xml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CemuSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "vulkan" | "opengl"
    pub graphics_api: String,
    /// "global" | "off" | "double" | "triple" | "match"
    pub vsync: String,
    /// "bilinear" | "bicubic" | "hermite" | "nearest"
    pub upscale_filter: String,
    /// "bilinear" | "bicubic" | "hermite" | "nearest"
    pub downscale_filter: String,
    /// "keep_aspect" | "stretch"
    pub fullscreen_scaling: String,
    pub async_compile: bool,
    pub accurate_barriers: bool,
    pub gx2_drawdone_sync: bool,
    /// "global" | "off" | "top_left" | "top_right" | "bottom_left" | "bottom_right"
    pub fps_overlay: String,
    /// "directsound" | "xaudio2" | "cubeb"
    pub audio_api: String,
    /// "global" | "mono" | "stereo" | "surround"
    pub audio_channels: String,
    pub volume: u8,
    /// "global" | "en" | "fr" | "de" | "it" | "es" | "ja" | "nl" | "pt" | "ru" | "zh" | "ko"
    pub console_language: String,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for CemuSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            graphics_api: default_str("vulkan"),
            vsync: default_global(),
            upscale_filter: default_str("bilinear"),
            downscale_filter: default_str("bilinear"),
            fullscreen_scaling: default_str("keep_aspect"),
            async_compile: true,
            accurate_barriers: true,
            gx2_drawdone_sync: true,
            fps_overlay: default_global(),
            audio_api: default_str("directsound"),
            audio_channels: default_global(),
            volume: 100,
            console_language: default_global(),
            dlss5: false,
        }
    }
}

/// Complete settings for Dolphin 2609b (GameCube emulator), mapped 1:1 to `Dolphin.ini`, `GFX.ini`, `Qt.ini`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DolphinSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "vulkan" | "d3d12" | "d3d11" | "opengl"
    pub backend: String,
    /// "global" | "auto" | "1x" | "2x" | "3x" | "4x" | "5x" | "6x"
    pub internal_resolution: String,
    /// "1x" | "2x" | "4x" | "8x"
    pub msaa: String,
    pub ssaa: bool,
    /// "global" | "1x" | "2x" | "4x" | "8x" | "16x"
    pub max_anisotropy: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    /// "global" | "auto" | "16:9" | "4:3" | "stretch"
    pub aspect_ratio: String,
    /// "global" | "on" | "off"
    pub widescreen_hack: String,
    /// "hybrid" | "sync" | "uber" | "skip"
    pub shader_compilation_mode: String,
    pub wait_for_shaders: bool,
    /// "global" | "on" | "off"
    pub show_fps: String,
    pub hires_textures: bool,
    pub force_true_color: bool,
    pub dual_core: bool,
    pub fast_disc_speed: bool,
    pub enable_cheats: bool,
    pub overclock_enable: bool,
    /// 50..=400 (%)
    pub overclock_percent: u16,
    pub audio_stretch: bool,
    pub volume: u8,
    /// "global" | "en" | "de" | "fr" | "es" | "it" | "nl"
    pub console_language: String,
    /// Wii controller layout: "classic" | "nunchuk" | "sideways"
    pub wiimote_profile: String,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for DolphinSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            backend: default_str("vulkan"),
            internal_resolution: default_global(),
            msaa: default_str("1x"),
            ssaa: false,
            max_anisotropy: default_global(),
            vsync: default_global(),
            aspect_ratio: default_global(),
            widescreen_hack: default_global(),
            shader_compilation_mode: default_str("hybrid"),
            wait_for_shaders: false,
            show_fps: default_global(),
            hires_textures: false,
            force_true_color: true,
            dual_core: true,
            fast_disc_speed: false,
            enable_cheats: false,
            overclock_enable: false,
            overclock_percent: 100,
            audio_stretch: false,
            volume: 100,
            console_language: default_global(),
            wiimote_profile: default_str("nunchuk"),
            dlss5: false,
        }
    }
}

/// Complete settings for gopher64 1.2.6 (N64 emulator), mapped 1:1 to `portable_data/config/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Gopher64Settings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "global" | "1x" | "2x" | "4x" | "8x"
    pub upscale: String,
    /// "global" | "on" | "off"
    pub widescreen: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    pub ssaa: bool,
    pub integer_scaling: bool,
    pub crt: bool,
    pub overclock: bool,
    pub disable_expansion_pak: bool,
    pub rewind: bool,
    /// 0..=30 (%)
    pub deadzone: u8,
    /// Enable community DLSS 5 (ReShade Add-on Vulkan layer + DFC + Feeder + LumeniteFX).
    #[serde(default)]
    pub dlss5: bool,
}

impl Default for Gopher64Settings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            upscale: default_global(),
            widescreen: default_global(),
            vsync: default_global(),
            ssaa: false,
            integer_scaling: false,
            crt: false,
            overclock: false,
            disable_expansion_pak: false,
            rewind: false,
            deadzone: 5,
            dlss5: false,
        }
    }
}

/// What ares calls a choice Mango up to 0.8.2 gave it under a name it does not have: there was no picture with `GDI`,
/// and no sound with `XAudio2` (EMU-01). Its own XAudio 2.9 plays on the first speakers of the list, not on those
/// Windows has chosen.
pub fn ares_name(name: &str) -> &str {
    match name {
        "GDI" => "OpenGL 3.2",
        "XAudio2" => "WASAPI",
        "Center" => "Integer",
        "Pixel" => "None",
        other => other,
    }
}

/// The same, among the settings a game has of its own.
pub fn ares_names(mut own: serde_json::Value) -> serde_json::Value {
    for setting in ["video_driver", "output", "aspect_correction", "audio_driver"] {
        if let Some(serde_json::Value::String(choice)) = own.get_mut(setting) {
            *choice = ares_name(choice).to_string();
        }
    }
    own
}

fn known_to_ares<'de, D: serde::Deserializer<'de>>(read: D) -> Result<String, D::Error> {
    String::deserialize(read).map(|name| ares_name(&name).to_string())
}

/// Complete settings for ares v148 (SNES and NES emulator), mapped 1:1 to `settings.bml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AresSettings {
    /// "global" | "on" | "off"
    pub fullscreen: String,
    /// "OpenGL 3.2" | "OpenGL 4.6" | "Direct3D 9.0"
    #[serde(deserialize_with = "known_to_ares")]
    pub video_driver: String,
    /// "global" | "on" | "off"
    pub vsync: String,
    /// "Scale" | "Integer" | "Stretch"
    #[serde(deserialize_with = "known_to_ares")]
    pub output: String,
    /// "Standard" (4:3) | "None" (its own pixels) | "Anamorphic" (16:9)
    #[serde(deserialize_with = "known_to_ares")]
    pub aspect_correction: String,
    pub color_emulation: bool,
    pub interframe_blending: bool,
    pub overscan: bool,
    pub color_bleed: bool,
    pub deep_black_boost: bool,
    pub pixel_accuracy: bool,
    /// 50..=100 (maps to 0.5..=1.0)
    pub luminance: u8,
    /// 0..=200 (maps to 0.0..=2.0)
    pub saturation: u8,
    /// 100..=200 (maps to 1.0..=2.0)
    pub gamma: u8,
    pub run_ahead: bool,
    pub rewind: bool,
    /// "WASAPI" | "DirectSound 7.0"
    #[serde(deserialize_with = "known_to_ares")]
    pub audio_driver: String,
    /// 0..=200 (maps to 0.0..=2.0)
    pub audio_volume: u8,
    /// 0..=100 (ms)
    pub audio_latency: u8,
    /// "NTSC-U" | "NTSC-J" | "PAL"
    pub region_prefer: String,
}

impl Default for AresSettings {
    fn default() -> Self {
        Self {
            fullscreen: default_global(),
            video_driver: default_str("OpenGL 3.2"),
            vsync: default_global(),
            output: default_str("Scale"),
            aspect_correction: default_str("Standard"),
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
            audio_driver: default_str("WASAPI"),
            audio_volume: 100,
            audio_latency: 0,
            region_prefer: default_str("NTSC-U"),
        }
    }
}

/// All per-emulator settings stored in `config.json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct EmulatorSettingsConfig {
    pub lichii: LichiiSettings,
    pub eden: EdenSettings,
    pub cemu: CemuSettings,
    pub dolphin: DolphinSettings,
    pub gopher64: Gopher64Settings,
    pub ares: AresSettings,
}

/// Live status of an emulator engine, shown in Settings -> Emulators.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmulatorStatus {
    pub console: String,
    pub engine_id: String,
    pub engine_name: String,
    pub version: String,
    pub installed: bool,
    pub has_keys: Option<bool>,
    pub has_firmware: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_exe: Option<String>,
    pub config_path: String,
}

