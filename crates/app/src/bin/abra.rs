//! The terminal front end.

use abrakeydabra::config::{self, Config};
use abrakeydabra::engine::{Cancel, Engine, pair_with, wait_for_pairing};
use abrakeydabra::platform;
use abrakeydabra_core::secure;
use anyhow::{Result, bail};
use std::io::Write;
use std::sync::Arc;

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
    Config::load()?.peer_key()?;
    platform::prepare()?;
    let _engine = Engine::start(Arc::new(|_| {}))?;
    loop {
        std::thread::park();
    }
}

fn pair(address: Option<&str>) -> Result<()> {
    let identity = config::identity()?;
    let name = match address {
        None => {
            let code = secure::new_pairing_code()?;
            println!("On the other machine, run:\n\n    abra pair {}\n", platform::machine_name());
            println!("and enter this code:  {code}\n");
            wait_for_pairing(&identity, &code, &Cancel::default())?
        }
        Some(address) => {
            print!("Code shown on the other machine: ");
            std::io::stdout().flush()?;
            let mut code = String::new();
            std::io::stdin().read_line(&mut code)?;
            pair_with(address, &identity, &code, &Cancel::default())?
        }
    };
    println!("Paired with {name}. Settings are in {}", config::file()?.display());
    println!("Now run `abra run` on both machines.");
    Ok(())
}
