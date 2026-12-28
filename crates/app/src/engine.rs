//! Runs the app in the background and reports what it is doing. Knows nothing
//! about menus or terminals.

use crate::config::{self, Config};
use crate::platform;
use abrakeydabra_core::apply::Applier;
use abrakeydabra_core::keys::Hotkey;
use abrakeydabra_core::protocol::{Message, VERSION};
use abrakeydabra_core::router::Router;
use abrakeydabra_core::secure::{self, Identity, Role};
use abrakeydabra_core::session::{self, Command, Feel, tune};
use anyhow::{Context, Result, bail};
use std::fs::File;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// A pairing code left on screen should not work forever.
const CODE_LIFETIME: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    NotPaired,
    /// Paired, and trying to reach that machine. The second part is set when
    /// waiting will not help, for example a version mismatch.
    Waiting(String, Option<String>),
    Connected(String),
    /// Showing this code until the other machine uses it.
    ShowingCode(String),
    Pairing,
}

pub struct Status {
    pub link: Link,
    pub controlling: bool,
    pub controlled: bool,
    /// False until the OS lets us see input.
    pub capturing: bool,
}

pub enum Event {
    /// Something in `status()` changed.
    Changed,
    /// Pairing ended: the other machine's name, or what went wrong.
    Paired(Result<String, String>),
}

pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;

enum Job {
    /// Stay connected to the paired machine.
    Connect,
    ShowCode(String),
    EnterCode {
        address: String,
        code: String,
    },
}

/// Lets one thread interrupt another that is waiting on the network.
#[derive(Default)]
pub struct Cancel {
    cancelled: AtomicBool,
    stream: Mutex<Option<TcpStream>>,
}

impl Cancel {
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Some(s) = self.stream.lock().unwrap().take() {
            let _ = s.shutdown(Shutdown::Both); // makes a blocked read return
        }
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    /// Register the socket in use, so that `cancel` can close it.
    fn watch(&self, stream: &TcpStream) -> Result<()> {
        *self.stream.lock().unwrap() = Some(stream.try_clone()?);
        if self.is_cancelled() {
            bail!("cancelled");
        }
        Ok(())
    }
}

struct Shared {
    router: Arc<Mutex<Router>>,
    injector: Sender<Command>,
    link: Mutex<Link>,
    capturing: AtomicBool,
    notify: Notify,
}

impl Shared {
    fn set_link(&self, link: Link) {
        *self.link.lock().unwrap() = link;
        (self.notify)(Event::Changed);
    }
}

pub struct Engine {
    shared: Arc<Shared>,
    jobs: Sender<(Job, Arc<Cancel>)>,
    current: Mutex<(Arc<Cancel>, Config)>,
    /// Held while running, so a second copy cannot fight over the keyboard.
    _lock: File,
}

impl Engine {
    pub fn start(notify: Notify) -> Result<Self> {
        let config = Config::load()?;
        let identity = config::identity()?;
        let lock = File::create(config::dir()?.join("running.lock"))?;
        if lock.try_lock().is_err() {
            bail!("Abrakeydabra is already running");
        }

        let hotkey = Hotkey::parse(&config.hotkey).map_err(anyhow::Error::msg)?;
        let mut router = Router::new(Box::new(platform::Local::default()), hotkey);
        let n = notify.clone();
        router.on_change(move || n(Event::Changed));

        let (injector, commands) = channel();
        let shared = Arc::new(Shared {
            router: Arc::new(Mutex::new(router)),
            injector,
            link: Mutex::new(Link::NotPaired),
            capturing: AtomicBool::new(false),
            notify,
        });

        thread::spawn(move || match platform::Input::new() {
            Ok(input) => session::run_injector(Applier::new(input), platform::OS, commands),
            Err(e) => log::error!("cannot create input on this machine: {e:#}"),
        });
        let s = shared.clone();
        thread::spawn(move || keep_capturing(&s));
        let (jobs, queue) = channel();
        let s = shared.clone();
        thread::spawn(move || network(&s, &identity, queue));

        let engine = Engine { shared, jobs, current: Mutex::new((Arc::default(), config.clone())), _lock: lock };
        engine.apply(&config)?;
        engine.submit(Job::Connect);
        Ok(engine)
    }

