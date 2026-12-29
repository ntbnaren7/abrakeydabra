//! Two complete machines, minus the OS, talking over a real encrypted socket.

use abrakeydabra_core::apply::{Applier, Injector};
use abrakeydabra_core::keys::*;
use abrakeydabra_core::protocol::Os;
use abrakeydabra_core::router::{LocalMachine, Router, Verdict};
use abrakeydabra_core::secure::{Identity, Role, connect};
use abrakeydabra_core::session::{self, Command, Feel, run_injector, tune};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

type Log = Arc<Mutex<Vec<String>>>;

struct FakeOs(Log);
impl LocalMachine for FakeOs {
    fn park_pointer(&mut self) {
        self.0.lock().unwrap().push("park".into());
    }
    fn unpark_pointer(&mut self) {
        self.0.lock().unwrap().push("unpark".into());
    }
    fn is_down(&self, _: Usage) -> bool {
        true
    }
}
impl Injector for FakeOs {
    fn key(&mut self, k: Usage, down: bool, repeat: bool) {
        if !repeat {
            self.0.lock().unwrap().push(format!("{}{k:x}", if down { "+" } else { "-" }));
        }
    }
    fn button(&mut self, b: u8, down: bool) {
        self.0.lock().unwrap().push(format!("{}b{b}", if down { "+" } else { "-" }));
    }
    fn motion(&mut self, dx: f64, dy: f64) {
        self.0.lock().unwrap().push(format!("move {dx} {dy}"));
    }
    fn scroll(&mut self, dx: f64, dy: f64) {
        self.0.lock().unwrap().push(format!("scroll {dx} {dy}"));
    }
    fn repeat_timing(&self) -> (Duration, Duration) {
        (Duration::from_secs(9), Duration::from_secs(9))
    }
}

struct Machine {
    router: Arc<Mutex<Router>>,
    log: Log,
}

impl Machine {
    fn hotkey(&self) {
        let mut r = self.router.lock().unwrap();
        for (k, down) in [(L_CTRL, true), (L_ALT, true), (0x2C, true), (0x2C, false), (L_ALT, false), (L_CTRL, false)] {
            r.on_key(k, down);
        }
    }
    fn wait_for(&self, want: &[&str]) {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if *self.log.lock().unwrap() == want {
                self.log.lock().unwrap().clear();
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("wanted {want:?}, got {:?}", self.log.lock().unwrap());
    }
}

fn machine(os: Os, role: Role, stream: TcpStream, me: Identity, peer: [u8; 32]) -> Machine {
    let log = Log::default();
    let router =
        Arc::new(Mutex::new(Router::new(Box::new(FakeOs(log.clone())), Hotkey::parse("ctrl+alt+space").unwrap())));
    let (tx, rx) = channel();
    let applier = Applier::new(FakeOs(log.clone()));
    thread::spawn(move || run_injector(applier, os, rx));
    tx.send(Command::Feel(Feel { swap_ctrl_cmd: true, pointer_speed: 1.0, scroll_speed: 1.0 })).unwrap();
    let (r, told) = (router.clone(), log.clone());
    thread::spawn(move || {
        tune(&stream).unwrap();
        let (mut reader, mut writer) = connect(stream, role, &me, &peer).unwrap();
        let (os, _) = session::greet(&mut reader, &mut writer, os, "test").unwrap();
        if session::run(reader, writer, os, &r, &tx, || {}).is_ok() {
            told.lock().unwrap().push("removed".into());
        }
    });
    Machine { router, log }
}

fn pair_up() -> (Machine, Machine, TcpStream) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let b = l.accept().unwrap().0;
    let cable = a.try_clone().unwrap();
    let (ida, idb) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let (pa, pb) = (ida.public, idb.public);
    let mac = machine(Os::Mac, Role::Listener, b, idb, pa);
    let win = machine(Os::Windows, Role::Dialer, a, ida, pb);
    // Retry until both sessions are up: with no peer the hotkey is ignored.
    let end = Instant::now() + Duration::from_secs(3);
    for m in [&mac, &win] {
        while !m.router.lock().unwrap().is_controlling() {
            assert!(Instant::now() < end, "sessions never came up");
            m.hotkey();
            thread::sleep(Duration::from_millis(20));
        }
    }
    // Windows switched last, so it should win.
    win.hotkey();
    thread::sleep(Duration::from_millis(100));
    assert!(!mac.router.lock().unwrap().is_controlling());
    assert!(!mac.router.lock().unwrap().is_controlled());
    mac.log.lock().unwrap().clear();
    win.log.lock().unwrap().clear();
    (mac, win, cable)
}

#[test]
fn the_other_side_hears_that_it_was_removed() {
    let (mac, win, _cable) = pair_up();
    win.hotkey(); // also while it is in control
    win.wait_for(&["park"]);
    assert!(mac.router.lock().unwrap().forget());
    win.wait_for(&["unpark", "removed"]);
    assert!(!mac.log.lock().unwrap().contains(&"removed".into()));
}

#[test]
fn both_directions_and_unplugging() {
    let (mac, win, cable) = pair_up();

    // Mac -> Windows: Cmd+C is typed, Ctrl+C arrives.
    mac.hotkey();
    mac.wait_for(&["park"]);
    {
        let mut r = mac.router.lock().unwrap();
        for (k, down) in [(L_GUI, true), (0x06, true), (0x06, false), (L_GUI, false)] {
            assert_eq!(r.on_key(k, down), Verdict::Swallow);
        }
        r.on_button(0, true);
        r.on_motion(3.0, -2.0);
        r.on_button(0, false);
        r.on_scroll(0.0, 120.0);
    }
    win.wait_for(&["+e0", "+6", "-6", "-e0", "+b0", "move 3 -2", "-b0", "scroll 0 120"]);

    // Windows takes over while the Mac is still in control: latest wins.
    win.hotkey();
    win.wait_for(&["park"]);
    mac.wait_for(&["unpark"]);
    win.router.lock().unwrap().on_key(0x04, true);
    mac.wait_for(&["+4"]);

    // Pull the plug with a key held: Mac lets go of it, Windows gets its
    // keyboard back, neither needs the other's help.
    cable.shutdown(Shutdown::Both).unwrap();
    mac.wait_for(&["-4"]);
    win.wait_for(&["unpark"]);
    assert_eq!(win.router.lock().unwrap().on_key(0x05, true), Verdict::Pass);
}
