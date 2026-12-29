//! Runs the app in the background and reports what it is doing. Knows nothing
//! about windows or terminals.

use crate::config::{self, Config, hex};
use crate::pairing::Pairing;
use crate::vault::{self, Owner, Peer};
use crate::{discovery, platform, short};
use abrakeydabra_core::apply::Applier;
use abrakeydabra_core::keys::Hotkey;
use abrakeydabra_core::keys::Usage;
use abrakeydabra_core::protocol::Os;
use abrakeydabra_core::router::{LocalMachine, Router};
use abrakeydabra_core::secure::{self, Identity, PublicKey, Role};
use abrakeydabra_core::session::{self, Command, Feel, tune};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::fs::File;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// The panel draws exactly this; `ui/panel.js` explains the names.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    Nearby,
    /// The person here clicked "Connect" and must compare the number.
    Confirm,
    /// The other computer clicked "Connect"; the person here must decide.
    Asked,
    /// Done here, waiting for the other computer.
    Asking,
    Waiting,
    Connected,
}

#[derive(Clone, Serialize)]
pub struct Nearby {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "os_name")]
    pub os: Os,
    #[serde(skip)]
    pub(crate) at: SocketAddr,
    #[serde(skip)]
    pub(crate) seen: Instant,
}

fn os_name<S: serde::Serializer>(os: &Os, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(if *os == Os::Mac { "mac" } else { "windows" })
}

#[derive(Clone, Serialize)]
pub struct Status {
    pub link: Link,
    pub peer: String,
    /// The paired computer, also while talking to another one.
    pub known: Option<String>,
    pub nearby: Vec<Nearby>,
    /// On both screens while pairing.
    pub number: String,
    /// Why waiting for the known computer will not help.
    pub problem: Option<String>,
    /// Why the last attempt to pair failed.
    pub error: Option<String>,
    /// The last attempt to pair succeeded.
    pub fresh: bool,
    pub controlling: bool,
    pub controlled: bool,
    /// This computer asked to pair, so the other one says "Allow", not "It Matches".
    pub asking: bool,
    /// False until the OS lets us see input.
    pub capturing: bool,
    /// The permissions that are in the way, as macOS calls them.
    pub missing: Vec<&'static str>,
}

/// Called whenever `status()` may have changed.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Lets one thread interrupt another that is waiting on the network.
#[derive(Default)]
pub(crate) struct Cancel {
    cancelled: AtomicBool,
    stream: Mutex<Option<TcpStream>>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(s) = self.stream.lock().unwrap().take() {
            let _ = s.shutdown(Shutdown::Both); // makes a blocked read return
        }
    }
    /// Register the socket in use, so that `cancel` can close it.
    pub fn watch(&self, stream: &TcpStream) -> Result<()> {
        let mut slot = self.stream.lock().unwrap();
        if self.cancelled.load(Ordering::SeqCst) {
            bail!("cancelled");
        }
        *slot = Some(stream.try_clone()?);
        Ok(())
    }
}

/// Wakes a thread that has nothing to do. Looking again and again for news
/// would keep the processor from resting, all day long.
#[derive(Default)]
pub(crate) struct Bell {
    rung: Mutex<bool>,
    heard: Condvar,
}

impl Bell {
    pub fn ring(&self) {
        *self.rung.lock().unwrap() = true;
        self.heard.notify_one();
    }
    /// Until it rings, or has rung since the last time.
    fn wait(&self) {
        let rung = self.rung.lock().unwrap();
        *self.heard.wait_while(rung, |r| !*r).unwrap() = false;
    }
    fn wait_at_most(&self, limit: Duration) {
        let rung = self.rung.lock().unwrap();
        *self.heard.wait_timeout_while(rung, limit, |r| !*r).unwrap().0 = false;
    }
}

/// Everything the threads tell each other. Never held while calling out.
pub(crate) struct State {
    pub config: Config,
    /// The one computer we trust.
    pub peer: Option<Peer>,
    pub connected: Option<String>,
    pub problem: Option<String>,
    pub error: Option<String>,
    pub nearby: Vec<Nearby>,
    pub pairing: Option<Pairing>,
    /// The person is looking at the list of computers.
    pub browsing: bool,
    /// macOS does not let us use the network.
    pub blocked: bool,
    /// The last attempt to pair succeeded.
    pub fresh: bool,
    pub quiet_until: Option<Instant>,
}

