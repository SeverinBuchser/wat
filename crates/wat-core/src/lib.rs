//! wat's core: Rounds and their Answers, the Glossary, the Inbox of waiting Rounds, the agents'
//! endpoint and its client, Sharing with Remotes, the Card in yap, and self-update. It has no UI
//! dependency: the `wat` crate is a thin Tauri shell around it (ADR 0001).

#![warn(clippy::unwrap_used)]

mod card;
pub mod client;
mod commands;
mod glossary;
mod inbox;
mod round;
pub mod server;
mod settings;
pub mod sharing;
mod source;
pub mod update;

pub use card::{CardError, run_backend, write_plugin, yap_lists_plugin};
pub use glossary::{Term, glossary};
pub use inbox::{Change, DraftError, Ending, Inbox, SubmitError, Waiting};
pub use round::{
    Answer, AnswerError, Answers, Draft, Format, Kind, Question, Round, RoundError, check_answers, parse_round,
};
pub use settings::{MenuBarIcon, Settings, SettingsError};
pub use source::source;
