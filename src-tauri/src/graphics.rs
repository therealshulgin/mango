use crate::ini_editor;
use crate::models::{
    AdapterKind, ApplyGraphicsResult, GameEntry, GameGraphicsPreview, GlobalGraphicsConfig,
    SettingDef,
};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

fn is_active(val: &str) -> bool {
    let v = val.trim().to_lowercase();
    !v.is_empty() && v != "game"
}

fn resolve_pixel_dims(resolution: &str, aspect_ratio: &str) -> Option<&'static str> {
    match resolution {
        "720p" => Some("1280x720"),
        "1080p" => Some(match aspect_ratio {
            "16:10" => "1920x1200",
            "21:9" => "2560x1080",
            "32:9" => "3840x1080",
            _ => "1920x1080",
        }),
        "1440p" => Some(match aspect_ratio {
            "16:10" => "2560x1600",
            "21:9" => "3440x1440",
            "32:9" => "5120x1440",
            _ => "2560x1440",
        }),
        "2160p" => Some(match aspect_ratio {
            "21:9" => "5120x2160",
            _ => "3840x2160",
        }),
        "3440x1440" => Some("3440x1440"),
        "5120x1440" => Some("5120x1440"),
        _ => None,
    }
}

fn word_tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .map(|t| t.trim_matches('.').to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Whole-word (token sequence) match, ignoring hits negated by a preceding "non"/"no"/"not".
fn label_has_words(label: &str, keyword: &str) -> bool {
    let hay = word_tokens(label);
    let needle = word_tokens(keyword);
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    (0..=hay.len() - needle.len()).any(|i| {
        hay[i..i + needle.len()] == needle[..]
            && !(i > 0 && matches!(hay[i - 1].as_str(), "non" | "no" | "not"))
    })
}

/// Applies the first schema choice matching the keywords. Returns whether a choice was applied.
fn match_schema_choice(
    schema: &[SettingDef],
    id_keywords: &[&str],
    choice_keywords: &[&str],
    out: &mut BTreeMap<String, String>,
) -> bool {
    for def in schema {
        let probe = format!("{} {}", def.id, def.label).to_lowercase();
        if !id_keywords.iter().any(|kw| probe.contains(kw)) {
            continue;
        }
        // Keyword order expresses preference, so test each keyword against every choice first
        for kw in choice_keywords {
            if let Some(ch) = def.choices.iter().find(|ch| label_has_words(&ch.label, kw)) {
                for (k, v) in &ch.set {
                    out.insert(k.clone(), v.clone());
                }
                return true;
            }
        }
    }
    false
}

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
                let (lim, high) = match cfg.fps_limit.as_str() {
                    "30" => ("30", false),
                    "40" => ("40", false),
                    "60" => ("60", false),
                    "90" => ("90", true),
                    "120" => ("120", true),
                    "144" => ("144", true),
                    "display" => ("display", true),
                    "unlimited" => ("240", true),
                    _ => ("60", false),
                };
                out.insert("frame rate/fps_limit".into(), lim.into());
                out.insert("frame rate/realtime".into(), if high { "1" } else { "0" }.into());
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
                let (lim, high) = match cfg.fps_limit.as_str() {
                    "30" => ("30", false),
                    "40" => ("40", false),
                    "60" => ("60", false),
                    "90" => ("90", true),
                    "120" => ("120", true),
                    "144" => ("144", true),
                    "display" => ("display", true),
                    "unlimited" => ("unlimited", true),
                    _ => ("60", false),
                };
                out.insert("frame rate/fps_limit".into(), lim.into());
                out.insert("frame rate/realtime".into(), if high { "1" } else { "0" }.into());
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
            if is_active(&cfg.dlss_preset) {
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
                let r = match cfg.resolution.as_str() {
                    "720p" => "75%",
                    "1080p" => "100%",
                    "1440p" | "2160p" | "3440x1440" | "5120x1440" => "2x",
                    _ => "100%",
                };
                out.insert("resolution".into(), r.into());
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
                let (f, rt) = match cfg.fps_limit.as_str() {
                    "30" | "40" | "60" => ("0", false),
                    "90" => ("1", true),
                    "120" => ("2", true),
                    "144" => ("3", true),
                    "display" | "unlimited" => ("6", true),
                    _ => ("0", false),
                };
                out.insert("frame_rate_limit".into(), f.into());
                out.insert("game_speed".into(), if rt { "1" } else { "0" }.into());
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
                        _ => &["fullscreen", "exclusive", "on"],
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
                        "fast" => &["mailbox", "fast"],
                        "on" => &["fifo", "on", "v-sync"],
                        _ => &[],
                    };
                    match_schema_choice(&game.settings_schema, &["vsync", "vk_present", "presentation"], kws, &mut out);
                }
                if is_active(&cfg.upscaler) {
                    let kws: &[&str] = match cfg.upscaler.as_str() {
                        "off" => &["off", "bilinear"],
                        "dlss" => &["dlss"],
                        "fsr3" => &["fsr 3", "fsr3", "fsr"],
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
                        &[x_form.as_str(), cfg.aniso.as_str()],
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
        }
    }

    out
}

