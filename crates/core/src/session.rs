//! One live connection. Three threads cooperate, linked by queues:
//!
//! ```text
//!  OS hook --> Router --queue--> writer thread ~~TCP~~> reader thread --queue--> injector thread
//! ```
//!
//! The hook thread never waits for the network, and a slow network never
//! delays key repeat, because each has a thread of its own.

use crate::apply::{Applier, Injector};
use crate::protocol::{Message, Os, VERSION, coalesce};
use crate::router::Router;
use crate::secure::{SecureReader, SecureWriter};
use anyhow::{Result, bail};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PING_EVERY: Duration = Duration::from_secs(1);
/// No traffic for this long, despite pings, means the peer is gone.
const DEAD_AFTER: Duration = Duration::from_secs(4);

/// Settings that make a socket suitable for input.
pub fn tune(stream: &TcpStream) -> Result<()> {
    // By default TCP holds back small writes hoping to batch them (Nagle's
    // algorithm). Every key press is a small write, so turn that off.
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(DEAD_AFTER))?;
    stream.set_write_timeout(Some(DEAD_AFTER))?;
    Ok(())
}

/// Preferences that apply to input arriving on this machine.
#[derive(Clone, Copy)]
pub struct Feel {
    pub swap_ctrl_cmd: bool,
    pub pointer_speed: f64,
    pub scroll_speed: f64,
}

pub enum Command {
    Feel(Feel),
    /// A session started with a peer running this OS.
    Peer(Os),
    Input(Message),
    ReleaseAll,
}

/// Owns the `Applier`. Runs for the life of the program.
pub fn run_injector<I: Injector>(mut applier: Applier<I>, me: Os, commands: Receiver<Command>) {
    let (mut swap, mut peer) = (false, me);
    loop {
        let wait =
            applier.next_repeat().map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(Instant::now()));
        match commands.recv_timeout(wait) {
            Ok(Command::Peer(os)) => peer = os,
            Ok(Command::Feel(feel)) => {
                swap = feel.swap_ctrl_cmd;
                applier.pointer_speed = feel.pointer_speed;
                applier.scroll_speed = feel.scroll_speed;
            }
            Ok(Command::Input(msg)) => applier.apply(&msg, Instant::now()),
            Ok(Command::ReleaseAll) => applier.release_all(Instant::now()),
            Err(RecvTimeoutError::Timeout) => applier.tick(Instant::now()),
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Ctrl and Cmd only trade places between a Mac and a PC.
        applier.swap_ctrl_cmd = swap && peer != me;
    }
}

/// Exchange names and versions. An answer also proves that the other side is
/// really there: a recording of an old handshake gets this far, but no further.
pub fn greet(reader: &mut SecureReader, writer: &mut SecureWriter, me: Os, my_name: &str) -> Result<(Os, String)> {
    writer.write(&[Message::Hello { version: VERSION, os: me, name: my_name.into() }])?;
    let Message::Hello { version, os, name } = reader.read()? else {
        bail!("peer did not introduce itself");
    };
    if version != VERSION {
        bail!("{name} speaks protocol {version}, this build speaks {VERSION}; update the older one");
    }
    Ok((os, name))
}

/// Runs until the connection ends, then puts everything back as it was. `Ok`
/// means the person at the other computer removed this one.
pub fn run(
    mut reader: SecureReader,
    mut writer: SecureWriter,
    peer: Os,
    router: &Arc<Mutex<Router>>,
    injector: &Sender<Command>,
    on_up: impl FnOnce(),
) -> Result<()> {
    injector.send(Command::Peer(peer))?;

    let (tx, rx) = channel();
    let started = Instant::now();
    router.lock().unwrap().connected(tx.clone());
    on_up();
    let writing = thread::spawn(move || {
        if let Err(e) = write_loop(&mut writer, rx, started) {
            log::debug!("writer stopped: {e:#}");
        }
        // Wakes the reader, which owns the clean-up.
        let _ = writer.stream().shutdown(Shutdown::Both);
    });

    let result = read_loop(&mut reader, router, injector, &tx, started);

    router.lock().unwrap().disconnected();
    injector.send(Command::ReleaseAll)?;
    let _ = reader.stream().shutdown(Shutdown::Both);
    drop(tx); // last sender gone, so the writer thread ends
    let _ = writing.join();
    result
}

fn write_loop(writer: &mut SecureWriter, queue: Receiver<Message>, started: Instant) -> Result<()> {
    let mut next_ping = Instant::now();
    loop {
        let mut batch = match queue.recv_timeout(next_ping.saturating_duration_since(Instant::now())) {
            Ok(first) => vec![first],
            Err(RecvTimeoutError::Timeout) => vec![],
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        batch.extend(queue.try_iter());
        if Instant::now() >= next_ping {
            batch.push(Message::Ping(started.elapsed().as_micros() as u64));
            next_ping = Instant::now() + PING_EVERY;
        }
        writer.write(&coalesce(batch))?;
    }
}

fn read_loop(
    reader: &mut SecureReader,
    router: &Mutex<Router>,
    injector: &Sender<Command>,
    reply: &Sender<Message>,
    started: Instant,
) -> Result<()> {
    let mut trips = Vec::new();
    loop {
        match reader.read::<Message>()? {
            Message::Enter => router.lock().unwrap().peer_entered(),
            Message::Leave => {
                router.lock().unwrap().peer_left();
                injector.send(Command::ReleaseAll)?;
            }
            Message::Ping(t) => reply.send(Message::Pong(t))?,
            Message::Pong(t) => {
                trips.push((started.elapsed().as_micros() as u64).saturating_sub(t) as f64 / 1000.0);
                if trips.len() == 60 {
                    trips.sort_by(f64::total_cmp);
                    log::info!(
                        "network round trip, last minute: typical {:.1} ms, worst {:.1} ms",
                        trips[30],
                        trips[59]
                    );
                    trips.clear();
                }
            }
            Message::Forget => return Ok(()),
            Message::Hello { .. } => bail!("unexpected second hello"),
            input => {
                if router.lock().unwrap().is_controlled() {
                    injector.send(Command::Input(input))?;
                }
            }
        }
    }
}
