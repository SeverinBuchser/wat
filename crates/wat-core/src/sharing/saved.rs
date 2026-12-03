//! Sharing's state on disk: its token, and the port Remotes last reached, so that Sharing
//! survives restarts and Self-update. No file means Sharing is off.

use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::SharingError;

/// How many random bytes make a token: 128 bits (ADR 0005).
const TOKEN_BYTES: usize = 16;

#[derive(Serialize, Deserialize)]
pub(super) struct Saved {
    /// The secret in the link, in lower-case hex.
    pub(super) token: String,
    /// The port Sharing listened on last; `None` before it first listened.
    #[serde(default)]
    pub(super) port: Option<u16>,
}

impl Saved {
    /// A new, random token, not listened on yet.
    pub(super) fn new() -> Result<Saved, getrandom::Error> {
        let mut bytes = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Saved { token: bytes.iter().map(|b| format!("{b:02x}")).collect(), port: None })
    }

    /// The state saved at `path`; `None` when Sharing is off.
    pub(super) fn load(path: &Path) -> Result<Option<Saved>, SharingError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(SharingError::Load { path: path.to_owned(), source }),
        };
        serde_json::from_str(&text).map(Some).map_err(|source| SharingError::Parse { path: path.to_owned(), source })
    }

    /// Saves the state at `path`, readable only by the user: the token lets anyone in.
    pub(super) fn save(&self, path: &Path) -> Result<(), SharingError> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(path)?;
            file.write_all(serde_json::to_string(self).expect("Sharing's state serialises to JSON").as_bytes())
        };
        write().map_err(|source| SharingError::Save { path: path.to_owned(), source })
    }

    /// Removes the state at `path`, turning Sharing off for later runs.
    pub(super) fn remove(path: &Path) -> Result<(), SharingError> {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(SharingError::Remove { path: path.to_owned(), source }),
        }
    }
}