impl State {
    pub fn peer_key(&self) -> Option<PublicKey> {
        self.peer.as_ref().map(|p| p.key)
    }
    pub fn calling(&self) -> Option<&str> {
        self.pairing.as_ref().and_then(Pairing::calling)
    }
    /// While everything works, strangers do not get to pop up questions.
    pub fn takes_requests(&self) -> bool {
        (self.browsing || self.connected.is_none()) && self.quiet_until.is_none_or(|t| Instant::now() > t)
    }
}

pub(crate) struct Shared {
    pub identity: Identity,
    pub owner: Owner,
    pub name: String,
    /// The PC connects to the Mac, because opening a connection *out* of
    /// Windows does not trigger its firewall question.
    pub dials: bool,
    /// Both computers are really this one, as in the tests.
    pub one_machine: bool,
    pub stopping: AtomicBool,
    /// Discovery should send a beacon here at once.
    pub ring: Mutex<Option<SocketAddr>>,
    /// Where discovery listens, to wake it up.
    pub finder: Mutex<Option<SocketAddr>>,
    /// There is a new reason to try to reach the known computer.
    pub redial: Bell,
    state: Mutex<State>,
    session: Mutex<Arc<Cancel>>,
    /// Held by the one live session.
    turn: Mutex<()>,
    router: Arc<Mutex<Router>>,
    injector: Sender<Command>,
    capturing: AtomicBool,
    missing: Mutex<Vec<&'static str>>,
    notify: Notify,
}

impl Shared {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
    pub fn changed(&self) {
        self.wake_finder();
        (self.notify)();
    }
    /// Discovery waits for packets, so an empty one from ourselves makes it look
    /// at what it should be doing now.
    pub fn wake_finder(&self) {
        let finder = *self.finder.lock().unwrap();
        if let Some(at) = finder
            && let Ok(socket) = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        {
            let _ = socket.send_to(&[], at);
        }
    }
    pub fn end_session(&self) {
        self.session.lock().unwrap().cancel();
        self.changed();
    }
    fn set_problem(&self, problem: Option<String>) {
        if self.state().problem != problem {
            if let Some(p) = &problem {
                log::warn!("not connected: {p}; retrying");
            }
            self.state().problem = problem;
            self.changed();
        }
    }
}

/// Without input to send there is no reason to hide the pointer here.
struct HandsOff;
impl LocalMachine for HandsOff {
    fn park_pointer(&mut self) {}
    fn unpark_pointer(&mut self) {}
    fn is_down(&self, _: Usage) -> bool {
        false
    }
}

