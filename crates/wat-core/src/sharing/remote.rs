//! The listener Remotes reach while Sharing is on: the page, the answering API and a WebSocket
//! of changes, behind the token (ADR 0005). It is separate from the agents' endpoint and never
//! accepts `POST /round`.

use std::collections::HashMap;
use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use serde::Deserialize;
use tiny_http::{Header, Method, Request, Response, StatusCode};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use super::SharingError;
use crate::inbox::{Change, Inbox};
use crate::round::{Answer, Draft};

/// The cookie a Remote gets for its token, so the token only travels once.
const COOKIE: &str = "wat_sharing";

/// The largest request body read: far above any real set of Answers, so a bad client can't fill
/// the memory.
const MAX_BODY: u64 = 1_000_000;

/// What a Remote hears when its token or cookie isn't Sharing's current one.
const REFUSED: &str = "this link no longer works; scan the QR code again";

/// How long a Remote's WebSocket stays quiet before it is pinged, so a Remote that went away
/// without closing it (a phone locked, out of range) is noticed and dropped.
const PING_INTERVAL: Duration = Duration::from_secs(20);

/// Why a listener closed, as its Remotes learn it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Closing {
    /// The user stopped Sharing: the Remote says so, and stops trying.
    Stopped,
    /// The machine left the network, or changed address: the Remote tries again, then asks for
    /// the QR code.
    Moved,
}

/// What a Remote's WebSocket thread hears.
enum Push {
    Change(Change),
    Closed(Closing),
}

#[derive(Default)]
struct Open {
    /// By a number of their own, so each removes itself when it ends.
    senders: HashMap<u64, mpsc::Sender<Push>>,
    /// Set once the listener closed, so a WebSocket that opens just then is refused rather than
    /// left streaming the Inbox after Sharing stopped.
    closed: bool,
}

/// The open WebSockets of one listener.
#[derive(Default)]
struct Sockets {
    open: Mutex<Open>,
    next: AtomicU64,
}

impl Sockets {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a WebSocket and returns its number; `None` once the listener closed.
    fn add(&self, sender: mpsc::Sender<Push>) -> Option<u64> {
        let mut open = self.open();
        if open.closed {
            return None;
        }
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        open.senders.insert(number, sender);
        Some(number)
    }

    fn remove(&self, number: u64) {
        self.open().senders.remove(&number);
    }

    /// Tells every WebSocket why the listener closed, and refuses new ones.
    fn close(&self, closing: Closing) {
        let mut open = self.open();
        open.closed = true;
        for (_, sender) in open.senders.drain() {
            // The socket's thread may have ended already.
            let _ = sender.send(Push::Closed(closing));
        }
    }
}

/// What every request of one listener needs.
struct Remote {
    inbox: Arc<Inbox>,
    token: String,
    page: Arc<str>,
    /// The `Host` a Remote sends, `<address>:<port>`: anything else is DNS rebinding.
    host: String,
    sockets: Arc<Sockets>,
}

/// Remotes' listener on one address, until it is closed.
pub(super) struct Listener {
    http: Arc<tiny_http::Server>,
    address: Ipv4Addr,
    port: u16,
    sockets: Arc<Sockets>,
}

impl Listener {
    /// Binds `address` on the first of `ports` that is free; port 0 picks any free one.
    pub(super) fn bind(address: Ipv4Addr, ports: &[u16]) -> Result<Listener, SharingError> {
        let mut last = String::from("no port to try");
        for &port in ports {
            match tiny_http::Server::http((address, port)) {
                Ok(http) => {
                    let port = http.server_addr().to_ip().map_or(port, |a| a.port());
                    let sockets = Arc::default();
                    return Ok(Listener { http: Arc::new(http), address, port, sockets });
                }
                Err(e) => last = e.to_string(),
            }
        }
        Err(SharingError::Listen { address, message: last })
    }

    pub(super) fn address(&self) -> Ipv4Addr {
        self.address
    }

    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// Answers Remotes on a thread of its own until the listener is closed, each request on its
    /// own thread, since a WebSocket stays open.
    pub(super) fn serve(&self, inbox: Arc<Inbox>, token: String, page: Arc<str>) {
        let host = format!("{}:{}", self.address, self.port);
        let remote = Arc::new(Remote { inbox, token, page, host, sockets: self.sockets.clone() });
        let http = self.http.clone();
        std::thread::spawn(move || {
            for request in http.incoming_requests() {
                let remote = remote.clone();
                std::thread::spawn(move || handle(request, &remote));
            }
        });
    }

    /// Stops listening and closes every WebSocket, telling the Remotes why. Dropping the
    /// listener closes it too, as [`Closing::Moved`].
    pub(super) fn close(&self, closing: Closing) {
        // Ends `serve`'s loop, which drops its share of the server and frees the port.
        self.http.unblock();
        self.sockets.close(closing);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Already closed when the user stopped Sharing; then this changes nothing.
        self.close(Closing::Moved);
    }
}

fn header(request: &Request, name: &str) -> String {
    request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.to_string())
        .unwrap_or_default()
}

/// Whether the request carries the token in its cookie.
fn signed_in(request: &Request, token: &str) -> bool {
    header(request, "Cookie")
        .split(';')
        .filter_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .any(|value| same_token(value, token))
}

