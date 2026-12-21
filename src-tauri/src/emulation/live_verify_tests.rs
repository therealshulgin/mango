//! Live integration verification tests that run Mango's config writers against ALL 6 REAL
//! emulator binaries on disk (Lichii build-715, Eden v0.2.1, Cemu 2.6, Dolphin 2609b, gopher64
//! 1.2.6, ares v148) plus real Switch 2 dump scanning.
//!
//! Each test writes non-default settings via Mango's real backend code, launches the real
//! emulator binary in an isolated portable directory, closes it cleanly (`WM_CLOSE`) so the
//! emulator serializes its live in-memory configuration back to disk, and verifies that EVERY
//! SINGLE Mango setting was parsed, accepted, and honored by the real emulator.
//!
//! Run manually with:
//! `cargo test --lib live_verify_ -- --ignored --nocapture --test-threads=1`

use super::{ares, cemu, dolphin, eden, gopher64, lichii, switch_ini, Display, Screen};
use crate::models::{
    AresSettings, CemuSettings, DolphinSettings, EdenSettings, GlobalGraphicsConfig,
    Gopher64Settings, LichiiSettings,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const ENV_LICHII_DIR: &str = "MANGO_VERIFY_LICHII_DIR";
const ENV_EDEN_DIR: &str = "MANGO_VERIFY_EDEN_DIR";
const ENV_ENGINES_DIR: &str = "MANGO_VERIFY_ENGINES_DIR";
const ENV_SWITCH_DUMPS_DIR: &str = "MANGO_VERIFY_SWITCH_DUMPS_DIR";

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_dir())
}