/// Held while running, so a second copy cannot fight over the keyboard.
pub struct OnlyCopy(#[allow(dead_code)] File);

impl OnlyCopy {
    pub fn new() -> Result<Self> {
        std::fs::create_dir_all(config::dir()?)?;
        let lock = File::create(config::dir()?.join("running.lock"))?;
        if lock.try_lock().is_err() {
            bail!("Abrakeydabra is already running");
        }
        Ok(OnlyCopy(lock))
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    _only: OnlyCopy,
}

impl Engine {
    /// Without `capture` it can pair and be controlled, but not control.
    pub fn start(only: OnlyCopy, owner: Owner, capture: bool, notify: Notify) -> Result<Self> {
        let config = Config::load()?;
        let (identity, peer) = vault::open(owner)?;
        // Early versions kept the secret key here.
        let _ = std::fs::remove_file(config::dir()?.join("identity.key"));
        // `ABRA_ROLE` allows trying two copies on one machine.
        let role = config::testing("ABRA_ROLE");
        let dials = role.as_deref().map_or(cfg!(windows), |r| r == "dial");

        let hotkey = Hotkey::parse(&config.hotkey).map_err(anyhow::Error::msg)?;
        let local: Box<dyn LocalMachine> =
            if capture { Box::new(platform::Local::default()) } else { Box::new(HandsOff) };
        let mut router = Router::new(local, hotkey);
        let n = notify.clone();
        router.on_change(move || n());

        let (injector, commands) = channel();
        let shared = Arc::new(Shared {
            identity,
            owner,
            name: platform::machine_name(),
            dials,
            one_machine: role.is_some(),
            stopping: AtomicBool::new(false),
            ring: Mutex::default(),
            finder: Mutex::default(),
            redial: Bell::default(),
            state: Mutex::new(State {
                config: config.clone(),
                peer,
                connected: None,
                problem: None,
                error: None,
                nearby: vec![],
                pairing: None,
                browsing: false,
                blocked: false,
                fresh: false,
                quiet_until: None,
            }),
            session: Mutex::default(),
            turn: Mutex::new(()),
            router: Arc::new(Mutex::new(router)),
            injector,
            capturing: AtomicBool::new(!capture),
            missing: Mutex::default(),
            notify,
        });

        thread::spawn(move || match platform::Input::new() {
            Ok(input) => session::run_injector(Applier::new(input), platform::OS, commands),
            Err(e) => log::error!("cannot create input on this machine: {e:#}"),
        });
        if capture {
            let s = shared.clone();
            thread::spawn(move || keep_capturing(&s));
        }
        let s = shared.clone();
        thread::spawn(move || {
            // One question at a time: macOS asks about the network once the
            // person has dealt with the keyboard.
            while capture && !s.capturing.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(500));
            }
            discovery::run(&s);
        });
        let s = shared.clone();
        thread::spawn(move || if dials { keep_dialing(&s) } else { keep_listening(&s) });

        let engine = Engine { shared, _only: only };
        engine.apply(&config)?;
        Ok(engine)
    }

    pub fn status(&self) -> Status {
        // One lock at a time: the hook may be waiting for the router.
        let (controlling, controlled) = {
            let router = self.shared.router.lock().unwrap();
            (router.is_controlling(), router.is_controlled())
        };
        let s = self.shared.state();
        // A request without a number is not ready to be judged.
        let pairing = s.pairing.as_ref().filter(|p| !p.asked || !p.number.is_empty());
        let step = |p: &Pairing| match (p.decided || p.number.is_empty(), p.asked) {
            (true, _) => Link::Asking,
            (_, true) => Link::Asked,
            _ => Link::Confirm,
        };
        let (link, peer) = match (pairing, &s.connected) {
            (Some(p), _) => (step(p), p.name.clone()),
            (_, Some(name)) => (Link::Connected, name.clone()),
            _ => match &s.peer {
                Some(peer) => (Link::Waiting, peer.name.clone()),
                None => (Link::Nearby, String::new()),
            },
        };
        let blocked = || {
            (s.blocked && s.nearby.is_empty()).then(|| {
                "macOS blocks the local network. Allow Abrakeydabra under Privacy & Security, Local Network.".to_owned()
            })
        };
        Status {
            link,
            peer,
            known: s.peer.as_ref().map(|p| p.name.clone()),
            nearby: s.nearby.clone(),
            number: pairing.map(|p| p.number.clone()).unwrap_or_default(),
            problem: s.problem.clone(),
            error: s.error.clone().or_else(blocked),
            fresh: s.fresh,
            controlling,
            controlled,
            asking: pairing.is_some_and(|p| p.asking),
            capturing: self.shared.capturing.load(Ordering::SeqCst),
            missing: self.shared.missing.lock().unwrap().clone(),
        }
    }

    /// True on the computer that can connect to an address typed by hand.
    pub fn dials(&self) -> bool {
        self.shared.dials
    }

    pub fn switch(&self) {
        let mut router = self.shared.router.lock().unwrap();
        // Without the hotkey there would be no way back from here.
        if self.shared.capturing.load(Ordering::SeqCst) || router.is_controlling() {
            router.switch();
        }
    }

    /// The list of computers is, or is no longer, on screen.
    pub fn browse(&self, on: bool) {
        let mut state = self.shared.state();
        state.browsing = on;
        if !on {
            state.error = None; // read, or no longer of interest
        }
        drop(state);
        self.shared.changed();
    }

    /// Ask a computer from `Status::nearby` to pair.
    pub fn connect(&self, id: &str) {
        self.shared.connect(id);
    }

    pub fn connect_address(&self, address: &str) {
        self.shared.connect_address(address);
    }

    /// The person here compared the numbers, and agrees or does not.
    pub fn answer(&self, yes: bool) {
        if let Some(p) = &self.shared.state().pairing {
            p.answer(yes);
        }
    }

    pub fn cancel_pairing(&self) {
        let pairing = self.shared.state().pairing.take();
        if let Some(p) = pairing {
            p.cancel();
        }
        self.shared.changed();
    }

    /// Stop trusting the paired computer.
    pub fn forget(&self) -> Result<()> {
        if self.shared.router.lock().unwrap().forget() {
            // They hang up when they have read it. Doing so first could lose it.
            let end = Instant::now() + Duration::from_millis(500);
            while self.shared.state().connected.is_some() && Instant::now() < end {
                thread::sleep(Duration::from_millis(5));
            }
        }
        {
            let mut state = self.shared.state();
            vault::save(self.shared.owner, &self.shared.identity, None)?;
            state.peer = None;
            state.problem = None;
        }
        log::info!("forgot the paired computer");
        self.shared.end_session();
        Ok(())
    }

    /// Pick up changed settings. Only reconnects when it has to.
    pub fn reload(&self) -> Result<()> {
        let new = Config::load()?;
        self.apply(&new)?;
        let old = std::mem::replace(&mut self.shared.state().config, new.clone());
        if (&old.dial, old.port) != (&new.dial, new.port) {
            self.shared.end_session();
            self.shared.redial.ring();
            // The thread that waits for callers only looks up when one comes.
            let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, old.port).into(), Duration::from_secs(1));
        }
        Ok(())
    }

    /// Hand everything back before the process ends.
    pub fn stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.cancel_pairing();
        self.shared.end_session();
        self.shared.redial.ring();
        self.shared.router.lock().unwrap().disconnected();
    }

    fn apply(&self, config: &Config) -> Result<()> {
        let hotkey = Hotkey::parse(&config.hotkey).map_err(anyhow::Error::msg)?;
        self.shared.router.lock().unwrap().set_hotkey(hotkey);
        self.shared.injector.send(Command::Feel(Feel {
            swap_ctrl_cmd: config.swap_ctrl_cmd,
            pointer_speed: config.pointer_speed,
            scroll_speed: config.scroll_speed,
        }))?;
        Ok(())
    }
}

