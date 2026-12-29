//! Two computers getting to know each other. One person clicks "Connect", both
//! screens show the same number, and it must be confirmed on both. On one alone
//! would not do: that computer would be sure of the other, but not the reverse.

use crate::config::{Config, hex};
use crate::discovery::clean;
use crate::engine::{Cancel, Shared, dial};
use crate::vault::{self, Peer};
use crate::{platform, short};
use abrakeydabra_core::protocol::{PairMessage, VERSION};
use abrakeydabra_core::secure::{self, PublicKey, Role, SecureReader, SecureWriter};
use abrakeydabra_core::session::tune;
use anyhow::{Context, Result, bail};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

/// How long a request stays on screen.
const PATIENCE: Duration = Duration::from_secs(120);
/// The PC should react to a Mac's call within a beacon or two.
const PICK_UP: Duration = Duration::from_secs(10);
/// After "Don't allow", so that nobody can wear a person down.
const QUIET: Duration = Duration::from_secs(20);

pub(crate) enum Say {
    Mine(bool),
    Theirs(bool),
    Gone,
}

/// At most one of these at a time.
pub(crate) struct Pairing {
    /// The key we expect, when the other computer was picked from the list.
    id: Option<String>,
    pub name: String,
    /// Empty until the computers have worked it out.
    pub number: String,
    /// The other computer started this.
    pub asked: bool,
    /// We started this. Both are true when two people click at the same time.
    pub asking: bool,
    /// The person here has compared the numbers and agreed.
    pub decided: bool,
    tell: Option<Sender<Say>>,
    cancel: Arc<Cancel>,
}

impl Pairing {
    /// The id of the computer that should connect to us now.
    pub fn calling(&self) -> Option<&str> {
        self.id.as_deref().filter(|_| !self.asked && self.number.is_empty())
    }
    pub fn answer(&self, yes: bool) {
        if let Some(tell) = &self.tell {
            let _ = tell.send(Say::Mine(yes));
        }
    }
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

impl Shared {
    fn begin(&self, id: Option<String>, name: String, asked: bool) -> Option<Arc<Cancel>> {
        let mut state = self.state();
        if state.pairing.is_some() || (asked && !state.takes_requests()) {
            return None;
        }
        let cancel = Arc::<Cancel>::default();
        state.error = None;
        state.fresh = false;
        state.pairing = Some(Pairing {
            id,
            name,
            number: String::new(),
            asked,
            asking: !asked,
            decided: false,
            tell: None,
            cancel: cancel.clone(),
        });
        drop(state);
        self.changed();
        Some(cancel)
    }

    /// Take the request off the screen, if it is still the same one.
    fn end(&self, cancel: &Arc<Cancel>, result: Result<bool>) {
        cancel.cancel(); // also ends the thread that listens for their answer
        {
            let mut state = self.state();
            if !state.pairing.as_ref().is_some_and(|p| Arc::ptr_eq(&p.cancel, cancel)) {
                return;
            }
            // A stranger's failed attempt is not worth a message, unless the
            // person here already said yes to it.
            let expecting = state.pairing.take().is_some_and(|p| !p.asked || p.decided);
            if let Err(e) = result {
                log::warn!("not paired: {e:#}");
                state.error = expecting.then(|| format!("{e:#}"));
            }
        }
        self.changed();
    }

    pub(crate) fn connect(self: &Arc<Self>, id: &str) {
        let (found, twins) = {
            let state = self.state();
            let Some(found) = state.nearby.iter().find(|n| n.id == id).cloned() else { return };
            let twins = state.nearby.iter().filter(|n| n.name == found.name).count();
            (found, twins)
        };
        // Someone could be posing as the computer you mean.
        if twins > 1 {
            return self.fail(format!(
                "{twins} computers here are called {}. Rename or close the wrong one.",
                short(&found.name)
            ));
        }
        let Some(cancel) = self.begin(Some(id.to_owned()), found.name.clone(), false) else { return };
        if self.dials {
            return self.pair_out(cancel, found.at.ip().to_string(), true);
        }
        *self.ring.lock().unwrap() = Some(found.at);
        self.wake_finder();
        let shared = self.clone();
        thread::spawn(move || {
            thread::sleep(PICK_UP);
            let waiting = shared
                .state()
                .pairing
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(&p.cancel, &cancel) && p.calling().is_some());
            if waiting {
                shared.end(&cancel, Err(anyhow::anyhow!("{} did not answer.", short(&found.name))));
            }
        });
    }

