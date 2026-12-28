mod config;
mod platform;

use abrakeydabra_core::apply::Applier;
use abrakeydabra_core::keys::Hotkey;
use abrakeydabra_core::protocol::{Message, VERSION};
use abrakeydabra_core::router::Router;
use abrakeydabra_core::secure::{self, Identity, Role};
use abrakeydabra_core::session::{self, Command, tune};
use anyhow::{Context, Result, bail};
use config::Config;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const HELP: &str = "\
Abrakeydabra - one keyboard and pointer for a Mac and a Windows PC

  abra pair            show a pairing code and wait (do this on the Mac)
  abra pair <address>  connect to the machine showing the code (on Windows)
  abra run             start sharing (on both)

While running, press Ctrl+Alt+Space on either keyboard (Alt is Option on a Mac)
to send that keyboard and pointer to the other machine; press it again to return.";

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).format_target(false).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["run"] => run(),
        ["pair"] => pair(None),
        ["pair", address] => pair(Some(address)),
        [] | ["help" | "-h" | "--help"] => {
            println!("{HELP}");
            Ok(())
        }
        _ => bail!("unknown command\n\n{HELP}"),
    }
}

fn run() -> Result<()> {
    let config = Config::load()?;
    let peer = config.peer_key()?;
    let hotkey = Hotkey::parse(&config.hotkey).map_err(anyhow::Error::msg)?;
    let identity = config::identity()?;
    platform::prepare()?;

    let router = Arc::new(Mutex::new(Router::new(Box::new(platform::Local::default()), hotkey)));
    let (injector, commands) = channel();
    let settings = config.clone();
    thread::spawn(move || match platform::Input::new() {
        Ok(input) => {
            let mut applier = Applier::new(input);
            applier.pointer_speed = settings.pointer_speed;
            applier.scroll_speed = settings.scroll_speed;
            session::run_injector(applier, platform::OS, settings.swap_ctrl_cmd, commands);
        }
        Err(e) => log::error!("cannot create input on this machine: {e:#}"),
    });

    // Fail here, visibly, rather than in a background thread.
    let listener = if config.dial.is_empty() { Some(listen(config.port)?) } else { None };
    let r = router.clone();
    thread::spawn(move || stay_connected(listener, &config, &identity, &peer, &r, &injector));

    // The OS delivers input to this thread, so it does nothing else.
    platform::capture(router)
}

/// Connect, run until it breaks, repeat.
fn stay_connected(
    listener: Option<TcpListener>,
    config: &Config,
    identity: &Identity,
    peer: &[u8; 32],
    router: &Arc<Mutex<Router>>,
    injector: &Sender<Command>,
) {
    let mut last_problem = String::new();
    loop {
        let session = (|| {
            let (stream, role) = match &listener {
                Some(l) => {
                    log::info!("waiting for {}", config.peer_name);
                    (l.accept()?.0, Role::Listener)
                }
                None => (dial(&config.dial, config.port)?, Role::Dialer),
            };
            tune(&stream)?;
            let (reader, writer) = secure::connect(stream, role, identity, peer)?;
            session::run(reader, writer, platform::OS, &platform::machine_name(), router, injector)
        })();
        if let Err(e) = session {
            let problem = format!("{e:#}");
            if problem != last_problem {
                log::warn!("not connected: {problem}; retrying");
                last_problem = problem;
            }
        }
        thread::sleep(Duration::from_millis(if listener.is_some() { 50 } else { 1000 }));
    }
}

fn pair(address: Option<&str>) -> Result<()> {
    let mut config = Config::load()?;
    let identity = config::identity()?;
    let (name, key) = match address {
        None => {
            let listener = listen(config.port)?;
            let code = secure::new_pairing_code()?;
            println!(
                "On the other machine, run:\n\n    abra pair {}\n\nand enter this code:  {code}\n",
                platform::machine_name()
            );
            loop {
                match pair_over(listener.accept()?.0, Role::Listener, &identity, &code) {
                    Ok(peer) => break peer,
                    Err(e) => println!("That attempt failed ({e:#}). Still waiting."),
                }
            }
        }
        Some(address) => {
            print!("Code shown on the other machine: ");
            std::io::stdout().flush()?;
            let mut code = String::new();
            std::io::stdin().read_line(&mut code)?;
            pair_over(dial(address, config.port)?, Role::Dialer, &identity, &code)
                .context("pairing failed; check the code")?
        }
    };
    config.dial = address.unwrap_or_default().into();
    config.peer_key = config::hex(&key);
    config.peer_name = name;
    let path = config.save()?;
    println!(
        "Paired with {}. Settings are in {}\nNow run `abra run` on both machines.",
        config.peer_name,
        path.display()
    );
    Ok(())
}

fn pair_over(stream: TcpStream, role: Role, identity: &Identity, code: &str) -> Result<(String, [u8; 32])> {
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