    pub fn status(&self) -> Status {
        // One lock at a time: the hook may be waiting for the router.
        let link = self.shared.link.lock().unwrap().clone();
        let router = self.shared.router.lock().unwrap();
        Status {
            link,
            controlling: router.is_controlling(),
            controlled: router.is_controlled(),
            capturing: self.shared.capturing.load(Ordering::SeqCst),
        }
    }

    pub fn switch(&self) {
        self.shared.router.lock().unwrap().switch();
    }

    /// Wait for the other machine to enter the returned code.
    pub fn show_code(&self) -> Result<String> {
        let code = secure::new_pairing_code()?;
        self.shared.set_link(Link::ShowingCode(code.clone()));
        self.submit(Job::ShowCode(code.clone()));
        Ok(code)
    }

    pub fn enter_code(&self, address: String, code: String) {
        self.shared.set_link(Link::Pairing);
        self.submit(Job::EnterCode { address, code });
    }

    pub fn cancel_pairing(&self) {
        self.submit(Job::Connect);
    }

    /// Pick up changed settings. Only reconnects when it has to.
    pub fn reload(&self) -> Result<()> {
        let new = Config::load()?;
        self.apply(&new)?;
        let old = std::mem::replace(&mut self.current.lock().unwrap().1, new.clone());
        if (&old.dial, old.port, &old.peer_key) != (&new.dial, new.port, &new.peer_key)
            && !matches!(*self.shared.link.lock().unwrap(), Link::ShowingCode(_) | Link::Pairing)
        {
            self.submit(Job::Connect);
        }
        Ok(())
    }

