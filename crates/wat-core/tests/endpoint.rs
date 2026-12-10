//! Seam C: the agents' endpoint over real HTTP on `127.0.0.1`, driven by the client `wat <file>`
//! uses, with a fake app (`Notifier`) that records what arrived.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wat_core::client::{self, ClientError, Outcome};
use wat_core::server::{Notifier, Server};
use wat_core::{Answer, Change, Inbox, Kind, Round};
use wat_testkit::wait_until;

const ROUND: &str = r#"{"title":"T","questions":[{"id":"a","title":"Pick?","suggestion":"yes"}]}"#;

#[derive(Default)]
struct FakeApp {
    arrived: Mutex<Vec<Round>>,
    updated: Mutex<Vec<String>>,
}

impl Notifier for FakeApp {
    fn round_arrived(&self, round: &Round) {
        self.arrived.lock().unwrap().push(round.clone());
    }

    fn update_installed(&self, version: &str) {
        self.updated.lock().unwrap().push(version.to_owned());
    }
}

struct Running {
    port: u16,
    inbox: Arc<Inbox>,
    app: Arc<FakeApp>,
}

fn start() -> Running {
    let server = Server::bind(0).unwrap();
    let port = server.port();
    let (inbox, app) = (Arc::new(Inbox::new()), Arc::new(FakeApp::default()));
    let (i, a) = (inbox.clone(), app.clone());
    std::thread::spawn(move || server.serve(i, a));
    Running { port, inbox, app }
}

/// Sends `body` as an agent would, on its own thread, returning a handle to its outcome.
fn send(port: u16, body: &str) -> std::thread::JoinHandle<Result<Outcome, ClientError>> {
    let body = body.to_owned();
    std::thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client::send_round(&mut stream, port, &body)
    })
}

/// The id of the Round once it has arrived at the app.
fn arrived(app: &FakeApp) -> String {
    wait_until(Duration::from_secs(5), "the Round to arrive", || {
        app.arrived.lock().unwrap().first().map(|r| r.id.clone())
    })
}

