//! Eden (`v0.2.1`), the Switch 1 engine (GPL-3.0-or-later): portable `user/` layout,
//! `qt-config.ini` generation strictly matching Eden v0.2.1's `settings.h` & `settings_enums.h`,
//! and direct launch command line.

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
use crate::models::{EdenSettings, GlobalGraphicsConfig};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Portable user directory next to `eden.exe`.
pub fn user_dir(engine_dir: &Path) -> PathBuf {
    engine_dir.join("user")
}

#[cfg(test)]
pub fn config_path(engine_dir: &Path) -> PathBuf {
    user_dir(engine_dir).join("config").join("qt-config.ini")
}

/// Merges optional sparse per-game JSON overrides onto global `EdenSettings`.
/// Never allows per-game overrides to redirect `custom_exe`.
pub fn effective_settings(base: &EdenSettings, overrides: Option<&Value>) -> EdenSettings {
    let Some(obj) = overrides.and_then(Value::as_object) else {
        return base.clone();
    };
    if obj.is_empty() {
        return base.clone();
    }
    let Ok(mut merged) = serde_json::to_value(base) else {
        return base.clone();
    };
    if let Some(target) = merged.as_object_mut() {
        for (k, v) in obj {
            if k.eq_ignore_ascii_case("custom_exe") {
                continue;
            }
            target.insert(k.clone(), v.clone());
        }
    }
    let mut out: EdenSettings = serde_json::from_value(merged).unwrap_or_else(|_| base.clone());
    out.custom_exe = base.custom_exe.clone();
    out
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
        _ => 6,
    }
}

fn anti_aliasing_index(choice: &str) -> u8 {
    match choice {
        "fxaa" => 1,
        "smaa" => 2,
        _ => 0,
    }
}

/// Eden v0.2.1 has 3 GPU accuracy levels: Low=0, Medium=1, High=2.
fn gpu_accuracy_index(choice: &str) -> u8 {
    match choice {
        "low" => 0,
        "high" => 2,
        _ => 1,
    }
}

/// Eden v0.2.1 `CpuClock` (`[Cpu] fast_cpu_time`): Off=0, Boost=1, Fast=2.
fn cpu_clock_index(choice: &str) -> u8 {
    match choice {
        "boost" => 1,
        "fast" => 2,
        _ => 0,
    }
}

/// Eden v0.2.1 `GpuOverclock` (`[Renderer] fast_gpu_time`): Normal=0, Medium=1, High=2.
fn gpu_overclock_index(choice: &str) -> u8 {
    match choice {
        "normal" => 0,
        "high" => 2,
        _ => 1,
    }
}

/// Eden v0.2.1 `AudioEngine` enum index: Auto=0, Cubeb=1, Sdl2=2, Null=3.
fn audio_engine_index(choice: &str) -> &'static str {
    match choice {
        "cubeb" => "1",
        "sdl2" => "2",
        "null" => "3",
        _ => "0",
    }
}

