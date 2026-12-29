//! Where this computer's secret key and the one computer it trusts are kept.
//!
//! Whoever can change these decides who controls this computer, so they do not
//! belong in a settings file that any program can write.
//!
//! * macOS: the login keychain. macOS marks each entry with the program that
//!   made it, so ours cannot be read by others and theirs are not taken for
//!   ours. Deleting ours is possible, and only unpairs. This matters, because a
//!   program without the Accessibility permission could otherwise borrow ours by
//!   adding itself as a trusted peer. In the downloads, a helper that is the same
//!   in every version makes the entry, so that updates can read it: see `helper`.
//! * Windows: a file encrypted for this user (DPAPI). That protects copies and
//!   backups of it, and keeps other users out. It cannot stop a program running
//!   as the same user, but such a program may already control the keyboard.

use abrakeydabra_core::secure::{Identity, PublicKey};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The two programs do not trust each other's computers. Otherwise a script
/// could answer the questions of the terminal one to get into the app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Owner {
    App,
    Terminal,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Peer {
    pub key: PublicKey,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    private: [u8; 32],
    public: PublicKey,
    peer: Option<Peer>,
}

/// Read what is stored. The first time, make a key and store that.
pub fn open(owner: Owner) -> Result<(Identity, Option<Peer>)> {
    if let Some(bytes) = store::read(owner)? {
        let c: Contents = serde_json::from_slice(&bytes).context("the stored key is damaged")?;
        return Ok((Identity { private: c.private, public: c.public }, c.peer));
    }
    let identity = Identity::generate()?;
    save(owner, &identity, None)?;
    Ok((identity, None))
}

pub fn save(owner: Owner, identity: &Identity, peer: Option<&Peer>) -> Result<()> {
    let contents = Contents { private: identity.private, public: identity.public, peer: peer.cloned() };
    store::write(owner, &serde_json::to_vec(&contents)?)
}

/// Tests and development only: see `config::testing`.
fn plain_file(owner: Owner) -> Option<std::path::PathBuf> {
    crate::config::testing("ABRA_DIR").map(|dir| std::path::Path::new(&dir).join(format!("{owner:?}.trust")))
}

