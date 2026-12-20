//! Lichii (`build-715`), the Switch 2 engine (GPL-3.0-or-later): portable `user/` layout,
//! `qt-config.ini` + per-game `custom/<TITLEID>.ini` generation, NX2 environment switches, and
//! direct launch command line.

#![cfg_attr(not(windows), allow(dead_code))]

use super::controllers::Controller;
use super::sdl::Pad;
use super::switch_ini::{
    self, anisotropy_index, aspect_ratio_index, astc_decode_index, astc_recompression_index,
    audio_mode_index, bool_str, cpu_accuracy_index, dma_accuracy_index, dyna_state_index,
    frame_pacing_index, fsr_sharpness_to_raw, fullscreen_mode_index, language_index,
    memory_layout_index, nvdec_index, region_index, resolution_setup_index, vram_usage_index,
    vsync_mode_index, wants_fullscreen, QtIni,
};
use crate::models::{GlobalGraphicsConfig, LichiiSettings};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Portable user directory next to `lichii.exe`. Its presence automatically enables portable mode
/// and skips Lichii's legacy profile migration prompt.
pub fn user_dir(engine_dir: &Path) -> PathBuf {
    engine_dir.join("user")
}

#[cfg(test)]
pub fn config_path(engine_dir: &Path) -> PathBuf {
    user_dir(engine_dir).join("config").join("qt-config.ini")
}

fn scaling_filter_index(choice: &str) -> u8 {
    match choice {
        "nearest" => 0,
        "bilinear" => 1,
        "bicubic" => 2,
        "gaussian" => 3,
        "lanczos" => 4,
        "scaleforce" => 5,
        "fsr" => 6,
        "area" => 7,
        "sgsr" => 13,
        "fsr3" => 15,
        _ => 15,
    }
}

fn anti_aliasing_index(choice: &str) -> u8 {
    match choice {
        "fxaa" => 1,
        "smaa" => 2,
        _ => 0,
    }
}

fn hdr_mode_index(choice: &str, global_hdr: &str) -> u8 {
    let effective = if choice == "global" {
        match global_hdr {
            "on" => "on",
            "off" => "off",
            _ => "off",
        }
    } else {
        choice
    };
    match effective {
        "on" => 1,
        "auto" => 2,
        _ => 0,
    }
}

fn dlss_quality_index(choice: &str, global_quality: &str) -> u8 {
    let effective = if choice == "global" {
        global_quality
    } else {
        choice
    };
    match effective {
        "native" => 1,
        "quality" => 2,
        "balanced" => 3,
        "performance" => 4,
        "ultra_performance" => 5,
        _ => 0,
    }
}

fn dlss_preset_index(choice: &str, global_preset: &str) -> u8 {
    let effective = if choice == "global" {
        global_preset
    } else {
        choice
    };
    match effective {
        "m" => 0,
        "default" => 1,
        "e" => 2,
        "f" => 3,
        "j" => 4,
        "k" => 5,
        "l" => 6,
        _ => 0,
    }
}

fn resolve_upscaler_flags(choice: &str, global_upscaler: &str) -> (bool, bool, bool) {
    let effective = if choice == "global" {
        match global_upscaler {
            "dlss" => "nvidia_dlss",
            "fsr4" => "amd_fsr4",
            _ => "fsr3",
        }
    } else {
        choice
    };
    match effective {
        "nvidia_dlss" => (true, false, false),
        "amd_fsr4" => (false, true, false),
        "game_dlss" => (false, false, true),
        _ => (false, false, false),
    }
}

fn resolve_frame_gen(
    choice: &str,
    multiplier: u8,
    global_fg: &str,
) -> (bool, u8) {
    let enabled = match choice {
        "on" => true,
        "off" => false,
        _ => matches!(global_fg, "auto" | "2x" | "3x" | "4x"),
    };
    let mult = if choice == "global" {
        match global_fg {
            "2x" => 2,
            "3x" => 3,
            "4x" => 4,
            _ => multiplier.clamp(2, 4),
        }
    } else {
        multiplier.clamp(2, 4)
    };
    (enabled, mult)
}

