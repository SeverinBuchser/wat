//! The Inbox: every Round waiting for the user's Answers, oldest first. Each one is a tab in the
//! window, and each one holds an agent's `wat` call open until it ends.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::round::{Answer, AnswerError, Answers, Round, check_answers};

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

struct Pending {
    round: Round,
    reply: mpsc::Sender<Ending>,
}

/// Every Round waiting for Answers, oldest first.
#[derive(Default)]
pub struct Inbox {
    pending: Mutex<Vec<Pending>>,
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

    /// The pending Rounds. The service keeps them consistent between statements, so a panic
    /// elsewhere must not take the Inbox down with it.
    fn pending(&self) -> MutexGuard<'_, Vec<Pending>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds `round` to the end of the Inbox under a fresh `id`, which also keys the page's saved
    /// drafts, so it stays unique across restarts.
    pub fn receive(&self, mut round: Round) -> Waiting {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        round.id = format!("{ms:x}-{}", self.next.fetch_add(1, Ordering::Relaxed));
        let (reply, ending) = mpsc::channel();
        self.pending().push(Pending { round: round.clone(), reply });
        Waiting { round, ending }
    }

    /// The waiting Rounds, oldest first.
    pub fn rounds(&self) -> Vec<Round> {
        self.pending().iter().map(|p| p.round.clone()).collect()
    }

    /// How many Questions are open across every waiting Round, for the menu bar badge.
    pub fn questions(&self) -> usize {
        self.pending().iter().map(|p| p.round.questions.len()).sum()
    }

    /// Ends the Round `round_id` with the user's `answers`, once they check out against it, and
    /// returns how many Rounds are still waiting.
    pub fn submit(&self, round_id: &str, answers: Vec<Answer>) -> Result<usize, SubmitError> {
        let mut pending = self.pending();
        let at = pending.iter().position(|p| p.round.id == round_id).ok_or(SubmitError::NotWaiting)?;
        let answers = check_answers(&pending[at].round, answers)?;
        // The agent may have gone (its call killed): the Round ends either way.
        let _ = pending.remove(at).reply.send(Ending::Answered(answers));
        Ok(pending.len())
    }

    /// Ends the Round `round_id` without Answers, as when the user closes its tab. `false` when
    /// it wasn't waiting.
    pub fn close(&self, round_id: &str) -> bool {
        let mut pending = self.pending();
        let Some(at) = pending.iter().position(|p| p.round.id == round_id) else { return false };
        // The agent may have gone (its call killed): the Round ends either way.
        let _ = pending.remove(at).reply.send(Ending::Abandoned);
        true
    }
}