fn read_file(path: &std::path::Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

#[cfg(target_os = "macos")]
mod helper;

#[cfg(target_os = "macos")]
mod store {
    use super::*;
    use security_framework::base::Error;
    use security_framework::item::{ItemClass, ItemSearchOptions, Reference, SearchResult};
    use security_framework::os::macos::keychain::SecKeychain;
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const NOT_FOUND: i32 = -25300; // errSecItemNotFound
    const NOT_OURS: i32 = -25293; // errSecAuthFailed
    const ACCOUNT: &str = "trust";

    fn service(owner: Owner) -> &'static str {
        match owner {
            Owner::App => "Abrakeydabra",
            Owner::Terminal => "Abrakeydabra terminal",
        }
    }

    /// Always this one file. The usual way searches a list of keychains that
    /// any program can add its own to, with entries made to look like ours. The
    /// home folder comes from the user database, because `HOME` can be faked too.
    fn login() -> Result<SecKeychain> {
        let home = unsafe {
            let user = libc::getpwuid(libc::getuid());
            anyhow::ensure!(!user.is_null(), "cannot find this user's home folder");
            CStr::from_ptr((*user).pw_dir)
        };
        let path = Path::new(OsStr::from_bytes(home.to_bytes())).join("Library/Keychains/login.keychain-db");
        anyhow::ensure!(path.exists(), "there is no login keychain at {}", path.display());
        Ok(SecKeychain::open(path)?)
    }

    /// Asks for the password only if it is locked. In a locked one, our entry looks
    /// like one of another program and can still be deleted.
    fn unlocked() -> Result<SecKeychain> {
        let mut keychain = login()?;
        keychain.unlock(None)?;
        Ok(keychain)
    }

    pub fn read(owner: Owner) -> Result<Option<Vec<u8>>> {
        match plain_file(owner) {
            Some(file) => read_file(&file),
            None => {
                let keychain = unlocked()?;
                if owner == Owner::App && helper::exists() {
                    let answer = helper::ask(None)?;
                    return found(answer.status, answer.bytes);
                }
                read_from(&keychain, service(owner))
            }
        }
    }

    pub fn write(owner: Owner, bytes: &[u8]) -> Result<()> {
        match plain_file(owner) {
            Some(file) => Ok(std::fs::write(file, bytes)?),
            None if owner == Owner::App && helper::exists() => {
                unlocked()?;
                let status = helper::ask(Some(bytes))?.status;
                anyhow::ensure!(status == 0, "could not save to the keychain: {}", Error::from_code(status));
                Ok(())
            }
            None => write_to(&unlocked()?, service(owner), bytes),
        }
    }

    pub fn read_from(keychain: &SecKeychain, service: &str) -> Result<Option<Vec<u8>>> {
        // For an entry made by another program, macOS would ask the person for
        // their password to let us in. Nobody can judge that question, so do not ask.
        let _silent = SecKeychain::disable_user_interaction()?;
        match keychain.find_generic_password(service, ACCOUNT) {
            Ok((bytes, _)) => found(0, bytes.to_vec()),
            Err(e) => found(e.code(), Vec::new()),
        }
    }

    /// An entry that is not ours counts as none: unpaired is always safe. This also
    /// happens after an update of an app without the helper.
    fn found(status: i32, bytes: Vec<u8>) -> Result<Option<Vec<u8>>> {
        match status {
            0 => Ok(Some(bytes)),
            NOT_FOUND => Ok(None),
            NOT_OURS => {
                log::warn!("the keychain entry was made by another program or build; starting unpaired");
                Ok(None)
            }
            _ => Err(Error::from_code(status)).context("macOS did not let Abrakeydabra read its key in the keychain"),
        }
    }

    /// Replaces the entry instead of changing it. A changed entry would keep
    /// the access rules of whoever made it.
    pub fn write_to(keychain: &SecKeychain, service: &str, bytes: &[u8]) -> Result<()> {
        let old = ItemSearchOptions::new()
            .keychains(std::slice::from_ref(keychain))
            .class(ItemClass::generic_password())
            .service(service)
            .account(ACCOUNT)
            .load_refs(true)
            .search();
        for item in old.unwrap_or_default() {
            if let SearchResult::Ref(Reference::KeychainItem(item)) = item {
                item.delete();
            }
        }
        keychain.add_generic_password(service, ACCOUNT, bytes).context("could not save to the keychain")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use security_framework::os::macos::keychain::CreateOptions;
        use std::process::Command;

        fn security(args: &[&str]) -> String {
            let out = Command::new("security").args(args).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            String::from_utf8(out.stdout).unwrap()
        }

        struct Temporary(String);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = Command::new("security").args(["delete-keychain", &self.0]).status();
            }
        }

        /// Uses a keychain of its own, never the user's. It has to be in this
        /// folder: elsewhere macOS does not mark who made an entry.
        #[test]
        fn entries_of_other_programs_do_not_count() {
            let before = security(&["list-keychains"]);
            let home = std::env::var("HOME").unwrap();
            let file = format!("{home}/Library/Keychains/abra-test-{}.keychain-db", std::process::id());
            let keychain = CreateOptions::new().password("test").create(&file).unwrap();
            let temporary = Temporary(file.clone());
            let read = |service| read_from(&keychain, service).unwrap();

            assert_eq!(read("ours"), None);
            write_to(&keychain, "ours", b"one").unwrap();
            write_to(&keychain, "ours", b"two").unwrap();
            assert_eq!(read("ours").unwrap(), b"two");

            // Planted by another program: one open to all, one naming only us.
            let me = std::env::current_exe().unwrap();
            for (service, rule) in [("all", vec!["-A"]), ("named", vec!["-T", me.to_str().unwrap()])] {
                let entry = ["-s", service, "-a", ACCOUNT, "-w", "evil", &file];
                security(&[&["add-generic-password"], &rule[..], &entry[..]].concat());
                assert_eq!(read(service), None, "accepted an entry from another program");
                // And it does not get in the way of our own.
                write_to(&keychain, service, b"good").unwrap();
                assert_eq!(read(service).unwrap(), b"good");
            }
            drop(temporary);
            assert_eq!(security(&["list-keychains"]), before, "the user's list of keychains changed");
        }
    }
}

#[cfg(windows)]
mod store {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::*;

    fn file(owner: Owner) -> Result<std::path::PathBuf> {
        Ok(crate::config::dir()?.join(format!("{owner:?}.trust")))
    }

    pub fn read(owner: Owner) -> Result<Option<Vec<u8>>> {
        if let Some(file) = plain_file(owner) {
            return read_file(&file);
        }
        read_file(&file(owner)?)?
            .map(|b| crypt(&b, false).context("Windows could not decrypt the stored key"))
            .transpose()
    }

    pub fn write(owner: Owner, bytes: &[u8]) -> Result<()> {
        if let Some(file) = plain_file(owner) {
            return Ok(std::fs::write(file, bytes)?);
        }
        let path = file(owner)?;
        std::fs::create_dir_all(crate::config::dir()?)?;
        // Written aside first, so that a crash cannot leave half a file.
        let new = path.with_extension("new");
        std::fs::write(&new, crypt(bytes, true)?)?;
        Ok(std::fs::rename(new, path)?)
    }

    fn crypt(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        unsafe {
            let ok = if encrypt {
                CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(result)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn encrypts_and_notices_changes() {
            let mut secret = crypt(b"the secret key", true).unwrap();
            assert!(!secret.windows(6).any(|w| w == b"secret"));
            assert_eq!(crypt(&secret, false).unwrap(), b"the secret key");
            let middle = secret.len() / 2;
            secret[middle] ^= 1;
            assert!(crypt(&secret, false).is_err());
        }
    }
}
