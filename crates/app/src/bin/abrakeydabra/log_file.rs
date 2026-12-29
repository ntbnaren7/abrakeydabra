//! A program without a terminal has nowhere to print, so its messages go to a
//! file. It goes on after a restart, or the reason for a crash would be gone,
//! and it never grows beyond two files of this size.

use std::fs::{File, OpenOptions};
use std::io::{Result, Write};
use std::path::PathBuf;

const FULL: u64 = 256 * 1024;

pub struct LogFile {
    path: PathBuf,
    file: File,
    size: u64,
}

impl LogFile {
    pub fn open(path: PathBuf) -> Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let size = file.metadata()?.len();
        Ok(LogFile { path, file, size })
    }
}

impl Write for LogFile {
    /// Gets one whole message at a time.
    fn write(&mut self, message: &[u8]) -> Result<usize> {
        if self.size >= FULL {
            // If this fails, a log that is too long is better than none.
            if std::fs::rename(&self.path, self.path.with_extension("old.log")).is_ok() {
                *self = Self::open(self.path.clone())?;
            } else {
                self.size = 0;
            }
        }
        self.file.write_all(message)?;
        self.size += message.len() as u64;
        Ok(message.len())
    }
    fn flush(&mut self) -> Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_on_and_stays_small() {
        let dir = std::env::temp_dir().join(format!("abra-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abra.log");
        LogFile::open(path.clone()).unwrap().write_all(b"first\n").unwrap();
        let mut log = LogFile::open(path.clone()).unwrap();
        log.write_all(b"second\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\nsecond\n");
        for _ in 0..FULL / 1000 * 5 {
            log.write_all(&[b'x'; 1000]).unwrap();
        }
        let total: u64 = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum();
        assert!(total > FULL && total <= 2 * FULL + 2000, "{total}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
