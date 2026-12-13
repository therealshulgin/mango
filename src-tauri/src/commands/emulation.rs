//! The emulators, as the settings ask for them.

use crate::emulation;
use tauri::AppHandle;

/// Installs a console's emulator when the player turns it on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(app: AppHandle, console: String) -> Result<(), String> {
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    let progress = format!("engine-{}", pin.id);
    emulation::install_engine(&app, &progress, pin.name, pin).await?;
    // It may be made for a more recent Linux than this one: said now, not at the first game
    #[cfg(not(windows))]
    emulation::gopher64::list_controllers(&emulation::engine::exe_path(pin)).await?;
    Ok(())
}