/// On a Mac this fails until the user grants permission, possibly minutes
/// after launch, so keep trying instead of asking for a restart.
fn keep_capturing(shared: &Shared) {
    let mut told = String::new();
    let mut tell = |e: String| {
        if told != e {
            log::warn!("{e}");
            told = e;
        }
    };
    loop {
        let missing = platform::missing_permissions();
        let news = *shared.missing.lock().unwrap() != missing;
        if news {
            *shared.missing.lock().unwrap() = missing.clone();
            shared.changed();
        }
        if !missing.is_empty() {
            tell(format!("waiting for a permission: {}", missing.join(", ")));
            thread::sleep(Duration::from_secs(2));
            continue;
        }
        let ready = || {
            shared.capturing.store(true, Ordering::SeqCst);
            shared.changed();
            log::info!("input capture is on");
        };
        if let Err(e) = platform::capture(shared.router.clone(), ready) {
            tell(format!("{e:#}"));
        }
        if shared.capturing.swap(false, Ordering::SeqCst) {
            shared.changed();
        }
        thread::sleep(Duration::from_secs(2));
    }
}

/// The PC's side: keep trying to reach the computer we are paired with.
fn keep_dialing(shared: &Shared) {
    let (mut missed, mut refused) = (0u32, 0u32);
    while !shared.stopping.load(Ordering::SeqCst) {
        let (peer, name, address, port) = {
            let s = shared.state();
            let (key, name) = s.peer.as_ref().map(|p| (p.key, p.name.clone())).unzip();
            // Addresses change. Where it was heard just now beats where it was
            // when we paired.
            let id = key.map(|k| hex(&k));
            let seen = s.nearby.iter().find(|n| Some(&n.id) == id.as_ref()).map(|n| n.at.ip().to_string());
            (key, name.unwrap_or_default(), seen.unwrap_or_else(|| s.config.dial.clone()), s.config.port)
        };
        let Some(peer) = peer.filter(|_| !address.is_empty()) else {
            shared.redial.wait(); // not paired, or not heard yet
            continue;
        };
        // Being switched off is normal and needs no explanation. Being
        // reachable and still failing does, unless it is just the once.
        let pause = match dial(&address, port) {
            Err(e) => {
                log::debug!("{e:#}");
                shared.set_problem(None);
                (missed, refused) = (missed + 1, 0);
                // It is also heard when it comes back, and that rings the bell.
                Duration::from_secs((1 + missed / 5).min(5).into())
            }
            Ok(stream) => match hold_session(shared, stream, Role::Dialer, &peer) {
                Ok(()) => {
                    (missed, refused) = (0, 0);
                    Duration::from_millis(200)
                }
                Err(e) => {
                    (missed, refused) = (0, refused + 1);
                    let why = if e.is::<secure::HungUp>() {
                        let here = if cfg!(windows) { "PC" } else { "Mac" };
                        format!(
                            "{} did not accept this {here}. If it was forgotten there, connect again under Settings.",
                            short(&name)
                        )
                    } else {
                        format!("{e:#}")
                    };
                    shared.set_problem((refused > 1).then_some(why));
                    // 1, 2, 4 ... It will not change its mind by itself.
                    Duration::from_secs((1 << (refused - 1).min(5)).min(30))
                }
            },
        };
        shared.redial.wait_at_most(pause);
    }
}