/// What Lichii's `Renderer/frame_gen` reads with these settings: the value a DLSS 5 game puts back after it.
pub fn frame_gen_value(s: &LichiiSettings, global: &GlobalGraphicsConfig) -> &'static str {
    bool_str(resolve_frame_gen(&s.frame_gen, s.frame_gen_multiplier, &global.frame_gen).0)
}

/// One frame generation at a time: with DLSS 5 about to run, Lichii's own is off for the game, since Deep Fried
/// Chicken pauses its neural rendering under DLSS-G and runs it on every made-up frame under the others. Returns
/// the value the player's settings give, to put back after the game, when it was on; the settings kept in Mango
/// never change.
pub fn frame_gen_off_for_dlss5(s: &mut LichiiSettings, global: &GlobalGraphicsConfig, dlss5: bool) -> Option<String> {
    let value = frame_gen_value(s, global);
    if !dlss5 || value != "true" {
        return None;
    }
    s.frame_gen = "off".into();
    Some(value.to_string())
}

fn frame_gen_type_index(choice: &str) -> u8 {
    match choice {
        "lsfg" => 0,
        "optical_flow" => 1,
        "dlss_g" => 2,
        _ => 3, // FlyHigh
    }
}

/// What Lichii reads as its limit, where 0 is none at all.
fn resolve_fps_limit(setting: u32, global_fps: &str) -> u32 {
    match setting {
        0 => {}
        1..=240 => return setting,
        // Chosen for want of any, whatever the global one is (EMU-11)
        _ => return 0,
    }
    match global_fps {
        "30" => 30,
        "40" => 40,
        "60" => 60,
        "90" => 90,
        "120" => 120,
        "144" => 144,
        _ => 0,
    }
}

fn clock_index(choice: &str) -> u8 {
    match choice {
        "boost" => 1,
        "overclock" => 2,
        _ => 0,
    }
}

fn precache_index(choice: &str) -> u8 {
    match choice {
        "ask" => 1,
        "always" => 2,
        _ => 0,
    }
}

fn native_async_draws_index(choice: &str) -> u8 {
    match choice {
        "wait" => 0,
        "skip" => 2,
        _ => 1,
    }
}

fn mesh_shaders_index(choice: &str) -> u8 {
    match choice {
        "native" => 1,
        "compute" => 2,
        _ => 0,
    }
}

fn audio_engine_index(choice: &str) -> &'static str {
    match choice {
        "cubeb" => "1",
        "sdl3" => "2",
        "null" => "3",
        _ => "0",
    }
}

