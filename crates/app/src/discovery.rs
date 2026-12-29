//! Finds the other computer, so nobody has to type an address.
//!
//! The PC calls out to the whole network ("broadcast") and Macs answer it. It
//! is never the other way around, because Windows asks an alarming firewall
//! question about any program that waits for strangers, but lets answers to its
//! own calls through.
//!
//! Nothing here is trusted. Anyone on the network can send any of this, so it
//! only says where to look; the handshakes decide who is really there.

use crate::config::hex;
use crate::engine::{Nearby, Shared};
use crate::platform;
use abrakeydabra_core::protocol::Os;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

/// How often to call out while someone may be looking at the list.
const EVERY: Duration = Duration::from_secs(2);
/// And while only the known computer is missing, which can take days.
const PATIENT: Duration = Duration::from_secs(5);
/// Several lost packets in a row are normal on Wi-Fi.
const FORGET_AFTER: Duration = Duration::from_secs(16);
/// Keeps a flood of made-up computers from filling the screen.
const MOST: usize = 8;

#[derive(Serialize, Deserialize)]
struct Beacon {
    abrakeydabra: u8,
    /// This computer's public key.
    id: String,
    os: Os,
    name: String,
    /// True from the PC. Macs ignore each other's beacons with this.
    dials: bool,
    /// The person at the Mac clicked "Connect" on the computer with this id.
    /// Only the PC can open a connection, so this asks it to.
    #[serde(default)]
    call: Option<String>,
}

pub(crate) fn run(shared: &Arc<Shared>) {
    let mut told = String::new();
    while !shared.stopping.load(Ordering::SeqCst) {
        if let Err(e) = look(shared) {
            let problem = format!("{e:#}");
            if told != problem {
                log::warn!("cannot look for other computers: {problem}");
                told = problem;
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Runs until the port changes in the settings or something breaks.
fn look(shared: &Arc<Shared>) -> Result<()> {
    let port = shared.state().config.port;
    // Port 0 means "any free one". Only the Mac's has to be known in advance.
    let own_port = if shared.dials { 0 } else { port };
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, own_port)).with_context(|| format!("port {own_port}"))?;
    socket.set_broadcast(true)?;
    *shared.finder.lock().unwrap() = Some((Ipv4Addr::LOCALHOST, socket.local_addr()?.port()).into());
    let mut called = None::<Instant>;
    let mut buf = [0u8; 1024];
    loop {
        let (active, every, calling) = {
            let state = shared.state();
            if state.config.port != port || shared.stopping.load(Ordering::SeqCst) {
                return Ok(());
            }
            let active = state.browsing || state.connected.is_none();
            let every = if state.browsing || state.peer.is_none() { EVERY } else { PATIENT };
            (active, every, state.calling().map(str::to_owned))
        };
        let beacon = serde_json::to_vec(&Beacon {
            abrakeydabra: 1,
            id: hex(&shared.identity.public),
            os: platform::OS,
            name: shared.name.clone(),
            dials: shared.dials,
            call: calling,
        })?;
        if active && called.is_none_or(|t| t.elapsed() >= every) {
            called = Some(Instant::now());
            call_out(shared, &socket, &beacon, port);
        }
        if active && let Some(to) = shared.ring.lock().unwrap().take() {
            let _ = socket.send_to(&beacon, to); // do not wait for its next beacon
        }
        // Sleep until there is something to do. While connected that is nothing
        // at all; `wake_finder` says when it changes.
        let wait = match called {
            Some(t) if active => Some(every.saturating_sub(t.elapsed()).max(Duration::from_millis(1))),
            _ if shared.state().nearby.is_empty() => None,
            _ => Some(FORGET_AFTER),
        };
        socket.set_read_timeout(wait)?;
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Ok(b) = serde_json::from_slice::<Beacon>(&buf[..n])
                    && b.dials != shared.dials
                    && active
                {
                    if !shared.dials {
                        let _ = socket.send_to(&beacon, from);
                    }
                    heard(shared, b, from);
                }
            }
            // Windows reports a refusal by some earlier destination here.
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset) => {}
            Err(e) => return Err(e.into()),
        }
        let forgot = {
            let mut state = shared.state();
            let before = state.nearby.len();
            state.nearby.retain(|n| n.seen.elapsed() < FORGET_AFTER);
            state.nearby.len() != before
        };
        if forgot {
            shared.changed();
        }
    }
}

/// The address that means "everyone" (255.255.255.255) leaves through one
/// network only, often the wrong one. So use each network's own.
fn call_out(shared: &Arc<Shared>, socket: &UdpSocket, beacon: &[u8], port: u16) {
    let mut blocked = false;
    for interface in if_addrs::get_if_addrs().unwrap_or_default() {
        let if_addrs::IfAddr::V4(v4) = interface.addr else { continue };
        // Two copies on one machine should not bother the network.
        let to = match shared.one_machine {
            true => Some(v4.ip).filter(Ipv4Addr::is_loopback),
            false => v4.broadcast.filter(|_| !v4.ip.is_loopback()),
        };
        // A Mac hears only PCs. It calls out anyway, because that makes macOS
        // ask for permission, and tells us when the answer was no.
        if let Some(to) = to
            && let Err(e) = socket.send_to(beacon, (to, port))
        {
            blocked |= cfg!(target_os = "macos") && e.kind() == ErrorKind::HostUnreachable;
        }
    }
    let changed = std::mem::replace(&mut shared.state().blocked, blocked) != blocked;
    if changed {
        shared.changed();
    }
}

fn heard(shared: &Arc<Shared>, beacon: Beacon, from: SocketAddr) {
    let me = hex(&shared.identity.public);
    let name = clean(&beacon.name);
    if beacon.id == me || beacon.id.len() != 64 || name.is_empty() {
        return;
    }
    let new = {
        let mut state = shared.state();
        let found = Nearby { id: beacon.id.clone(), name: name.clone(), os: beacon.os, at: from, seen: Instant::now() };
        let room = state.nearby.len() < MOST;
        match state.nearby.iter_mut().find(|n| n.id == found.id) {
            Some(old) => {
                let same = old.name == found.name && old.at.ip() == found.at.ip();
                *old = found;
                !same
            }
            None if room => {
                state.nearby.push(found);
                state.nearby.sort_by(|a, b| a.name.cmp(&b.name));
                true
            }
            None => false,
        }
    };
    if new {
        shared.redial.ring();
        shared.changed();
    }
    if beacon.call == Some(me) {
        shared.called(beacon.id, name, from.ip());
    }
}

/// Names come from strangers: no line breaks, no characters that reverse the
/// text around them, and no walls of text.
pub(crate) fn clean(name: &str) -> String {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    name.chars().filter(|c| !odd(*c)).take(63).collect::<String>().trim().to_owned()
}

/// Where other computers can reach this one.
pub fn my_addresses() -> Vec<String> {
    let mut all: Vec<_> = if_addrs::get_if_addrs().unwrap_or_default();
    all.sort_by(|a, b| a.name.cmp(&b.name)); // en0, the main one on a Mac, comes first
    let ips = all.into_iter().filter(|i| !i.name.starts_with("utun") && !i.name.starts_with("bridge")).map(|i| i.ip());
    ips.filter(|ip| matches!(ip, IpAddr::V4(v4) if v4.is_private())).map(|ip| ip.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_strangers_are_cleaned() {
        assert_eq!(clean(" Sam's\nMac\u{202e} "), "Sam'sMac");
        assert_eq!(clean(&"x".repeat(500)).len(), 63);
    }
}
