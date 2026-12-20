//! The overrides a Switch-style `.ini` gets from Mango's global graphics settings.

use super::*;

/// Computes the exact INI key/value overrides for a given game based on Mango's GlobalGraphicsConfig.
/// Every option set to `"game"` is omitted so the game's own setting remains untouched.
pub fn compute_overrides_for_game(
    game: &GameEntry,
    cfg: &GlobalGraphicsConfig,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if game.ini_path.is_none() {
        return out;
    }

    let is_hookshot = game
        .ini_path
        .as_deref()
        .map(|p| p.to_lowercase().contains("hookshot"))
        .unwrap_or(false)
        || game
            .repo
            .as_deref()
            .map(|r| r.to_lowercase().contains("heylisten"))
            .unwrap_or(false);

    match game.adapter {
        AdapterKind::TotkRecomp => {
            if is_active(&cfg.display_mode) {
                let fs = if cfg.display_mode == "windowed" { "0" } else { "1" };
                out.insert("display/fullscreen".into(), fs.into());
            }
            if let Some(dims) = resolve_pixel_dims(&cfg.resolution, &cfg.aspect_ratio) {
                out.insert("display/output_res".into(), dims.into());
                out.insert("display/window_size".into(), dims.into());
            }
            if is_active(&cfg.aspect_ratio) {
                out.insert("display/aspect".into(), "fit".into());
            }
            if is_active(&cfg.fps_limit) {
                let limit = match cfg.fps_limit.as_str() {
                    known @ ("30" | "40" | "60" | "90" | "120" | "144" | "display") => known,
                    "unlimited" => "240",
                    _ => "60",
                };
                out.insert("frame rate/fps_limit".into(), limit.into());
                // The game's speed follows the clock, as it does by itself: without it, the game slows down with
                // its picture, and several of its fixes are off (REC-03)
                out.insert("frame rate/realtime".into(), "1".into());
            }
            if is_active(&cfg.vsync) {
                let v = match cfg.vsync.as_str() {
                    "off" => "immediate",
                    "fast" => "mailbox",
                    "on" => "fifo",
                    _ => "mailbox",
                };
                out.insert("display/vk_present".into(), v.into());
            }
            if is_active(&cfg.upscaler) {
                let u = match cfg.upscaler.as_str() {
                    "off" => "off",
                    "dlss" => "dlss",
                    "fsr3" => "fsr3",
                    "fsr4" => "fsr4",
                    _ => "off",
                };
                out.insert("display/scene_upscaler".into(), u.into());
            }
            if is_active(&cfg.upscaler_quality) {
                let q = match cfg.upscaler_quality.as_str() {
                    "native" => "dlaa",
                    "quality" => "quality",
                    "balanced" => "balanced",
                    "performance" => "performance",
                    "ultra_performance" => "ultra_performance",
                    _ => "quality",
                };
                out.insert("display/dlss".into(), q.into());
            }
            if is_active(&cfg.dlss_preset) {
                let p = match cfg.dlss_preset.as_str() {
                    "default" => "default",
                    "k" => "k",
                    "j" => "j",
                    "m" => "m",
                    "l" => "l",
                    "e" => "e",
                    _ => "default",
                };
                out.insert("display/dlss_preset".into(), p.into());
            }
            if is_active(&cfg.frame_gen) {
                let fg = if cfg.frame_gen == "off" { "off" } else { "fsr3" };
                out.insert("frame rate/frame_gen".into(), fg.into());
            }
            if is_active(&cfg.hdr) {
                out.insert(
                    "display/hdr".into(),
                    if cfg.hdr == "on" { "1" } else { "0" }.into(),
                );
            }
            if is_active(&cfg.low_latency) {
                let r = match cfg.low_latency.as_str() {
                    "off" => "off",
                    "on" => "on",
                    "boost" => "boost",
                    _ => "off",
                };
                out.insert("display/reflex".into(), r.into());
            }
            if is_active(&cfg.perf_overlay) {
                let o = match cfg.perf_overlay.as_str() {
                    "off" => "off",
                    "fps" => "fps",
                    "full" => "full",
                    _ => "off",
                };
                out.insert("display/perf_overlay".into(), o.into());
            }
            if is_active(&cfg.aniso) {
                out.insert("display/aniso".into(), cfg.aniso.clone());
            }
            if is_active(&cfg.game_language) {
                out.insert("language/lang".into(), cfg.game_language.clone());
                let menu_lang = match cfg.game_language.as_str() {
                    "en-US" | "en-GB" => "en",
                    other => other,
                };
                out.insert("language/menu_lang".into(), menu_lang.into());
            }
            if is_active(&cfg.button_prompts) {
                let p = match cfg.button_prompts.as_str() {
                    "nintendo" => "nintendo",
                    "xbox" => "xbox",
                    "playstation" => "playstation",
                    "pc" => "pc",
                    _ => "nintendo",
                };
                out.insert("input/prompts".into(), p.into());
            }
            if is_active(&cfg.audio_channels) {
                let a = match cfg.audio_channels.as_str() {
                    "auto" => "auto",
                    "stereo" => "stereo",
                    "5.1" => "5.1",
                    _ => "auto",
                };
                out.insert("audio/audio_channels".into(), a.into());
            }
        }

        AdapterKind::DkbRecomp => {
            if is_active(&cfg.display_mode) {
                let (wm, fs) = match cfg.display_mode.as_str() {
                    "windowed" => ("windowed", "0"),
                    "borderless" => ("borderless", "1"),
                    "fullscreen" => ("fullscreen", "1"),
                    _ => ("borderless", "1"),
                };
                out.insert("display/window_mode".into(), wm.into());
                out.insert("display/fullscreen".into(), fs.into());
            }
            if let Some(dims) = resolve_pixel_dims(&cfg.resolution, &cfg.aspect_ratio) {
                out.insert("display/output_res".into(), dims.into());
                out.insert("display/window_size".into(), dims.into());
            }
            if is_active(&cfg.aspect_ratio) {
                out.insert("display/aspect".into(), "fit".into());
            }
            if is_active(&cfg.fps_limit) {
                let limit = match cfg.fps_limit.as_str() {
                    known @ ("30" | "40" | "60" | "90" | "120" | "144" | "display" | "unlimited") => known,
                    _ => "60",
                };
                out.insert("frame rate/fps_limit".into(), limit.into());
                // Its real-time step is off by itself, at 60. Above it needs it, and below it holds no limit without
                // ("a 30 fps limit still ran at 60", runtime/frame_rate.c) (REC-03)
                out.insert("frame rate/realtime".into(), if limit == "60" { "0" } else { "1" }.into());
            }
            if is_active(&cfg.vsync) {
                let v = match cfg.vsync.as_str() {
                    "off" => "immediate",
                    "fast" => "mailbox",
                    "on" => "fifo",
                    _ => "mailbox",
                };
                out.insert("display/vk_present".into(), v.into());
            }
            if is_active(&cfg.upscaler) {
                // DKB has no true "off" upscaler: plain FSR at native scale is the closest match
                let from_schema = cfg.upscaler == "off"
                    && match_schema_choice(
                        &game.settings_schema,
                        &["upscal"],
                        &["off", "native", "none", "bilinear"],
                        &mut out,
                    );
                if !from_schema {
                    let u = match cfg.upscaler.as_str() {
                        "off" => "fsr",
                        "dlss" => "dlss",
                        "fsr3" => "fsr3",
                        "fsr4" => "fsr4",
                        _ => "fsr",
                    };
                    out.insert("display/upscaler".into(), u.into());
                }
            }
            if is_active(&cfg.upscaler_quality) {
                let q = match cfg.upscaler_quality.as_str() {
                    "native" => "dlaa",
                    "quality" => "quality",
                    "balanced" => "balanced",
                    "performance" => "performance",
                    "ultra_performance" => "ultra_performance",
                    _ => "auto",
                };
                out.insert("display/dlss_mode".into(), q.into());
            }
            if is_active(&cfg.frame_gen) {
                let fg = match cfg.frame_gen.as_str() {
                    "off" => "off",
                    "auto" => "auto",
                    "2x" => "2x",
                    "3x" => "3x",
                    "4x" => "4x",
                    _ => "off",
                };
                out.insert("display/frame_gen".into(), fg.into());
            }
            if is_active(&cfg.hdr) {
                out.insert(
                    "display/hdr".into(),
                    if cfg.hdr == "on" { "1" } else { "0" }.into(),
                );
            }
            if is_active(&cfg.low_latency) {
                out.insert(
                    "frame rate/antilag".into(),
                    if cfg.low_latency == "off" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.perf_overlay) {
                let o = match cfg.perf_overlay.as_str() {
                    "off" => "off",
                    "fps" => "fps",
                    "full" => "full",
                    _ => "off",
                };
                out.insert("display/perf_overlay".into(), o.into());
            }
            if is_active(&cfg.game_language) {
                out.insert("language/lang".into(), cfg.game_language.clone());
            }
            if is_active(&cfg.button_prompts) {
                let p = match cfg.button_prompts.as_str() {
                    "nintendo" => "nintendo",
                    "xbox" => "xbox",
                    "playstation" => "playstation",
                    "pc" => "keyboard",
                    _ => "auto",
                };
                out.insert("input/pad_prompts".into(), p.into());
            }
            if is_active(&cfg.audio_channels) {
                let a = match cfg.audio_channels.as_str() {
                    "auto" => "auto",
                    "stereo" => "stereo",
                    "5.1" => "5.1",
                    _ => "auto",
                };
                out.insert("audio/audio_channels".into(), a.into());
            }
        }

        AdapterKind::MkwRecomp => {
            if is_active(&cfg.display_mode) {
                let fs = if cfg.display_mode == "windowed" { "0" } else { "1" };
                out.insert("display/fullscreen".into(), fs.into());
            }
            if is_active(&cfg.resolution) {
                let (res_h, win_sz, forced_aspect) = match cfg.resolution.as_str() {
                    "720p" => ("720", "1280x720", None),
                    "1080p" => ("1080", "1920x1080", None),
                    "1440p" => ("1440", "2560x1440", None),
                    "2160p" => ("2160", "3840x2160", None),
                    "3440x1440" => ("1440", "3440x1440", Some("21:9")),
                    "5120x1440" => ("1440", "5120x1440", Some("32:9")),
                    _ => ("original", "1920x1080", None),
                };
                out.insert("display/resolution".into(), res_h.into());
                out.insert("display/window_size".into(), win_sz.into());
                if let Some(a) = forced_aspect {
                    out.insert("display/aspect".into(), a.into());
                }
            }
            if is_active(&cfg.aspect_ratio) {
                let a = match cfg.aspect_ratio.as_str() {
                    "16:9" => "16:9",
                    "21:9" => "21:9",
                    "32:9" => "32:9",
                    "16:10" | "auto" => "window",
                    _ => "16:9",
                };
                out.insert("display/aspect".into(), a.into());
            }
            if is_active(&cfg.fps_limit) {
                let f = match cfg.fps_limit.as_str() {
                    "30" => "30",
                    "40" | "60" => "60",
                    _ => "auto",
                };
                out.insert("display/fps".into(), f.into());
            }
            if is_active(&cfg.vsync) {
                let v = match cfg.vsync.as_str() {
                    "off" => "immediate",
                    "fast" => "mailbox",
                    "on" => "fifo",
                    _ => "mailbox",
                };
                out.insert("display/vk_present".into(), v.into());
            }
            if is_active(&cfg.upscaler) {
                let kws: &[&str] = match cfg.upscaler.as_str() {
                    "off" => &["bilinear", "off"],
                    "dlss" => &["dlss"],
                    "fsr3" => &["fsr 3", "fsr3", "fsr"],
                    "fsr4" => &["fsr 4", "fsr4"],
                    _ => &[],
                };
                if !match_schema_choice(&game.settings_schema, &["upscal"], kws, &mut out) {
                    let u = match cfg.upscaler.as_str() {
                        "off" => "bilinear",
                        "dlss" => "dlss",
                        "fsr4" => "fsr4",
                        _ => "fsr",
                    };
                    out.insert("display/upscaler".into(), u.into());
                }
            }
            // `mkw.exe` takes default, j, k, l and m (REC-10)
            if is_active(&cfg.dlss_preset) && cfg.dlss_preset != "e" {
                out.insert("display/dlss_preset".into(), cfg.dlss_preset.clone());
            }
            if is_active(&cfg.hdr) {
                out.insert(
                    "display/hdr".into(),
                    if cfg.hdr == "on" { "auto" } else { "off" }.into(),
                );
            }
            if is_active(&cfg.aniso) {
                out.insert("graphics/aniso".into(), cfg.aniso.clone());
            }
        }

        AdapterKind::OdysseyRecomp => {
            if is_active(&cfg.display_mode) {
                let wm = match cfg.display_mode.as_str() {
                    "windowed" => "windowed",
                    "borderless" => "borderless",
                    "fullscreen" => "exclusive",
                    _ => "borderless",
                };
                out.insert("window_mode".into(), wm.into());
            }
            if is_active(&cfg.resolution) {
                // What it draws, against the screen it fills: its whole resolution, or less. Twice that was 8K on a
                // 4K screen (REC-10)
                let drawn = if cfg.resolution == "720p" { "75%" } else { "100%" };
                out.insert("resolution".into(), drawn.into());
            }
            if is_active(&cfg.aspect_ratio) {
                let a = match cfg.aspect_ratio.as_str() {
                    "16:9" => "16:9",
                    "16:10" => "16:10",
                    "21:9" => "21:9",
                    "32:9" => "32:9",
                    "auto" => "fill",
                    _ => "16:9",
                };
                out.insert("aspect".into(), a.into());
            }
            if is_active(&cfg.fps_limit) {
                let from_schema = matches!(cfg.fps_limit.as_str(), "30" | "40")
                    && match_schema_choice(
                        &game.settings_schema,
                        &["frame_rate", "fps", "frame rate"],
                        &[cfg.fps_limit.as_str()],
                        &mut out,
                    );
                if !from_schema {
                    let f = match cfg.fps_limit.as_str() {
                        "30" | "40" | "60" => "60",
                        "90" => "90",
                        "120" => "120",
                        "144" => "144",
                        _ => "display",
                    };
                    out.insert("frame_rate".into(), f.into());
                }
            }
            if is_active(&cfg.vsync) {
                let v = match cfg.vsync.as_str() {
                    "off" => "off",
                    "fast" => "fast",
                    "on" => "on",
                    _ => "off",
                };
                out.insert("vsync_mode".into(), v.into());
            }
        }

        _ if is_hookshot => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.resolution) {
                let r = match cfg.resolution.as_str() {
                    "720p" | "1080p" => Some("3"),
                    "1440p" | "3440x1440" => Some("1"),
                    "2160p" => Some("2"),
                    "5120x1440" => Some("4"),
                    _ => None,
                };
                if let Some(rv) = r {
                    out.insert("output_res".into(), rv.into());
                }
            }
            if is_active(&cfg.aspect_ratio) {
                out.insert(
                    "ultrawide".into(),
                    if cfg.aspect_ratio == "16:9" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.fps_limit) {
                let limit = match cfg.fps_limit.as_str() {
                    "90" => "1",
                    "120" => "2",
                    "144" => "3",
                    "display" | "unlimited" => "6",
                    _ => "0",
                };
                out.insert("frame_rate_limit".into(), limit.into());
                // In real time, as it is by itself: one step a picture slowed the game down below 60 (REC-03)
                out.insert("game_speed".into(), "1".into());
            }
            if is_active(&cfg.vsync) {
                match cfg.vsync.as_str() {
                    "off" => {
                        out.insert("vsync".into(), "0".into());
                    }
                    "fast" => {
                        out.insert("vsync".into(), "1".into());
                        out.insert("vsync_mode".into(), "2".into());
                    }
                    "on" => {
                        out.insert("vsync".into(), "1".into());
                        out.insert("vsync_mode".into(), "1".into());
                    }
                    _ => {}
                }
            }
            if is_active(&cfg.upscaler) {
                let u = match cfg.upscaler.as_str() {
                    "off" => "6",
                    "dlss" => "1",
                    "fsr3" => "3",
                    "fsr4" => "4",
                    _ => "0",
                };
                out.insert("dlss".into(), u.into());
            }
            if is_active(&cfg.upscaler_quality) {
                let q = match cfg.upscaler_quality.as_str() {
                    "native" => "7",
                    "quality" => "3",
                    "balanced" => "5",
                    "performance" => "4",
                    "ultra_performance" => "6",
                    _ => "0",
                };
                out.insert("resolution".into(), q.into());
            }
            if is_active(&cfg.dlss_preset) {
                let m = match cfg.dlss_preset.as_str() {
                    "k" | "j" => "0",
                    "m" => "1",
                    "l" => "2",
                    "default" => "3",
                    "e" => "4",
                    _ => "3",
                };
                out.insert("dlss_model".into(), m.into());
            }
            if is_active(&cfg.frame_gen) {
                let fg = match cfg.frame_gen.as_str() {
                    "off" => "0",
                    "auto" => "1",
                    "2x" => "2",
                    "3x" => "3",
                    "4x" => "4",
                    _ => "0",
                };
                out.insert("frame_generation".into(), fg.into());
            }
            if is_active(&cfg.hdr) {
                out.insert(
                    "hdr".into(),
                    if cfg.hdr == "on" { "2" } else { "0" }.into(),
                );
            }
            if is_active(&cfg.low_latency) {
                let r = match cfg.low_latency.as_str() {
                    "off" => "0",
                    "on" => "1",
                    "boost" => "2",
                    _ => "0",
                };
                out.insert("nvidia_reflex".into(), r.into());
            }
            if is_active(&cfg.perf_overlay) {
                let p = match cfg.perf_overlay.as_str() {
                    "off" => "0",
                    "fps" => "1",
                    "full" => "2",
                    _ => "0",
                };
                out.insert("fps_counter".into(), p.into());
            }
            if is_active(&cfg.audio_channels) {
                let a = match cfg.audio_channels.as_str() {
                    "auto" => "0",
                    "stereo" => "1",
                    "5.1" => "2",
                    _ => "0",
                };
                out.insert("audio_output".into(), a.into());
            }
        }

        // Dynamic fallback for any future `recomplauncher.json` game using its own declared settings schema
        _ => {
            if !game.settings_schema.is_empty() {
                if is_active(&cfg.display_mode) {
                    let kws: &[&str] = match cfg.display_mode.as_str() {
                        "windowed" => &["windowed", "off"],
                        "borderless" => &["borderless", "fullscreen", "on"],
                        _ => &["exclusive", "fullscreen", "on"],
                    };
                    match_schema_choice(
                        &game.settings_schema,
                        &["fullscreen", "window"],
                        kws,
                        &mut out,
                    );
                }
                if is_active(&cfg.resolution) {
                    let kws: &[&str] = match cfg.resolution.as_str() {
                        "720p" => &["720"],
                        "1080p" => &["1080"],
                        "1440p" => &["1440"],
                        "2160p" => &["2160", "4k"],
                        "3440x1440" => &["3440"],
                        "5120x1440" => &["5120"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(
                            &game.settings_schema,
                            &["output_res", "resolution"],
                            kws,
                            &mut out,
                        );
                    }
                }
                if is_active(&cfg.fps_limit) {
                    let kws: &[&str] = match cfg.fps_limit.as_str() {
                        "display" => &["display", "refresh", "monitor"],
                        "unlimited" => &["unlimited"],
                        other => &[other],
                    };
                    match_schema_choice(&game.settings_schema, &["fps", "frame rate"], kws, &mut out);
                }
                if is_active(&cfg.vsync) {
                    let kws: &[&str] = match cfg.vsync.as_str() {
                        "off" => &["off", "immediate"],
                        "fast" => &["mailbox", "fast", "low latency"],
                        "on" => &["fifo", "on", "v-sync"],
                        _ => &[],
                    };
                    match_schema_choice(&game.settings_schema, &["vsync", "vk_present", "presentation"], kws, &mut out);
                }
                if is_active(&cfg.upscaler) {
                    let kws: &[&str] = match cfg.upscaler.as_str() {
                        "off" => &["off", "bilinear"],
                        "dlss" => &["dlss"],
                        // FSR 1 is another thing, which Savage Wind's manifest alone offers (REC-09)
                        "fsr3" => &["fsr 3", "fsr 3.1", "fsr3"],
                        "fsr4" => &["fsr 4", "fsr4"],
                        _ => &[],
                    };
                    match_schema_choice(&game.settings_schema, &["upscal"], kws, &mut out);
                }
                if is_active(&cfg.hdr) {
                    let kws: &[&str] = if cfg.hdr == "on" {
                        &["on", "auto", "game's own"]
                    } else {
                        &["off"]
                    };
                    match_schema_choice(&game.settings_schema, &["hdr"], kws, &mut out);
                }
                if is_active(&cfg.game_language) {
                    let kws: &[&str] = match cfg.game_language.as_str() {
                        "fr" => &["français", "french"],
                        "en-US" => &["english (us)", "english"],
                        "en-GB" => &["english (uk)", "english"],
                        "de" => &["deutsch", "german"],
                        "es" => &["español", "spanish"],
                        "it" => &["italiano", "italian"],
                        "ja" => &["日本語", "japanese"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["language", "lang"], kws, &mut out);
                    }
                }
                if is_active(&cfg.button_prompts) {
                    let kws: &[&str] = match cfg.button_prompts.as_str() {
                        "nintendo" => &["nintendo", "switch"],
                        "xbox" => &["xbox"],
                        "playstation" => &["playstation", "ps"],
                        "pc" => &["pc", "keyboard"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["prompt", "button"], kws, &mut out);
                    }
                }
                if is_active(&cfg.aspect_ratio) {
                    let kws: &[&str] = match cfg.aspect_ratio.as_str() {
                        "16:9" => &["16:9"],
                        "16:10" => &["16:10"],
                        "21:9" => &["21:9", "ultrawide"],
                        "32:9" => &["32:9", "super ultrawide"],
                        "auto" => &["auto", "fit", "fill", "window"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["aspect", "ultrawide"], kws, &mut out);
                    }
                }
                if is_active(&cfg.upscaler_quality) {
                    let kws: &[&str] = match cfg.upscaler_quality.as_str() {
                        "native" => &["dlaa", "native"],
                        "quality" => &["quality"],
                        "balanced" => &["balanced"],
                        "performance" => &["performance"],
                        "ultra_performance" => &["ultra performance", "ultra_performance"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["dlss", "quality", "upscal"], kws, &mut out);
                    }
                }
                if is_active(&cfg.dlss_preset) {
                    let kws: &[&str] = match cfg.dlss_preset.as_str() {
                        "default" => &["default", "auto"],
                        other => &[other],
                    };
                    match_schema_choice(&game.settings_schema, &["preset", "dlss_model"], kws, &mut out);
                }
                if is_active(&cfg.frame_gen) {
                    let kws: &[&str] = match cfg.frame_gen.as_str() {
                        "off" => &["off", "disabled"],
                        "auto" => &["auto", "on", "fsr3"],
                        other => &[other],
                    };
                    match_schema_choice(&game.settings_schema, &["frame_gen", "frame gen"], kws, &mut out);
                }
                if is_active(&cfg.low_latency) {
                    let kws: &[&str] = match cfg.low_latency.as_str() {
                        "off" => &["off", "disabled"],
                        "boost" => &["boost", "on"],
                        "on" => &["on", "enabled"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["reflex", "antilag", "latency"], kws, &mut out);
                    }
                }
                if is_active(&cfg.perf_overlay) {
                    let kws: &[&str] = match cfg.perf_overlay.as_str() {
                        "off" => &["off", "none"],
                        "fps" => &["fps", "simple"],
                        "full" => &["full", "detailed"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["overlay", "fps_counter", "perf"], kws, &mut out);
                    }
                }
                if is_active(&cfg.aniso) {
                    let x_form = format!("{}x", cfg.aniso);
                    match_schema_choice(
                        &game.settings_schema,
                        &["aniso"],
                        // Or a switch alone (New Super Mario Bros. U)
                        &[x_form.as_str(), cfg.aniso.as_str(), "on"],
                        &mut out,
                    );
                }
                if is_active(&cfg.audio_channels) {
                    let kws: &[&str] = match cfg.audio_channels.as_str() {
                        "auto" => &["auto"],
                        "stereo" => &["stereo", "stéréo"],
                        "5.1" => &["5.1", "surround"],
                        _ => &[],
                    };
                    if !kws.is_empty() {
                        match_schema_choice(&game.settings_schema, &["audio", "speaker"], kws, &mut out);
                    }
                }
            }
            // Savage Wind's window, which its manifest does not declare: `fullscreen = 1` at the top of
            // savagewind.ini (its `fullscreen_mode` left to it)
            if is_active(&cfg.display_mode) && is_savage_wind(game) {
                let full = cfg.display_mode != "windowed";
                out.insert("fullscreen".into(), if full { "1" } else { "0" }.into());
            }
        }
    }

    out
}

/// Savage Wind (Breath of the Wild), started by `savagewind.exe` and set by its `savagewind.ini`.
fn is_savage_wind(game: &GameEntry) -> bool {
    let program = Path::new(&game.exe_path).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    program.eq_ignore_ascii_case("savagewind")
        || game.repo.as_deref().is_some_and(|repo| repo.to_ascii_lowercase().contains("savagewind"))
}