/// Applies all Lichii settings (UI hygiene, Renderer, System, Core, Cpu, Audio, Controls) to a
/// `QtIni` representation of `user/config/qt-config.ini`.
pub fn apply_to_ini(
    ini: &mut QtIni,
    s: &LichiiSettings,
    global: &GlobalGraphicsConfig,
    app_lang: &str,
    plugged: &[Controller],
    sdl_pads: &[Pad],
) {
    // UI hygiene: zero dialogs, clean WM_CLOSE exit, no self-update popup
    ini.set_global("UI", "confirmStop", "2");
    ini.set_global("UI", "firstStart", "false");
    ini.set_global("UI", "check_for_updates", "false");
    ini.set_global("UI", "show_low_ram_warning", "false");
    ini.set_global("UI", "select_user_on_boot", "false");
    ini.set_global("UI", "singleWindowMode", "true");
    ini.set_global("UI", "hideInactiveMouse", "true");
    ini.set_global("UI", "enable_discord_presence", "false");
    // Its own shortcuts over each game in full screen, which build-715 lets one turn off: Mango's are on the game's page
    ini.set_global("UI", "show_fullscreen_hint", "false");
    ini.set_global("UI", "fullscreen", bool_str(wants_fullscreen(&s.fullscreen, &global.display_mode)));
    let show_perf = match s.perf_overlay.as_str() {
        "on" => true,
        "off" => false,
        _ => matches!(global.perf_overlay.as_str(), "fps" | "full"),
    };
    ini.set_global("UI", "UIGameList\\show_perf_overlay", bool_str(show_perf));

    ini.set_global("Miscellaneous", "first_launch", "false");
    ini.set_global("Miscellaneous", "show_fw_warning", "false");

    // Renderer: Switch 2 requires Vulkan (1)
    ini.set_global("Renderer", "backend", "1");
    ini.set_global(
        "Renderer",
        "fullscreen_mode",
        &fullscreen_mode_index(&s.fullscreen_mode, &global.display_mode).to_string(),
    );
    ini.set_global(
        "Renderer",
        "resolution_setup",
        &resolution_setup_index(&s.resolution_setup, &global.resolution).to_string(),
    );
    ini.set_global(
        "Renderer",
        "aspect_ratio",
        &aspect_ratio_index(&s.aspect_ratio, &global.aspect_ratio).to_string(),
    );
    ini.set_global(
        "Renderer",
        "scaling_filter",
        &scaling_filter_index(&s.scaling_filter).to_string(),
    );
    ini.set_global(
        "Renderer",
        "fsr_sharpening_slider",
        &fsr_sharpness_to_raw(s.fsr_sharpness).to_string(),
    );
    ini.set_global(
        "Renderer",
        "anti_aliasing",
        &anti_aliasing_index(&s.anti_aliasing).to_string(),
    );
    ini.set_global(
        "Renderer",
        "use_vsync",
        &vsync_mode_index(&s.vsync, &global.vsync).to_string(),
    );
    ini.set_global(
        "Renderer",
        "fps_limit",
        &resolve_fps_limit(s.fps_limit, &global.fps_limit).to_string(),
    );
    ini.set_global(
        "Renderer",
        "nx2_frame_rate_limit",
        &s.nx2_frame_rate_limit.clamp(30, 240).to_string(),
    );

    // HDR
    ini.set_global(
        "Renderer",
        "hdr_mode",
        &hdr_mode_index(&s.hdr_mode, &global.hdr).to_string(),
    );
    ini.set_global(
        "Renderer",
        "hdr_swapchain",
        if s.hdr_swapchain == "scrgb" { "1" } else { "0" },
    );

    // Switch 2 upscalers (DLSS / FSR 4 / Game DLSS)
    let (nvidia_dlss, amd_fsr4, game_dlss_network) =
        resolve_upscaler_flags(&s.upscaler, &global.upscaler);
    ini.set_global("Renderer", "nvidia_dlss", bool_str(nvidia_dlss));
    ini.set_global(
        "Renderer",
        "nvidia_dlss_quality",
        &dlss_quality_index(&s.nvidia_dlss_quality, &global.upscaler_quality).to_string(),
    );
    ini.set_global(
        "Renderer",
        "nvidia_dlss_preset",
        &dlss_preset_index(&s.nvidia_dlss_preset, &global.dlss_preset).to_string(),
    );
    ini.set_global("Renderer", "amd_fsr4", bool_str(amd_fsr4));
    ini.set_global("Renderer", "game_dlss_network", bool_str(game_dlss_network));

    // Frame Generation + FlyHigh tuning
    let (fg_on, fg_mult) =
        resolve_frame_gen(&s.frame_gen, s.frame_gen_multiplier, &global.frame_gen);
    ini.set_global("Renderer", "frame_gen", bool_str(fg_on));
    ini.set_global(
        "Renderer",
        "frame_gen_type",
        &frame_gen_type_index(&s.frame_gen_type).to_string(),
    );
    ini.set_global("Renderer", "frame_gen_multiplier", &fg_mult.to_string());
    ini.set_global(
        "Renderer",
        "frame_gen_flyhigh_protect_hud",
        bool_str(s.frame_gen_flyhigh_protect_hud),
    );
    ini.set_global(
        "Renderer",
        "frame_gen_flyhigh_precise_motion",
        bool_str(s.frame_gen_flyhigh_precise_motion),
    );
    ini.set_global(
        "Renderer",
        "frame_gen_flyhigh_gpu_priority",
        bool_str(s.frame_gen_flyhigh_gpu_priority),
    );

    // Advanced Renderer & Performance
    ini.set_global(
        "Renderer",
        "gpu_accuracy",
        if s.gpu_accuracy == "high" { "1" } else { "0" },
    );
    ini.set_global(
        "Renderer",
        "dma_accuracy",
        &dma_accuracy_index(&s.dma_accuracy).to_string(),
    );
    ini.set_global(
        "Renderer",
        "max_anisotropy",
        &anisotropy_index(&s.max_anisotropy, &global.aniso).to_string(),
    );
    ini.set_global(
        "Renderer",
        "accelerate_astc",
        &astc_decode_index(&s.accelerate_astc).to_string(),
    );
    ini.set_global(
        "Renderer",
        "astc_recompression",
        &astc_recompression_index(&s.astc_recompression).to_string(),
    );
    ini.set_global(
        "Renderer",
        "vram_usage_mode",
        &vram_usage_index(&s.vram_usage_mode).to_string(),
    );
    ini.set_global(
        "Renderer",
        "nvdec_emulation",
        &nvdec_index(&s.nvdec_emulation).to_string(),
    );
    ini.set_global(
        "Renderer",
        "frame_pacing_mode",
        &frame_pacing_index(&s.frame_pacing_mode).to_string(),
    );
    ini.set_global(
        "Renderer",
        "use_disk_shader_cache",
        bool_str(s.use_disk_shader_cache),
    );
    ini.set_global(
        "Renderer",
        "use_asynchronous_shaders",
        bool_str(s.use_asynchronous_shaders),
    );
    ini.set_global(
        "Renderer",
        "async_presentation",
        bool_str(s.async_presentation),
    );
    ini.set_global(
        "Renderer",
        "use_reactive_flushing",
        bool_str(s.use_reactive_flushing),
    );
    // Mark its migration (build-650) done so `render_thread=false` is never overwritten on first boot
    ini.set_raw("Renderer", "render_thread_default_migrated", "true");
    ini.set_global("Renderer", "render_thread", bool_str(s.render_thread));
    ini.set_global(
        "Renderer",
        "precache_shaders",
        &precache_index(&s.precache_shaders).to_string(),
    );
    ini.set_global(
        "Renderer",
        "native_async_draws",
        &native_async_draws_index(&s.native_async_draws).to_string(),
    );
    ini.set_global(
        "Renderer",
        "mesh_shaders",
        &mesh_shaders_index(&s.mesh_shaders).to_string(),
    );
    ini.set_global(
        "Renderer",
        "dyna_state",
        &dyna_state_index(&s.dyna_state).to_string(),
    );
    ini.set_global(
        "Renderer",
        "force_max_clock",
        bool_str(s.force_max_clock),
    );
    ini.set_global("Renderer", "use_asynchronous_gpu_emulation", "true");

    // System (Lichii keeps fast_cpu_time, fast_gpu_time, and sound_index in [System])
    ini.set_global(
        "System",
        "use_docked_mode",
        if s.docked_mode { "1" } else { "0" },
    );
    ini.set_global(
        "System",
        "language_index",
        &language_index(&s.language, &global.game_language, app_lang).to_string(),
    );
    ini.set_global(
        "System",
        "region_index",
        &region_index(&s.region).to_string(),
    );
    ini.set_global(
        "System",
        "sound_index",
        &audio_mode_index(&s.audio_mode, &global.audio_channels).to_string(),
    );
    ini.set_global("System", "fast_cpu_time", &clock_index(&s.cpu_clock).to_string());
    ini.set_global("System", "fast_gpu_time", &clock_index(&s.gpu_clock).to_string());
    // The player's, once they gave their console one
    if ini.get("System", "device_name").is_none() {
        ini.set_global("System", "device_name", "Lichii");
    }

    // Core
    ini.set_global("Core", "use_multi_core", "true");
    ini.set_global(
        "Core",
        "memory_layout_mode",
        &memory_layout_index(&s.memory_layout).to_string(),
    );
    ini.set_global("Core", "use_speed_limit", bool_str(s.use_speed_limit));
    ini.set_global(
        "Core",
        "speed_limit",
        &s.speed_limit.clamp(10, 9999).to_string(),
    );

    // Cpu
    ini.set_global(
        "Cpu",
        "cpu_accuracy",
        &cpu_accuracy_index(&s.cpu_accuracy).to_string(),
    );

    // Audio
    ini.set_global("Audio", "output_engine", audio_engine_index(&s.audio_engine));
    ini.set_global("Audio", "volume", &s.volume.min(200).to_string());

    // Controls
    switch_ini::write_controls(
        ini,
        plugged,
        sdl_pads,
        s.docked_mode,
        s.vibration_enabled,
        s.motion_enabled,
        // Built with SDL 3, as ares's SDL3.dll
        false,
    );
}