    /// Hand everything back before the process ends.
    pub fn stop(&self) {
        self.current.lock().unwrap().0.cancel();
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

    /// Replace whatever the network thread is doing.
    fn submit(&self, job: Job) {
        let cancel = Arc::<Cancel>::default();
        std::mem::replace(&mut self.current.lock().unwrap().0, cancel.clone()).cancel();
        let _ = self.jobs.send((job, cancel));
    }
}

/// On a Mac this fails until the user grants permission, possibly minutes
/// after launch, so keep trying instead of asking for a restart.
fn keep_capturing(shared: &Shared) {
    let mut told = false;
    loop {
        let ready = || {
            shared.capturing.store(true, Ordering::SeqCst);
            (shared.notify)(Event::Changed);
            log::info!("input capture is on");
        };
        if let Err(e) = platform::capture(shared.router.clone(), ready)
            && !std::mem::replace(&mut told, true)
        {
            log::warn!("{e:#}");
        }
        shared.capturing.store(false, Ordering::SeqCst);
        thread::sleep(Duration::from_secs(2));
    }
}

/// The only thread that opens connections. One job at a time means pairing and
/// normal use can never compete for the port.
fn network(shared: &Shared, identity: &Identity, queue: Receiver<(Job, Arc<Cancel>)>) {
    while let Ok((job, cancel)) = queue.recv() {
        let paired = match job {
            Job::Connect => None,
            Job::ShowCode(code) => Some(wait_for_pairing(identity, &code, &cancel)),
            Job::EnterCode { address, code } => Some(pair_with(&address, identity, &code, &cancel)),
        };
        if cancel.is_cancelled() {
            continue; // its replacement is already in the queue
        }
        if let Some(result) = paired {
            (shared.notify)(Event::Paired(result.map_err(|e| format!("{e:#}"))));
        }
        stay_connected(shared, identity, &cancel);
    }
}

fn stay_connected(shared: &Shared, identity: &Identity, cancel: &Cancel) {
    let config = match Config::load() {
        Ok(c) => c,
        Err(e) => return shared.set_link(Link::Waiting("the other computer".into(), Some(format!("{e:#}")))),
    };
    let Ok(peer) = config.peer_key() else { return shared.set_link(Link::NotPaired) };
    let mut last_problem = None;
    while !cancel.is_cancelled() {
        shared.set_link(Link::Waiting(config.peer_name.clone(), last_problem.clone()));
        let was_up = AtomicBool::new(false);
        let mut reached = false;
        let result = (|| {
            let (stream, role) = if config.dial.is_empty() {
                (accept(&listen(config.port)?, cancel, None)?, Role::Listener)
            } else {
                (dial(&config.dial, config.port)?, Role::Dialer)
            };
            reached = true;
            cancel.watch(&stream)?;
            tune(&stream)?;
            let (reader, writer) = secure::connect(stream, role, identity, &peer)?;
            let me = platform::machine_name();
            session::run(reader, writer, platform::OS, &me, &shared.router, &shared.injector, |name| {
                was_up.store(true, Ordering::SeqCst);
                shared.set_link(Link::Connected(name.into()));
            })
        })();
        if cancel.is_cancelled() {
            return;
        }
        if let Err(e) = result {
            let problem = format!("{e:#}");
            // Being switched off is normal and needs no explanation. Being
            // reachable and still failing does.
            let show = (reached || config.dial.is_empty()) && !was_up.load(Ordering::SeqCst);
            if last_problem.as_ref() != Some(&problem) {
                log::warn!("not connected: {problem}; retrying");
            }
            last_problem = show.then_some(problem);
        }
        thread::sleep(Duration::from_secs(1));
    }
}

/// Wait until some machine proves it knows the code, then save it as our peer.
pub fn wait_for_pairing(identity: &Identity, code: &str, cancel: &Cancel) -> Result<String> {
    let listener = listen(Config::load()?.port)?;
    let deadline = Instant::now() + CODE_LIFETIME;
    loop {
        let stream = accept(&listener, cancel, Some(deadline))?;
        match pair_over(stream, Role::Listener, identity, code, cancel) {
            Ok((name, key)) => return remember(name, key, ""),
            Err(e) => log::warn!("a pairing attempt failed ({e:#}); still waiting"),
        }
    }
}

pub fn pair_with(address: &str, identity: &Identity, code: &str, cancel: &Cancel) -> Result<String> {
    let address = address.trim();
    let stream = dial(address, Config::load()?.port)?;
    let (name, key) =
        pair_over(stream, Role::Dialer, identity, code, cancel).context("pairing failed; check the code")?;
    remember(name, key, address)
}

fn remember(name: String, key: [u8; 32], dial: &str) -> Result<String> {
    let mut config = Config::load()?;
    config.dial = dial.into();
    config.peer_key = config::hex(&key);
    config.peer_name = name.clone();
    config.save()?;
    log::info!("paired with {name}");
    Ok(name)
}

fn pair_over(
    stream: TcpStream,
    role: Role,
    identity: &Identity,
    code: &str,
    cancel: &Cancel,
) -> Result<(String, [u8; 32])> {
    cancel.watch(&stream)?;
    tune(&stream)?;
    let (mut reader, mut writer, key) = secure::pair(stream, role, identity, code)?;
    writer.write(&[Message::Hello { version: VERSION, os: platform::OS, name: platform::machine_name() }])?;
    // Reading their first encrypted message is what proves they had the code.
    match reader.read()? {
        Message::Hello { name, .. } => Ok((name, key)),
        _ => bail!("unexpected reply"),
    }
}

fn listen(port: u16) -> Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .with_context(|| format!("cannot listen on port {port}; is Abrakeydabra already running?"))
}

/// Like `TcpListener::accept`, but can be interrupted.
fn accept(listener: &TcpListener, cancel: &Cancel, deadline: Option<Instant>) -> Result<TcpStream> {
    listener.set_nonblocking(true)?;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?; // some systems pass the setting on
                return Ok(stream);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.into()),
        }
        if cancel.is_cancelled() {
            bail!("cancelled");
        }
        if deadline.is_some_and(|d| Instant::now() > d) {
            bail!("the code expired before it was used");
        }
    }
}

fn dial(address: &str, port: u16) -> Result<TcpStream> {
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
