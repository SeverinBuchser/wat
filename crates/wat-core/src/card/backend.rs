//! A Card's Backend: the `wat` binary, which yap runs beside each Card as `wat yap-backend` and
//! talks to in JSON lines (yap's ADR 0013). It passes the Card's calls on to the App, sends the
//! Card the changes to its Round, and ends when the Round does (ADR 0006).

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::client::{self, ClientError};
use crate::inbox::Change;

/// How long the Backend waits after `closed` before it abandons the Round. yap writes `closed`
/// both when the Card closes and when yap quits, but as it quits, SIGTERM follows at once and
/// ends the Backend first, so the Round stays in the App; closing a Card, yap waits a second
/// before SIGTERM, well past this.
const QUIT_WINDOW: Duration = Duration::from_millis(300);

/// Why a Backend failed. yap shows it in the Card, which stays open with a Close button.
#[derive(Debug, thiserror::Error)]
pub enum CardError {
    /// The Card was opened with an input other than `{"round": <id>}`, as from yap's Search.
    #[error("this Card names no Round ({0}); wat opens its Cards itself when an agent asks")]
    NoRound(String),
    #[error("can't reach the wat app: {0}")]
    App(#[from] ClientError),
    #[error("the wat app quit, and its Rounds with it")]
    AppQuit,
    #[error("can't write to yap: {0}")]
    Write(std::io::Error),
}

/// A line yap writes: where it's from, and what.
#[derive(Deserialize)]
struct Line {
    from: String,
    #[serde(default)]
    message: Value,
}

/// A call the Card's page makes, as `yap.send({ id, command, args })`: a page command, and an
/// `id` the reply comes back under.
#[derive(Deserialize)]
struct Call {
    id: Value,
    command: String,
    #[serde(default)]
    args: Value,
}

/// What the Backend waits on: yap and the App, each heard on a thread of its own.
enum Event {
    Yap(Line),
    /// yap closed the Backend's stdin without `closed` first.
    YapGone,
    Change(Change),
    AppGone,
}

/// Runs the Backend of a Card on the App on `port`, reading yap's lines from `input` and writing
/// its own to `output`, until the Card's Round ends, the Card closes or yap goes. Blocks.
///
/// Closing the Card abandons the Round. yap quitting, or going without closing it, leaves the
/// Round in the App, and its Card comes back when yap starts again.
pub fn run_backend(port: u16, input: impl BufRead + Send + 'static, mut output: impl Write) -> Result<(), CardError> {
    let (tx, events) = mpsc::channel();
    let yap = tx.clone();
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str(&line) {
                Ok(line) => {
                    if yap.send(Event::Yap(line)).is_err() {
                        return;
                    }
                }
                // A line from a newer yap is one this Backend has nothing to do with.
                Err(e) => eprintln!("wat: skipped a line from yap: {e}"),
            }
        }
        let _ = yap.send(Event::YapGone);
    });

    let round_id = loop {
        match events.recv() {
            Ok(Event::Yap(Line { from, message })) if from == "input" => {
                match message.get("round").and_then(Value::as_str) {
                    Some(id) => break id.to_owned(),
                    None => return Err(CardError::NoRound(message.to_string())),
                }
            }
            Ok(Event::Yap(_)) => continue,
            _ => return Ok(()),
        }
    };

    // Followed before the Round is looked up, so its end can't slip in between.
    let changes = client::changes(port)?;
    std::thread::spawn(move || {
        for change in changes {
            if tx.send(Event::Change(change)).is_err() {
                return;
            }
        }
        let _ = tx.send(Event::AppGone);
    });
    if !waiting_rounds(port, &round_id)?.iter().any(|r| r["id"] == round_id.as_str()) {
        return Ok(());
    }

    for event in events {
        match event {
            Event::Yap(Line { from, message }) if from == "card" => {
                let reply = relay_call(port, &round_id, message);
                to_card(&mut output, reply)?;
            }
            Event::Yap(Line { from, .. }) if from == "closed" => {
                std::thread::sleep(QUIT_WINDOW);
                // Ended already, when its end is what closed the Card.
                let _ = client::call(port, "close_round", &json!({ "roundId": round_id }));
                return Ok(());
            }
            Event::Yap(_) => {}
            Event::YapGone => return Ok(()),
            Event::Change(Change::RoundEnded { round }) if round == round_id => return Ok(()),
            Event::Change(change) if change_is_for(&change, &round_id) => {
                to_card(&mut output, json!({ "change": change }))?;
            }
            Event::Change(_) => {}
            Event::AppGone => return Err(CardError::AppQuit),
        }
    }
    Ok(())
}

fn change_is_for(change: &Change, round_id: &str) -> bool {
    matches!(change, Change::DraftSaved { round, .. } if round == round_id)
}

/// The Rounds waiting in the App, as JSON.
fn waiting_rounds(port: u16, round_id: &str) -> Result<Vec<Value>, ClientError> {
    let rounds = client::call(port, "rounds", &json!({ "roundId": round_id }))?;
    Ok(rounds.as_array().cloned().unwrap_or_default())
}

/// Calls the App as the Card's page asked, and returns the reply for the page: `{reply, value}`,
/// or `{reply, error}`. The page asks for every waiting Round, as the window does, and gets only
/// its own, so it shows one.
fn relay_call(port: u16, round_id: &str, message: Value) -> Value {
    let call = match serde_json::from_value::<Call>(message) {
        Ok(call) => call,
        Err(e) => return json!({ "reply": Value::Null, "error": format!("not a call: {e}") }),
    };
    let result = if call.command == "rounds" {
        waiting_rounds(port, round_id).map(|rounds| rounds.into_iter().filter(|r| r["id"] == round_id).collect())
    } else {
        client::call(port, &call.command, &call.args)
    };
    match result {
        Ok(value) => json!({ "reply": call.id, "value": value }),
        Err(ClientError::Refused(reason)) => json!({ "reply": call.id, "error": reason }),
        Err(e) => json!({ "reply": call.id, "error": e.to_string() }),
    }
}

/// Writes `message` to the Card, as one line yap passes to its page's `receive`.
fn to_card(output: &mut impl Write, message: Value) -> Result<(), CardError> {
    let line = json!({ "to": "card", "message": message });
    writeln!(output, "{line}").and_then(|()| output.flush()).map_err(CardError::Write)
}
