//! Settings on disk. Nothing in here is secret or decides who is trusted; see
//! `vault` for that.

use abrakeydabra_core::protocol::DEFAULT_PORT;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Press on either keyboard to switch.
    pub hotkey: String,
    /// Cmd on the Mac acts as Ctrl on Windows, and the reverse.
    pub swap_ctrl_cmd: bool,
    /// How fast the *other* machine's pointer and wheel feel on this one.
    pub pointer_speed: f64,
    pub scroll_speed: f64,
    pub port: u16,
    /// Address to dial. Empty: wait for the other machine to dial us.
    pub dial: String,
    /// Written by early versions. Not used, because any program can write here.
    #[serde(skip_serializing)]
    peer_name: String,
    #[serde(skip_serializing)]
    peer_key: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: "ctrl+alt+space".into(),
            swap_ctrl_cmd: true,
            pointer_speed: 1.0,
            scroll_speed: 1.0,
            port: DEFAULT_PORT,
            dial: String::new(),
            peer_name: String::new(),
            peer_key: String::new(),
        }
    }
}

/// Switches for tests and development. They do not exist in release builds:
/// another program could start the real app, which has permission to control
/// this computer, with settings of its own.
///
/// * `ABRA_DIR`: keep everything here, which allows two copies on one machine
/// * `ABRA_ROLE`: `dial` or `listen`; both computers are then this one
/// * `ABRA_CAPTURE=off`: leave the real keyboard alone
pub fn testing(name: &str) -> Option<OsString> {
    if cfg!(debug_assertions) { std::env::var_os(name) } else { None }
}

pub fn dir() -> Result<PathBuf> {
    if let Some(d) = testing("ABRA_DIR") {
        return Ok(d.into());
    }
    let (var, rest) =
        if cfg!(windows) { ("APPDATA", "abrakeydabra") } else { ("HOME", "Library/Application Support/abrakeydabra") };
    Ok(PathBuf::from(std::env::var_os(var).with_context(|| format!("{var} is not set"))?).join(rest))
}

pub fn file() -> Result<PathBuf> {
    Ok(dir()?.join("config.toml"))
}

/// What the menu bar or tray app did since it last started.
pub fn log_file() -> Result<PathBuf> {
    Ok(dir()?.join("abra.log"))
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = file()?;
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("in {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<PathBuf> {
        fs::create_dir_all(dir()?)?;
        let path = file()?;
        fs::write(&path, toml::to_string_pretty(self)?)?;
        Ok(path)
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_defaults() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap().port, DEFAULT_PORT);
        assert!(toml::from_str::<Config>("port = 1").unwrap().swap_ctrl_cmd);
        assert!(toml::from_str::<Config>("prot = 1").is_err()); // typos are reported
        // From an early version: still readable, but not kept.
        let old = toml::from_str::<Config>("peer_key = 'ab'").unwrap();
        assert!(!toml::to_string_pretty(&old).unwrap().contains("peer"));
    }
}
