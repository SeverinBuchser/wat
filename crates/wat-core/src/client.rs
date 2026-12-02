//! The agent's side of the endpoint: what `wat <file>` sends to the app, and what it makes of
//! the answer.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use crate::Term;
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
