//! Seam C: Sharing's listener for Remotes over real HTTP and WebSocket on `127.0.0.1`: the page,
//! the token swapped for a cookie, the answering API and the changes a Remote hears.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use tungstenite::client::IntoClientRequest;
use tungstenite::{Message, WebSocket};
use wat_core::sharing::Sharing;
use wat_core::{Ending, Inbox, Kind, Waiting, parse_round};
use wat_testkit::TestDirs;

const PAGE: &str = "<!doctype html><title>wat</title>";

struct Shared {
    _dirs: TestDirs,
    sharing: Sharing,
    inbox: Arc<Inbox>,
    port: u16,
    token: String,
}

impl Shared {
    /// The `Host` a Remote sends.
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// The cookie a Remote signed in with.
    fn cookie(&self) -> String {
        format!("wat_sharing={}", self.token)
    }

    /// POSTs `body` as JSON to `path`, signed in.
    fn call(&self, path: &str, body: &str) -> Reply {
        let cookie = self.cookie();
        http(
            self.port,
            "POST",
            path,
            &[("Host", &self.host()), ("Cookie", &cookie), ("Content-Type", "application/json")],
            body,
        )
    }

    /// A Round with one Question `a`, waiting in the Inbox.
    fn ask(&self) -> Waiting {
        self.inbox.receive(parse_round(r#"{"questions":[{"id":"a","title":"Pick?"}]}"#).unwrap())
    }

    /// Opens the changes WebSocket as the page does, sending `cookie`.
    fn changes(&self, cookie: &str) -> Result<WebSocket<TcpStream>, tungstenite::Error> {
        let mut request = format!("ws://{}/api/changes", self.host()).into_client_request().unwrap();
        request.headers_mut().insert("Cookie", cookie.parse().unwrap());
        request.headers_mut().insert("Origin", format!("http://{}", self.host()).parse().unwrap());
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tungstenite::client(request, stream).map(|(socket, _)| socket).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => e,
            tungstenite::HandshakeError::Interrupted(_) => panic!("the handshake was interrupted"),
        })
    }
}

fn start() -> Shared {
    let dirs = TestDirs::new();
    let inbox = Arc::new(Inbox::new());
    let sharing = Sharing::new(dirs.path().join("sharing.json"), inbox.clone(), PAGE.into())
        .port(0)
        .address(|| Some(Ipv4Addr::LOCALHOST));
    sharing.start().unwrap();
    let link = sharing.link().unwrap();
    let (port, token) = parse_link(&link);
    Shared { _dirs: dirs, sharing, inbox, port, token }
}

/// The port and token of `link`.
fn parse_link(link: &str) -> (u16, String) {
    let rest = link.strip_prefix("http://127.0.0.1:").unwrap();
    let (port, token) = rest.split_once("/#t=").unwrap();
    (port.parse().unwrap(), token.to_owned())
}

struct Reply {
    status: u16,
    head: String,
    body: String,
}

/// Sends one HTTP request and reads the whole reply.
fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).expect("a status line");
    Reply { status, head: head.to_owned(), body: body.to_owned() }
}

/// The next text message on `socket`, skipping pings.
fn next_text(socket: &mut WebSocket<TcpStream>) -> serde_json::Value {
    loop {
        match socket.read().expect("a message before the timeout") {
            Message::Text(text) => return serde_json::from_str(&text).unwrap(),
            Message::Ping(_) | Message::Pong(_) => continue,
            other => panic!("expected a change, got {other:?}"),
        }
    }
}

#[test]
fn the_page_loads_without_the_token() {
    let shared = start();

    let reply = http(shared.port, "GET", "/", &[("Host", &shared.host())], "");

    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, PAGE);
}

#[test]
fn the_token_from_the_link_is_swapped_for_a_cookie() {
    let shared = start();
    let body = serde_json::json!({ "token": shared.token }).to_string();

    let reply = http(
        shared.port,
        "POST",
        "/api/session",
        &[("Host", &shared.host()), ("Content-Type", "application/json")],
        &body,
    );

    assert_eq!(reply.status, 204);
    let set_cookie = reply.head.lines().find(|l| l.to_ascii_lowercase().starts_with("set-cookie:")).expect("a cookie");
    assert!(set_cookie.contains(&shared.cookie()), "{set_cookie} doesn't carry the token");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie} is readable by scripts");
}

#[test]
fn a_wrong_token_gets_no_cookie() {
    let shared = start();

    let reply = http(
        shared.port,
        "POST",
        "/api/session",
        &[("Host", &shared.host()), ("Content-Type", "application/json")],
        r#"{"token":"00000000000000000000000000000000"}"#,
    );

    assert_eq!(reply.status, 401);
    assert!(!reply.head.to_ascii_lowercase().contains("set-cookie"), "a wrong token got a cookie");
}

#[test]
fn the_api_refuses_a_remote_without_the_cookie() {
    let shared = start();
    let _waiting = shared.ask();

    let reply = http(
        shared.port,
        "POST",
        "/api/rounds",
        &[("Host", &shared.host()), ("Content-Type", "application/json")],
        "{}",
    );

    assert_eq!(reply.status, 401);
    assert!(!reply.body.contains("Pick?"), "the Inbox leaked without the token");
}

#[test]
fn requests_for_another_host_are_refused() {
    let shared = start();
    let cookie = shared.cookie();

    let reply = http(
        shared.port,
        "POST",
        "/api/rounds",
        &[("Host", "evil.example"), ("Cookie", &cookie), ("Content-Type", "application/json")],
        "{}",
    );

    assert_eq!(reply.status, 403);
}