/// The status line of a raw request sent to the endpoint.
fn raw_status(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn a_round_blocks_until_the_user_submits_then_returns_the_answers() {
    let running = start();
    let agent = send(running.port, ROUND);
    let id = arrived(&running.app);

    running
        .inbox
        .submit(&id, vec![Answer { id: "a".into(), kind: Kind::Approved, text: String::new(), selected: vec![] }])
        .unwrap();

    let Ok(Outcome::Answered(json)) = agent.join().unwrap() else { panic!("no answers") };
    let answers: wat_core::Answers = serde_json::from_str(&json).unwrap();
    assert_eq!(answers.round, id);
    assert_eq!(answers.answers[0].text, "yes");
}

#[test]
fn closing_the_round_returns_abandoned_to_the_agent() {
    let running = start();
    let agent = send(running.port, ROUND);
    let id = arrived(&running.app);

    running.inbox.close(&id);

    let outcome = agent.join().unwrap().unwrap();
    assert_eq!(outcome, Outcome::Abandoned("the user closed this Round without answering".into()));
}

#[test]
fn an_invalid_round_is_refused_with_the_reason_and_never_shown() {
    let running = start();

    let refused = send(running.port, r#"{"questions":[]}"#).join().unwrap();

    assert!(matches!(&refused, Err(ClientError::Invalid(m)) if m.contains("non-empty")), "{refused:?}");
    assert!(running.app.arrived.lock().unwrap().is_empty());
}

#[test]
fn a_request_for_another_host_is_forbidden() {
    let running = start();
    let request = format!(
        "POST /round HTTP/1.1\r\nHost: evil.test:{}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
        running.port
    );

    assert!(raw_status(running.port, &request).contains("403"));
}

#[test]
fn a_round_not_sent_as_json_is_refused() {
    let running = start();
    let request = format!(
        "POST /round HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}",
        running.port
    );

    assert!(raw_status(running.port, &request).contains("415"));
}

#[test]
fn other_paths_are_not_found() {
    let running = start();
    let request = format!("GET /round HTTP/1.1\r\nHost: localhost:{}\r\nConnection: close\r\n\r\n", running.port);

    assert!(raw_status(running.port, &request).contains("404"));
}

#[test]
fn the_cli_can_tell_the_app_an_update_was_installed() {
    let running = start();

    client::notify_updated(running.port, "0.2.0").unwrap();

    assert_eq!(*running.app.updated.lock().unwrap(), vec!["0.2.0".to_owned()]);
}

#[test]
fn the_round_gets_the_source_label_unless_it_names_one() {
    let labelled = client::with_source(r#"{"source":"mine","questions":[]}"#, "repo · main");
    let unlabelled = client::with_source(r#"{"questions":[]}"#, "repo · main");

    assert!(labelled.contains(r#""source":"mine""#));
    assert!(unlabelled.contains(r#""source":"repo · main""#));
    assert_eq!(client::with_source("not json", "x"), "not json");
}

#[test]
fn without_terms_the_round_drops_a_glossary_the_agent_sent() {
    let raw = r#"{"glossary":[{"term":"X","definition":"y"}],"questions":[]}"#;

    let sent = client::with_glossary(raw, &[]);

    assert!(!sent.contains("glossary"), "{sent}");
}

#[test]
fn a_card_waits_in_the_inbox_without_the_app_showing_it() {
    let running = start();
    let body = client::with_card(ROUND, Some("card-1"));

    let _agent = send(running.port, &body);

    wait_until(Duration::from_secs(5), "the Round to wait", || running.inbox.rounds().first().map(|r| r.id.clone()));
    assert_eq!(running.inbox.rounds()[0].id, "card-1");
    assert!(running.app.arrived.lock().unwrap().is_empty(), "the app showed a Card's Round");
}

#[test]
fn the_cli_can_ask_the_app_to_show_a_card_after_all() {
    let running = start();
    let _agent = send(running.port, &client::with_card(ROUND, Some("card-1")));
    wait_until(Duration::from_secs(5), "the Round to wait", || running.inbox.rounds().first().map(|r| r.id.clone()));

    client::show(running.port, "card-1").unwrap();

    assert_eq!(arrived(&running.app), "card-1");
}

#[test]
fn showing_a_round_that_is_not_waiting_is_refused() {
    let running = start();

    let shown = client::show(running.port, "gone");

    assert!(matches!(shown, Err(ClientError::Refused(_))), "{shown:?}");
}

#[test]
fn an_agents_file_can_name_neither_its_id_nor_a_card() {
    let raw = r#"{"id":"mine","card":true,"questions":[]}"#;

    let sent = client::with_card(raw, None);

    let sent: serde_json::Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent.get("id"), None);
    assert_eq!(sent.get("card"), None);
}

#[test]
fn a_page_on_this_machine_can_save_a_draft_and_read_it_back() {
    let running = start();
    let _agent = send(running.port, ROUND);
    let id = arrived(&running.app);
    let draft = serde_json::json!({ "kind": "answer", "text": "maybe" });

    client::call(running.port, "save_draft", &serde_json::json!({ "roundId": id, "questionId": "a", "draft": draft }))
        .unwrap();

    let drafts = client::call(running.port, "drafts", &serde_json::json!({ "roundId": id })).unwrap();
    assert_eq!(drafts, serde_json::json!({ "a": draft }));
}

#[test]
fn a_page_on_this_machine_can_submit_and_the_agent_gets_the_answers() {
    let running = start();
    let agent = send(running.port, ROUND);
    let id = arrived(&running.app);

    client::call(
        running.port,
        "submit",
        &serde_json::json!({ "roundId": id, "answers": [{ "id": "a", "kind": "approved", "text": "" }] }),
    )
    .unwrap();

    assert!(matches!(agent.join().unwrap(), Ok(Outcome::Answered(_))));
}

#[test]
fn a_command_the_inbox_refuses_says_why() {
    let running = start();

    let refused = client::call(running.port, "submit", &serde_json::json!({ "roundId": "gone", "answers": [] }));

    let Err(ClientError::Refused(message)) = refused else { panic!("not refused: {refused:?}") };
    assert!(message.contains("no longer waiting"), "{message}");
}

#[test]
fn a_page_on_this_machine_hears_each_change_to_the_inbox() {
    let running = start();
    let mut changes = client::changes(running.port).unwrap();

    let _agent = send(running.port, ROUND);

    let id = arrived(&running.app);
    assert_eq!(changes.next(), Some(Change::RoundAdded { round: id }));
}

#[test]
fn a_web_page_cant_follow_the_changes() {
    let running = start();
    let request = format!(
        "GET /api/changes HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: http://evil.example\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        running.port
    );

    assert!(raw_status(running.port, &request).contains("403"));
}
