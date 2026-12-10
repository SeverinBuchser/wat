//! The agents' endpoint on `127.0.0.1`: `POST /round` holds the request open until the user
//! submits or closes the Round (ADR 0002), `POST /show` shows a Card's Round in the App after all,
//! and `POST /updated` tells the app that `wat update` replaced its install. A Card's Backend
//! follows the Inbox here as Remotes do on Sharing's listener: the page commands under `/api/`,
//! and a WebSocket of changes (ADR 0006).

use std::io::Read;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use tiny_http::{Header, Method, Request, Response, StatusCode};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use crate::commands::{self, Args};
use crate::inbox::{Ending, Inbox};
use crate::round::{Round, parse_round};

/// The port the app listens on and the CLI connects to.
pub const PORT: u16 = 4777;

/// The largest Round body read: far above any real Round, so a bad client can't fill the memory.
const MAX_BODY: u64 = 1_000_000;

/// How long a page's WebSocket stays quiet before it is pinged, so one that went away without
/// closing it is noticed and unsubscribed.
const PING_INTERVAL: Duration = Duration::from_secs(20);

/// What `wat <file>` prints when the user closed the Round, after `Abandoned: `.
pub const ABANDONED: &str = "the user closed this Round without answering";

/// What the app does when something arrives at the endpoint. Called on the request's own
/// thread, outside any lock.
pub trait Notifier: Send + Sync {
    /// A Round joined the Inbox: show it.
    fn round_arrived(&self, round: &Round);
    /// `wat update` installed `version` in place of the running app's install.
    fn update_installed(&self, version: &str);
}

/// Why the endpoint couldn't start.
#[derive(Debug, thiserror::Error)]
#[error("can't listen on 127.0.0.1:{port}: {message}; is another wat app already running?")]
pub struct BindError {
    port: u16,
    message: String,
}

/// The bound endpoint, not serving yet.
pub struct Server {
    http: tiny_http::Server,
    port: u16,
}

impl Server {
    /// Binds `127.0.0.1:port`; port 0 picks a free one, for tests.
    pub fn bind(port: u16) -> Result<Server, BindError> {
        let http =
            tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| BindError { port, message: e.to_string() })?;
        let port = http.server_addr().to_ip().map_or(port, |a| a.port());
        Ok(Server { http, port })
    }

    /// The port it is bound to.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Answers requests until the process ends, each on its own thread, since a Round's request
    /// stays open until the user acts.
    pub fn serve(self, inbox: Arc<Inbox>, notifier: Arc<dyn Notifier>) {
        for request in self.http.incoming_requests() {
            let (inbox, notifier) = (inbox.clone(), notifier.clone());
            let port = self.port;
            std::thread::spawn(move || handle(request, port, &inbox, notifier.as_ref()));
        }
    }
}

fn handle(mut request: Request, port: u16, inbox: &Inbox, notifier: &dyn Notifier) {
    let header = |name: &str| {
        request
            .headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
            .map(|h| h.value.to_string())
            .unwrap_or_default()
    };
    let (host, content_type) = (header("Host"), header("Content-Type"));
    // The Host check blocks DNS rebinding; requiring JSON forces a CORS preflight, so web pages
    // can't post Rounds.
    let (status, body) = if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        (403, "forbidden".to_owned())
    } else if *request.method() == Method::Get && request.url() == "/api/changes" {
        // Every browser sends an `Origin` with a WebSocket, and nothing else here needs one, so
        // web pages can't follow the Inbox (ADR 0006).
        if !header("Origin").is_empty() {
            (403, "forbidden".to_owned())
        } else if header("Sec-WebSocket-Key").is_empty() || !header("Upgrade").eq_ignore_ascii_case("websocket") {
            (400, "expected a WebSocket".to_owned())
        } else {
            let key = header("Sec-WebSocket-Key");
            return changes(request, &key, inbox);
        }
    } else if *request.method() != Method::Post {
        (404, "not found".to_owned())
    } else if !content_type.starts_with("application/json") {
        (415, "expected application/json".to_owned())
    } else {
        match request.url().to_owned().as_str() {
            "/round" => receive(&mut request, inbox, notifier),
            "/updated" => updated(&mut request, notifier),
            "/show" => show(&mut request, inbox, notifier),
            path => match path.strip_prefix("/api/") {
                Some(command) => page_command(&mut request, command, inbox),
                None => (404, "not found".to_owned()),
            },
        }
    };
    // The client may have gone; there's no one left to tell.
    let _ = request.respond(Response::from_string(body).with_status_code(status));
}

