//! How a game is shown: in full screen or not, its picture, and the screen it opens on.

use super::*;

/// How one emulated game is shown, from Mango's graphics settings (global, unless the game
/// keeps its own) and the screen it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    pub fullscreen: bool,
    pub widescreen: bool,
    pub vsync: bool,
    pub upscale: u8,
    /// The lines of the picture the player chose; none, and it follows the screen.
    pub height: Option<u32>,
}

pub fn display_for(graphics: &GlobalGraphicsConfig, screen_height: u32) -> Display {
    Display {
        // Borderless and exclusive full screen look the same here: gopher64 draws borderless
        fullscreen: graphics.display_mode != "windowed",
        // gopher64 only knows 4:3 and 16:9; the wider formats keep the original picture
        widescreen: graphics.aspect_ratio == "16:9",
        vsync: graphics.vsync != "off",
        upscale: match graphics.resolution.as_str() {
            "720p" => 2,
            "1080p" | "1440p" | "3440x1440" => 4,
            "2160p" | "5120x1440" => 8,
            _ => gopher64::upscale_for(screen_height),
        },
        height: match graphics.resolution.as_str() {
            "720p" => Some(720),
            "1080p" => Some(1080),
            "1440p" | "3440x1440" | "5120x1440" => Some(1440),
            "2160p" => Some(2160),
            _ => None,
        },
    }
}

/// The screen Mango is on, where its games open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Its rank as Qt programs count them: the main screen is 0, the others follow.
    pub rank: i32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// How much Windows enlarges what is drawn there: 2.5 for 250 %.
    pub scale: f64,
}

impl Default for Screen {
    fn default() -> Self {
        Screen { rank: 0, x: 0, y: 0, width: 1920, height: 1080, scale: 1.0 }
    }
}

pub(super) fn screen_of(app: &AppHandle) -> Screen {
    let main = app.primary_monitor().ok().flatten();
    let its_own = app.get_webview_window("main").and_then(|window| window.current_monitor().ok().flatten());
    // Without a window, there for a game alone: the main one
    let Some(here) = its_own.or_else(|| main.clone()) else {
        return Screen::default();
    };
    let main = main.map(|m| *m.position());
    let mut others = app.available_monitors().unwrap_or_default();
    others.retain(|m| Some(*m.position()) != main);
    let rank = others.iter().position(|m| m.position() == here.position()).map_or(0, |i| i + 1);
    Screen {
        rank: rank as i32,
        x: here.position().x,
        y: here.position().y,
        width: here.size().width,
        height: here.size().height,
        scale: here.scale_factor(),
    }
}

