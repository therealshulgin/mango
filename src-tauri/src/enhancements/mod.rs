//! Visual & frame-pacing enhancements layered cleanly over launched emulators.
//!
//! Phase 1 (`dlss5`): Community DLSS 5 stack for Windows Vulkan emulators: ReShade 6.8.0+ Add-on as a local
//! explicit Vulkan layer, Deep Fried Chicken, the add-ons the player brings and their NVIDIA NGX DLLs, isolated per
//! process with zero Windows Registry mutations and manifest-tracked cleanup on exit.
//!
//! One frame generation at a time: Deep Fried Chicken's own stays off, and in a game DLSS 5 runs in, the emulator's
//! own (Lichii's) is off too, the player's setting kept in Mango and put back after the game. Deep Fried Chicken pauses
//! its neural rendering under DLSS-G, and runs it on every made-up frame under the others.

pub mod dlss5;

pub use dlss5::{
    replay_pending_dlss5_cleanup, restore_dlss5_session, Dlss5SessionRestore,
};