#[test]
fn the_listener_never_accepts_rounds_from_agents() {
    let shared = start();
    let cookie = shared.cookie();

    let reply = http(
        shared.port,
        "POST",
        "/round",
        &[("Host", &shared.host()), ("Cookie", &cookie), ("Content-Type", "application/json")],
        r#"{"questions":[{"id":"a","title":"Pick?"}]}"#,
    );

    assert_eq!(reply.status, 404);
    assert!(shared.inbox.rounds().is_empty());
}

#[test]
fn api_calls_must_be_json() {
    let shared = start();
    let cookie = shared.cookie();

    let reply = http(
        shared.port,
        "POST",
        "/api/rounds",
        &[("Host", &shared.host()), ("Cookie", &cookie), ("Content-Type", "text/plain")],
        "{}",
    );

    assert_eq!(reply.status, 415);
}

#[test]
fn a_signed_in_remote_sees_the_whole_inbox() {
    let shared = start();
    let waiting = shared.ask();

    let reply = shared.call("/api/rounds", "{}");

    assert_eq!(reply.status, 200);
    let rounds: serde_json::Value = serde_json::from_str(&reply.body).unwrap();
    assert_eq!(rounds[0]["id"], waiting.round().id.as_str());
}

#[test]
fn a_remote_submits_a_round_for_the_waiting_agent() {
    let shared = start();
    let waiting = shared.ask();
    let body = serde_json::json!({ "roundId": waiting.round().id, "answers": [{ "id": "a", "kind": "answer", "text": "yes" }] });

    let reply = shared.call("/api/submit", &body.to_string());

    assert_eq!(reply.status, 200, "{}", reply.body);
    let Some(Ending::Answered(answers)) = waiting.wait() else { panic!("the agent got no Answers") };
    assert_eq!(answers.answers[0].text, "yes");
}

#[test]
fn a_remote_s_invalid_answers_are_refused_with_the_reason() {
    let shared = start();
    let waiting = shared.ask();
    let body = serde_json::json!({ "roundId": waiting.round().id, "answers": [] });

    let reply = shared.call("/api/submit", &body.to_string());

    assert_eq!(reply.status, 409);
    assert!(reply.body.contains("every Question needs exactly one Answer"), "{}", reply.body);
    assert_eq!(shared.inbox.rounds().len(), 1);
}

#[test]
fn a_remote_closes_a_round_and_the_agent_hears_it_was_abandoned() {
    let shared = start();
    let waiting = shared.ask();
    let body = serde_json::json!({ "roundId": waiting.round().id });

    let reply = shared.call("/api/close_round", &body.to_string());

    assert_eq!(reply.status, 200);
    assert_eq!(waiting.wait(), Some(Ending::Abandoned));
}

#[test]
fn a_remote_s_draft_is_saved_in_the_app() {
    let shared = start();
    let waiting = shared.ask();
    let id = waiting.round().id.clone();
    let body = serde_json::json!({ "roundId": id, "questionId": "a", "draft": { "kind": "answer", "text": "maybe" } });

    let saved = shared.call("/api/save_draft", &body.to_string());
    let loaded = shared.call("/api/drafts", &serde_json::json!({ "roundId": id }).to_string());

    assert_eq!(saved.status, 200, "{}", saved.body);
    assert_eq!(shared.inbox.drafts(&id)["a"].kind, Kind::Answer);
    let drafts: serde_json::Value = serde_json::from_str(&loaded.body).unwrap();
    assert_eq!(drafts["a"]["text"], "maybe");
}

#[test]
fn a_remote_hears_each_change_to_the_inbox_over_its_websocket() {
    let shared = start();
    let mut socket = shared.changes(&shared.cookie()).unwrap();

    let waiting = shared.ask();

    let change = next_text(&mut socket);
    assert_eq!(change, serde_json::json!({ "type": "round_added", "round": waiting.round().id }));
}

#[test]
fn the_websocket_refuses_a_remote_without_the_cookie() {
    let shared = start();

    let refused = shared.changes("wat_sharing=00000000000000000000000000000000");

    let Err(tungstenite::Error::Http(response)) = refused else { panic!("the WebSocket opened without the token") };
    assert_eq!(response.status(), 401);
}

#[test]
fn the_websocket_refuses_a_page_from_another_origin() {
    let shared = start();
    let mut request = format!("ws://{}/api/changes", shared.host()).into_client_request().unwrap();
    request.headers_mut().insert("Cookie", shared.cookie().parse().unwrap());
    request.headers_mut().insert("Origin", "http://evil.example".parse().unwrap());
    let stream = TcpStream::connect(("127.0.0.1", shared.port)).unwrap();

    let refused = tungstenite::client(request, stream);

    let Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))) = refused else {
        panic!("another site's page opened the WebSocket")
    };
    assert_eq!(response.status(), 403);
}

#[test]
fn stopping_sharing_tells_each_remote() {
    let shared = start();
    let mut socket = shared.changes(&shared.cookie()).unwrap();

    shared.sharing.stop();

    assert_eq!(next_text(&mut socket), serde_json::json!({ "type": "sharing_stopped" }));
}

#[test]
fn after_a_restart_of_sharing_the_old_link_no_longer_works() {
    let shared = start();
    let old = shared.cookie();
    shared.sharing.stop();
    shared.sharing.start().unwrap();
    let (port, _) = parse_link(&shared.sharing.link().unwrap());

    let reply = http(
        port,
        "POST",
        "/api/rounds",
        &[("Host", &format!("127.0.0.1:{port}")), ("Cookie", &old), ("Content-Type", "application/json")],
        "{}",
    );

    assert_eq!(reply.status, 401);
}