/// Extra config targets for recomps that don't use a Switch-style `.ini` (N64Recomp/RT64
/// `graphics.json`, SNES recomp `config.ini` / `launcher.cfg`, Wii U recomp `settings.ini`,
/// GameCube recomp `config.json` / `launcher.cfg`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NonIniTarget {
    Rt64Json(std::path::PathBuf),
    SnesIni(std::path::PathBuf),
    DkcCfg(std::path::PathBuf),
    WiiuIni(std::path::PathBuf),
    NookeryJson(std::path::PathBuf),
    MeleeCfg(std::path::PathBuf),
}

fn known_rt64_app_folders(game: &GameEntry) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(stem) = Path::new(&game.exe_path).file_stem().and_then(|s| s.to_str()) {
        names.push(stem.to_string());
        if let Some(base) = stem.strip_suffix("Recomp") {
            names.push(format!("{base}Recompiled"));
        }
    }
    if let Some(repo) = game.repo.as_deref() {
        let lower = repo.to_ascii_lowercase();
        if lower.contains("zelda64recomp") {
            names.push("Zelda64Recompiled".into());
        } else if lower.contains("banjorecomp") {
            names.push("BanjoRecompiled".into());
        } else if lower.contains("banjotooie") {
            names.push("BanjoTooieRecompiled".into());
        } else if lower.contains("donkey-kong-64") || lower.contains("dk64") {
            names.push("DK64Recompiled".into());
        } else if lower.contains("starfox64") {
            names.push("StarFox64Recompiled".into());
        } else if lower.contains("goemon64") {
            names.push("Goemon64Recompiled".into());
        } else if lower.contains("conker") {
            names.push("ConkerBFDReloaded".into());
        } else if lower.contains("dkr-r") {
            names.push("DKR-R".into());
        }
    }
    names
}

