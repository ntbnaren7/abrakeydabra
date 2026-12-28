//! Encryption, using the Noise protocol framework (the design behind
//! WireGuard). There is no cryptography of our own here, only the choice of
//! handshake.
//!
//! * Pairing, once: `XXpsk3`. Neither side knows the other yet, so both send
//!   their public key, and a code typed by the user proves nobody sits between.
//! * Every connection after that: `KK`. Both sides already know the key they
//!   expect, so any other machine fails the handshake.

use crate::protocol::Message;
use anyhow::{Context, Result, bail};
use snow::{Builder, HandshakeState, StatelessTransportState};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

const SESSION: &str = "Noise_KK_25519_ChaChaPoly_BLAKE2s";
const PAIRING: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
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

/// 16 characters from a 32-letter alphabet: 80 random bits. A short 6-digit
/// code would be guessable offline by someone who recorded the handshake.
/// The alphabet has no I, L, O or U, so nothing is easily misread.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub fn new_pairing_code() -> Result<String> {
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let chars: Vec<u8> = raw.iter().map(|b| ALPHABET[(b % 32) as usize]).collect();
    Ok(chars.chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-"))
}

/// Stretch the typed code to the 32 bytes Noise wants. Plain padding is fine
/// because the code itself is random, unlike a human-chosen password.
fn code_to_psk(code: &str) -> Result<[u8; 32]> {
    let mut psk = [0u8; 32];
    let mut n = 0;
    for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        if n == 16 || !ALPHABET.contains(&(c as u8)) || !c.is_ascii() {
            bail!("that is not a pairing code");
        }
        psk[n] = c as u8;
        n += 1;
    }
    if n != 16 {
        bail!("a pairing code has 16 characters, got {n}");
    }
    Ok(psk)
}

/// Exchange public keys, authenticated by the code. The result is only safe to
/// save after the peer's first encrypted message has been read successfully.
pub fn pair(
    stream: TcpStream,
    role: Role,
    me: &Identity,
    code: &str,
) -> Result<(SecureReader, SecureWriter, PublicKey)> {
    let psk = code_to_psk(code)?;
    let builder = Builder::new(PAIRING.parse()?)
        .prologue(b"abrakeydabra pair 1")?
        .local_private_key(&me.private)?
        .psk(3, &psk)?;
    finish(stream, role, builder)
}

pub fn connect(stream: TcpStream, role: Role, me: &Identity, peer: &PublicKey) -> Result<(SecureReader, SecureWriter)> {
    let builder = Builder::new(SESSION.parse()?)
        .prologue(b"abrakeydabra session 1")?
        .local_private_key(&me.private)?
        .remote_public_key(peer)?;
    let (r, w, _) = finish(stream, role, builder)?;
    Ok((r, w))
}

fn finish(mut stream: TcpStream, role: Role, builder: Builder) -> Result<(SecureReader, SecureWriter, PublicKey)> {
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
    // "Stateless" lets the reading and writing threads share the keys without
    // a lock; each keeps its own message counter.
    let state = Arc::new(hs.into_stateless_transport_mode()?);
    let reader = SecureReader { stream: stream.try_clone()?, state: state.clone(), nonce: 0 };
    Ok((reader, SecureWriter { stream, state, nonce: 0 }, peer))
}

pub struct SecureReader {
    stream: TcpStream,
    state: Arc<StatelessTransportState>,
    nonce: u64,
}

impl SecureReader {
    pub fn read(&mut self) -> Result<Message> {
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
    pub fn write(&mut self, messages: &[Message]) -> Result<()> {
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

fn explain(e: std::io::Error) -> anyhow::Error {
    use std::io::ErrorKind::*;
    match e.kind() {
        UnexpectedEof | ConnectionReset | ConnectionAborted => {
            anyhow::anyhow!("the other machine closed the connection")
        }
        WouldBlock | TimedOut => anyhow::anyhow!("the other machine stopped responding"),
        _ => e.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn pairs_with_the_right_code() {
        let (a, b) = sockets();
        let (ida, idb) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let (puba, pubb) = (ida.public, idb.public);
        let code = new_pairing_code().unwrap();
        // Typed sloppily: lower case, no dashes.
        let typed = code.replace('-', " ").to_lowercase();
        let t = thread::spawn(move || {
            let (mut r, mut w, peer) = pair(b, Role::Listener, &idb, &code).unwrap();
            assert_eq!(r.read().unwrap(), Message::Enter);
            w.write(&[Message::Leave, Message::Ping(7)]).unwrap();
            peer
        });
        let (mut r, mut w, peer) = pair(a, Role::Dialer, &ida, &typed).unwrap();
        w.write(&[Message::Enter]).unwrap();
        assert_eq!(r.read().unwrap(), Message::Leave);
        assert_eq!(r.read().unwrap(), Message::Ping(7));
        assert_eq!(peer, pubb);
        assert_eq!(t.join().unwrap(), puba);
    }

    #[test]
    fn wrong_code_is_rejected_by_both() {
        let (a, b) = sockets();
        let t = thread::spawn(move || {
            pair(b, Role::Listener, &Identity::generate().unwrap(), &new_pairing_code().unwrap()).map(|_| ())
        });
        let dialer = pair(a, Role::Dialer, &Identity::generate().unwrap(), &new_pairing_code().unwrap());
        // The dialer sends last, so it learns of the failure on its first read.
        let dialer = dialer.and_then(|(mut r, _, _)| r.read());
        assert!(t.join().unwrap().is_err());
        assert!(dialer.is_err());
    }

    #[test]
    fn strangers_cannot_connect() {
        let (a, b) = sockets();
        let (me, friend, stranger) =
            (Identity::generate().unwrap(), Identity::generate().unwrap(), Identity::generate().unwrap());
        let my_public = me.public;
        let t = thread::spawn(move || connect(b, Role::Listener, &me, &friend.public).map(|_| ()));
        let theirs = connect(a, Role::Dialer, &stranger, &my_public);
        assert!(t.join().unwrap().is_err());
        assert!(theirs.is_err());
    }

    #[test]
    fn bad_codes() {
        assert!(code_to_psk("1234").is_err());
        assert!(code_to_psk("0123-4567-89AB-CDE!").is_err());
        assert!(code_to_psk("0123-4567-89AB-CDEÉ").is_err());
        assert_eq!(code_to_psk("oil3-4567-89AB-CDEF").unwrap(), code_to_psk("0113456789ABCDEF").unwrap());
    }
}
