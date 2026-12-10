//! Seam C: a Card's Backend, as yap runs it, talking JSON lines to yap through pipes and to the
//! agents' endpoint over real HTTP on `127.0.0.1`, with a fake app (`Notifier`).

use std::io::{PipeWriter, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};
use wat_core::client::{self, ClientError, Outcome};
use wat_core::server::{Notifier, Server};
use wat_core::{CardError, Inbox, Round, run_backend};
use wat_testkit::wait_until;

const ROUND: &str = r#"{"title":"T","questions":[{"id":"a","title":"Pick?","suggestion":"yes"}]}"#;

#[derive(Default)]
struct FakeApp {
    arrived: Mutex<Vec<Round>>,
}

impl Notifier for FakeApp {
    fn round_arrived(&self, round: &Round) {
        self.arrived.lock().unwrap().push(round.clone());
    }

    fn update_installed(&self, _version: &str) {}
}

struct Running {
    port: u16,
    inbox: Arc<Inbox>,
}

fn start() -> Running {
    let server = Server::bind(0).unwrap();
    let port = server.port();
    let inbox = Arc::new(Inbox::new());
    let i = inbox.clone();
    std::thread::spawn(move || server.serve(i, Arc::new(FakeApp::default())));
    Running { port, inbox }
}

impl Running {
    /// Asks `round` as the CLI does in yap, as a Card under `id`, and waits until it is in the
    /// Inbox.
    fn ask_card(&self, id: &str, round: &str) -> JoinHandle<Result<Outcome, ClientError>> {
        let (port, body) = (self.port, client::with_card(round, Some(id)));
        let agent = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            client::send_round(&mut stream, port, &body)
        });
        wait_until(Duration::from_secs(5), "the Round to wait", || {
            self.inbox.rounds().iter().any(|r| r.id == id).then_some(())
        });
        agent
    }
}

/// What a Backend writes, one JSON line at a time.
struct Lines(mpsc::Sender<Value>, Vec<u8>);

impl Write for Lines {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.1.extend_from_slice(buf);
        while let Some(end) = self.1.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.1.drain(..=end).collect();
            let _ = self.0.send(serde_json::from_slice(&line).expect("the Backend writes JSON lines"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A Backend running as yap runs it, for the Card opened with `input`.
struct Backend {
    yap: Option<PipeWriter>,
    written: mpsc::Receiver<Value>,
    ended: JoinHandle<Result<(), CardError>>,
}

impl Backend {
    fn start(port: u16, input: Value) -> Backend {
        let (reader, writer) = std::io::pipe().unwrap();
        let (tx, written) = mpsc::channel();
        let ended =
            std::thread::spawn(move || run_backend(port, std::io::BufReader::new(reader), Lines(tx, Vec::new())));
        let mut backend = Backend { yap: Some(writer), written, ended };
        backend.say("input", input);
        backend
    }

    /// Writes yap's line `{"from": from, "message": message}`.
    fn say(&mut self, from: &str, message: Value) {
        let line = json!({ "from": from, "message": message }).to_string() + "\n";
        self.yap.as_mut().expect("yap is still there").write_all(line.as_bytes()).unwrap();
    }

    /// The next message the Backend writes to the Card.
    fn to_card(&self) -> Value {
        let line = self.written.recv_timeout(Duration::from_secs(5)).expect("the Backend wrote nothing");
        assert_eq!(line["to"], "card", "{line}");
        line["message"].clone()
    }

    /// How the Backend ended, once it does.
    fn ended(self) -> Result<(), CardError> {
        wait_until(Duration::from_secs(5), "the Backend to end", || self.ended.is_finished().then_some(()));
        self.ended.join().unwrap()
    }
}

#[test]
fn the_card_sees_only_its_own_round() {
    let running = start();
    let _other = running.ask_card("other", ROUND);
    let _agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));

    backend.say("card", json!({ "id": 1, "command": "rounds", "args": {} }));

    let reply = backend.to_card();
    assert_eq!(reply["reply"], 1);
    let ids: Vec<_> = reply["value"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect();
    assert_eq!(ids, vec![json!("card-1")]);
}

#[test]
fn the_cards_submit_reaches_the_agent() {
    let running = start();
    let agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));

    backend.say(
        "card",
        json!({ "id": 7, "command": "submit", "args": { "roundId": "card-1", "answers": [{ "id": "a", "kind": "approved", "text": "" }] } }),
    );

    assert!(matches!(agent.join().unwrap(), Ok(Outcome::Answered(_))));
    assert!(backend.ended().is_ok());
}

#[test]
fn a_call_the_app_refuses_comes_back_with_the_reason() {
    let running = start();
    let _agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));

    backend.say("card", json!({ "id": 2, "command": "submit", "args": { "roundId": "card-1", "answers": [] } }));

    let reply = backend.to_card();
    assert_eq!(reply["reply"], 2);
    assert!(reply["error"].as_str().is_some_and(|e| !e.is_empty()), "{reply}");
}

#[test]
fn a_draft_saved_elsewhere_reaches_the_card() {
    let running = start();
    let _agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));
    backend.say("card", json!({ "id": 1, "command": "rounds", "args": {} }));
    backend.to_card();
    let draft: wat_core::Draft = serde_json::from_value(json!({ "kind": "answer", "text": "maybe" })).unwrap();

    running.inbox.save_draft("card-1", "a", Some(draft)).unwrap();

    let message = backend.to_card();
    assert_eq!(message["change"]["type"], "draft_saved");
    assert_eq!(message["change"]["draft"]["text"], "maybe");
}

#[test]
fn the_backend_ends_when_the_round_is_answered_elsewhere() {
    let running = start();
    let _agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));
    backend.say("card", json!({ "id": 1, "command": "rounds", "args": {} }));
    backend.to_card();

    running.inbox.close("card-1");

    assert!(backend.ended().is_ok());
}

#[test]
fn a_card_whose_round_is_gone_ends_at_once() {
    let running = start();

    let backend = Backend::start(running.port, json!({ "round": "gone" }));

    assert!(backend.ended().is_ok());
}

#[test]
fn closing_the_card_abandons_the_round() {
    let running = start();
    let agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));

    backend.say("closed", Value::Null);

    assert!(matches!(agent.join().unwrap(), Ok(Outcome::Abandoned(_))));
    assert!(backend.ended().is_ok());
}

#[test]
fn when_yap_goes_away_without_closing_the_card_the_round_stays() {
    let running = start();
    let _agent = running.ask_card("card-1", ROUND);
    let mut backend = Backend::start(running.port, json!({ "round": "card-1" }));
    backend.say("card", json!({ "id": 1, "command": "rounds", "args": {} }));
    backend.to_card();

    backend.yap = None;

    assert!(backend.ended().is_ok());
    assert_eq!(running.inbox.rounds().len(), 1, "the Round left the Inbox");
}

#[test]
fn an_input_that_names_no_round_fails_the_backend() {
    let running = start();

    let backend = Backend::start(running.port, Value::Null);

    assert!(matches!(backend.ended(), Err(CardError::NoRound(_))));
}
