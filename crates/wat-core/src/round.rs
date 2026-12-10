//! The two data formats agents and the user exchange, and their validation: the agent's Round
//! (in) and the user's Answers (out).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::Term;

/// A batch of Questions an agent sends in one `wat` call. Shown as one tab.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Round {
    /// Assigned by the [`Inbox`](crate::Inbox) when the Round arrives; empty in the agent's file.
    #[serde(default)]
    pub id: String,
    /// The tab label, such as `wat · main`. The CLI fills it from the agent's git repo when absent.
    pub source: Option<String>,
    pub title: Option<String>,
    /// Plain-text lead-in shown under the title.
    pub intro: Option<String>,
    pub questions: Vec<Question>,
    /// Set by the CLI in a Terminal of yap, where a Card shows the Round: the App leaves its window
    /// closed and doesn't notify, unless the CLI asks it to show the Round after all (ADR 0006).
    /// Not part of the agent's file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub card: bool,
    /// The terms of the agent's repo's Glossary, which the App explains on hover. The CLI fills it
    /// from `GLOSSARY.md`; it isn't part of the agent's file. Empty when the repo has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub glossary: Vec<Term>,
}

/// One Question of a [`Round`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Question {
    /// Unique within the Round; the Answer comes back under it.
    pub id: String,
    /// The Question itself, in one line.
    pub title: String,
    /// Context, shown as plain text or rendered HTML depending on `format`.
    pub body: Option<String>,
    #[serde(default)]
    pub format: Format,
    /// The agent's proposed answer, which the user can approve in one click.
    pub suggestion: Option<String>,
    /// What the user said last Round when this Question is re-asked, shown above the agent's reply.
    pub previously: Option<String>,
    /// Choices shown as radio buttons, or checkboxes when `multiple` is set.
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub multiple: bool,
}

/// How a Question's `body` is shown.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// As-is, line breaks kept.
    #[default]
    Text,
    /// Rendered in a sandboxed iframe where scripts don't run (ADR 0003).
    Html,
}

/// How the user answered a Question.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The user accepted the Suggestion.
    Approved,
    /// The user's own text: a decision, or a question back to the agent.
    Answer,
    /// The user picked from the Options; `text` is an optional note.
    Selected,
}

/// The user's Answer to one Question.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The Question's `id`.
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub text: String,
    /// The picked Options; only for [`Kind::Selected`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<String>,
}

/// A Draft: the Answer the user is still writing to one Question, as the page holds it. The Inbox
/// keeps it unchecked, since only [`check_answers`] decides what can be submitted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub kind: Kind,
    #[serde(default)]
    pub text: String,
    /// The picked Options; only for [`Kind::Selected`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<String>,
}

/// What the agent's `wat` call prints: one [`Answer`] per Question, in Question order.
#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Answers {
    /// The Round's `id`.
    pub round: String,
    pub answers: Vec<Answer>,
}

/// Why an agent's Round was refused. The message goes back to the agent on stderr.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RoundError {
    /// The file isn't JSON in the Round's shape; serde's message says where.
    #[error("{0}")]
    Json(String),
    #[error("\"questions\" must be a non-empty array")]
    NoQuestions,
    #[error("questions[{0}].id must be a non-empty string")]
    BlankId(usize),
    #[error("duplicate Question id \"{0}\"")]
    DuplicateId(String),
    #[error("questions[{0}].title must be a non-empty string")]
    BlankTitle(usize),
    #[error("questions[{0}].options must be non-empty, unique, non-blank strings")]
    BadOptions(usize),
    #[error("questions[{0}].multiple needs options")]
    MultipleWithoutOptions(usize),
}

/// Why the user's Answers to a Round were refused. The page should never send these.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AnswerError {
    #[error("every Question needs exactly one Answer")]
    Count,
    #[error("unknown or duplicate Answer id \"{0}\"")]
    UnknownId(String),
    #[error("nothing to approve in \"{0}\": it has no Suggestion")]
    NothingToApprove(String),
    #[error("\"{0}\" has no Options to select")]
    NoOptions(String),
    #[error("invalid selection for \"{0}\"")]
    InvalidSelection(String),
    #[error("the Answer to \"{0}\" is empty")]
    EmptyText(String),
}

/// Reads an agent's Round from JSON and checks it can be shown and answered.
pub fn parse_round(raw: &str) -> Result<Round, RoundError> {
    let round: Round = serde_json::from_str(raw).map_err(|e| RoundError::Json(e.to_string()))?;
    if round.questions.is_empty() {
        return Err(RoundError::NoQuestions);
    }
    let mut ids = HashSet::new();
    for (i, q) in round.questions.iter().enumerate() {
        if q.id.trim().is_empty() {
            return Err(RoundError::BlankId(i));
        }
        if !ids.insert(&q.id) {
            return Err(RoundError::DuplicateId(q.id.clone()));
        }
        if q.title.trim().is_empty() {
            return Err(RoundError::BlankTitle(i));
        }
        match &q.options {
            Some(opts) => {
                let unique: HashSet<_> = opts.iter().collect();
                if opts.is_empty() || unique.len() != opts.len() || opts.iter().any(|o| o.trim().is_empty()) {
                    return Err(RoundError::BadOptions(i));
                }
            }
            None if q.multiple => return Err(RoundError::MultipleWithoutOptions(i)),
            None => {}
        }
    }
    Ok(round)
}

/// Checks the user's `answers` against `round` and normalises them: one per Question, in Question
/// order as sent, text trimmed, and an approval's text taken from the Round's Suggestion rather
/// than from the page.
pub fn check_answers(round: &Round, answers: Vec<Answer>) -> Result<Answers, AnswerError> {
    if answers.len() != round.questions.len() {
        return Err(AnswerError::Count);
    }
    let mut seen = HashSet::new();
    let answers = answers
        .into_iter()
        .map(|a| {
            let q = round.questions.iter().find(|q| q.id == a.id).filter(|_| seen.insert(a.id.clone()));
            let q = q.ok_or_else(|| AnswerError::UnknownId(a.id.clone()))?;
            let text = match a.kind {
                Kind::Approved => q.suggestion.clone().ok_or_else(|| AnswerError::NothingToApprove(a.id.clone()))?,
                // The note is optional when something is selected.
                Kind::Selected => {
                    let opts = q.options.as_ref().ok_or_else(|| AnswerError::NoOptions(a.id.clone()))?;
                    let unique: HashSet<_> = a.selected.iter().collect();
                    let n = a.selected.len();
                    if n == 0
                        || (n > 1 && !q.multiple)
                        || unique.len() != n
                        || a.selected.iter().any(|s| !opts.contains(s))
                    {
                        return Err(AnswerError::InvalidSelection(a.id.clone()));
                    }
                    a.text.trim().to_owned()
                }
                Kind::Answer if a.text.trim().is_empty() => return Err(AnswerError::EmptyText(a.id.clone())),
                Kind::Answer => a.text.trim().to_owned(),
            };
            let selected = if a.kind == Kind::Selected { a.selected } else { Vec::new() };
            Ok(Answer { id: a.id, kind: a.kind, text, selected })
        })
        .collect::<Result<_, _>>()?;
    Ok(Answers { round: round.id.clone(), answers })
}
