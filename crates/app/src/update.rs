//! Looks for a newer version, and on a Mac installs it. Only when someone asks
//! for it: the app never goes to the internet by itself.
//!
//! macOS warns about every download from a browser, so without this each update
//! would need a trip to System Settings. A file that the app fetches itself does
//! not get that mark. That makes our own check the only one, so nothing is
//! replaced before the new app has proven to carry our certificate.
//!
//! The work is done by `curl`, which is part of both systems. A library for
//! encrypted downloads would be larger than the rest of the app.

use anyhow::{Context, Result, bail, ensure};
use std::process::Command;

const RELEASES: &str = "https://github.com/ntbnaren7/abrakeydabra/releases";
const HERE: &str = env!("CARGO_PKG_VERSION");

/// The page to download from by hand.
pub fn page() -> String {
    format!("{RELEASES}/latest")
}

/// The version of the latest release, if it is newer than this one.
pub fn newer() -> Result<Option<String>> {
    // This address leads to the one of the latest release, which ends in its version.
    let to = curl(&["--max-time", "20", "--output", NOWHERE, "--write-out", "%{redirect_url}", &page()])
        .context("Could not reach GitHub. Is this computer online?")?;
    let version = to.trim().strip_prefix(RELEASES).and_then(|rest| rest.strip_prefix("/tag/v"));
    let version = version.context("GitHub gave an unexpected answer. Try again later.")?;
    Ok(is_newer(version, HERE)?.then(|| version.to_string()))
}

fn is_newer(there: &str, here: &str) -> Result<bool> {
    Ok(numbers(there)? > numbers(here)?)
}

/// Also makes sure that a version is nothing but numbers. It becomes part of file names.
fn numbers(version: &str) -> Result<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(str::parse).collect::<Result<_, _>>().unwrap_or_default();
    let numbers = parts.try_into().ok().filter(|n: &[u32; 3]| version == n.map(|n| n.to_string()).join("."));
    numbers.with_context(|| format!("{version:?} is not a version"))
}

const NOWHERE: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn curl(args: &[&str]) -> Result<String> {
    // By its full path, so that no other program can take its place.
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let system = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
        let mut command = Command::new(format!(r"{system}\System32\curl.exe"));
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    #[cfg(not(windows))]
    let mut command = Command::new("/usr/bin/curl");
    // -q: without the settings of the user, which could turn off the encryption.
    command.args(["-q", "--silent", "--show-error", "--fail", "--proto", "=https", "--connect-timeout", "10"]);
    run(command.args(args))
}

