//! Seam A: the Inbox of waiting Rounds, in-process.

use std::sync::Arc;
use std::time::Duration;

use wat_core::{Answer, AnswerError, Ending, Inbox, Kind, SubmitError, parse_round};

fn round(ids: &[&str]) -> wat_core::Round {
    let questions: Vec<_> = ids.iter().map(|id| serde_json::json!({ "id": id, "title": "?" })).collect();
    parse_round(&serde_json::json!({ "questions": questions }).to_string()).unwrap()
}

fn typed(id: &str, text: &str) -> Answer {
    Answer { id: id.into(), kind: Kind::Answer, text: text.into(), selected: vec![] }
}

#[test]
fn a_received_round_gets_an_id_and_waits_in_the_inbox() {
    let inbox = Inbox::new();

    let waiting = inbox.receive(round(&["a", "b"]));

    assert!(!waiting.round().id.is_empty());
    assert_eq!(inbox.rounds(), vec![waiting.round().clone()]);
    assert_eq!(inbox.questions(), 2);
}

#[test]
fn rounds_get_distinct_ids_in_arrival_order() {
    let inbox = Inbox::new();

    let first = inbox.receive(round(&["a"]));
    let second = inbox.receive(round(&["a"]));

    assert_ne!(first.round().id, second.round().id);
    let ids: Vec<_> = inbox.rounds().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![first.round().id.clone(), second.round().id.clone()]);
}

#[test]
fn submitting_hands_the_answers_to_the_waiting_agent_and_leaves_the_inbox() {
    let inbox = Arc::new(Inbox::new());
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();
    let agent = std::thread::spawn(move || waiting.wait());

    let left = inbox.submit(&id, vec![typed("a", " yes ")]).unwrap();

    assert_eq!(left, 0);
    let Some(Ending::Answered(answers)) = agent.join().unwrap() else { panic!("the agent got no answers") };
    assert_eq!(answers.round, id);
    assert_eq!(answers.answers, vec![typed("a", "yes")]);
    assert_eq!(inbox.questions(), 0);
}

#[test]
fn invalid_answers_are_refused_and_the_round_keeps_waiting() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));

    let refused = inbox.submit(&waiting.round().id, vec![typed("a", " ")]);

    assert_eq!(refused, Err(SubmitError::Answer(AnswerError::EmptyText("a".into()))));
    assert_eq!(inbox.rounds().len(), 1);
}

#[test]
fn submitting_a_round_that_isnt_waiting_is_refused() {
    let inbox = Inbox::new();

    assert_eq!(inbox.submit("gone", vec![typed("a", "y")]), Err(SubmitError::NotWaiting));
}

#[test]
fn closing_a_round_abandons_it_for_the_waiting_agent() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();

    let closed = inbox.close(&id);

    assert!(closed);
    assert_eq!(waiting.wait(), Some(Ending::Abandoned));
    assert!(inbox.rounds().is_empty());
}

#[test]
fn closing_a_round_that_isnt_waiting_does_nothing() {
    let inbox = Inbox::new();
    let _waiting = inbox.receive(round(&["a"]));

    assert!(!inbox.close("gone"));
    assert_eq!(inbox.rounds().len(), 1);
}

#[test]
fn an_agent_keeps_waiting_until_the_user_acts() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(waiting.wait()));

    // A short wait is fine here: it proves the agent is *not* answered on its own.
    let early = finished.recv_timeout(Duration::from_millis(100));

    assert!(early.is_err(), "the agent got an ending before the user acted");
    let _ = inbox;
}

#[test]
fn a_round_that_arrives_with_an_id_keeps_it() {
    let inbox = Inbox::new();
    let mut card = round(&["a"]);
    card.id = "card-1".into();

    let waiting = inbox.receive(card);

    assert_eq!(waiting.round().id, "card-1");
}

#[test]
fn a_round_whose_id_is_already_waiting_gets_a_fresh_one() {
    let inbox = Inbox::new();
    let mut card = round(&["a"]);
    card.id = "card-1".into();
    let _first = inbox.receive(card.clone());

    let second = inbox.receive(card);

    assert_ne!(second.round().id, "card-1");
}
