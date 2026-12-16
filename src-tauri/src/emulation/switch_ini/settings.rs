//! Each choice of Mango's settings, as Eden and Lichii write it in their files.

/// Converts UI FSR sharpness percentage (`0..=100`, 100 = sharpest) to Lichii/Eden's inverted
/// `fsr_sharpening_slider` (`0..=200`, 0 = 100% sharp, 200 = 0% sharp).
pub fn fsr_sharpness_to_raw(percent: u8) -> u16 {
    let clamped = u16::from(percent.min(100));
    200 - 2 * clamped
}

pub fn resolution_setup_index(choice: &str, global_res: &str) -> u8 {
    let effective = if choice == "global" {
        match global_res {
            "720p" => "1x",
            "1080p" => "1x",
            "1440p" | "3440x1440" | "5120x1440" => "1.5x",
            "2160p" => "2x",
            _ => "1x",
        }
    } else {
        choice
    };
    match effective {
        "0.25x" => 0,
        "0.5x" => 1,
        "0.75x" => 2,
        "1x" => 3,
        "1.25x" => 4,
        "1.5x" => 5,
        "2x" => 6,
        "3x" => 7,
        "4x" => 8,
        "5x" => 9,
        "6x" => 10,
        _ => 3,
    }
}

pub fn aspect_ratio_index(choice: &str, global_aspect: &str) -> u8 {
    let effective = if choice == "global" {
        match global_aspect {
            "16:9" => "16:9",
            "16:10" => "16:10",
            "21:9" | "32:9" => "21:9",
            "auto" => "stretch",
            _ => "16:9",
        }
    } else {
        choice
    };
    match effective {
        "4:3" => 1,
        "21:9" => 2,
        "16:10" => 3,
        "stretch" => 4,
        _ => 0,
    }
}

pub fn fullscreen_mode_index(choice: &str, global_display: &str) -> u8 {
    let effective = if choice == "global" {
        if global_display == "fullscreen" {
            "exclusive"
        } else {
            "borderless"
        }
    } else {
        choice
    };
    u8::from(effective == "exclusive")
}

pub fn wants_fullscreen(choice: &str, global_display: &str) -> bool {
    match choice {
        "on" => true,
        "off" => false,
        _ => global_display != "windowed",
    }
}

pub fn vsync_mode_index(choice: &str, global_vsync: &str) -> u8 {
    let effective = if choice == "global" {
        match global_vsync {
            "off" => "off",
            "fast" => "mailbox",
            "on" => "fifo",
            _ => "fifo",
        }
    } else {
        choice
    };
    match effective {
        "off" | "immediate" => 0,
        "mailbox" => 1,
        "fifo_relaxed" => 3,
        _ => 2,
    }
}

pub fn anisotropy_index(choice: &str, global_aniso: &str) -> u8 {
    let effective = if choice == "global" {
        match global_aniso {
            "4" => "4x",
            "8" => "8x",
            "16" => "16x",
            _ => "auto",
        }
    } else {
        choice
    };
    match effective {
        "default" => 1,
        "2x" => 2,
        "4x" => 3,
        "8x" => 4,
        "16x" => 5,
        _ => 0,
    }
}

pub fn language_index(choice: &str, global_lang: &str, app_lang: &str) -> u8 {
    let raw = if choice == "global" {
        if global_lang == "game" {
            app_lang
        } else {
            global_lang
        }
    } else {
        choice
    };
    match raw {
        "ja" => 0,
        "en-US" => 1,
        "fr" => 2,
        "de" => 3,
        "it" => 4,
        "es" => 5,
        "zh" => 6,
        "ko" => 7,
        "nl" => 8,
        "pt" => 9,
        "ru" => 10,
        "en-GB" => 12,
        "fr-CA" => 13,
        "pl" => 18,
        "en" => 1,
        _ => match raw.split('-').next().unwrap_or("") {
            "ja" => 0,
            "fr" => 2,
            "de" => 3,
            "it" => 4,
            "es" => 5,
            "zh" => 6,
            "ko" => 7,
            "nl" => 8,
            "pt" => 9,
            "ru" => 10,
            _ => 1,
        },
    }
}

pub fn region_index(choice: &str) -> u8 {
    match choice {
        "japan" => 0,
        "usa" => 1,
        "europe" => 2,
        "australia" => 3,
        "china" => 4,
        "korea" => 5,
        "taiwan" => 6,
        _ => 2,
    }
}

pub fn audio_mode_index(choice: &str, global_audio: &str) -> u8 {
    let effective = if choice == "global" {
        match global_audio {
            "stereo" => "stereo",
            "5.1" => "surround",
            _ => "stereo",
        }
    } else {
        choice
    };
    match effective {
        "mono" => 0,
        "surround" => 2,
        _ => 1,
    }
}

pub fn cpu_accuracy_index(choice: &str) -> u8 {
    match choice {
        "accurate" => 1,
        "unsafe" => 2,
        "paranoid" => 3,
        _ => 0,
    }
}

pub fn memory_layout_index(choice: &str) -> u8 {
    match choice {
        "6gb" => 1,
        "8gb" => 2,
        "10gb" => 3,
        "12gb" => 4,
        _ => 0,
    }
}

pub fn dma_accuracy_index(choice: &str) -> u8 {
    match choice {
        "unsafe" => 1,
        "safe" => 2,
        _ => 0,
    }
}

pub fn astc_decode_index(choice: &str) -> u8 {
    match choice {
        "cpu" => 0,
        "cpu_async" => 2,
        _ => 1,
    }
}

pub fn astc_recompression_index(choice: &str) -> u8 {
    match choice {
        "uncompressed" => 0,
        "bc1" => 1,
        _ => 2,
    }
}

pub fn vram_usage_index(choice: &str) -> u8 {
    u8::from(choice == "aggressive")
}

pub fn nvdec_index(choice: &str) -> u8 {
    match choice {
        "off" => 0,
        "cpu" => 1,
        _ => 2,
    }
}

pub fn frame_pacing_index(choice: &str) -> u8 {
    match choice {
        "30" => 1,
        "60" => 2,
        "90" => 3,
        "120" => 4,
        _ => 0,
    }
}

pub fn dyna_state_index(choice: &str) -> u8 {
    match choice {
        "disabled" => 0,
        "eds1" => 1,
        "eds3" => 3,
        _ => 2,
    }
}

pub fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