fn read_body(request: &mut Request) -> Result<String, (u16, String)> {
    let mut raw = String::new();
    request.as_reader().take(MAX_BODY).read_to_string(&mut raw).map_err(|_| (400, "body must be UTF-8".to_owned()))?;
    Ok(raw)
}

fn receive(request: &mut Request, inbox: &Inbox, notifier: &dyn Notifier) -> (u16, String) {
    let raw = match read_body(request) {
        Ok(raw) => raw,
        Err(refusal) => return refusal,
    };
    let round = match parse_round(&raw) {
        Ok(round) => round,
        Err(e) => return (400, e.to_string()),
    };
    let waiting = inbox.receive(round);
    // A Card shows the Round in yap instead, unless the CLI asks for it after all (ADR 0006).
    if !waiting.round().card {
        notifier.round_arrived(waiting.round());
    }
    // If the agent disconnects, its tab stays until the user answers or closes it.
    match waiting.wait() {
        Some(Ending::Answered(answers)) => {
            (200, serde_json::to_string_pretty(&answers).expect("Answers serialise to JSON"))
        }
        Some(Ending::Abandoned) => (409, ABANDONED.to_owned()),
        None => (500, "the wat app stopped".to_owned()),
    }
}

fn updated(request: &mut Request, notifier: &dyn Notifier) -> (u16, String) {
    #[derive(serde::Deserialize)]
    struct Updated {
        version: String,
    }
    let raw = match read_body(request) {
        Ok(raw) => raw,
        Err(refusal) => return refusal,
    };
    match serde_json::from_str::<Updated>(&raw) {
        Ok(u) => {
            notifier.update_installed(&u.version);
            (200, String::new())
        }
        Err(e) => (400, e.to_string()),
    }
}

/// Shows a Card's Round in the App after all, as if it had just arrived.
fn show(request: &mut Request, inbox: &Inbox, notifier: &dyn Notifier) -> (u16, String) {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Show {
        round_id: String,
    }
    let raw = match read_body(request) {
        Ok(raw) => raw,
        Err(refusal) => return refusal,
    };
    let show = match serde_json::from_str::<Show>(&raw) {
        Ok(show) => show,
        Err(e) => return (400, e.to_string()),
    };
    match inbox.rounds().into_iter().find(|r| r.id == show.round_id) {
        Some(round) => {
            notifier.round_arrived(&round);
            (200, String::new())
        }
        None => (409, "this Round is no longer waiting for Answers".to_owned()),
    }
}

/// A command a page on this machine sends the Inbox, as a Card's Backend does (ADR 0006).
fn page_command(request: &mut Request, command: &str, inbox: &Inbox) -> (u16, String) {
    let raw = match read_body(request) {
        Ok(raw) => raw,
        Err(refusal) => return refusal,
    };
    match serde_json::from_str::<Args>(&raw) {
        Ok(args) => commands::run(command, args, inbox),
        Err(e) => (400, e.to_string()),
    }
}

/// Upgrades the request to a WebSocket and sends every change to the Inbox until the page goes
/// away, as Sharing's listener does for Remotes.
fn changes(request: Request, key: &str, inbox: &Inbox) {
    // Subscribed before the handshake ends, so a page misses no change made once it is open.
    let (tx, rx) = mpsc::channel();
    inbox.subscribe(move |change| tx.send(change.clone()).is_ok());
    let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
    let accept = Header::from_bytes("Sec-WebSocket-Accept", accept).expect("a valid header");
    let stream = request.upgrade("websocket", Response::empty(StatusCode(101)).with_header(accept));
    let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);
    loop {
        let message = match rx.recv_timeout(PING_INTERVAL) {
            Ok(change) => Message::text(serde_json::to_string(&change).expect("a Change serialises to JSON")),
            Err(mpsc::RecvTimeoutError::Timeout) => Message::Ping(Default::default()),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        // Dropping `rx` unsubscribes it from the Inbox at its next change.
        if socket.send(message).is_err() {
            break;
        }
    }
}
