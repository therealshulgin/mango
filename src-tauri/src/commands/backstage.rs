//! What came while Mango had no page (`crate::backstage`).

use crate::backstage::{self, Waiting};

/// What the page has to settle, told once.
#[tauri::command]
pub fn take_waiting() -> Waiting {
    backstage::take_waiting()
}
