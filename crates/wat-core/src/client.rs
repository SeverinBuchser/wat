//! The agent's side of the endpoint: what `wat <file>` sends to the app, and what it makes of
//! the answer.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use tungstenite::{Message, WebSocket};

use crate::Term;
use crate::inbox::Change;
use crate::server::ABANDONED;

/// How a Round the agent sent ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The user submitted: the Answers as JSON, as the app sent them.
    Answered(String),
    /// The user closed the Round without answering; the app's reason.
    Abandoned(String),
}

/// Why a Round got no [`Outcome`].
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The app refused the Round as invalid: the agent must fix its file.
    #[error("invalid Round: {0}")]
    Invalid(String),
    /// The connection to the app broke while the Round was waiting, or never opened.
    #[error("lost connection to the app: {0}")]
    Lost(io::Error),
    /// The connection closed with no answer, as when the user quits the app.
    #[error("the wat app quit before the Round was submitted")]
    AppQuit,
    /// Any other status, with the app's message.
    #[error("{0}")]
    Refused(String),
}

/// Adds `source` as the Round's tab label to the agent's `raw` JSON, unless it names one. Text
/// that isn't a JSON object is passed on as it is, for the app to explain what's wrong with it.
pub fn with_source(raw: &str, source: &str) -> String {
    match serde_json::from_str(raw) {
        Ok(serde_json::Value::Object(mut round)) => {
            round.entry("source").or_insert_with(|| source.into());
            serde_json::Value::Object(round).to_string()
        }
        _ => raw.to_owned(),
    }
}

/// Sets the Round's Glossary in the agent's `raw` JSON to `terms`, for the App to explain on
/// hover. The CLI owns it: without terms, a Glossary the agent's file names is dropped. Text that
/// isn't a JSON object is passed on as it is.
pub fn with_glossary(raw: &str, terms: &[Term]) -> String {
    match serde_json::from_str(raw) {
        Ok(serde_json::Value::Object(mut round)) => {
            if terms.is_empty() {
                round.remove("glossary");
            } else {
                round.insert("glossary".into(), serde_json::json!(terms));
            }
            serde_json::Value::Object(round).to_string()
        }
        _ => raw.to_owned(),
    }
}

/// A fresh `id` for a Card's Round, which the CLI gives it to open the Card on it: unique across
/// restarts, as the Inbox's own are.
pub fn card_id() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let mut bytes = [0u8; 8];
    // Without randomness, the time alone still tells this Card's Round from the others.
    let _ = getrandom::fill(&mut bytes);
    format!("{ms:x}-{:x}", u64::from_le_bytes(bytes))
}

/// Makes the agent's `raw` JSON a Card's Round under `id`, or, with `None`, one shown in the
/// App's window. The CLI owns both fields: an `id` or `card` the agent's file names is dropped.
/// Text that isn't a JSON object is passed on as it is.
pub fn with_card(raw: &str, id: Option<&str>) -> String {
    match serde_json::from_str(raw) {
        Ok(serde_json::Value::Object(mut round)) => {
            round.remove("id");
            round.remove("card");
            if let Some(id) = id {
                round.insert("id".into(), id.into());
                round.insert("card".into(), true.into());
            }
            serde_json::Value::Object(round).to_string()
        }
        _ => raw.to_owned(),
    }
}

/// Posts `body` to `path` on the app listening on `port`, over `stream`, and returns the status
/// and body of its answer; status `None` when the app closed the connection without one.
fn post(stream: &mut TcpStream, port: u16, path: &str, body: &str) -> Result<(Option<u16>, String), ClientError> {
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut response = String::new();
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.read_to_string(&mut response))
        .map_err(ClientError::Lost)?;
    let (head, answer) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head.split(' ').nth(1).and_then(|s| s.parse().ok());
    Ok((status, answer.to_owned()))
}

/// Sends the Round `body` to the app listening on `port`, over `stream`, and blocks until the
/// user submits or closes it.
pub fn send_round(stream: &mut TcpStream, port: u16, body: &str) -> Result<Outcome, ClientError> {
    match post(stream, port, "/round", body)? {
        (Some(200), answers) => Ok(Outcome::Answered(answers)),
        (Some(400), message) => Err(ClientError::Invalid(message)),
        (Some(409), message) => Ok(Outcome::Abandoned(if message.is_empty() { ABANDONED.to_owned() } else { message })),
        (None, _) => Err(ClientError::AppQuit),
        (Some(_), message) => Err(ClientError::Refused(message)),
    }
}

/// Asks the App on `port` to show the waiting Round `round_id` in its window and notify, as it
/// does a Round that isn't a Card: the Card couldn't be opened, or yap quit.
pub fn show(port: u16, round_id: &str) -> Result<(), ClientError> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(ClientError::Lost)?;
    let body = serde_json::json!({ "roundId": round_id }).to_string();
    match post(&mut stream, port, "/show", &body)? {
        (Some(200), _) => Ok(()),
        (None, _) => Err(ClientError::AppQuit),
        (Some(_), message) => Err(ClientError::Refused(message)),
    }
}

/// Sends the App on `port` the page command `command` with `args`, as the window's Tauri command
/// of that name, and returns its result. A command the Inbox refuses is
/// [`ClientError::Refused`], with the reason.
pub fn call(port: u16, command: &str, args: &serde_json::Value) -> Result<serde_json::Value, ClientError> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(ClientError::Lost)?;
    match post(&mut stream, port, &format!("/api/{command}"), &args.to_string())? {
        (Some(200), body) => serde_json::from_str(&body)
            .map_err(|e| ClientError::Refused(format!("the wat app answered `{command}` with what isn't JSON: {e}"))),
        (None, _) => Err(ClientError::AppQuit),
        // The reason comes as a JSON string, except from an App too old to know the command.
        (Some(_), body) => Err(ClientError::Refused(serde_json::from_str(&body).unwrap_or(body))),
    }
}

/// Tells the app on `port` that `version` now replaces its install, so it offers a restart.
pub fn notify_updated(port: u16, version: &str) -> Result<(), ClientError> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(ClientError::Lost)?;
    let body = serde_json::json!({ "version": version }).to_string();
    match post(&mut stream, port, "/updated", &body)? {
        (Some(200), _) => Ok(()),
        (None, _) => Err(ClientError::AppQuit),
        (Some(_), message) => Err(ClientError::Refused(message)),
    }
}

/// Every change to the App's Inbox, in order, as a page on this machine follows it. Ends when the
/// App goes away.
pub struct Changes {
    socket: WebSocket<TcpStream>,
}

impl Iterator for Changes {
    type Item = Change;

    /// Blocks until the next change.
    fn next(&mut self) -> Option<Change> {
        loop {
            match self.socket.read().ok()? {
                // A change this version doesn't know is one it has nothing to do with.
                Message::Text(text) => match serde_json::from_str(&text) {
                    Ok(change) => return Some(change),
                    Err(_) => continue,
                },
                Message::Close(_) => return None,
                // Pings are answered by `read` itself.
                _ => continue,
            }
        }
    }
}

/// Follows the Inbox of the App on `port`, from now on.
pub fn changes(port: u16) -> Result<Changes, ClientError> {
    let stream = TcpStream::connect(("127.0.0.1", port)).map_err(ClientError::Lost)?;
    let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}/api/changes"), stream)
        .map_err(|e| ClientError::Refused(e.to_string()))?;
    Ok(Changes { socket })
}
