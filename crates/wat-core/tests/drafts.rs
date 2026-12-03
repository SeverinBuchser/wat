//! Seam A: the Inbox's Drafts and the change stream every page follows, in-process.

use std::sync::mpsc;

use wat_core::{Change, Draft, DraftError, Inbox, Kind, parse_round};

fn round(ids: &[&str]) -> wat_core::Round {
    let questions: Vec<_> = ids.iter().map(|id| serde_json::json!({ "id": id, "title": "?" })).collect();
    parse_round(&serde_json::json!({ "questions": questions }).to_string()).unwrap()
}

fn typed(text: &str) -> Draft {
    Draft { kind: Kind::Answer, text: text.into(), selected: vec![] }
}

fn watch(inbox: &Inbox) -> mpsc::Receiver<Change> {
    let (tx, rx) = mpsc::channel();
    inbox.subscribe(move |change| tx.send(change.clone()).is_ok());
    rx
}

#[test]
fn a_saved_draft_is_there_for_every_page_that_loads_the_round() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a", "b"]));
    let id = waiting.round().id.clone();

    inbox.save_draft(&id, "a", Some(typed("maybe"))).unwrap();

    let drafts = inbox.drafts(&id);
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts["a"], typed("maybe"));
}

#[test]
fn the_last_save_of_a_question_wins() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();

    inbox.save_draft(&id, "a", Some(typed("first"))).unwrap();
    inbox.save_draft(&id, "a", Some(typed("second"))).unwrap();

    assert_eq!(inbox.drafts(&id)["a"], typed("second"));
}

#[test]
fn saving_no_draft_clears_the_question() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();
    inbox.save_draft(&id, "a", Some(typed("maybe"))).unwrap();

    inbox.save_draft(&id, "a", None).unwrap();

    assert!(inbox.drafts(&id).is_empty());
}

#[test]
fn a_draft_for_a_question_the_round_doesnt_ask_is_refused() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));

    let refused = inbox.save_draft(&waiting.round().id, "z", Some(typed("x")));

    assert_eq!(refused, Err(DraftError::UnknownQuestion("z".into())));
}

#[test]
fn a_draft_for_a_round_that_isnt_waiting_is_refused() {
    let inbox = Inbox::new();

    assert_eq!(inbox.save_draft("gone", "a", Some(typed("x"))), Err(DraftError::NotWaiting));
}

#[test]
fn drafts_end_with_their_round() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();
    inbox.save_draft(&id, "a", Some(typed("maybe"))).unwrap();

    inbox.close(&id);

    assert!(inbox.drafts(&id).is_empty());
}

#[test]
fn subscribers_see_rounds_arrive_drafts_saved_and_rounds_end_in_order() {
    let inbox = Inbox::new();
    let changes = watch(&inbox);

    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();
    inbox.save_draft(&id, "a", Some(typed("maybe"))).unwrap();
    inbox.close(&id);

    let seen: Vec<_> = changes.try_iter().collect();
    assert_eq!(
        seen,
        vec![
            Change::RoundAdded { round: id.clone() },
            Change::DraftSaved { round: id.clone(), question: "a".into(), draft: Some(typed("maybe")) },
            Change::RoundEnded { round: id },
        ]
    );
}

#[test]
fn a_submitted_round_ends_for_subscribers() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let id = waiting.round().id.clone();
    let changes = watch(&inbox);

    inbox
        .submit(&id, vec![wat_core::Answer { id: "a".into(), kind: Kind::Answer, text: "y".into(), selected: vec![] }])
        .unwrap();

    assert_eq!(changes.try_iter().collect::<Vec<_>>(), vec![Change::RoundEnded { round: id }]);
}

#[test]
fn a_refused_draft_changes_nothing_for_subscribers() {
    let inbox = Inbox::new();
    let waiting = inbox.receive(round(&["a"]));
    let changes = watch(&inbox);

    let _ = inbox.save_draft(&waiting.round().id, "z", Some(typed("x")));

    assert_eq!(changes.try_iter().count(), 0);
}

#[test]
fn changes_serialise_for_the_page() {
    let change = Change::DraftSaved { round: "r".into(), question: "a".into(), draft: Some(typed("maybe")) };

    let json = serde_json::to_value(&change).unwrap();

    assert_eq!(
        json,
        serde_json::json!({ "type": "draft_saved", "round": "r", "question": "a", "draft": { "kind": "answer", "text": "maybe" } })
    );
}
