//! Sharing: the App serving its Inbox to Remotes on the local network, through a secret link the
//! user starts and stops (ADR 0005). It keeps its token on disk, so it survives restarts and
//! Self-update, and follows the machine from network to network.

mod remote;
mod saved;

use std::net::{Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use qrcode::QrCode;
use qrcode::render::svg;

use crate::inbox::Inbox;
use remote::{Closing, Listener};
use saved::Saved;

/// The port Remotes reach first. When it's taken, Sharing takes any free port instead, and the
/// link says which.
pub const PORT: u16 = 4778;

/// The side of the QR code in the window, in pixels: big enough for a phone to read across a
/// desk.
const QR_SIZE: u32 = 240;

/// What went wrong with Sharing. Only [`Sharing::start`] returns one; the rest is logged, since it
/// must not keep the user from answering in the window.
#[derive(Debug, thiserror::Error)]
pub enum SharingError {
    #[error("can't make a token for Sharing: {0}")]
    Token(getrandom::Error),
    #[error("can't save Sharing's token to {path}: {source}")]
    Save { path: PathBuf, source: std::io::Error },
    #[error("can't read {path}: {source}")]
    Load { path: PathBuf, source: std::io::Error },
    #[error("{path} is not Sharing's state: {source}")]
    Parse { path: PathBuf, source: serde_json::Error },
    #[error("can't remove {path}; delete it to keep Sharing off after a restart: {source}")]
    Remove { path: PathBuf, source: std::io::Error },
    #[error("can't listen for Remotes on {address}: {message}")]
    Listen { address: Ipv4Addr, message: String },
}

/// Finds the machine's address on the local network; `None` when it has none.
type Address = Box<dyn Fn() -> Option<Ipv4Addr> + Send + Sync>;

struct State {
    /// `None` while Sharing is off.
    saved: Option<Saved>,
    /// `None` while Sharing is off, or on with no network to listen on.
    listener: Option<Listener>,
}

/// Sharing's state and its listener for Remotes. Only the user starts and stops it.
pub struct Sharing {
    file: PathBuf,
    inbox: Arc<Inbox>,
    /// The page Remotes load: the window's own `index.html`.
    page: Arc<str>,
    port: u16,
    address: Address,
    state: Mutex<State>,
}

impl Sharing {
    /// Sharing for `inbox`, saved in `file` and serving `page`, as the user left it: on with the
    /// same token if they never stopped it. It doesn't listen until [`Sharing::refresh`].
    pub fn new(file: PathBuf, inbox: Arc<Inbox>, page: String) -> Self {
        let saved = Saved::load(&file).unwrap_or_else(|e| {
            // Best-effort: a broken file must not keep the App from starting; the user starts
            // Sharing again.
            eprintln!("wat: {e}; Sharing is off");
            None
        });
        Sharing {
            file,
            inbox,
            page: page.into(),
            port: PORT,
            address: Box::new(lan_address),
            state: Mutex::new(State { saved, listener: None }),
        }
    }

    /// Tries `port` first instead of [`PORT`]; 0 picks a free one, for tests.
    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Finds the machine's address with `address` instead of [`lan_address`], for tests.
    pub fn address(mut self, address: impl Fn() -> Option<Ipv4Addr> + Send + Sync + 'static) -> Self {
        self.address = Box::new(address);
        self
    }

    /// Where Sharing keeps its token: `WAT_SHARING`, else `sharing.json` in the platform's data
    /// dir (`~/.local/share/wat` on Linux, `~/Library/Application Support/wat` on macOS).
    pub fn file_from_env() -> PathBuf {
        std::env::var_os("WAT_SHARING").map(PathBuf::from).unwrap_or_else(|| {
            dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("wat").join("sharing.json")
        })
    }

    /// Sharing's state. Its methods keep it consistent between statements, so a panic elsewhere
    /// must not take Sharing down with it.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Turns Sharing on with a new token, so links from before stop working, and listens on the
    /// network if there is one.
    pub fn start(&self) -> Result<(), SharingError> {
        let saved = Saved::new().map_err(SharingError::Token)?;
        saved.save(&self.file)?;
        let mut state = self.state();
        if let Some(old) = state.listener.take() {
            old.close(Closing::Stopped);
        }
        state.saved = Some(saved);
        self.follow(&mut state);
        Ok(())
    }

    /// Turns Sharing off: tells every Remote that it stopped and stops listening. The token is
    /// gone for good.
    pub fn stop(&self) {
        let mut state = self.state();
        state.saved = None;
        if let Some(listener) = state.listener.take() {
            listener.close(Closing::Stopped);
        }
        // Best-effort: Sharing is off for this run either way. A leftover file only turns it back
        // on with the old token after a restart, and the log says how to stop that.
        Saved::remove(&self.file).unwrap_or_else(|e| eprintln!("wat: {e}"));
    }

    /// Whether the user has Sharing on, network or not.
    pub fn is_on(&self) -> bool {
        self.state().saved.is_some()
    }

    /// Whether the machine has a network Sharing could listen on.
    pub fn has_network(&self) -> bool {
        (self.address)().is_some()
    }

    /// The link a Remote opens, `http://<address>:<port>/#t=<token>`. `None` while Sharing is
    /// off or has no network to listen on.
    pub fn link(&self) -> Option<String> {
        let state = self.state();
        let (saved, listener) = (state.saved.as_ref()?, state.listener.as_ref()?);
        Some(format!("http://{}:{}/#t={}", listener.address(), listener.port(), saved.token))
    }

    /// Follows the machine to its current network: listens there when Sharing is on, keeping
    /// the token. Remotes of the old address have to scan the QR code again. `true` when the
    /// link changed. Call it now and then; it is quick when nothing changed.
    pub fn refresh(&self) -> bool {
        let mut state = self.state();
        self.follow(&mut state)
    }

    fn follow(&self, state: &mut State) -> bool {
        let Some(saved) = state.saved.as_mut() else { return false };
        let address = (self.address)();
        if state.listener.as_ref().map(Listener::address) == address {
            return false;
        }
        if let Some(old) = state.listener.take() {
            old.close(Closing::Moved);
        }
        let Some(address) = address else { return true };
        // The port Remotes knew before, if any, so a restart doesn't make them scan again.
        let ports: Vec<u16> = saved.port.into_iter().chain([self.port, 0]).collect();
        match Listener::bind(address, &ports) {
            Ok(listener) => {
                listener.serve(self.inbox.clone(), saved.token.clone(), self.page.clone());
                if saved.port != Some(listener.port()) {
                    saved.port = Some(listener.port());
                    // Best-effort: the next restart only takes another port, and Remotes scan again.
                    saved.save(&self.file).unwrap_or_else(|e| eprintln!("wat: {e}"));
                }
                state.listener = Some(listener);
            }
            // Best-effort: Sharing stays on and tries again on the next refresh.
            Err(e) => eprintln!("wat: {e}"),
        }
        true
    }
}

/// The IPv4 address of the interface the default route leaves through: the one other devices on
/// the local network reach. `None` without a network. Never `0.0.0.0`, which would also answer
/// on VPN and container interfaces (ADR 0005).
pub fn lan_address() -> Option<Ipv4Addr> {
    // Connecting a UDP socket only picks a route; it sends nothing. 192.0.2.1 is a documentation
    // address (RFC 5737), so it goes out through the default route like any other.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// The QR code of `link`, as an SVG image: dark modules on white, which every camera reads.
pub fn qr_svg(link: &str) -> String {
    match QrCode::new(link) {
        Ok(code) => code.render::<svg::Color>().min_dimensions(QR_SIZE, QR_SIZE).quiet_zone(true).build(),
        // A link is far shorter than a QR code holds, so this is never reached in practice.
        Err(e) => {
            eprintln!("wat: can't draw the QR code of {link}: {e}");
            String::new()
        }
    }
}
