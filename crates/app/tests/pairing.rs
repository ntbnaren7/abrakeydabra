//! Two real copies find each other on this machine and pair, driven through
//! the terminal command the way two people would.

use std::io::{Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Person {
    child: Child,
    screen: Arc<Mutex<String>>,
    dir: PathBuf,
}

impl Drop for Person {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Person {
    fn new(test: &str, role: &str, port: u16, args: &[&str]) -> Self {
        let dir = std::env::temp_dir().join(format!("abra-{test}-{role}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), format!("port = {port}")).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_abra"))
            .arg("pair")
            .args(args)
            .envs([("ABRA_DIR", dir.as_os_str()), ("ABRA_ROLE", role.as_ref())])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let screen = Arc::<Mutex<String>>::default();
        let (mut out, s) = (child.stdout.take().unwrap(), screen.clone());
        std::thread::spawn(move || {
            let mut buf = [0; 1024];
            while let Ok(n @ 1..) = out.read(&mut buf) {
                s.lock().unwrap().push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        });
        Person { child, screen, dir }
    }

    fn types(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    /// Wait for these words and return what follows them on the line.
    fn sees(&self, words: &str) -> String {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let screen = self.screen.lock().unwrap().clone();
            if let Some((_, rest)) = screen.split_once(words)
                && let Some((line, _)) = rest.split_once('\n')
            {
                return line.trim().to_owned();
            }
            assert!(Instant::now() < end, "never saw {words:?} in:\n{screen}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn saved_a_peer(&self) -> bool {
        std::fs::read_to_string(self.dir.join("Terminal.trust")).unwrap_or_default().contains("\"peer\":{")
    }
}

/// The app uses the same number for UDP and TCP. Windows keeps ranges of TCP
/// ports for itself, and a port that is free for UDP can lie in one of them.
fn free_port() -> u16 {
    let mut tried = vec![]; // kept open, or the next one could be the same
    loop {
        let udp = UdpSocket::bind("0.0.0.0:0").unwrap();
        let port = udp.local_addr().unwrap().port();
        if TcpListener::bind(("0.0.0.0", port)).is_ok() {
            return port;
        }
        tried.push(udp);
        assert!(tried.len() < 5000, "no free port");
    }
}

const NUMBER: &str = "must show this number:";

fn meet(test: &str, asker_role: &str, answer: &str) -> (Person, Person) {
    let port = free_port();
    let other_role = if asker_role == "dial" { "listen" } else { "dial" };
    let mut other = Person::new(test, other_role, port, &[]);
    let mut asker = Person::new(test, asker_role, port, &[]);
    asker.sees("  1. ");
    asker.types("1");
    let number = asker.sees(NUMBER);
    assert_eq!(number.len(), 7, "{number:?}");
    assert_eq!(other.sees(NUMBER), number);
    assert!(!asker.saved_a_peer() && !other.saved_a_peer(), "saved before anyone allowed it");
    other.types(answer);
    if answer == "y" {
        // One yes is not enough, whichever side it comes from.
        other.sees("Waiting for");
        std::thread::sleep(Duration::from_millis(500));
        assert!(!asker.saved_a_peer() && !other.saved_a_peer(), "saved after only one side agreed");
        asker.types("y");
    }
    (asker, other)
}

#[test]
fn the_pc_asks_and_the_mac_allows() {
    let (pc, mac) = meet("pc-asks", "dial", "y");
    pc.sees("Connected to");
    mac.sees("Connected to");
}

#[test]
fn the_mac_asks_and_the_pc_allows() {
    let (mac, pc) = meet("mac-asks", "listen", "y");
    pc.sees("Connected to");
    mac.sees("Connected to");
}

#[test]
fn no_means_no() {
    for role in ["dial", "listen"] {
        let (mut asker, other) = meet("refused", role, "n");
        asker.sees("didn’t allow it");
        // Asking again at once must not put the question back on the screen.
        asker.types("1");
        asker.sees(if role == "dial" { "not taking requests" } else { "did not answer" });
        assert_eq!(other.screen.lock().unwrap().matches(NUMBER).count(), 1);
        assert!(!asker.saved_a_peer() && !other.saved_a_peer());
    }
}

/// Someone posing as the other computer says yes, but the numbers differ and
/// the person who clicked "Connect" notices.
#[test]
fn the_asker_can_refuse_too() {
    let port = free_port();
    let mut other = Person::new("asker-no", "listen", port, &[]);
    let mut asker = Person::new("asker-no", "dial", port, &[]);
    asker.sees("  1. ");
    asker.types("1");
    other.sees(NUMBER);
    other.types("y");
    asker.sees(NUMBER);
    asker.types("n");
    other.sees("cancelled it");
    assert!(!other.screen.lock().unwrap().contains("Connected to"));
    assert!(!asker.saved_a_peer() && !other.saved_a_peer());
}

#[test]
fn by_address() {
    let port = free_port();
    let mut mac = Person::new("address", "listen", port, &[]);
    mac.sees("Looking for");
    let mut pc = Person::new("address", "dial", port, &["127.0.0.1"]);
    assert_eq!(pc.sees(NUMBER), mac.sees(NUMBER));
    pc.types("y"); // this order works too
    pc.sees("Waiting for");
    mac.types("y");
    pc.sees("Connected to");
}
