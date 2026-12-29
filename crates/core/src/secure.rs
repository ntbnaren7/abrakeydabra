//! Encryption, using the Noise protocol framework (the design behind
//! WireGuard). There is no cryptography of our own here, only the choice of
//! handshake.
//!
//! * Pairing, once: `XX`. Neither side knows the other yet, so both send their
//!   public key. Both then show the same six digits, and a person comparing them
//!   proves nobody sits between.
//! * Every connection after that: `KK`. Both sides already know the key they
//!   expect, so any other machine fails the handshake.

use anyhow::{Context, Result, bail};
use blake2::{Blake2s256, Digest};
use serde::Serialize;
use serde::de::DeserializeOwned;
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

const SESSION: &str = "Noise_KK_25519_ChaChaPoly_BLAKE2s";
const PAIRING: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
const TAG: usize = 16;
/// Far above any real message; stops a bad length from allocating much.
const MAX_FRAME: usize = 4096;

pub type PublicKey = [u8; 32];

pub struct Identity {
    pub private: [u8; 32],
    pub public: PublicKey,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let pair = Builder::new(SESSION.parse()?).generate_keypair()?;
        Ok(Identity { private: key(&pair.private)?, public: key(&pair.public)? })
    }
}

fn key(bytes: &[u8]) -> Result<[u8; 32]> {
    bytes.try_into().context("key is not 32 bytes")
}

/// Whoever opened the TCP connection speaks first. This has nothing to do with
/// who controls whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Dialer,
    Listener,
}

/// Exchange public keys. The result may only be saved after a person has seen
/// the same number on both screens.
///
/// Someone in the middle runs two separate handshakes, which give two numbers,
/// and would try many keys until both happen to match. Six digits alone would
/// not stop that. So the number also depends on a random value from each side,
/// and the dialer must commit to its value before it sees the other one. Nobody
/// can then steer the result; an attacker has one try, at one in a million.
/// Bluetooth's "do these numbers match?" works the same way.
pub fn pair(stream: TcpStream, role: Role, me: &Identity) -> Result<(SecureReader, SecureWriter, PublicKey, String)> {
    let builder = Builder::new(PAIRING.parse()?).prologue(b"abrakeydabra pair 2")?.local_private_key(&me.private)?;
    let (mut reader, mut writer, peer, transcript) = finish(stream, role, builder)?;

    let mut mine = [0u8; 32];
    getrandom::fill(&mut mine).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let commit = |value: &[u8; 32]| hash(&[b"commit", &transcript, value]);
    let (dialer, listener) = match role {
        Role::Dialer => {
            writer.write(&[commit(&mine)])?;
            let theirs: [u8; 32] = reader.read()?;
            writer.write(&[mine])?;
            (mine, theirs)
        }
        Role::Listener => {
            let promise: [u8; 32] = reader.read()?;
            writer.write(&[mine])?;
            let theirs: [u8; 32] = reader.read()?;
            if commit(&theirs) != promise {
                bail!("the other machine changed its mind about its number");
            }
            (theirs, mine)
        }
    };
    let digest = hash(&[b"number", &transcript, &dialer, &listener]);
    let number = u64::from_be_bytes(digest[..8].try_into()?) % 1_000_000;
    Ok((reader, writer, peer, format!("{:03} {:03}", number / 1000, number % 1000)))
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Blake2s256::new();
    parts.iter().for_each(|p| h.update(p));
    h.finalize().into()
}

/// Which handshake is a new caller starting? The first message of `XX` is a
/// bare 32-byte key; the one of `KK` also carries an authentication tag.
pub fn wants_to_pair(stream: &TcpStream) -> Result<bool> {
    let mut len = [0u8; 2];
    for _ in 0..50 {
        match stream.peek(&mut len).map_err(explain)? {
            0 => bail!("closed before saying anything"),
            1 => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => return Ok(u16::from_be_bytes(len) == 32),
        }
    }
    bail!("sent half a message")
}

pub fn connect(stream: TcpStream, role: Role, me: &Identity, peer: &PublicKey) -> Result<(SecureReader, SecureWriter)> {
    let builder = Builder::new(SESSION.parse()?)
        .prologue(b"abrakeydabra session 1")?
        .local_private_key(&me.private)?
        .remote_public_key(peer)?;
    let (r, w, ..) = finish(stream, role, builder)?;
    Ok((r, w))
}

/// The last part of the result identifies this one handshake.
fn finish(
    mut stream: TcpStream,
    role: Role,
    builder: Builder,
) -> Result<(SecureReader, SecureWriter, PublicKey, Vec<u8>)> {
    let mut hs: HandshakeState = match role {
        Role::Dialer => builder.build_initiator()?,
        Role::Listener => builder.build_responder()?,
    };
    let mut buf = [0u8; 1024];
    while !hs.is_handshake_finished() {
        if hs.is_my_turn() {
            let n = hs.write_message(&[], &mut buf)?;
            write_frame(&mut stream, &buf[..n])?;
        } else {
            let frame = read_frame(&mut stream)?;
            hs.read_message(&frame, &mut buf).context("the other machine did not prove its identity")?;
        }
    }
    let peer = key(hs.get_remote_static().context("peer sent no key")?)?;
    let transcript = hs.get_handshake_hash().to_vec();
    // "Stateless" lets the reading and writing threads share the keys without
    // a lock; each keeps its own message counter.
    let state = Arc::new(hs.into_stateless_transport_mode()?);
    let reader = SecureReader { stream: stream.try_clone()?, state: state.clone(), nonce: 0 };
    Ok((reader, SecureWriter { stream, state, nonce: 0 }, peer, transcript))
}

pub struct SecureReader {
    stream: TcpStream,
    state: Arc<StatelessTransportState>,
    nonce: u64,
}

