//! The only code that talks to an operating system. Each file provides:
//! `OS`, `machine_name`, `prepare`, `missing_permissions`, `Local`, `Input` and
//! `capture`.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// Stamped on every event we create, so our own hook can tell it from real
/// input. Without it, injected input would be captured and sent straight back.
const MAGIC: i64 = 0x6162_7261; // "abra"
