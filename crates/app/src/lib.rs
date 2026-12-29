//! Two front ends share this: `abra` (terminal) and `abrakeydabra` (menu bar
//! on a Mac, tray on Windows).

pub mod config;
pub mod discovery;
pub mod engine;
pub mod icon;
mod pairing;
pub mod platform;
pub mod update;
pub mod vault;

/// "MacBook-Air.local" is an address; people want the name.
pub fn short(name: &str) -> &str {
    name.strip_suffix(".local").unwrap_or(name)
}