/// Process environment variables for Lichii's Switch 2 (`nx2`) switches. Process env takes highest
/// precedence over `nx2_switches.txt`.
pub fn launch_env(s: &LichiiSettings) -> HashMap<String, String> {
    let mut env = HashMap::new();
    let split = match s.nx2_split.as_str() {
        "0" => "0",
        "1" => "1",
        _ => "2",
    };
    env.insert("EDEN_NX2_SPLIT".to_string(), split.to_string());
    env.insert(
        "EDEN_NX2_FENCE_BATCH".to_string(),
        if s.nx2_fence_batch { "1" } else { "0" }.to_string(),
    );
    if matches!(s.nx2_frames_ahead.as_str(), "0" | "1") {
        env.insert(
            "EDEN_NX2_FRAMES_AHEAD".to_string(),
            s.nx2_frames_ahead.clone(),
        );
    }
    env
}

/// Command line for `lichii.exe`: `-f` MUST be passed for fullscreen because Lichii forces
/// fullscreen OFF whenever `-g <game>` is given without `-f`.
pub fn launch_args(game_path: &str, fullscreen: bool) -> Vec<String> {
    let mut args = Vec::with_capacity(3);
    if fullscreen {
        args.push("-f".to_string());
    }
    args.push("-g".to_string());
    args.push(game_path.to_string());
    args
}