/// Applies all Eden v0.2.1 settings to `user/config/qt-config.ini`.
pub fn apply_to_ini(
    ini: &mut QtIni,
    s: &EdenSettings,
    global: &GlobalGraphicsConfig,
    app_lang: &str,
    plugged: &[Controller],
    sdl_pads: &[Pad],
) {
    // UI hygiene: zero dialogs, clean exit, no update check
    ini.set_global("UI", "confirmStop", "2");
    ini.set_global("UI", "firstStart", "false");
    ini.set_global("UI", "check_for_updates", "false");
    ini.set_global("UI", "select_user_on_boot", "false");
    ini.set_global("UI", "singleWindowMode", "true");
    ini.set_global("UI", "hideInactiveMouse", "true");
    ini.set_global("UI", "enable_discord_presence", "false");
    ini.set_global(
        "UI",
        "fullscreen",
        bool_str(wants_fullscreen(&s.fullscreen, &global.display_mode)),
    );

    ini.set_global("Miscellaneous", "first_launch", "false");

    // Renderer
    ini.set_global(
        "Renderer",
        "backend",
        if s.backend == "opengl" { "0" } else { "1" },
    );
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
    ini.set_global("Renderer", "use_asynchronous_gpu_emulation", "true");
    ini.set_global(
        "Renderer",
        "gpu_accuracy",
        &gpu_accuracy_index(&s.gpu_accuracy).to_string(),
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
    // In Eden v0.2.1, `fast_gpu_time` belongs to Category::RendererHacks -> [Renderer]
    ini.set_global(
        "Renderer",
        "fast_gpu_time",
        &gpu_overclock_index(&s.gpu_overclock).to_string(),
    );

    // System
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

    // Cpu (in Eden v0.2.1, `fast_cpu_time` belongs to Category::Cpu -> [Cpu])
    ini.set_global(
        "Cpu",
        "cpu_accuracy",
        &cpu_accuracy_index(&s.cpu_accuracy).to_string(),
    );
    ini.set_global(
        "Cpu",
        "fast_cpu_time",
        &cpu_clock_index(&s.cpu_clock).to_string(),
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
        // Eden v0.2.1 is built with SDL 2 (input_common/drivers/sdl_driver.cpp)
        true,
    );
}

pub fn launch_args(game_path: &str, fullscreen: bool) -> Vec<String> {
    let mut args = Vec::with_capacity(3);
    if fullscreen {
        args.push("-f".to_string());
    }
    args.push("-g".to_string());
    args.push(game_path.to_string());
    args
}

pub fn is_fullscreen(s: &EdenSettings, global: &GlobalGraphicsConfig) -> bool {
    wants_fullscreen(&s.fullscreen, &global.display_mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eden_settings_write_exact_v021_sections_and_keys() {
        let s = EdenSettings {
            backend: "opengl".into(),
            fullscreen_mode: "exclusive".into(),
            fullscreen: "on".into(),
            resolution_setup: "3x".into(),
            aspect_ratio: "16:10".into(),
            scaling_filter: "lanczos".into(),
            fsr_sharpness: 50,
            anti_aliasing: "smaa".into(),
            vsync: "fifo_relaxed".into(),
            gpu_accuracy: "high".into(),
            dma_accuracy: "unsafe".into(),
            max_anisotropy: "8x".into(),
            accelerate_astc: "cpu".into(),
            astc_recompression: "bc3".into(),
            vram_usage_mode: "aggressive".into(),
            nvdec_emulation: "off".into(),
            frame_pacing_mode: "120".into(),
            use_disk_shader_cache: false,
            use_asynchronous_shaders: true,
            async_presentation: true,
            use_reactive_flushing: false,
            dyna_state: "eds1".into(),
            force_max_clock: true,
            gpu_overclock: "high".into(),
            docked_mode: false,
            language: "de".into(),
            region: "usa".into(),
            cpu_accuracy: "unsafe".into(),
            cpu_clock: "fast".into(),
            memory_layout: "6gb".into(),
            use_speed_limit: false,
            speed_limit: 200,
            audio_engine: "sdl2".into(),
            audio_mode: "mono".into(),
            volume: 65,
            vibration_enabled: false,
            motion_enabled: false,
            custom_exe: None,
            dlss5: false,
        };
        let mut ini = QtIni::default();
        apply_to_ini(&mut ini, &s, &GlobalGraphicsConfig::default(), "fr", &[], &[]);
        let parsed = QtIni::parse(&ini.render());

        let check = |sec: &str, key: &str, expected: &str| {
            assert_eq!(parsed.get(sec, key).as_deref(), Some(expected), "{sec}/{key}");
            assert_eq!(
                parsed.get(sec, &format!("{key}\\default")).as_deref(),
                Some("false"),
                "{sec}/{key}\\default"
            );
        };

        check("UI", "confirmStop", "2");
        check("Renderer", "backend", "0");
        check("Renderer", "fullscreen_mode", "1");
        check("Renderer", "resolution_setup", "7");
        check("Renderer", "aspect_ratio", "3");
        check("Renderer", "scaling_filter", "4");
        check("Renderer", "fsr_sharpening_slider", "100");
        check("Renderer", "anti_aliasing", "2");
        check("Renderer", "use_vsync", "3");
        check("Renderer", "gpu_accuracy", "2");
        check("Renderer", "dma_accuracy", "1");
        check("Renderer", "max_anisotropy", "4");
        check("Renderer", "accelerate_astc", "0");
        check("Renderer", "astc_recompression", "2");
        check("Renderer", "vram_usage_mode", "1");
        check("Renderer", "nvdec_emulation", "0");
        check("Renderer", "frame_pacing_mode", "4");
        check("Renderer", "use_disk_shader_cache", "false");
        check("Renderer", "use_asynchronous_shaders", "true");
        check("Renderer", "async_presentation", "true");
        check("Renderer", "use_reactive_flushing", "false");
        check("Renderer", "dyna_state", "1");
        check("Renderer", "force_max_clock", "true");
        // Critical Eden v0.2.1 section placements
        check("Renderer", "fast_gpu_time", "2");
        check("Cpu", "fast_cpu_time", "2");
        check("Cpu", "cpu_accuracy", "2");
        check("System", "use_docked_mode", "0");
        check("System", "language_index", "3");
        check("System", "region_index", "1");
        check("System", "sound_index", "0");
        check("Core", "memory_layout_mode", "1");
        check("Core", "use_speed_limit", "false");
        check("Core", "speed_limit", "200");
        check("Audio", "output_engine", "2");
        check("Audio", "volume", "65");
        check("Controls", "vibration_enabled", "false");
        check("Controls", "motion_enabled", "false");
    }

    /// Eden v0.2.1 reads the controllers with SDL 2 (input_common/drivers/sdl_driver.cpp), which
    /// numbers those it drives itself, a Pro Controller or a DualSense, without a hat: the cross on
    /// buttons 11 to 14 and Capture on 15 (SDL_hidapi_switch.c, SDL_gamecontroller.c, 2.30). With
    /// SDL 3's numbers its cross did nothing, and its up took a capture. Lichii, built with SDL 3,
    /// keeps them.
    #[test]
    fn the_cross_and_capture_of_a_switch_controller_are_eden_s() {
        use crate::emulation::controllers::{Controller, Hid, PRO_CONTROLLER_ID};
        let (vendor, product) = PRO_CONTROLLER_ID;
        let label = "Nintendo Co., Ltd. Pro Controller".to_string();
        let pro = Controller::Hid(Hid { vendor, product, version: 0x0200, label });
        // As ares's SDL3.dll gives it, when the SNES is on
        let probed = Pad {
            device: "0300bb977e0500000920000000026803/0".into(),
            mapping: "a:b0,b:b1,x:b2,y:b3,back:b4,guide:b5,start:b6,leftstick:b7,rightstick:b8,leftshoulder:b9,rightshoulder:b10,dpup:h0.1,dpright:h0.2,dpdown:h0.4,dpleft:h0.8,leftx:a0,lefty:a1,rightx:a2,righty:a3,lefttrigger:a4,righttrigger:a5,misc1:b11".into(),
        };
        let button = |ini: &QtIni, name: &str| ini.get("Controls", &format!("player_0_button_{name}")).unwrap_or_default();
        for pads in [Vec::new(), vec![probed]] {
            let mut eden = QtIni::default();
            let plugged = std::slice::from_ref(&pro);
            apply_to_ini(&mut eden, &EdenSettings::default(), &GlobalGraphicsConfig::default(), "fr", plugged, &pads);
            for (name, number) in [("dup", 11), ("ddown", 12), ("dleft", 13), ("dright", 14), ("screenshot", 15), ("a", 1), ("b", 0)] {
                let bound = button(&eden, name);
                assert!(bound.starts_with(&format!("engine:sdl,button:{number},")), "{name}: {bound}");
            }
            let mut lichii = QtIni::default();
            let settings = crate::models::LichiiSettings::default();
            crate::emulation::lichii::apply_to_ini(&mut lichii, &settings, &GlobalGraphicsConfig::default(), "fr", plugged, &pads);
            assert!(button(&lichii, "dup").contains("hat:0"));
            assert!(button(&lichii, "screenshot").starts_with("engine:sdl,button:11,"));
        }
    }
}