    pub(crate) fn connect_address(self: &Arc<Self>, address: &str) {
        let address = address.trim().to_owned();
        if let Some(cancel) = self.begin(None, address.clone(), false) {
            self.pair_out(cancel, address, true);
        }
    }

    /// The Mac at this address asks us to connect to it.
    pub(crate) fn called(self: &Arc<Self>, id: String, name: String, from: IpAddr) {
        if let Some(cancel) = self.begin(Some(id), name, true) {
            self.pair_out(cancel, from.to_string(), false);
        }
    }

    fn fail(&self, error: String) {
        self.state().error = Some(error);
        self.changed();
    }

    fn pair_out(self: &Arc<Self>, cancel: Arc<Cancel>, address: String, asking: bool) {
        let shared = self.clone();
        thread::spawn(move || {
            let result = (|| {
                let port = shared.state().config.port;
                let stream = dial(&address, port).map_err(|e| {
                    log::warn!("{e:#}");
                    anyhow::anyhow!("Nothing answered at {address}. Is Abrakeydabra open there?")
                })?;
                cancel.watch(&stream)?;
                tune(&stream)?;
                let (reader, writer, key, number) = secure::pair(stream, Role::Dialer, &shared.identity)?;
                let expected = shared.state().pairing.as_ref().and_then(|p| p.id.clone());
                if expected.is_some_and(|id| id != hex(&key)) {
                    bail!("A different computer answered. Try again.");
                }
                shared.agree(reader, writer, key, number, &cancel, asking, &address)
            })();
            shared.end(&cancel, result);
        });
    }

    /// Someone connected to us and wants to pair.
    pub(crate) fn pair_in(self: &Arc<Self>, stream: TcpStream) -> Result<()> {
        let (mut reader, mut writer, key, number) = secure::pair(stream.try_clone()?, Role::Listener, &self.identity)?;
        let id = hex(&key);
        let called = {
            let state = self.state();
            state.pairing.as_ref().filter(|p| p.calling() == Some(&id)).map(|p| p.cancel.clone())
        };
        let asking = called.is_some();
        // The name follows in a moment. Nothing is shown before that.
        let Some(cancel) = called.or_else(|| self.begin(Some(id), String::new(), true)) else {
            writer.write(&[PairMessage::Busy])?;
            // Take in their introduction. Hanging up on something unread makes
            // Windows drop our answer as well, before they have seen it.
            let _ = reader.read::<PairMessage>();
            return Ok(());
        };
        let result = cancel.watch(&stream).and_then(|()| self.agree(reader, writer, key, number, &cancel, asking, ""));
        self.end(&cancel, result);
        Ok(())
    }