pub fn is_fullscreen(s: &LichiiSettings, global: &GlobalGraphicsConfig) -> bool {
    wants_fullscreen(&s.fullscreen, &global.display_mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lichii_settings_write_exact_ini_keys_with_default_false() {
        let s = LichiiSettings {
            fullscreen_mode: "exclusive".into(),
            fullscreen: "on".into(),
            resolution_setup: "2x".into(),
            aspect_ratio: "21:9".into(),
            scaling_filter: "fsr".into(),
            fsr_sharpness: 75,
            anti_aliasing: "smaa".into(),
            vsync: "mailbox".into(),
            fps_limit: 120,
            nx2_frame_rate_limit: 120,
            hdr_mode: "on".into(),
            hdr_swapchain: "scrgb".into(),
            upscaler: "nvidia_dlss".into(),
            nvidia_dlss_quality: "quality".into(),
            nvidia_dlss_preset: "k".into(),
            frame_gen: "on".into(),
            frame_gen_type: "flyhigh".into(),
            frame_gen_multiplier: 3,
            frame_gen_flyhigh_protect_hud: false,
            frame_gen_flyhigh_precise_motion: true,
            frame_gen_flyhigh_gpu_priority: true,
            perf_overlay: "on".into(),
            gpu_accuracy: "high".into(),
            dma_accuracy: "safe".into(),
            max_anisotropy: "16x".into(),
            accelerate_astc: "cpu_async".into(),
            astc_recompression: "bc1".into(),
            vram_usage_mode: "aggressive".into(),
            nvdec_emulation: "cpu".into(),
            frame_pacing_mode: "60".into(),
            use_disk_shader_cache: false,
            use_asynchronous_shaders: false,
            async_presentation: false,
            use_reactive_flushing: false,
            render_thread: false,
            precache_shaders: "always".into(),
            native_async_draws: "skip".into(),
            mesh_shaders: "compute".into(),
            dyna_state: "eds3".into(),
            force_max_clock: true,
            nx2_split: "1".into(),
            nx2_fence_batch: false,
            nx2_frames_ahead: "1".into(),
            docked_mode: false,
            language: "fr".into(),
            region: "japan".into(),
            cpu_accuracy: "accurate".into(),
            cpu_clock: "overclock".into(),
            gpu_clock: "normal".into(),
            memory_layout: "8gb".into(),
            use_speed_limit: false,
            speed_limit: 150,
            audio_engine: "cubeb".into(),
            audio_mode: "surround".into(),
            volume: 85,
            vibration_enabled: false,
            motion_enabled: false,
            custom_exe: None,
            dlss5: false,
        };
        let mut ini = QtIni::default();
        apply_to_ini(&mut ini, &s, &GlobalGraphicsConfig::default(), "en", &[], &[]);
        let rendered = ini.render();
        let parsed = QtIni::parse(&rendered);

        let check = |sec: &str, key: &str, expected: &str| {
            assert_eq!(parsed.get(sec, key).as_deref(), Some(expected), "{sec}/{key}");
            assert_eq!(
                parsed.get(sec, &format!("{key}\\default")).as_deref(),
                Some("false"),
                "{sec}/{key}\\default"
            );
        };

        check("UI", "confirmStop", "2");
        check("UI", "check_for_updates", "false");
        check("UI", "UIGameList\\show_perf_overlay", "true");
        check("Renderer", "backend", "1");
        check("Renderer", "fullscreen_mode", "1");
        check("Renderer", "resolution_setup", "6");
        check("Renderer", "aspect_ratio", "2");
        check("Renderer", "scaling_filter", "6");
        check("Renderer", "fsr_sharpening_slider", "50");
        check("Renderer", "anti_aliasing", "2");
        check("Renderer", "use_vsync", "1");
        check("Renderer", "fps_limit", "120");
        check("Renderer", "nx2_frame_rate_limit", "120");
        check("Renderer", "hdr_mode", "1");
        check("Renderer", "hdr_swapchain", "1");
        check("Renderer", "nvidia_dlss", "true");
        check("Renderer", "nvidia_dlss_quality", "2");
        check("Renderer", "nvidia_dlss_preset", "5");
        check("Renderer", "amd_fsr4", "false");
        check("Renderer", "game_dlss_network", "false");
        check("Renderer", "frame_gen", "true");
        check("Renderer", "frame_gen_type", "3");
        check("Renderer", "frame_gen_multiplier", "3");
        check("Renderer", "frame_gen_flyhigh_protect_hud", "false");
        check("Renderer", "frame_gen_flyhigh_precise_motion", "true");
        check("Renderer", "frame_gen_flyhigh_gpu_priority", "true");
        check("Renderer", "gpu_accuracy", "1");
        check("Renderer", "dma_accuracy", "2");
        check("Renderer", "max_anisotropy", "5");
        check("Renderer", "accelerate_astc", "2");
        check("Renderer", "astc_recompression", "1");
        check("Renderer", "vram_usage_mode", "1");
        check("Renderer", "nvdec_emulation", "1");
        check("Renderer", "frame_pacing_mode", "2");
        check("Renderer", "use_disk_shader_cache", "false");
        check("Renderer", "render_thread", "false");
        assert_eq!(
            parsed.get("Renderer", "render_thread_default_migrated").as_deref(),
            Some("true")
        );
        check("Renderer", "precache_shaders", "2");
        check("Renderer", "native_async_draws", "2");
        check("Renderer", "mesh_shaders", "2");
        check("Renderer", "dyna_state", "3");
        check("Renderer", "force_max_clock", "true");
        check("System", "use_docked_mode", "0");
        check("System", "language_index", "2");
        check("System", "region_index", "0");
        check("System", "sound_index", "2");
        check("System", "fast_cpu_time", "2");
        check("System", "fast_gpu_time", "0");
        check("Core", "memory_layout_mode", "2");
        check("Core", "use_speed_limit", "false");
        check("Core", "speed_limit", "150");
        check("Cpu", "cpu_accuracy", "1");
        check("Audio", "output_engine", "1");
        check("Audio", "volume", "85");
        check("Controls", "vibration_enabled", "false");
        check("Controls", "motion_enabled", "false");

        let env = launch_env(&s);
        assert_eq!(env.get("EDEN_NX2_SPLIT").map(String::as_str), Some("1"));
        assert_eq!(env.get("EDEN_NX2_FENCE_BATCH").map(String::as_str), Some("0"));
        assert_eq!(env.get("EDEN_NX2_FRAMES_AHEAD").map(String::as_str), Some("1"));
        assert_eq!(launch_args("game.nup", true), vec!["-f", "-g", "game.nup"]);
        assert_eq!(launch_args("game.nup", false), vec!["-g", "game.nup"]);
    }

    #[test]
    fn a_game_has_its_shaders_translated_before_it_starts() {
        // Without it, Ocarina of Time froze twice for about two seconds the first time Kokiri Forest showed
        let mut ini = QtIni::default();
        apply_to_ini(&mut ini, &LichiiSettings::default(), &GlobalGraphicsConfig::default(), "en", &[], &[]);
        let parsed = QtIni::parse(&ini.render());
        assert_eq!(parsed.get("Renderer", "precache_shaders").as_deref(), Some("2"));
        assert_eq!(parsed.get("Renderer", "precache_shaders\\default").as_deref(), Some("false"));
        // Turned off by the player, it stays off
        let off = LichiiSettings { precache_shaders: "off".into(), ..LichiiSettings::default() };
        let mut ini = QtIni::default();
        apply_to_ini(&mut ini, &off, &GlobalGraphicsConfig::default(), "en", &[], &[]);
        assert_eq!(QtIni::parse(&ini.render()).get("Renderer", "precache_shaders").as_deref(), Some("0"));
    }

    #[test]
    fn per_game_overrides_merge_cleanly() {
        let base = LichiiSettings { volume: 80, ..Default::default() };
        // A volume that cannot be undid all the others (EMU-12)
        let ov = serde_json::json!({ "resolution_setup": "2x", "frame_gen": "on", "render_thread": false, "volume": 999, "vsync": 3, "later": "kept" });
        let merged = crate::emulation::effective_settings(&base, Some(&ov));
        assert_eq!((merged.volume, &merged.vsync), (80, &base.vsync));
        assert_eq!(merged.resolution_setup, "2x");
        assert_eq!(merged.frame_gen, "on");
        assert!(!merged.render_thread);
        assert_eq!(merged.scaling_filter, base.scaling_filter);
    }

    #[test]
    fn the_frames_made_and_their_limit_are_those_chosen() {
        // EMU-04: 2x for every game, with 4x left from an earlier choice, was 4x
        assert_eq!(resolve_frame_gen("global", 4, "2x"), (true, 2));
        assert_eq!(resolve_frame_gen("global", 2, "3x"), (true, 3));
        assert_eq!(resolve_frame_gen("global", 4, "auto"), (true, 4));
        assert_eq!(resolve_frame_gen("on", 4, "2x"), (true, 4));
        // EMU-11: none at all can be chosen, whatever the limit of every game
        assert_eq!(resolve_fps_limit(0, "60"), 60);
        assert_eq!(resolve_fps_limit(90, "60"), 90);
        assert_eq!(resolve_fps_limit(250, "60"), 0);
        assert_eq!(resolve_fps_limit(0, "game"), 0);
    }

    #[test]
    fn the_player_s_console_keeps_its_name() {
        // EMU-10: each save named it Lichii again
        let name = |text: &str| {
            let mut ini = QtIni::parse(text);
            apply_to_ini(&mut ini, &LichiiSettings::default(), &GlobalGraphicsConfig::default(), "fr", &[], &[]);
            ini.get("System", "device_name")
        };
        assert_eq!(name("[System]\ndevice_name\\default=false\ndevice_name=Salon\n").as_deref(), Some("Salon"));
        assert_eq!(name("").as_deref(), Some("Lichii"));
    }
}