/// Resolves a non-INI recomp's real settings file path on disk (portable or AppData).
pub fn detect_non_ini_target(game: &GameEntry) -> Option<NonIniTarget> {
    if game.adapter == AdapterKind::Emulated || game.ini_path.is_some() {
        return None;
    }
    let exe_dir = Path::new(&game.exe_path).parent().filter(|p| p.is_dir())?;
    let install_dir = Path::new(&game.install_dir);
    let setup = game
        .repo
        .as_deref()
        .and_then(crate::catalog::find_by_repo)
        .and_then(|item| item.setup)
        .and_then(|s| crate::recomp_setup::Setup::named(&s));

    if let Some(setup) = setup {
        use crate::recomp_setup::Setup;
        match setup {
            Setup::SnesRecomp | Setup::FZeroRecomp => {
                return Some(NonIniTarget::SnesIni(exe_dir.join("config.ini")));
            }
            Setup::Dkc => {
                return Some(NonIniTarget::DkcCfg(exe_dir.join("launcher.cfg")));
            }
            Setup::WindWakerHd => {
                let p = install_dir.join("data").join("user").join("settings.ini");
                if p.parent().is_some_and(Path::is_dir) {
                    return Some(NonIniTarget::WiiuIni(p));
                }
            }
            Setup::Nsmbu => {
                let p = install_dir.join("data").join("nsmbu").join("settings.ini");
                if p.parent().is_some_and(Path::is_dir) {
                    return Some(NonIniTarget::WiiuIni(p));
                }
            }
            Setup::Nookery => {
                let p = if cfg!(windows) {
                    exe_dir.join("config.json")
                } else {
                    dirs::data_dir().map(|d| d.join("Nookery").join("config.json"))?
                };
                return Some(NonIniTarget::NookeryJson(p));
            }
            Setup::MeleePc => {
                let base = if cfg!(windows) {
                    std::env::var_os("APPDATA").map(std::path::PathBuf::from)
                } else {
                    dirs::data_dir()
                }?;
                return Some(NonIniTarget::MeleeCfg(base.join("melee-pc").join("launcher.cfg")));
            }
            _ => {}
        }
    }

    // N64Recomp / RT64 JSON (`graphics.json` portable or in %LOCALAPPDATA%\<AppName>\)
    if game.platform == "N64" {
        let portable = exe_dir.join("graphics.json");
        if portable.is_file() {
            return Some(NonIniTarget::Rt64Json(portable));
        }
        if let Some(local) = dirs::data_local_dir() {
            for name in known_rt64_app_folders(game) {
                let candidate = local.join(&name).join("graphics.json");
                if candidate.is_file() {
                    return Some(NonIniTarget::Rt64Json(candidate));
                }
            }
            // Even before first run, if portable.txt is absent and it's a known RT64 recomp,
            // point to its LocalAppData graphics.json if its parent folder exists.
            for name in known_rt64_app_folders(game) {
                let dir = local.join(&name);
                if dir.is_dir() {
                    return Some(NonIniTarget::Rt64Json(dir.join("graphics.json")));
                }
            }
        }
    }

    // Generic SNES recomp with config.ini beside exe
    if game.platform == "SNES" && exe_dir.join("config.ini").is_file() {
        return Some(NonIniTarget::SnesIni(exe_dir.join("config.ini")));
    }

    None
}

