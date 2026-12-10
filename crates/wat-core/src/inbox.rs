//! The Inbox: every Round waiting for the user's Answers, oldest first, with the user's Drafts.
//! Each Round is a tab on every page, and each one holds an agent's `wat` call open until it
//! ends. Every page follows the Inbox through its change stream (ADR 0005).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::round::{Answer, AnswerError, Answers, Draft, Round, check_answers};

/// How a waiting Round ended, as its agent's `wat` call learns it.
#[derive(Debug, PartialEq, Eq)]
pub enum Ending {
    /// The user submitted these Answers.
    Answered(Answers),
    /// The user closed the Round's tab without answering.
    Abandoned,
}

/// Why the user's Submit was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SubmitError {
    /// The Round was closed or answered already, or never arrived.
    #[error("this Round is no longer waiting for Answers")]
    NotWaiting,
    #[error(transparent)]
    Answer(#[from] AnswerError),
}

/// Why a page's Draft was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DraftError {
    /// The Round was closed or answered already, or never arrived.
    #[error("this Round is no longer waiting for Answers")]
    NotWaiting,
    #[error("this Round has no Question \"{0}\"")]
    UnknownQuestion(String),
}

/// A change to the Inbox, sent to every subscriber in the order it happened, so each page can
/// follow it: the window through Tauri events, and Remotes over WebSocket.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    /// The Round `round` joined the Inbox.
    RoundAdded { round: String },
    /// The Round `round` was submitted or closed, and left the Inbox with its Drafts.
    RoundEnded { round: String },
    /// A page saved the Draft of Question `question` in Round `round`; `None` when it cleared it.
    DraftSaved { round: String, question: String, draft: Option<Draft> },
}

/// Hears every [`Change`]; returns `false` once it no longer listens, which unsubscribes it.
type Subscriber = Box<dyn Fn(&Change) -> bool + Send>;

struct Pending {
    round: Round,
    /// Keyed by Question id.
    drafts: HashMap<String, Draft>,
    reply: mpsc::Sender<Ending>,
}

#[derive(Default)]
struct State {
    pending: Vec<Pending>,
    subscribers: Vec<Subscriber>,
}

impl State {
    /// Tells every subscriber about `change`, dropping those that stopped listening. Called with
    /// the Inbox locked, so each subscriber sees changes in the order they happened.
    fn announce(&mut self, change: Change) {
        self.subscribers.retain(|hears| hears(&change));
    }

    fn at(&self, round_id: &str) -> Option<usize> {
        self.pending.iter().position(|p| p.round.id == round_id)
    }

    /// Ends the Round at `at` with `ending`, and tells the subscribers.
    fn end(&mut self, at: usize, ending: Ending) {
        let ended = self.pending.remove(at);
        // The agent may have gone (its call killed): the Round ends either way.
        let _ = ended.reply.send(ending);
        self.announce(Change::RoundEnded { round: ended.round.id });
    }
}

/// Every Round waiting for Answers, oldest first.
#[derive(Default)]
pub struct Inbox {
    state: Mutex<State>,
    /// Keeps ids unique within one millisecond; the time keeps them unique across restarts.
    next: AtomicU64,
}

/// An agent's place in line: [`Waiting::wait`] blocks until its Round ends.
pub struct Waiting {
    round: Round,
    ending: mpsc::Receiver<Ending>,
}

impl Waiting {
    /// The Round as the Inbox holds it, with its assigned `id`.
    pub fn round(&self) -> &Round {
        &self.round
    }

    /// Blocks until the user submits or closes the Round. `None` when the Inbox went away first.
    pub fn wait(self) -> Option<Ending> {
        self.ending.recv().ok()
    }
}

impl Inbox {
    pub fn new() -> Self {
        Inbox::default()
    }

    /// The Inbox's state. The service keeps it consistent between statements, so a panic
    /// elsewhere must not take the Inbox down with it.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds `round` to the end of the Inbox. It keeps its `id` when it has one that no waiting
    /// Round has, as a Card's does: the CLI named it, to open the Card on it (ADR 0006). Otherwise
    /// it gets a fresh `id`, unique across restarts so that a page never mistakes it for a Round
    /// it showed before.
    pub fn receive(&self, mut round: Round) -> Waiting {
        let mut state = self.state();
        if round.id.is_empty() || state.at(&round.id).is_some() {
            let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
            round.id = format!("{ms:x}-{}", self.next.fetch_add(1, Ordering::Relaxed));
        }
        let (reply, ending) = mpsc::channel();
        state.pending.push(Pending { round: round.clone(), drafts: HashMap::new(), reply });
        state.announce(Change::RoundAdded { round: round.id.clone() });
        Waiting { round, ending }
    }

    /// The waiting Rounds, oldest first.
    pub fn rounds(&self) -> Vec<Round> {
        self.state().pending.iter().map(|p| p.round.clone()).collect()
    }

    /// How many Questions are open across every waiting Round, for the menu bar badge.
    pub fn questions(&self) -> usize {
        self.state().pending.iter().map(|p| p.round.questions.len()).sum()
    }

    /// The Drafts of the Round `round_id`, by Question id. Empty when it isn't waiting.
    pub fn drafts(&self, round_id: &str) -> HashMap<String, Draft> {
        let state = self.state();
        state.at(round_id).map(|at| state.pending[at].drafts.clone()).unwrap_or_default()
    }

    /// Saves `draft` as the Draft of Question `question_id` in the Round `round_id`, replacing
    /// whatever was there (the last save wins), and tells the subscribers. `None` clears it.
    pub fn save_draft(&self, round_id: &str, question_id: &str, draft: Option<Draft>) -> Result<(), DraftError> {
        let mut state = self.state();
        let at = state.at(round_id).ok_or(DraftError::NotWaiting)?;
        let pending = &mut state.pending[at];
        if !pending.round.questions.iter().any(|q| q.id == question_id) {
            return Err(DraftError::UnknownQuestion(question_id.to_owned()));
        }
        match &draft {
            Some(d) => pending.drafts.insert(question_id.to_owned(), d.clone()),
            None => pending.drafts.remove(question_id),
        };
        state.announce(Change::DraftSaved { round: round_id.to_owned(), question: question_id.to_owned(), draft });
        Ok(())
    }

    /// Ends the Round `round_id` with the user's `answers`, once they check out against it, and
    /// returns how many Rounds are still waiting.
    pub fn submit(&self, round_id: &str, answers: Vec<Answer>) -> Result<usize, SubmitError> {
        let mut state = self.state();
        let at = state.at(round_id).ok_or(SubmitError::NotWaiting)?;
        let answers = check_answers(&state.pending[at].round, answers)?;
        state.end(at, Ending::Answered(answers));
        Ok(state.pending.len())
    }

    /// Ends the Round `round_id` without Answers, as when the user closes its tab. `false` when
    /// it wasn't waiting.
    pub fn close(&self, round_id: &str) -> bool {
        let mut state = self.state();
        let Some(at) = state.at(round_id) else { return false };
        state.end(at, Ending::Abandoned);
        true
    }

    /// Calls `hears` with every later [`Change`], in order, until it returns `false`. It runs
    /// with the Inbox locked, so it must return quickly and must not call the Inbox: hand the
    /// change to a channel and act on it elsewhere.
    pub fn subscribe(&self, hears: impl Fn(&Change) -> bool + Send + 'static) {
        self.state().subscribers.push(Box::new(hears));
    }
}
