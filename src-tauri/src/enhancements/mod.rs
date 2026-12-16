//! Visual & frame-pacing enhancements layered cleanly over launched emulators.
//!
//! Phase 1 (`dlss5`): Community DLSS 5 stack for Windows Vulkan emulators
//! (ReShade 6.8.0+ Add-on local explicit Vulkan layer + Deep Fried Chicken + DLSS5-Feeder
//! + LumeniteFX + user-supplied NVIDIA NGX DLLs), isolated per process with zero Windows
//! Registry mutations and manifest-tracked cleanup on exit.
//!
//! Phase 2 (future): Universal Frame Generation (`framegen` — HSF / Lossless Scaling) plugs
//! into the same per-launch lifecycle (`trusted_env` + session restore journal).

pub mod dlss5;

pub use dlss5::{
    replay_pending_dlss5_cleanup, restore_dlss5_session, Dlss5SessionRestore,
};