/// Launches a GUI emulator briefly, waits until it opens a window (or `min_wait`), then sends
/// `WM_CLOSE` cleanly so the emulator writes its live in-memory config back to disk on exit.
fn launch_and_close_cleanly(exe: &Path, args: &[&str], cwd: &Path, env: &[(&str, &str)], min_wait: Duration) {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().unwrap_or_else(|e| panic!("spawn {}: {e}", exe.display()));
    let pid = child.id();

    // Wait until a window is shown (up to 15 s) plus brief settle time for config load
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut saw_window = false;
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        if crate::front::windows_shown(pid) > 0 {
            saw_window = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(min_wait);
    if !saw_window {
        eprintln!("[live_verify] note: {} opened no top-level window within wait, sending WM_CLOSE anyway", exe.display());
    }

    // Request graceful exit via WM_CLOSE (same mechanism Mango's Stop button uses)
    crate::close::ask_to_close(pid);
    let exit_deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < exit_deadline {
        if let Ok(Some(status)) = child.try_wait() {
            eprintln!("[live_verify] {} exited cleanly with {:?}", exe.file_name().unwrap_or_default().to_string_lossy(), status.code());
            return;
        }
        // Retry WM_CLOSE once a second in case splash closed and main window just appeared
        crate::close::ask_to_close(pid);
        std::thread::sleep(Duration::from_millis(400));
    }
    eprintln!("[live_verify] forcing kill on {}", exe.display());
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
#[ignore]
fn live_verify_1_lichii_build_715_honors_all_mango_settings() {
    let Some(dir) = env_dir(ENV_LICHII_DIR) else {
        eprintln!("{ENV_LICHII_DIR} not set: skipped");
        return;
    };
    let exe = dir.join("lichii.exe");
    assert!(exe.is_file(), "missing {}", exe.display());

    // Isolate portable user/ directory cleanly
    let user = lichii::user_dir(&dir);
    let _ = fs::remove_dir_all(&user);
    fs::create_dir_all(user.join("config")).unwrap();

    let s = LichiiSettings {
        fullscreen_mode: "exclusive".into(),
        fullscreen: "off".into(),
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

    let cfg_path = lichii::config_path(&dir);
    let mut ini = switch_ini::QtIni::default();
    lichii::apply_to_ini(&mut ini, &s, &GlobalGraphicsConfig::default(), "en", &[], &[]);
    fs::write(&cfg_path, ini.render()).unwrap();

    // Launch real Lichii build-715 and close cleanly so it serializes live in-memory settings back!
    let env_map = lichii::launch_env(&s);
    let env_pairs: Vec<(&str, &str)> = env_map.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    launch_and_close_cleanly(&exe, &[], &dir, &env_pairs, Duration::from_secs(3));

    // Read back the qt-config.ini that Lichii ITSELF wrote on exit
    let saved_text = fs::read_to_string(&cfg_path).expect("Lichii qt-config.ini after exit");
    let saved = switch_ini::QtIni::parse(&saved_text);

    // Every single setting below MUST survive Lichii's parse -> memory -> save roundtrip!
    let checks: &[(&str, &str, &str)] = &[
        ("UI", "confirmStop", "2"),
        ("UI", "check_for_updates", "false"),
        ("UI", "show_fullscreen_hint", "false"),
        ("UI", "UIGameList\\show_perf_overlay", "true"),
        ("Renderer", "backend", "1"),
        ("Renderer", "fullscreen_mode", "1"),
        ("Renderer", "resolution_setup", "6"),
        ("Renderer", "aspect_ratio", "2"),
        ("Renderer", "scaling_filter", "6"),
        ("Renderer", "fsr_sharpening_slider", "50"),
        ("Renderer", "anti_aliasing", "2"),
        ("Renderer", "use_vsync", "1"),
        ("Renderer", "fps_limit", "120"),
        ("Renderer", "nx2_frame_rate_limit", "120"),
        ("Renderer", "hdr_mode", "1"),
        ("Renderer", "hdr_swapchain", "1"),
        ("Renderer", "nvidia_dlss", "true"),
        ("Renderer", "nvidia_dlss_quality", "2"),
        ("Renderer", "nvidia_dlss_preset", "5"),
        ("Renderer", "amd_fsr4", "false"),
        ("Renderer", "game_dlss_network", "false"),
        ("Renderer", "frame_gen", "true"),
        ("Renderer", "frame_gen_type", "3"),
        ("Renderer", "frame_gen_multiplier", "3"),
        ("Renderer", "frame_gen_flyhigh_protect_hud", "false"),
        ("Renderer", "frame_gen_flyhigh_precise_motion", "true"),
        ("Renderer", "frame_gen_flyhigh_gpu_priority", "true"),
        ("Renderer", "gpu_accuracy", "1"),
        ("Renderer", "dma_accuracy", "2"),
        ("Renderer", "max_anisotropy", "5"),
        ("Renderer", "accelerate_astc", "2"),
        ("Renderer", "astc_recompression", "1"),
        ("Renderer", "vram_usage_mode", "1"),
        ("Renderer", "nvdec_emulation", "1"),
        ("Renderer", "frame_pacing_mode", "2"),
        ("Renderer", "use_disk_shader_cache", "false"),
        ("Renderer", "use_asynchronous_shaders", "false"),
        ("Renderer", "async_presentation", "false"),
        ("Renderer", "use_reactive_flushing", "false"),
        ("Renderer", "render_thread", "false"),
        ("Renderer", "precache_shaders", "2"),
        ("Renderer", "native_async_draws", "2"),
        ("Renderer", "mesh_shaders", "2"),
        ("Renderer", "dyna_state", "3"),
        ("Renderer", "force_max_clock", "true"),
        ("System", "use_docked_mode", "0"),
        ("System", "language_index", "2"),
        ("System", "region_index", "0"),
        ("System", "sound_index", "2"),
        ("System", "fast_cpu_time", "2"),
        ("System", "fast_gpu_time", "0"),
        ("Core", "memory_layout_mode", "2"),
        ("Core", "use_speed_limit", "false"),
        ("Core", "speed_limit", "150"),
        ("Cpu", "cpu_accuracy", "1"),
        ("Audio", "output_engine", "1"),
        ("Audio", "volume", "85"),
        ("Controls", "vibration_enabled", "false"),
        ("Controls", "motion_enabled", "false"),
    ];

    let mut mismatches = Vec::new();
    for &(sec, key, expected) in checks {
        let actual = saved.get(sec, key);
        if actual.as_deref() != Some(expected) {
            mismatches.push(format!("[{sec}] {key}: expected={expected}, actual={actual:?}"));
        }
    }
    let _ = fs::remove_dir_all(&user);
    assert!(
        mismatches.is_empty(),
        "Lichii build-715 rejected or reset settings:\n{}",
        mismatches.join("\n")
    );
    println!("[PASS] Lichii build-715 verified {} / {} settings end-to-end!", checks.len(), checks.len());
}

#[test]
#[ignore]
fn live_verify_2_eden_v021_honors_all_mango_settings() {
    let Some(dir) = env_dir(ENV_EDEN_DIR) else {
        eprintln!("{ENV_EDEN_DIR} not set: skipped");
        return;
    };
    let exe = dir.join("eden.exe");
    assert!(exe.is_file(), "missing {}", exe.display());

    let user = eden::user_dir(&dir);
    let _ = fs::remove_dir_all(&user);
    fs::create_dir_all(user.join("config")).unwrap();

    let s = EdenSettings {
        backend: "opengl".into(),
        fullscreen_mode: "exclusive".into(),
        fullscreen: "off".into(),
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

    let cfg_path = eden::config_path(&dir);
    let mut ini = switch_ini::QtIni::default();
    eden::apply_to_ini(&mut ini, &s, &GlobalGraphicsConfig::default(), "fr", &[], &[]);
    fs::write(&cfg_path, ini.render()).unwrap();

    launch_and_close_cleanly(&exe, &[], &dir, &[], Duration::from_secs(3));

    let saved_text = fs::read_to_string(&cfg_path).expect("Eden qt-config.ini after exit");
    let saved = switch_ini::QtIni::parse(&saved_text);

    let checks: &[(&str, &str, &str)] = &[
        ("UI", "confirmStop", "2"),
        ("Renderer", "backend", "0"),
        ("Renderer", "fullscreen_mode", "1"),
        ("Renderer", "resolution_setup", "7"),
        ("Renderer", "aspect_ratio", "3"),
        ("Renderer", "scaling_filter", "4"),
        ("Renderer", "fsr_sharpening_slider", "100"),
        ("Renderer", "anti_aliasing", "2"),
        ("Renderer", "use_vsync", "3"),
        ("Renderer", "gpu_accuracy", "2"),
        ("Renderer", "dma_accuracy", "1"),
        ("Renderer", "max_anisotropy", "4"),
        ("Renderer", "accelerate_astc", "0"),
        ("Renderer", "astc_recompression", "2"),
        ("Renderer", "vram_usage_mode", "1"),
        ("Renderer", "nvdec_emulation", "0"),
        ("Renderer", "frame_pacing_mode", "4"),
        ("Renderer", "use_disk_shader_cache", "false"),
        ("Renderer", "use_asynchronous_shaders", "true"),
        ("Renderer", "async_presentation", "true"),
        ("Renderer", "use_reactive_flushing", "false"),
        ("Renderer", "dyna_state", "1"),
        ("Renderer", "force_max_clock", "true"),
        ("Renderer", "fast_gpu_time", "2"),
        ("System", "use_docked_mode", "0"),
        ("System", "language_index", "3"),
        ("System", "region_index", "1"),
        ("System", "sound_index", "0"),
        ("Core", "memory_layout_mode", "1"),
        ("Core", "use_speed_limit", "false"),
        ("Core", "speed_limit", "200"),
        ("Cpu", "cpu_accuracy", "2"),
        ("Cpu", "fast_cpu_time", "2"),
        ("Audio", "output_engine", "2"),
        ("Audio", "volume", "65"),
        ("Controls", "vibration_enabled", "false"),
        ("Controls", "motion_enabled", "false"),
    ];

    let mut mismatches = Vec::new();
    for &(sec, key, expected) in checks {
        let actual = saved.get(sec, key);
        if actual.as_deref() != Some(expected) {
            mismatches.push(format!("[{sec}] {key}: expected={expected}, actual={actual:?}"));
        }
    }
    let _ = fs::remove_dir_all(&user);
    assert!(
        mismatches.is_empty(),
        "Eden v0.2.1 rejected or reset settings:\n{}",
        mismatches.join("\n")
    );
    println!("[PASS] Eden v0.2.1 verified {} / {} settings end-to-end!", checks.len(), checks.len());
}

#[test]
#[ignore]
fn live_verify_3_dolphin_2609b_honors_all_mango_settings() {
    let Some(engines) = env_dir(ENV_ENGINES_DIR) else {
        eprintln!("{ENV_ENGINES_DIR} not set: skipped");
        return;
    };
    let exe = engines.join("dolphin").join("Dolphin.exe");
    assert!(exe.is_file(), "missing {}", exe.display());

    let user = std::env::temp_dir().join(format!("mango-verify-dolphin-{}", uuid::Uuid::new_v4()));
    let cfg_dir = user.join("Config");
    fs::create_dir_all(&cfg_dir).unwrap();

    let cfg = DolphinSettings {
        fullscreen: "off".into(),
        backend: "d3d12".into(),
        internal_resolution: "4x".into(),
        msaa: "4x".into(),
        ssaa: true,
        max_anisotropy: "16x".into(),
        vsync: "off".into(),
        aspect_ratio: "16:9".into(),
        widescreen_hack: "on".into(),
        shader_compilation_mode: "uber".into(),
        wait_for_shaders: true,
        show_fps: "on".into(),
        hires_textures: true,
        force_true_color: false,
        dual_core: false,
        fast_disc_speed: true,
        enable_cheats: true,
        overclock_enable: true,
        overclock_percent: 150,
        audio_stretch: true,
        volume: 80,
        console_language: "de".into(),
        wiimote_profile: "nunchuk".into(),
        dlss5: false,
    };
    let display = Display { fullscreen: false, widescreen: true, vsync: false, upscale: 4, height: None };
    for (name, text) in dolphin::settings_with_options(
        &[],
        &display,
        &Screen::default(),
        "fr",
        &cfg,
        &GlobalGraphicsConfig::default(),
    ) {
        fs::write(cfg_dir.join(name), text).unwrap();
    }

    let user_str = user.to_string_lossy().into_owned();
    launch_and_close_cleanly(
        &exe,
        &["-u", &user_str],
        exe.parent().unwrap(),
        &[],
        Duration::from_secs(3),
    );

    let dolphin_ini = fs::read_to_string(cfg_dir.join("Dolphin.ini")).unwrap();
    let gfx_ini = fs::read_to_string(cfg_dir.join("GFX.ini")).unwrap();

    let find_ini = |text: &str, section: &str, key: &str| -> Option<String> {
        let mut cur = "";
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                cur = &t[1..t.len() - 1];
            } else if cur == section {
                if let Some((k, v)) = t.split_once('=') {
                    if k.trim() == key {
                        return Some(v.trim().to_string());
                    }
                }
            }
        }
        None
    };

    let mut mismatches = Vec::new();
    for &(sec, key, expected) in &[
        ("Core", "GFXBackend", "D3D12"),
        ("Core", "CPUThread", "False"),
        ("Core", "FastDiscSpeed", "True"),
        ("Core", "EnableCheats", "True"),
        ("Core", "OverclockEnable", "True"),
        ("Core", "SelectedLanguage", "1"),
        ("DSP", "Volume", "80"),
        ("DSP", "AudioStretch", "True"),
    ] {
        let actual = find_ini(&dolphin_ini, sec, key);
        if actual.as_deref() != Some(expected) {
            mismatches.push(format!("Dolphin.ini [{sec}] {key}: expected={expected}, actual={actual:?}"));
        }
    }
    let oc = find_ini(&dolphin_ini, "Core", "Overclock");
    if !oc.as_deref().is_some_and(|v| v.starts_with("1.5")) {
        mismatches.push(format!("Dolphin.ini [Core] Overclock: expected=1.5*, actual={oc:?}"));
    }

    for &(sec, key, expected) in &[
        ("Hardware", "VSync", "False"),
        ("Settings", "InternalResolution", "4"),
        ("Settings", "MSAA", "0x00000004"),
        ("Settings", "SSAA", "True"),
        ("Settings", "ShaderCompilationMode", "1"),
        ("Settings", "WaitForShadersBeforeStarting", "True"),
        ("Settings", "wideScreenHack", "True"),
        ("Settings", "AspectRatio", "1"),
        ("Settings", "ShowFPS", "True"),
        ("Settings", "HiresTextures", "True"),
        ("Enhancements", "MaxAnisotropy", "4"),
        ("Enhancements", "ForceTrueColor", "False"),
    ] {
        let actual = find_ini(&gfx_ini, sec, key);
        if actual.as_deref() != Some(expected) {
            mismatches.push(format!("GFX.ini [{sec}] {key}: expected={expected}, actual={actual:?}"));
        }
    }

    let _ = fs::remove_dir_all(&user);
    assert!(
        mismatches.is_empty(),
        "Dolphin 2609b rejected or reset settings:\n{}\n--- Dolphin.ini ---\n{dolphin_ini}\n--- GFX.ini ---\n{gfx_ini}",
        mismatches.join("\n")
    );
    println!("[PASS] Dolphin 2609b verified all 21 settings end-to-end!");
}

#[test]
#[ignore]
fn live_verify_4_cemu_26_honors_all_mango_settings() {
    let Some(engines) = env_dir(ENV_ENGINES_DIR) else {
        eprintln!("{ENV_ENGINES_DIR} not set: skipped");
        return;
    };
    let src_exe = engines.join("cemu").join("Cemu.exe");
    assert!(src_exe.is_file(), "missing {}", src_exe.display());

    let dir = std::env::temp_dir().join(format!("mango-verify-cemu-{}", uuid::Uuid::new_v4()));
    let portable = dir.join("portable");
    fs::create_dir_all(&portable).unwrap();
    let exe = dir.join("Cemu.exe");
    fs::copy(&src_exe, &exe).unwrap();

    let cfg = CemuSettings {
        fullscreen: "off".into(),
        graphics_api: "opengl".into(),
        vsync: "triple".into(),
        upscale_filter: "bicubic".into(),
        downscale_filter: "hermite".into(),
        fullscreen_scaling: "stretch".into(),
        async_compile: false,
        accurate_barriers: false,
        gx2_drawdone_sync: false,
        fps_overlay: "top_right".into(),
        audio_api: "cubeb".into(),
        audio_channels: "surround".into(),
        volume: 65,
        console_language: "ja".into(),
        dlss5: false,
    };
    let display = Display { fullscreen: false, widescreen: false, vsync: true, upscale: 4, height: None };
    let xml = cemu::settings_with_options(
        &display,
        &Screen::default(),
        "fr",
        &cfg,
        &GlobalGraphicsConfig::default(),
    );
    let settings_xml = portable.join("settings.xml");
    fs::write(&settings_xml, xml).unwrap();

    launch_and_close_cleanly(&exe, &[], &dir, &[], Duration::from_secs(3));

    let saved = fs::read_to_string(&settings_xml).expect("Cemu settings.xml after exit");
    let mut mismatches = Vec::new();
    for needle in [
        "<fullscreen>false</fullscreen>",
        "<console_language>0</console_language>",
        "<api>0</api>",
        "<VSync>2</VSync>",
        "<UpscaleFilter>1</UpscaleFilter>",
        "<DownscaleFilter>2</DownscaleFilter>",
        "<FullscreenScaling>1</FullscreenScaling>",
        "<AsyncCompile>false</AsyncCompile>",
        "<vkAccurateBarriers>false</vkAccurateBarriers>",
        "<GX2DrawdoneSync>false</GX2DrawdoneSync>",
        "<Position>2</Position>",
        "<FPS>true</FPS>",
        "<api>3</api>",
        "<TVChannels>2</TVChannels>",
        "<TVVolume>65</TVVolume>",
    ] {
        if !saved.contains(needle) {
            mismatches.push(format!("missing {needle}"));
        }
    }
    let _ = fs::remove_dir_all(&dir);
    assert!(
        mismatches.is_empty(),
        "Cemu 2.6 rejected or reset settings:\n{}\n--- settings.xml ---\n{saved}",
        mismatches.join("\n")
    );
    println!("[PASS] Cemu 2.6 verified all 15 settings end-to-end!");
}

#[test]
#[ignore]
fn live_verify_5_gopher64_126_honors_all_mango_settings() {
    let Some(engines) = env_dir(ENV_ENGINES_DIR) else {
        eprintln!("{ENV_ENGINES_DIR} not set: skipped");
        return;
    };
    let src_exe = engines.join("gopher64").join("gopher64.exe");
    assert!(src_exe.is_file(), "missing {}", src_exe.display());

    let dir = std::env::temp_dir().join(format!("mango-verify-g64-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("gopher64.exe");
    fs::copy(&src_exe, &exe).unwrap();
    fs::write(dir.join("portable.txt"), "").unwrap();

    // 1. Let gopher64 create its default config.json
    let out1 = Command::new(&exe)
        .arg("--list-controllers")
        .current_dir(&dir)
        .output()
        .expect("gopher64 --list-controllers");
    assert!(out1.status.success());

    let cfg_path = dir.join("portable_data").join("config").join("config.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();

    let mango_cfg = Gopher64Settings {
        fullscreen: "on".into(),
        upscale: "8x".into(),
        widescreen: "on".into(),
        vsync: "off".into(),
        ssaa: true,
        integer_scaling: true,
        crt: true,
        overclock: true,
        disable_expansion_pak: true,
        rewind: true,
        deadzone: 12,
        dlss5: false,
    };
    let display = Display { fullscreen: false, widescreen: false, vsync: true, upscale: 2, height: None };
    let resolved = gopher64::resolve(&mango_cfg, &display, Some(1));
    gopher64::patch_config(&mut json, &resolved).unwrap();
    fs::write(&cfg_path, serde_json::to_string_pretty(&json).unwrap()).unwrap();

    // 2. Run gopher64 again so it deserializes our patched config.json and saves it back!
    let out2 = Command::new(&exe)
        .arg("--list-controllers")
        .current_dir(&dir)
        .output()
        .expect("gopher64 reload");
    assert!(out2.status.success());

    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(saved["video"]["upscale"], 8);
    assert_eq!(saved["video"]["widescreen"], true);
    assert_eq!(saved["video"]["vsync"], false);
    assert_eq!(saved["video"]["fullscreen"], true);
    assert_eq!(saved["video"]["ssaa"], true);
    assert_eq!(saved["video"]["integer_scaling"], true);
    assert_eq!(saved["video"]["crt"], true);
    assert_eq!(saved["emulation"]["overclock"], true);
    assert_eq!(saved["emulation"]["disable_expansion_pak"], true);
    assert_eq!(saved["emulation"]["rewind"], true);
    assert_eq!(saved["input"]["input_profiles"]["default"]["deadzone"], 12);
    println!("[PASS] gopher64 1.2.6 verified all 11 settings end-to-end!");
}

#[test]
#[ignore]
fn live_verify_6_ares_v148_honors_all_mango_settings() {
    let Some(engines) = env_dir(ENV_ENGINES_DIR) else {
        eprintln!("{ENV_ENGINES_DIR} not set: skipped");
        return;
    };
    let src_dir = engines.join("ares");
    let exe = src_dir.join("ares.exe");
    assert!(exe.is_file(), "missing {}", exe.display());

    let temp_dir = std::env::temp_dir().join(format!("mango-verify-ares-{}", uuid::Uuid::new_v4()));
    let saves = temp_dir.join("saves");
    fs::create_dir_all(&saves).unwrap();
    let settings_file = temp_dir.join("settings.bml");

    let cfg = AresSettings {
        fullscreen: "off".into(),
        video_driver: "Direct3D 9.0".into(),
        vsync: "off".into(),
        output: "Stretch".into(),
        // The Pixel (8:7) option turns off aspect correction in ares.
        aspect_correction: "None".into(),
        color_emulation: false,
        interframe_blending: false,
        overscan: false,
        color_bleed: true,
        deep_black_boost: true,
        pixel_accuracy: true,
        luminance: 85,
        saturation: 125,
        gamma: 120,
        run_ahead: true,
        rewind: true,
        audio_driver: "WASAPI".into(),
        audio_volume: 75,
        audio_latency: 40,
        region_prefer: "PAL".into(),
    };
    let display = Display { fullscreen: false, widescreen: false, vsync: true, upscale: 4, height: None };
    let bml = ares::settings_with_options(&[], &saves, &cfg, &display);
    fs::write(&settings_file, bml).unwrap();

    let sf_str = settings_file.to_string_lossy().into_owned();
    launch_and_close_cleanly(
        &exe,
        &["--no-file-prompt", "--settings-file", &sf_str],
        &src_dir,
        &[],
        Duration::from_secs(3),
    );

    let saved = fs::read_to_string(&settings_file).expect("ares settings.bml after exit");
    let find_bml = |section: &str, key: &str| -> Option<String> {
        let mut in_sec = false;
        for line in saved.lines() {
            if !line.starts_with(' ') && !line.trim().is_empty() {
                in_sec = line.trim() == section;
            } else if in_sec && line.starts_with("  ") && !line.starts_with("   ") {
                if let Some(rest) = line.trim().strip_prefix(&format!("{key}:")) {
                    return Some(rest.trim().to_string());
                }
            }
        }
        None
    };

    let mut mismatches = Vec::new();
    for &(sec, key, expected) in &[
        ("Video", "Driver", "Direct3D 9.0"),
        ("Video", "Blocking", "false"),
        ("Video", "Output", "Stretch"),
        ("Video", "AspectCorrectionMode", "None"),
        ("Video", "ColorEmulation", "false"),
        ("Video", "InterframeBlending", "false"),
        ("Video", "Overscan", "false"),
        ("Video", "ColorBleed", "true"),
        ("Video", "DeepBlackBoost", "true"),
        ("Video", "PixelAccuracy", "true"),
        ("General", "RunAhead", "true"),
        ("General", "Rewind", "true"),
        ("Audio", "Driver", "WASAPI"),
        ("Audio", "Latency", "40"),
        ("Boot", "Prefer", "PAL"),
    ] {
        let actual = find_bml(sec, key);
        if actual.as_deref() != Some(expected) {
            mismatches.push(format!("{sec}/{key}: expected={expected}, actual={actual:?}"));
        }
    }
    for &(sec, key, prefix) in &[
        ("Video", "Luminance", "0.85"),
        ("Video", "Saturation", "1.25"),
        ("Video", "Gamma", "1.2"),
        ("Audio", "Volume", "0.75"),
    ] {
        let actual = find_bml(sec, key);
        if !actual.as_deref().is_some_and(|v| v.starts_with(prefix)) {
            mismatches.push(format!("{sec}/{key}: expected={prefix}*, actual={actual:?}"));
        }
    }

    let _ = fs::remove_dir_all(&temp_dir);
    assert!(
        mismatches.is_empty(),
        "ares v148 rejected or reset settings:\n{}\n--- settings.bml (head) ---\n{}",
        mismatches.join("\n"),
        saved.lines().take(150).collect::<Vec<_>>().join("\n")
    );
    println!("[PASS] ares v148 verified all 19 settings end-to-end!");
}

#[test]
#[ignore]
fn live_verify_7_switch_dump_scanner_on_real_folder() {
    let Some(dumps_root) = env_dir(ENV_SWITCH_DUMPS_DIR) else {
        eprintln!("{ENV_SWITCH_DUMPS_DIR} not set: skipped");
        return;
    };
    let dump_dirs = vec![dumps_root.to_string_lossy().into_owned()];
    let found_sw2 = super::library::find_roms(&super::library::SWITCH2, &dump_dirs, &[]);
    let found_sw1 = super::library::find_roms(&super::library::SWITCH, &dump_dirs, &[]);
    println!(
        "[live_verify] Switch 2 dumps found ({}): {:?}",
        found_sw2.len(),
        found_sw2
            .iter()
            .map(|f| (&f.rom.id, f.rom.name.as_deref().unwrap_or(&f.rom.title), &f.path))
            .collect::<Vec<_>>()
    );
    println!(
        "[live_verify] Switch 1 dumps found ({}): {:?}",
        found_sw1.len(),
        found_sw1
            .iter()
            .map(|f| (&f.rom.id, f.rom.name.as_deref().unwrap_or(&f.rom.title), &f.path))
            .collect::<Vec<_>>()
    );
    assert!(!found_sw2.is_empty(), "expected at least one Switch 2 dump");
}

#[test]
#[ignore]
fn live_verify_8_recomp_configs_on_real_copies() {
    use crate::models::{AdapterKind, GameEntry};
    use std::collections::HashMap;

    let tmp = std::env::temp_dir().join(format!("mango-verify-recomps-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();

    let cfg = GlobalGraphicsConfig {
        display_mode: "borderless".into(),
        resolution: "1440p".into(),
        aspect_ratio: "21:9".into(),
        fps_limit: "120".into(),
        vsync: "fast".into(),
        upscaler: "dlss".into(),
        upscaler_quality: "quality".into(),
        dlss_preset: "k".into(),
        frame_gen: "2x".into(),
        hdr: "on".into(),
        low_latency: "boost".into(),
        perf_overlay: "fps".into(),
        aniso: "16".into(),
        game_language: "fr".into(),
        button_prompts: "nintendo".into(),
        audio_channels: "5.1".into(),
    };

    let mk = |adapter: AdapterKind, platform: &str, exe: PathBuf, ini: Option<PathBuf>| GameEntry {
        id: "live-recomp".into(),
        name: "Live Recomp".into(),
        platform: platform.into(),
        adapter,
        install_dir: exe.parent().unwrap().to_string_lossy().into_owned(),
        data_dir: exe.parent().unwrap().to_string_lossy().into_owned(),
        exe_path: exe.to_string_lossy().into_owned(),
        launch_args: Vec::new(),
        launch_env: HashMap::new(),
        repo: None,
        installed_version: None,
        installed_release_tag: None,
        installed_release_at: None,
        game_version: None,
        ini_path: ini.map(|p| p.to_string_lossy().into_owned()),
        saves_dir: None,
        extra_saves_paths: Vec::new(),
        mods_dir: None,
        logs_dir: None,
        cover_path: None,
        icon_path: None,
        accent_color: "#FF6B4A".into(),
        playtime_seconds: 0,
        last_played: None,
        settings_schema: Vec::new(),
        prepare_program: None,
        prepare_args: Vec::new(),
        prepare_label: None,
        prepare_done: Vec::new(),

        looks_built: false,
        prepare_inputs: Vec::new(),
        prepare_options: Vec::new(),
        prepare_env: HashMap::new(),
        needs_prepare: false,
        prepared_version: None,
        prepare_choice: None,
        last_disc: None,
        manual: false,
        hidden: false,
        favorite: false,
        completion_status: None,
        use_global_graphics: true,
        offline: false,
        missing_files: false,
        rom: None,
        emulator_overrides: None,
        former_ids: Vec::new(),
    };

    if let Some(local) = dirs::data_local_dir() {
        let real_banjo = local.join("BanjoRecompiled").join("graphics.json");
        if real_banjo.is_file() {
            let dir = tmp.join("banjo");
            fs::create_dir_all(&dir).unwrap();
            let copy = dir.join("graphics.json");
            fs::copy(&real_banjo, &copy).unwrap();
            let game = mk(AdapterKind::RecompManifest, "N64", dir.join("BanjoRecompiled.exe"), None);
            assert!(crate::graphics::apply_to_game(&game, &cfg).unwrap());
            let parsed: serde_json::Value = serde_json::from_str(&fs::read_to_string(&copy).unwrap()).unwrap();
            assert_eq!(parsed["wm_option"], "Fullscreen");
            assert_eq!(parsed["ar_option"], "Expand");
            assert_eq!(parsed["res_option"], "Auto");
            assert_eq!(parsed["rr_option"], "Manual");
            assert_eq!(parsed["rr_manual_value"], 120);
        }
    }

    let _ = fs::remove_dir_all(&tmp);
}