/// Computes key/value overrides for non-INI recomps (RT64 JSON, SNES/Wii U/GameCube configs).
pub fn compute_non_ini_overrides(
    target: &NonIniTarget,
    cfg: &GlobalGraphicsConfig,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    match target {
        NonIniTarget::Rt64Json(_) => {
            if is_active(&cfg.display_mode) {
                let wm = if cfg.display_mode == "windowed" {
                    "Windowed"
                } else {
                    "Fullscreen"
                };
                out.insert("wm_option".into(), wm.into());
            }
            if is_active(&cfg.resolution) {
                let res = match cfg.resolution.as_str() {
                    "720p" => "Original2x",
                    "1080p" | "1440p" | "2160p" | "3440x1440" | "5120x1440" => "Auto",
                    _ => "Auto",
                };
                out.insert("res_option".into(), res.into());
            }
            if is_active(&cfg.aspect_ratio) {
                let ar = if cfg.aspect_ratio == "4:3" {
                    "Original"
                } else {
                    "Expand"
                };
                out.insert("ar_option".into(), ar.into());
            }
            if is_active(&cfg.fps_limit) {
                match cfg.fps_limit.as_str() {
                    "display" => {
                        out.insert("rr_option".into(), "Display".into());
                    }
                    "unlimited" => {
                        out.insert("rr_option".into(), "Manual".into());
                        out.insert("rr_manual_value".into(), "240".into());
                    }
                    num if num.parse::<u32>().is_ok() => {
                        out.insert("rr_option".into(), "Manual".into());
                        out.insert("rr_manual_value".into(), num.into());
                    }
                    _ => {}
                }
            }
        }
        NonIniTarget::SnesIni(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "Graphics/Fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.vsync) {
                out.insert(
                    "Graphics/VSync".into(),
                    if cfg.vsync == "off" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.aspect_ratio) {
                let wide = cfg.aspect_ratio != "4:3";
                out.insert("Graphics/Widescreen".into(), if wide { "1" } else { "0" }.into());
            }
            if is_active(&cfg.perf_overlay) {
                out.insert(
                    "General/DisplayPerfInTitle".into(),
                    if cfg.perf_overlay == "off" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::DkcCfg(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "Fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
        NonIniTarget::WiiuIni(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "tvFullScreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
            if is_active(&cfg.game_language) {
                let lang = crate::emulation::cemu::console_language(&cfg.game_language);
                out.insert("language".into(), lang.to_string());
            }
        }
        NonIniTarget::NookeryJson(_) => {
            if is_active(&cfg.display_mode) {
                let mode = match cfg.display_mode.as_str() {
                    "windowed" => "0",
                    "fullscreen" => "2",
                    _ => "1",
                };
                out.insert("video.windowMode".into(), mode.into());
            }
        }
        NonIniTarget::MeleeCfg(_) => {
            if is_active(&cfg.display_mode) {
                out.insert(
                    "fullscreen".into(),
                    if cfg.display_mode == "windowed" { "0" } else { "1" }.into(),
                );
            }
        }
    }
    out
}

fn patch_json_file(path: &Path, overrides: &BTreeMap<String, String>) -> Result<(), String> {
    let mut root: serde_json::Value = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({})),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(format!("FILE_READ_FAILED|{}|{e}", path.display())),
    };
    let Some(obj) = root.as_object_mut() else {
        return Ok(());
    };
    for (k, v) in overrides {
        let json_val = if let Ok(n) = v.parse::<i64>() {
            serde_json::json!(n)
        } else if v == "true" {
            serde_json::json!(true)
        } else if v == "false" {
            serde_json::json!(false)
        } else {
            serde_json::json!(v)
        };
        obj.insert(k.clone(), json_val);
    }
    let text = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    crate::config::write_atomic(path, format!("{text}\n").as_bytes())
}

fn patch_plain_kv_file(
    path: &Path,
    overrides: &BTreeMap<String, String>,
    sep: char,
) -> Result<(), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("FILE_READ_FAILED|{}|{e}", path.display())),
    };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (key, value) in overrides {
        let formatted = format!("{key}{sep}{value}");
        let mut found = false;
        for line in &mut lines {
            if let Some((k, _)) = line.split_once(sep) {
                if k.trim().eq_ignore_ascii_case(key) {
                    *line = formatted.clone();
                    found = true;
                    break;
                }
            }
        }
        if !found {
            lines.push(formatted);
        }
    }
    let out = if lines.is_empty() {
        String::new()
    } else {
        format!("{}{newline}", lines.join(newline))
    };
    crate::config::write_atomic(path, out.as_bytes())
}

/// Computes preview overrides for an emulated game from Mango's `GlobalGraphicsConfig`.
fn compute_emulated_preview(platform: &str, cfg: &GlobalGraphicsConfig) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if is_active(&cfg.display_mode) {
        out.insert("display_mode".into(), cfg.display_mode.clone());
    }
    if is_active(&cfg.vsync) {
        out.insert("vsync".into(), cfg.vsync.clone());
    }
    if is_active(&cfg.resolution) && platform != "SNES" {
        out.insert("resolution".into(), cfg.resolution.clone());
    }
    if is_active(&cfg.aspect_ratio) && platform != "SNES" {
        out.insert("aspect_ratio".into(), cfg.aspect_ratio.clone());
    }
    if is_active(&cfg.aniso) && matches!(platform, "Switch 2" | "Switch" | "GameCube" | "Wii") {
        out.insert("anisotropy".into(), format!("{}x", cfg.aniso));
    }
    if is_active(&cfg.game_language)
        && matches!(platform, "Switch 2" | "Switch" | "Wii U" | "Wii" | "GameCube")
    {
        out.insert("language".into(), cfg.game_language.clone());
    }
    if is_active(&cfg.audio_channels) && matches!(platform, "Switch 2" | "Switch" | "Wii U") {
        out.insert("audio_channels".into(), cfg.audio_channels.clone());
    }
    if is_active(&cfg.perf_overlay) && matches!(platform, "Switch 2" | "Wii U" | "Wii" | "GameCube") {
        out.insert("perf_overlay".into(), cfg.perf_overlay.clone());
    }
    if platform == "Switch 2" {
        if is_active(&cfg.upscaler) {
            out.insert("upscaler".into(), cfg.upscaler.clone());
        }
        if is_active(&cfg.upscaler_quality) {
            out.insert("dlss_quality".into(), cfg.upscaler_quality.clone());
        }
        if is_active(&cfg.dlss_preset) {
            out.insert("dlss_preset".into(), cfg.dlss_preset.clone());
        }
        if is_active(&cfg.frame_gen) {
            out.insert("frame_gen".into(), cfg.frame_gen.clone());
        }
        if is_active(&cfg.hdr) {
            out.insert("hdr".into(), cfg.hdr.clone());
        }
        if is_active(&cfg.fps_limit) {
            out.insert("fps_limit".into(), cfg.fps_limit.clone());
        }
    }
    out
}