fn run(command: &mut Command) -> Result<String> {
    let out = command.stdin(std::process::Stdio::null()).output()?;
    ensure!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr).trim());
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(target_os = "macos"))]
pub use elsewhere::*;
#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use super::*;

    pub fn can_install() -> bool {
        false
    }

    pub fn install(_: &str) -> Result<()> {
        bail!("Please download the new version from the website.")
    }
}

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::DirBuilderExt;
    use std::path::{Path, PathBuf};

    const OURS: &str = "=identifier \"io.github.ntbnaren7.abrakeydabra\" and certificate leaf = H\"5528a94342c614502ac414885d24c0c2d50005cc\"";

    /// The folder `Abrakeydabra.app` that this program is in.
    fn this_app() -> Option<PathBuf> {
        let app = std::env::current_exe().ok()?.ancestors().nth(3)?.to_owned();
        app.extension().is_some_and(|e| e == "app").then_some(app)
    }

    /// Not for a build of your own: it would be replaced by something you did not
    /// build. And not when macOS runs the app from a hidden copy, as it does until
    /// a download is moved to another folder, or when this user may not change the folder.
    pub fn can_install() -> bool {
        let writable = |folder: &Path| {
            let path = CString::new(folder.as_os_str().as_bytes());
            path.is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
        };
        this_app().is_some_and(|app| {
            app.parent().is_some_and(writable)
                && !app.starts_with("/Volumes")
                && !app.to_string_lossy().contains("/AppTranslocation/")
                && is_ours(&app).is_ok()
        })
    }

    fn is_ours(app: &Path) -> Result<()> {
        let check = ["--verify", "--deep", "--strict", "-R", OURS];
        run(Command::new("/usr/bin/codesign").args(check).arg(app)).map(|_| ())
    }

    /// A folder that is gone when this is dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(inside: &Path, name: &str) -> Result<Self> {
            let path = inside.join(format!("{name}-{}", std::process::id()));
            // Fails if it exists, so nobody can have prepared it.
            std::fs::DirBuilder::new().mode(0o700).create(&path)?;
            Ok(Folder(path))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// An opened disk image, closed when this is dropped.
    struct Disk(PathBuf);

    impl Drop for Disk {
        fn drop(&mut self) {
            let _ = run(Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&self.0));
        }
    }

    /// Puts this version in the place of the running one. Start the app again afterwards.
    pub fn install(version: &str) -> Result<()> {
        numbers(version)?;
        let app = this_app().context("This is not an app.")?;
        let place = app.parent().context("The app is in no folder.")?;
        // On the same disk as the app, so that the two can be swapped.
        let next = Folder::new(place, ".Abrakeydabra-update")
            .with_context(|| format!("Abrakeydabra may not change the folder {}.", place.display()))?;
        let new = next.0.join("Abrakeydabra.app");
        {
            let work = Folder::new(&std::env::temp_dir(), "abrakeydabra-update")?;
            let (file, disk) = (work.0.join("new.dmg"), work.0.join("disk"));
            let from = format!("{RELEASES}/download/v{version}/Abrakeydabra-{version}-mac.dmg");
            let to = file.to_string_lossy();
            curl(&["--location", "--max-time", "600", "--max-filesize", "100000000", "--output", &to, &from])
                .context("The download did not work.")?;
            std::fs::create_dir(&disk)?;
            let open = ["attach", "-quiet", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"];
            run(Command::new("/usr/bin/hdiutil").args(open).arg(&disk).arg(&file))
                .context("The download is damaged.")?;
            let disk = Disk(disk);
            run(Command::new("/usr/bin/ditto").arg(disk.0.join("Abrakeydabra.app")).arg(&new))
                .context("The new version could not be copied.")?;
        }
        check(&new, version)?;
        swap(&new, &app).context("The new version could not be put in place.")
    }

    /// Checks the copy that will be used, not the download it came from.
    fn check(new: &Path, version: &str) -> Result<()> {
        is_ours(new).context("The new version is not signed by us, so it was not installed.")?;
        // An old version has our signature too, and its old mistakes.
        let field = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"];
        let is = run(Command::new("/usr/bin/plutil").args(field).arg(new.join("Contents/Info.plist")))?;
        ensure!(is.trim() == version, "The download is version {}, not {version}.", is.trim());
        ensure!(is_newer(version, HERE)?, "Version {version} is not newer.");
        Ok(())
    }

    /// In one step: there is no moment without a working app.
    fn swap(a: &Path, b: &Path) -> Result<()> {
        let c = |p: &Path| CString::new(p.as_os_str().as_bytes());
        if unsafe { libc::renamex_np(c(a)?.as_ptr(), c(b)?.as_ptr(), libc::RENAME_SWAP) } != 0 {
            bail!(std::io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn other_apps_are_refused() {
            // Signed by Apple, so valid, but not ours.
            let calculator = Path::new("/System/Applications/Calculator.app");
            assert!(calculator.exists());
            let error = check(calculator, "99.0.0").unwrap_err();
            assert!(error.to_string().contains("not signed by us"), "{error:#}");
        }

        #[test]
        fn swaps_two_folders() {
            let folder = Folder::new(&std::env::temp_dir(), "abra-swap").unwrap();
            let (a, b) = (folder.0.join("a"), folder.0.join("b"));
            for (path, words) in [(&a, "new"), (&b, "old")] {
                std::fs::create_dir(path).unwrap();
                std::fs::write(path.join("x"), words).unwrap();
            }
            swap(&a, &b).unwrap();
            assert_eq!(std::fs::read_to_string(b.join("x")).unwrap(), "new");
            assert_eq!(std::fs::read_to_string(a.join("x")).unwrap(), "old");
            let path = folder.0.clone();
            drop(folder);
            assert!(!path.exists());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.10", "0.1.9").unwrap());
        assert!(is_newer("1.0.0", "0.9.9").unwrap());
        assert!(!is_newer("0.1.1", "0.1.1").unwrap());
        assert!(!is_newer("0.1.0", "0.1.1").unwrap());
        for bad in ["", "1.0", "1.0.0.0", "1.0.0-beta", "1.0.+1", "01.0.0", "../../x", "1.0.0/.."] {
            assert!(numbers(bad).is_err(), "accepted {bad:?}");
        }
    }
}