/// The Mac's side: strangers who want to pair and the computer we know both
/// come in through one port.
fn keep_listening(shared: &Arc<Shared>) {
    let guests = Arc::new(AtomicUsize::new(0));
    while !shared.stopping.load(Ordering::SeqCst) {
        let port = shared.state().config.port;
        let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)) {
            Ok(l) => l,
            Err(e) => {
                shared.set_problem(Some(format!("Port {port} is not available ({e}).")));
                thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        shared.set_problem(None);
        loop {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) => {
                    log::warn!("cannot accept connections: {e}");
                    thread::sleep(Duration::from_secs(1));
                    break;
                }
            };
            // `reload` calls just to wake us up.
            if shared.state().config.port != port || shared.stopping.load(Ordering::SeqCst) {
                break;
            }
            if guests.fetch_add(1, Ordering::SeqCst) >= 8 {
                guests.fetch_sub(1, Ordering::SeqCst);
                continue; // hanging up on a crowd
            }
            let (shared, guests) = (shared.clone(), guests.clone());
            thread::spawn(move || {
                if let Err(e) = welcome(&shared, stream) {
                    log::info!("turned a connection away: {e:#}");
                }
                guests.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }
}

fn welcome(shared: &Arc<Shared>, stream: TcpStream) -> Result<()> {
    tune(&stream)?;
    if secure::wants_to_pair(&stream)? {
        return shared.pair_in(stream);
    }
    let peer = shared.state().peer_key().context("not paired with anyone")?;
    hold_session(shared, stream, Role::Listener, &peer)
}

/// Runs for as long as the connection lasts. An error means it never worked.
fn hold_session(shared: &Shared, stream: TcpStream, role: Role, peer: &PublicKey) -> Result<()> {
    let cancel = Arc::<Cancel>::default();
    cancel.watch(&stream)?;
    tune(&stream)?;
    let (mut reader, mut writer) = secure::connect(stream, role, &shared.identity, peer)?;
    let (os, name) = match session::greet(&mut reader, &mut writer, platform::OS, &shared.name) {
        Ok(them) => them,
        Err(e) => {
            log::info!("{e:#}");
            return Err(e);
        }
    };
    // The newest wins: after a crash, the other computer is back before we
    // notice that the old connection is dead.
    std::mem::replace(&mut *shared.session.lock().unwrap(), cancel.clone()).cancel();
    let _turn = shared.turn.lock().unwrap();
    if cancel.cancelled.load(Ordering::SeqCst) || shared.state().peer_key() != Some(*peer) {
        return Ok(());
    }
    log::info!("connected to {name} ({os:?})");
    let result = session::run(reader, writer, os, &shared.router, &shared.injector, || {
        let mut s = shared.state();
        s.connected = Some(name.clone());
        s.problem = None;
        drop(s);
        shared.changed();
    });
    let removed = result.is_ok();
    log::info!("disconnected from {name}: {}", result.err().map_or("it removed us".into(), |e| format!("{e:#}")));
    let mut state = shared.state();
    state.connected = None;
    // Only what the person there did to us. We may know another computer by now.
    if removed && state.peer_key() == Some(*peer) {
        if let Err(e) = vault::save(shared.owner, &shared.identity, None) {
            log::warn!("could not remove {name} for good: {e:#}");
        }
        state.peer = None;
        state.error = Some(format!("{} forgot this computer. Connect again to use it.", short(&name)));
    }
    drop(state);
    shared.changed();
    Ok(())
}

pub(crate) fn dial(address: &str, port: u16) -> Result<TcpStream> {
    let mut found: Vec<SocketAddr> = (address, port)
        .to_socket_addrs()
        .with_context(|| format!("cannot find {address:?} on this network"))?
        .collect();
    found.retain(SocketAddr::is_ipv4);
    let mut result = Err(anyhow::anyhow!("no IPv4 address for {address:?}"));
    for addr in found {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
            Ok(s) => return Ok(s),
            Err(e) => result = Err(e).with_context(|| format!("cannot reach {addr}")),
        }
    }
    result
}