/// Compares tokens in constant time, so the time a refusal takes says nothing about the token.
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn handle(mut request: Request, remote: &Remote) {
    let path = request.url().split('?').next().unwrap_or_default().to_owned();
    let method = request.method().clone();
    // The Host check blocks DNS rebinding, as on the agents' endpoint.
    if header(&request, "Host") != remote.host {
        return respond(request, 403, "forbidden");
    }
    // The page holds no secret, and it has to load before it can read the token from the link.
    if method == Method::Get && path == "/" {
        let html = Header::from_bytes("Content-Type", "text/html; charset=utf-8").expect("a valid header");
        // The Remote may have gone; there's no one left to tell.
        let _ = request.respond(Response::from_string(remote.page.as_ref()).with_header(html));
        return;
    }
    if method == Method::Get && path == "/api/changes" {
        if !signed_in(&request, &remote.token) {
            return respond(request, 401, REFUSED);
        }
        return changes(request, remote);
    }
    if method != Method::Post || !path.starts_with("/api/") {
        return respond(request, 404, "not found");
    }
    // Requiring JSON forces a CORS preflight, so other web pages can't post here.
    if !header(&request, "Content-Type").starts_with("application/json") {
        return respond(request, 415, "expected application/json");
    }
    let mut raw = String::new();
    if request.as_reader().take(MAX_BODY).read_to_string(&mut raw).is_err() {
        return respond(request, 400, "body must be UTF-8");
    }
    let args = match serde_json::from_str::<Args>(&raw) {
        Ok(args) => args,
        Err(e) => return respond(request, 400, &e.to_string()),
    };
    if path == "/api/session" {
        return sign_in(request, remote, &args);
    }
    if !signed_in(&request, &remote.token) {
        return respond(request, 401, REFUSED);
    }
    let (status, body) = answer(&path, args, &remote.inbox);
    let json = Header::from_bytes("Content-Type", "application/json").expect("a valid header");
    let _ = request.respond(Response::from_string(body).with_status_code(status).with_header(json));
}

fn respond(request: Request, status: u16, body: &str) {
    // The Remote may have gone; there's no one left to tell.
    let _ = request.respond(Response::from_string(body).with_status_code(status));
}

/// The arguments of every API call, named as the window's Tauri commands name them, so the page
/// sends the same ones either way.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Args {
    token: String,
    round_id: String,
    question_id: String,
    draft: Option<Draft>,
    answers: Vec<Answer>,
}

/// Swaps the token from the link for a cookie.
fn sign_in(request: Request, remote: &Remote, args: &Args) {
    if !same_token(&args.token, &remote.token) {
        return respond(request, 401, REFUSED);
    }
    let cookie = format!("{COOKIE}={}; Path=/; HttpOnly; SameSite=Strict", remote.token);
    let cookie = Header::from_bytes("Set-Cookie", cookie).expect("a valid header");
    let _ = request.respond(Response::empty(204).with_header(cookie));
}

/// Calls the Inbox as the window's Tauri command of the same name does, returning the status and
/// the JSON body.
fn answer(path: &str, args: Args, inbox: &Inbox) -> (u16, String) {
    let refused = |e: &dyn std::fmt::Display| (409, json(&e.to_string()));
    match path {
        "/api/rounds" => (200, json(&inbox.rounds())),
        "/api/drafts" => (200, json(&inbox.drafts(&args.round_id))),
        "/api/save_draft" => match inbox.save_draft(&args.round_id, &args.question_id, args.draft) {
            Ok(()) => (200, "null".to_owned()),
            Err(e) => refused(&e),
        },
        "/api/submit" => match inbox.submit(&args.round_id, args.answers) {
            Ok(_) => (200, "null".to_owned()),
            Err(e) => refused(&e),
        },
        "/api/close_round" => {
            inbox.close(&args.round_id);
            (200, "null".to_owned())
        }
        _ => (404, json(&"not found")),
    }
}

fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("the Inbox's data serialises to JSON")
}

/// Upgrades the request to a WebSocket and sends the Remote every change to the Inbox until it
/// goes away or the listener closes.
fn changes(request: Request, remote: &Remote) {
    let key = header(&request, "Sec-WebSocket-Key");
    if key.is_empty() || !header(&request, "Upgrade").eq_ignore_ascii_case("websocket") {
        return respond(request, 400, "expected a WebSocket");
    }
    // A page on another site can open a WebSocket here too; only the page itself may.
    if header(&request, "Origin") != format!("http://{}", remote.host) {
        return respond(request, 403, "forbidden");
    }
    let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
    let accept = Header::from_bytes("Sec-WebSocket-Accept", accept).expect("a valid header");
    let stream = request.upgrade("websocket", Response::empty(StatusCode(101)).with_header(accept));
    let mut socket = WebSocket::from_raw_socket(stream, Role::Server, None);

    let (tx, rx) = mpsc::channel();
    let Some(number) = remote.sockets.add(tx.clone()) else {
        let _ = socket.close(None);
        let _ = socket.flush();
        return;
    };
    remote.inbox.subscribe(move |change| tx.send(Push::Change(change.clone())).is_ok());

    loop {
        let message = match rx.recv_timeout(PING_INTERVAL) {
            Ok(Push::Change(change)) => {
                Message::text(serde_json::to_string(&change).expect("a Change serialises to JSON"))
            }
            Ok(Push::Closed(closing)) => {
                if closing == Closing::Stopped {
                    let _ = socket.send(Message::text(r#"{"type":"sharing_stopped"}"#));
                }
                let _ = socket.close(None);
                let _ = socket.flush();
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Message::Ping(Default::default()),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if socket.send(message).is_err() {
            break;
        }
    }
    // Dropping `rx` also unsubscribes it from the Inbox at its next change.
    remote.sockets.remove(number);
}
