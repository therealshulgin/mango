//! The emulators, as the settings and the games ask for them.

use crate::emulation;
use tauri::AppHandle;

/// Installs a console's emulator when the player turns it on, so the first game starts at once.
#[tauri::command]
pub async fn install_emulation_engine(app: AppHandle, console: String) -> Result<(), String> {
    let pin = emulation::engine_for(&console).ok_or_else(|| format!("EMU_ENGINE_FAILED|{console}"))?;
    let progress = format!("engine-{}", pin.id);
    emulation::install_engine(&app, &progress, pin.name, pin).await?;
    emulation::check_runtime(pin)?;
    // It may be made for a more recent Linux than this one: said now, not at the first game
    #[cfg(not(windows))]
    emulation::gopher64::list_controllers(&emulation::engine::exe_path(pin)).await?;
    Ok(())
}

/// Installs the Visual C++ runtime a console's emulator needs, once the player agreed to.
#[cfg(windows)]
#[tauri::command]
pub async fn install_vcredist(app: AppHandle, engine: String) -> Result<(), String> {
    let pin = [&emulation::engine::DOLPHIN].into_iter().find(|pin| pin.name == engine);
    let pin = pin.ok_or_else(|| format!("EMU_ENGINE_FAILED|{engine}"))?;
    emulation::vcredist::install(&app, pin.vc_runtime).await
}
