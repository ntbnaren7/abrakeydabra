//! The terminal front end.

use abrakeydabra::config;
use abrakeydabra::engine::{Engine, Link, OnlyCopy, Status};
use abrakeydabra::platform;
use abrakeydabra::vault::{self, Owner};
use anyhow::{Result, bail};
use std::io::BufRead;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

const HELP: &str = "\
Abrakeydabra - one keyboard and pointer for a Mac and a Windows PC

  abra pair            find the other computer and connect it (run on both)
  abra pair <address>  the same, for networks that hide computers from each
                       other (on Windows, with the Mac's address)
  abra run             start sharing (on both)

While running, press Ctrl+Alt+Space on either keyboard (Alt is Option on a Mac)
to send that keyboard and pointer to the other machine; press it again to return.";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let level = if args.first() == Some(&"pair") { "error" } else { "info" };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(level)).format_target(false).init();
    match args.as_slice() {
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
    if vault::open(Owner::Terminal)?.1.is_none() {
        bail!("not paired yet; run `abra pair` on both machines first");
    }
    platform::prepare()?;
    let _engine = Engine::start(OnlyCopy::new()?, Owner::Terminal, true, Arc::new(|| {}))?;
    loop {
        std::thread::park();
    }
}

enum Event {
    Changed,
    Typed(String),
}

fn pair(address: Option<&str>) -> Result<()> {
    let (events, inbox) = channel();
    let e = events.clone();
    let engine = Engine::start(
        OnlyCopy::new()?,
        Owner::Terminal,
        false,
        Arc::new(move || {
            let _ = e.send(Event::Changed);
        }),
    )?;
    if address.is_some() && !engine.dials() {
        bail!("only the PC can connect by address; run this on the PC, with this Mac's address");
    }
    std::thread::spawn(move || read_lines(&events));
    engine.browse(true);
    println!("Looking for your other computer. Run `abra pair` on it too.");
    if let Some(address) = address {
        engine.connect_address(address);
    }

    let (mut shown, mut paired) = (String::new(), false);
    loop {
        let event = match inbox.recv_timeout(Duration::from_secs(if paired { 5 } else { 3600 })) {
            Err(RecvTimeoutError::Timeout) if paired => break, // it is saved; the connection can wait
            Err(_) => continue,
            Ok(event) => event,
        };
        let now = engine.status();
        match event {
            Event::Typed(line) => match (now.link, line.trim().parse::<usize>()) {
                (Link::Asked | Link::Confirm, _) => engine.answer(line.trim().eq_ignore_ascii_case("y")),
                (Link::Asking, _) => {}
                (_, Ok(n)) if (1..=now.nearby.len()).contains(&n) => engine.connect(&now.nearby[n - 1].id),
                _ => println!("Type the number in front of a computer."),
            },
            Event::Changed => {
                paired |= now.fresh;
                if paired && now.link == Link::Connected {
                    println!("Connected to {}.", now.peer);
                    break;
                }
                let text = describe(&now);
                if !paired && text != shown {
                    println!("{text}");
                    shown = text;
                }
                if address.is_some() && now.error.is_some() {
                    std::process::exit(1);
                }
            }
        }
    }
    engine.stop();
    println!("Settings are in {}", config::file()?.display());
    println!("Now run `abra run` on both.");
    Ok(())
}

fn describe(now: &Status) -> String {
    match now.link {
        Link::Asked => {
            format!(
                "\n{} wants to connect. It must show this number: {}\nDoes it, and do you allow it? [y/n]",
                now.peer, now.number
            )
        }
        Link::Asking if now.number.is_empty() => format!("\nCalling {}...", now.peer),
        Link::Confirm => format!("\n{} must show this number: {}\nDoes it? [y/n]", now.peer, now.number),
        Link::Asking => format!("\nWaiting for {}...", now.peer),
        _ => {
            let mut lines: Vec<String> = now.error.iter().map(|e| format!("\n{e}")).collect();
            for (i, n) in now.nearby.iter().enumerate() {
                lines.push(format!("  {}. {}", i + 1, n.name));
            }
            if !now.nearby.is_empty() {
                lines.push("Type a number and press Enter to connect:".into());
            }
            lines.join("\n")
        }
    }
}

fn read_lines(events: &Sender<Event>) {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if events.send(Event::Typed(line)).is_err() {
            return;
        }
    }
}