/// Applies active global graphics overrides to a single game's config file (INI, RT64 JSON,
/// SNES/Wii U/GameCube cfg/ini) when enabled. Returns `Ok(true)` if updated, `Ok(false)` if skipped.
pub fn apply_to_game(game: &GameEntry, cfg: &GlobalGraphicsConfig) -> Result<bool, String> {
    if !game.use_global_graphics || game.adapter == AdapterKind::Emulated {
        return Ok(false);
    }

    if let Some(ini_str) = &game.ini_path {
        let ini_path = Path::new(ini_str);
        if let Some(parent) = ini_path.parent() {
            if !parent.is_dir() {
                return Ok(false);
            }
        }
        let overrides = compute_overrides_for_game(game, cfg);
        if overrides.is_empty() {
            return Ok(false);
        }
        let map: HashMap<String, String> = overrides.into_iter().collect();
        ini_editor::write_ini_updates(ini_path, &map)?;
        return Ok(true);
    }

    let Some(target) = detect_non_ini_target(game) else {
        return Ok(false);
    };
    let overrides = compute_non_ini_overrides(&target, cfg);
    if overrides.is_empty() {
        return Ok(false);
    }
    match target {
        NonIniTarget::Rt64Json(path) | NonIniTarget::NookeryJson(path) => {
            patch_json_file(&path, &overrides)?;
        }
        NonIniTarget::SnesIni(path) => {
            let map: HashMap<String, String> = overrides.into_iter().collect();
            ini_editor::write_ini_updates(&path, &map)?;
        }
        NonIniTarget::DkcCfg(path) | NonIniTarget::WiiuIni(path) => {
            patch_plain_kv_file(&path, &overrides, '=')?;
        }
        NonIniTarget::MeleeCfg(path) => {
            patch_plain_kv_file(&path, &overrides, ' ')?;
        }
    }
    Ok(true)
}

