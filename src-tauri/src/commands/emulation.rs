//! The N64 emulator engine, as the settings see it.

use crate::emulation::{self, engine};
use crate::models::EmulationStatus;
use tauri::AppHandle;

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
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    let progress = format!("engine-{}", pin.id);
    emulation::install_engine(&app, &progress, pin.name, pin).await?;
    Ok(emulation_status())
}