impl SecureReader {
    pub fn read<T: DeserializeOwned>(&mut self) -> Result<T> {
        let frame = read_frame(&mut self.stream)?;
        let mut plain = vec![0u8; frame.len()];
        // The counter is part of the encryption, so a replayed, reordered or
        // altered message fails here.
        let n = self.state.read_message(self.nonce, &frame, &mut plain).context("message failed authentication")?;
        self.nonce += 1;
        postcard::from_bytes(&plain[..n]).context("unknown message; are both machines on the same version?")
    }

    pub fn stream(&self) -> &TcpStream {
        &self.stream
    }
}

pub struct SecureWriter {
    stream: TcpStream,
    state: Arc<StatelessTransportState>,
    nonce: u64,
}

impl SecureWriter {
    /// Several messages go out in one system call, so usually one packet.
    pub fn write<T: Serialize>(&mut self, messages: &[T]) -> Result<()> {
        let mut out = Vec::new();
        for msg in messages {
            let plain = postcard::to_stdvec(msg)?;
            let mut frame = vec![0u8; plain.len() + TAG];
            let n = self.state.write_message(self.nonce, &plain, &mut frame)?;
            self.nonce += 1;
            out.extend_from_slice(&(n as u16).to_be_bytes());
            out.extend_from_slice(&frame[..n]);
        }
        self.stream.write_all(&out)?;
        Ok(())
    }

    pub fn stream(&self) -> &TcpStream {
        &self.stream
    }
}

/// TCP is a stream of bytes with no message boundaries, so each message is
/// preceded by its length.
fn write_frame(stream: &mut TcpStream, body: &[u8]) -> Result<()> {
    let mut out = (body.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(body);
    stream.write_all(&out)?;
    Ok(())
}

fn read_frame(stream: &mut TcpStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 2];
    stream.read_exact(&mut len).map_err(explain)?;
    let len = u16::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        bail!("oversized message ({len} bytes)");
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).map_err(explain)?;
    Ok(body)
}

/// Told apart from other errors, because during a handshake it is how a computer
/// that does not know us says no.
#[derive(Debug)]
pub struct HungUp;
impl std::error::Error for HungUp {}
impl std::fmt::Display for HungUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the other machine closed the connection")
    }
}

fn explain(e: std::io::Error) -> anyhow::Error {
    use std::io::ErrorKind::*;
    match e.kind() {
        UnexpectedEof | ConnectionReset | ConnectionAborted => HungUp.into(),
        WouldBlock | TimedOut => anyhow::anyhow!("the other machine stopped responding"),
        _ => e.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Message;
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    fn sockets() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let b = l.accept().unwrap().0;
        for s in [&a, &b] {
            s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        }
        (a, b)
    }

    #[test]
    fn both_sides_show_the_same_number() {
        let (a, b) = sockets();
        let (ida, idb) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let (puba, pubb) = (ida.public, idb.public);
        let t = thread::spawn(move || {
            assert!(wants_to_pair(&b).unwrap());
            let (mut r, _w, peer, number) = pair(b, Role::Listener, &idb).unwrap();
            assert_eq!(r.read::<Message>().unwrap(), Message::Ping(7));
            (peer, number)
        });
        let (_r, mut w, peer, number) = pair(a, Role::Dialer, &ida).unwrap();
        w.write(&[Message::Ping(7)]).unwrap();
        assert_eq!(peer, pubb);
        assert_eq!(t.join().unwrap(), (puba, number.clone()));
        assert_eq!((number.len(), &number[3..4]), (7, " "));
    }

    /// Someone relaying between two people who want to pair must hold two
    /// separate conversations, and the numbers give it away.
    #[test]
    fn a_middleman_makes_the_numbers_differ() {
        let ((a, a2), (b2, b)) = (sockets(), sockets());
        let end = |s, role| thread::spawn(move || pair(s, role, &Identity::generate().unwrap()).unwrap().3);
        let ends = [end(a, Role::Dialer), end(a2, Role::Listener), end(b2, Role::Dialer), end(b, Role::Listener)];
        let numbers = ends.map(|t| t.join().unwrap());
        assert_eq!(numbers[0], numbers[1]);
        assert_eq!(numbers[2], numbers[3]);
        assert_ne!(numbers[0], numbers[3]);
    }

    #[test]
    fn nobody_can_swap_their_number_afterwards() {
        let (a, b) = sockets();
        let t = thread::spawn(move || pair(b, Role::Listener, &Identity::generate().unwrap()).map(|_| ()));
        let me = Identity::generate().unwrap();
        let builder = Builder::new(PAIRING.parse().unwrap()).prologue(b"abrakeydabra pair 2").unwrap();
        let builder = builder.local_private_key(&me.private).unwrap();
        let (mut r, mut w, ..) = finish(a, Role::Dialer, builder).unwrap();
        w.write(&[[1u8; 32]]).unwrap(); // a promise
        let _: [u8; 32] = r.read().unwrap();
        w.write(&[[2u8; 32]]).unwrap(); // something else
        assert!(t.join().unwrap().is_err());
    }

    #[test]
    fn strangers_cannot_connect() {
        let (a, b) = sockets();
        let (me, friend, stranger) =
            (Identity::generate().unwrap(), Identity::generate().unwrap(), Identity::generate().unwrap());
        let my_public = me.public;
        let t = thread::spawn(move || {
            assert!(!wants_to_pair(&b).unwrap());
            connect(b, Role::Listener, &me, &friend.public).map(|_| ())
        });
        let theirs = connect(a, Role::Dialer, &stranger, &my_public);
        assert!(t.join().unwrap().is_err());
        assert!(theirs.is_err());
    }
}
