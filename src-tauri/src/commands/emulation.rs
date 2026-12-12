//! The N64 emulator engine, as the settings see it.

use crate::emulation::{self, engine};
use crate::models::EmulationStatus;
use tauri::AppHandle;

/// Progress panel id for an install started from the settings.
const ENGINE_PROGRESS_ID: &str = "engine-gopher64";

#[tauri::command]
pub fn emulation_status() -> EmulationStatus {
    let pin = &engine::GOPHER64;
    EmulationStatus {
        engine: pin.name.into(),
        version: pin.version.into(),
        installed: engine::is_installed(pin),
    }
}

/// Installs the engine when the player turns emulation on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(app: AppHandle, console: String) -> Result<EmulationStatus, String> {
    if console != emulation::library::PLATFORM {
        return Err(format!("EMU_ENGINE_FAILED|{console}"));
    }
    let pin = &engine::GOPHER64;
    emulation::install_engine(&app, ENGINE_PROGRESS_ID, pin.name).await?;
    Ok(emulation_status())
}
