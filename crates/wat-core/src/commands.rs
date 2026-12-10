//! The commands every page sends the Inbox, by name: the window as Tauri commands, and Remotes
//! and Cards over HTTP (ADR 0005, ADR 0006). Both HTTP listeners answer them here, so each page
//! sends the same ones with the same arguments.

use serde::Deserialize;

use crate::inbox::Inbox;
use crate::round::{Answer, Draft};

/// The arguments of every command, named as the window's Tauri commands name them.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Args {
    round_id: String,
    question_id: String,
    draft: Option<Draft>,
    answers: Vec<Answer>,
}

/// Calls the Inbox as the window's Tauri command `command` does, returning the status and the
/// JSON body: the command's result, or the reason the Inbox refused it, as a JSON string.
pub(crate) fn run(command: &str, args: Args, inbox: &Inbox) -> (u16, String) {
    let refused = |e: &dyn std::fmt::Display| (409, json(&e.to_string()));
    match command {
        "rounds" => (200, json(&inbox.rounds())),
        "drafts" => (200, json(&inbox.drafts(&args.round_id))),
        "save_draft" => match inbox.save_draft(&args.round_id, &args.question_id, args.draft) {
            Ok(()) => (200, "null".to_owned()),
            Err(e) => refused(&e),
        },
        "submit" => match inbox.submit(&args.round_id, args.answers) {
            Ok(_) => (200, "null".to_owned()),
            Err(e) => refused(&e),
        },
        "close_round" => {
            inbox.close(&args.round_id);
            (200, "null".to_owned())
        }
        _ => (404, json(&"not found")),
    }
}

pub(crate) fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).expect("the Inbox's data serialises to JSON")
}
