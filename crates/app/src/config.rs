//! Settings and keys on disk.

use abrakeydabra_core::protocol::DEFAULT_PORT;
use abrakeydabra_core::secure::Identity;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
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
    pub peer_name: String,
    pub peer_key: String,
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

/// `ABRA_DIR` overrides the location, which allows two copies on one machine.
pub fn dir() -> Result<PathBuf> {
    if let Some(d) = std::env::var_os("ABRA_DIR") {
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

    pub fn peer_key(&self) -> Result<[u8; 32]> {
        unhex(&self.peer_key).context("not paired yet; run `abra pair` on both machines first")
    }
}

/// This machine's secret key, created on first use. It lives apart from the
/// settings so that sharing a config file never shares the key.
pub fn identity() -> Result<Identity> {
    let path = dir()?.join("identity.key");
    if let Ok(text) = fs::read_to_string(&path) {
        let (private, public) = text.trim().split_once(' ').context("identity.key is damaged")?;
        return Ok(Identity {
            private: unhex(private).context("identity.key is damaged")?,
            public: unhex(public).context("identity.key is damaged")?,
        });
    }
    let id = Identity::generate()?;
    fs::create_dir_all(dir()?)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600); // only this user may read it
    let mut f = options.open(&path).with_context(|| format!("creating {}", path.display()))?;
    writeln!(f, "{} {}", hex(&id.private), hex(&id.public))?;
    Ok(id)
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trip() {
        let key: [u8; 32] = std::array::from_fn(|i| (i * 9) as u8);
        assert_eq!(unhex(&hex(&key)), Some(key));
        assert_eq!(unhex("zz"), None);
    }

    #[test]
    fn config_round_trip_and_defaults() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap().port, DEFAULT_PORT);
        assert!(toml::from_str::<Config>("port = 1").unwrap().swap_ctrl_cmd);
        assert!(toml::from_str::<Config>("prot = 1").is_err()); // typos are reported
    }
}