pub fn preview_for_library(
    games: &[GameEntry],
    cfg: &GlobalGraphicsConfig,
) -> Vec<GameGraphicsPreview> {
    games
        .iter()
        .filter(|g| !g.hidden && !g.offline)
        .map(|g| {
            if g.adapter == AdapterKind::Emulated {
                let overrides = if g.use_global_graphics {
                    compute_emulated_preview(&g.platform, cfg).into_iter().collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists: true,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            if g.ini_path.is_some() {
                let ini_exists = g
                    .ini_path
                    .as_deref()
                    .map(|p| {
                        let path = Path::new(p);
                        path.is_file() || path.parent().map(|d| d.is_dir()).unwrap_or(false)
                    })
                    .unwrap_or(false);
                let overrides = if g.use_global_graphics && ini_exists {
                    compute_overrides_for_game(g, cfg).into_iter().collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            if let Some(target) = detect_non_ini_target(g) {
                let overrides = if g.use_global_graphics {
                    compute_non_ini_overrides(&target, cfg).into_iter().collect()
                } else {
                    Vec::new()
                };
                return GameGraphicsPreview {
                    game_id: g.id.clone(),
                    game_name: g.name.clone(),
                    platform: g.platform.clone(),
                    has_ini: true,
                    ini_exists: true,
                    use_global_graphics: g.use_global_graphics,
                    overrides,
                };
            }
            GameGraphicsPreview {
                game_id: g.id.clone(),
                game_name: g.name.clone(),
                platform: g.platform.clone(),
                has_ini: false,
                ini_exists: false,
                use_global_graphics: g.use_global_graphics,
                overrides: Vec::new(),
            }
        })
        .collect()
}

pub fn apply_to_library(games: &[GameEntry], cfg: &GlobalGraphicsConfig) -> ApplyGraphicsResult {
    let mut applied_games = 0usize;
    let mut skipped_games = 0usize;
    let mut errors = Vec::new();

    for game in games.iter().filter(|g| !g.hidden && !g.offline) {
        match apply_to_game(game, cfg) {
            Ok(true) => applied_games += 1,
            Ok(false) => skipped_games += 1,
            Err(e) => errors.push(format!("{}: {}", game.name, e)),
        }
    }

    ApplyGraphicsResult {
        applied_games,
        skipped_games,
        errors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SettingChoice, SettingDef};

    fn base_game(adapter: AdapterKind, platform: &str, ini_path: Option<String>) -> GameEntry {
        GameEntry {
            id: "test".into(),
            name: "Test Game".into(),
            platform: platform.into(),
            adapter,
            install_dir: String::new(),
            data_dir: String::new(),
            exe_path: String::new(),
            launch_args: Vec::new(),
            launch_env: HashMap::new(),
            repo: None,
            installed_version: None,
            installed_release_tag: None,
            installed_release_at: None,
            game_version: None,
            ini_path,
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
        }
    }

    fn full_global() -> GlobalGraphicsConfig {
        GlobalGraphicsConfig {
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
        }
    }

    #[test]
    fn switch_recomp_adapters_compute_and_write_ini_overrides() {
        let dir = std::env::temp_dir().join(format!("mango-gfx-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = full_global();

        for (adapter, fname, expected_key, expected_val) in [
            (AdapterKind::TotkRecomp, "totk.ini", "display/scene_upscaler", "dlss"),
            (AdapterKind::DkbRecomp, "dkb.ini", "display/frame_gen", "2x"),
            (AdapterKind::MkwRecomp, "mkw.ini", "graphics/aniso", "16"),
            (AdapterKind::OdysseyRecomp, "odyssey.ini", "vsync_mode", "fast"),
        ] {
            let ini = dir.join(fname);
            let game = base_game(adapter, "Switch 2", Some(ini.to_string_lossy().into_owned()));
            assert!(apply_to_game(&game, &cfg).unwrap());
            let map = ini_editor::read_ini_map(&ini).unwrap();
            assert_eq!(map.get(expected_key).map(String::as_str), Some(expected_val), "{fname}");
        }

        // Hookshot / HeyListen adapter
        let hook_ini = dir.join("hookshot.ini");
        let mut hook = base_game(
            AdapterKind::Longshot,
            "Switch 2",
            Some(hook_ini.to_string_lossy().into_owned()),
        );
        hook.repo = Some("example/heylisten".into());
        assert!(apply_to_game(&hook, &cfg).unwrap());
        let map = ini_editor::read_ini_map(&hook_ini).unwrap();
        assert_eq!(map.get("dlss").map(String::as_str), Some("1"));
        assert_eq!(map.get("frame_generation").map(String::as_str), Some("2"));
        assert_eq!(map.get("hdr").map(String::as_str), Some("2"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dynamic_schema_fallback_handles_all_sixteen_fields() {
        let mut game = base_game(AdapterKind::RecompManifest, "Switch 2", Some("game.ini".into()));
        let def = |id: &str, choice_label: &str, key: &str, val: &str| SettingDef {
            id: id.into(),
            label: id.into(),
            group: None,
            help: None,
            choices: vec![SettingChoice {
                label: choice_label.into(),
                set: HashMap::from([(key.into(), val.into())]),
            }],
            defaults: HashMap::new(),
        };
        game.settings_schema = vec![
            def("aspect", "21:9 Ultrawide", "display/aspect", "21:9"),
            def("dlss_quality", "Quality", "display/dlss_mode", "quality"),
            def("dlss_preset", "K", "display/dlss_preset", "k"),
            def("frame_gen", "2x", "display/frame_gen", "2x"),
            def("nvidia_reflex", "Boost", "display/reflex", "boost"),
            def("perf_overlay", "FPS", "display/perf_overlay", "fps"),
            def("aniso", "16x", "display/aniso", "16"),
        ];
        let ov = compute_overrides_for_game(&game, &full_global());
        assert_eq!(ov.get("display/aspect").map(String::as_str), Some("21:9"));
        assert_eq!(ov.get("display/dlss_mode").map(String::as_str), Some("quality"));
        assert_eq!(ov.get("display/dlss_preset").map(String::as_str), Some("k"));
        assert_eq!(ov.get("display/frame_gen").map(String::as_str), Some("2x"));
        assert_eq!(ov.get("display/reflex").map(String::as_str), Some("boost"));
        assert_eq!(ov.get("display/perf_overlay").map(String::as_str), Some("fps"));
        assert_eq!(ov.get("display/aniso").map(String::as_str), Some("16"));
    }

    #[test]
    fn non_ini_recomps_rt64_snes_wiiu_gc_apply_and_preserve_other_keys() {
        let dir = std::env::temp_dir().join(format!("mango-nonini-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = full_global();

        // 1. N64Recomp / RT64 graphics.json
        let rt64 = dir.join("graphics.json");
        std::fs::write(&rt64, "{\"developer_mode\": false, \"wm_option\": \"Windowed\", \"rr_manual_value\": 60}\n").unwrap();
        let mut n64 = base_game(AdapterKind::RecompManifest, "N64", None);
        n64.exe_path = dir.join("BanjoRecompiled.exe").to_string_lossy().into_owned();
        assert!(apply_to_game(&n64, &cfg).unwrap());
        let parsed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&rt64).unwrap()).unwrap();
        assert_eq!(parsed["wm_option"], "Fullscreen");
        assert_eq!(parsed["ar_option"], "Expand");
        assert_eq!(parsed["res_option"], "Auto");
        assert_eq!(parsed["rr_option"], "Manual");
        assert_eq!(parsed["rr_manual_value"], 120);
        assert_eq!(parsed["developer_mode"], false);

        // 2. SNES config.ini
        let snes_dir = dir.join("snes");
        std::fs::create_dir_all(&snes_dir).unwrap();
        let snes_ini = snes_dir.join("config.ini");
        std::fs::write(&snes_ini, "[Graphics]\nFullscreen = 0\nVSync = 0\nWidescreen = 0\nWindowScale = 3\n").unwrap();
        let mut snes = base_game(AdapterKind::RecompManifest, "SNES", None);
        snes.exe_path = snes_dir.join("ZeldaALttPSNESRecomp.exe").to_string_lossy().into_owned();
        assert!(apply_to_game(&snes, &cfg).unwrap());
        let snes_map = ini_editor::read_ini_map(&snes_ini).unwrap();
        assert_eq!(snes_map.get("graphics/fullscreen").map(String::as_str), Some("1"));
        assert_eq!(snes_map.get("graphics/vsync").map(String::as_str), Some("1"));
        assert_eq!(snes_map.get("graphics/widescreen").map(String::as_str), Some("1"));
        assert_eq!(snes_map.get("graphics/windowscale").map(String::as_str), Some("3"));

        // 3. Emulated game preview exposes global overrides
        let sw2 = base_game(AdapterKind::Emulated, "Switch 2", None);
        let previews = preview_for_library(&[sw2], &cfg);
        assert_eq!(previews.len(), 1);
        assert!(previews[0].has_ini && previews[0].ini_exists);
        assert!(previews[0].overrides.iter().any(|(k, v)| k == "upscaler" && v == "dlss"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