    /// Introduce ourselves, show the number, and wait for both sides to agree.
    /// `Ok(false)`: it ended without anything worth telling the person here.
    #[allow(clippy::too_many_arguments)]
    fn agree(
        &self,
        mut reader: SecureReader,
        mut writer: SecureWriter,
        key: PublicKey,
        number: String,
        cancel: &Arc<Cancel>,
        asking: bool,
        address: &str,
    ) -> Result<bool> {
        writer.write(&[PairMessage::Hello { version: VERSION, os: platform::OS, name: self.name.clone(), asking }])?;
        let (version, name, they_ask) = match reader.read()? {
            PairMessage::Hello { version, name, asking, .. } => (version, clean(&name), asking),
            PairMessage::Busy => bail!("It is not taking requests right now. Try again in a moment."),
            _ => bail!("The other computer did not introduce itself."),
        };
        if version != VERSION {
            bail!("The two computers run different versions of Abrakeydabra. Update both.");
        }
        if name.is_empty() || !(asking || they_ask) {
            bail!("The other computer did not introduce itself.");
        }

        let who = short(&name).to_owned();
        // Either may come first, and nothing is saved before both are there.
        let (mut mine, mut theirs) = (false, false);
        let (tell, answers) = channel();
        self.show(cancel, |p| {
            p.name = name.clone();
            p.number = number.clone();
            p.asked = they_ask;
            p.asking = asking;
            p.tell = Some(tell.clone());
        })?;
        log::info!("pairing with {name}");
        reader.stream().set_read_timeout(None)?; // people take longer than networks
        thread::spawn(move || {
            loop {
                let said = match reader.read() {
                    Ok(PairMessage::Allow) => Say::Theirs(true),
                    Ok(PairMessage::Refuse) => Say::Theirs(false),
                    _ => Say::Gone,
                };
                let last = matches!(said, Say::Gone | Say::Theirs(false));
                if tell.send(said).is_err() || last {
                    return;
                }
            }
        });

        let deadline = Instant::now() + PATIENCE;
        while !(mine && theirs) {
            match answers.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Say::Mine(true)) if !mine => {
                    mine = true;
                    writer.write(&[PairMessage::Allow])?;
                    self.show(cancel, |p| p.decided = true)?;
                }
                Ok(Say::Mine(true)) => {}
                Ok(Say::Mine(false)) => {
                    self.state().quiet_until = Some(Instant::now() + QUIET);
                    writer.write(&[PairMessage::Refuse])?;
                    // Only stop talking, and listen until they hang up. Their
                    // "Allow" may be on its way, and when it finds nobody,
                    // Windows takes back our answer before they have read it.
                    let _ = writer.stream().shutdown(Shutdown::Write);
                    let end = Instant::now() + Duration::from_secs(1);
                    while !matches!(
                        answers.recv_timeout(end.saturating_duration_since(Instant::now())),
                        Ok(Say::Gone) | Err(_)
                    ) {}
                    return Ok(false);
                }
                Ok(Say::Theirs(true)) => theirs = true,
                Ok(Say::Theirs(false)) if asking => bail!("{who} didn’t allow it."),
                Ok(Say::Theirs(false)) => bail!("{who} cancelled it."),
                Ok(Say::Gone) if !mine && !asking => return Ok(false), // they changed their mind
                Ok(Say::Gone) => bail!("{who} went away."),
                Err(_) if mine => bail!("Nobody answered on {who}."),
                Err(_) => return Ok(false),
            }
        }
        self.remember(cancel, name, &key, address)?;
        Ok(true)
    }

    fn show(&self, cancel: &Arc<Cancel>, edit: impl FnOnce(&mut Pairing)) -> Result<()> {
        {
            let mut state = self.state();
            edit(state.pairing.as_mut().filter(|p| Arc::ptr_eq(&p.cancel, cancel)).context("cancelled")?);
        }
        self.changed();
        Ok(())
    }

    fn remember(&self, cancel: &Arc<Cancel>, name: String, key: &PublicKey, address: &str) -> Result<()> {
        {
            // Holding the lock means "Cancel" either came first or is too late.
            let mut state = self.state();
            if !state.pairing.as_ref().is_some_and(|p| Arc::ptr_eq(&p.cancel, cancel)) {
                bail!("cancelled");
            }
            let peer = Peer { key: *key, name: name.clone() };
            vault::save(self.owner, &self.identity, Some(&peer))?;
            state.peer = Some(peer);
            state.fresh = true;
            let mut config = Config::load()?;
            config.dial = address.into();
            config.save()?;
            state.config = config;
            state.problem = None;
        }
        log::info!("paired with {name}");
        self.end_session(); // it was with the previous one
        self.redial.ring();
        Ok(())
    }
}
