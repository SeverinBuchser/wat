//! Seam A: reading an agent's Round and checking the user's Answers against it.

use wat_core::{Answer, AnswerError, Kind, Round, RoundError, check_answers, parse_round};

fn example() -> Round {
    let mut round = parse_round(include_str!("../../../examples/round.json")).unwrap();
    round.id = "r1".into();
    round
}

fn answer(id: &str, kind: Kind, text: &str) -> Answer {
    Answer { id: id.into(), kind, text: text.into(), selected: vec![] }
}

fn selected(id: &str, picked: &[&str], text: &str) -> Answer {
    Answer { selected: picked.iter().map(|s| s.to_string()).collect(), ..answer(id, Kind::Selected, text) }
}

fn choices() -> Round {
    parse_round(
        r#"{"questions":[
            {"id":"one","title":"x","options":["a","b"]},
            {"id":"many","title":"y","options":["a","b","c"],"multiple":true}]}"#,
    )
    .unwrap()
}

#[test]
fn the_example_round_is_valid() {
    let round = example();

    assert_eq!(round.questions.len(), 4);
}

#[test]
fn a_round_without_questions_is_refused() {
    assert_eq!(parse_round(r#"{"questions":[]}"#), Err(RoundError::NoQuestions));
}

#[test]
fn duplicate_question_ids_are_refused() {
    let raw = r#"{"questions":[{"id":"a","title":"x"},{"id":"a","title":"y"}]}"#;

    assert_eq!(parse_round(raw), Err(RoundError::DuplicateId("a".into())));
}

#[test]
fn a_question_needs_a_title() {
    assert!(matches!(parse_round(r#"{"questions":[{"id":"a"}]}"#), Err(RoundError::Json(m)) if m.contains("title")));
    assert_eq!(parse_round(r#"{"questions":[{"id":"a","title":" "}]}"#), Err(RoundError::BlankTitle(0)));
}

#[test]
fn an_unknown_format_is_refused() {
    let raw = r#"{"questions":[{"id":"a","title":"x","format":"md"}]}"#;

    assert!(matches!(parse_round(raw), Err(RoundError::Json(m)) if m.contains("unknown variant")));
}

#[test]
fn options_must_be_non_empty_and_unique() {
    let with = |opts: &str| parse_round(&format!(r#"{{"questions":[{{"id":"a","title":"x","options":{opts}}}]}}"#));

    assert_eq!(with(r#"["p","p"]"#), Err(RoundError::BadOptions(0)));
    assert_eq!(with("[]"), Err(RoundError::BadOptions(0)));
    assert_eq!(with(r#"["p"," "]"#), Err(RoundError::BadOptions(0)));
}

#[test]
fn multiple_select_needs_options() {
    let raw = r#"{"questions":[{"id":"a","title":"x","multiple":true}]}"#;

    assert_eq!(parse_round(raw), Err(RoundError::MultipleWithoutOptions(0)));
}

#[test]
fn an_approval_takes_the_rounds_suggestion_not_the_pages_text() {
    let round = example();
    let answers = vec![
        answer("store", Kind::Approved, "spoofed"),
        answer("flow", Kind::Answer, "y"),
        answer("logout", Kind::Answer, "y"),
        answer("events", Kind::Answer, "y"),
    ];

    let out = check_answers(&round, answers).unwrap();

    assert_eq!(out.round, "r1");
    assert_eq!(
        out.answers[0],
        answer("store", Kind::Approved, "Redis, with a 24h TTL. It is already in docker-compose for the job queue.")
    );
}

#[test]
fn answer_text_is_trimmed() {
    let round = example();
    let answers = vec![
        answer("store", Kind::Answer, "  Postgres  "),
        answer("flow", Kind::Answer, " Why Lax? "),
        answer("logout", Kind::Answer, "Yes"),
        answer("events", Kind::Answer, "All"),
    ];

    let out = check_answers(&round, answers).unwrap();

    assert_eq!(out.answers[0].text, "Postgres");
    assert_eq!(out.answers[1].text, "Why Lax?");
}

#[test]
fn every_question_needs_exactly_one_answer() {
    let round = example();
    let three = vec![
        answer("store", Kind::Approved, ""),
        answer("flow", Kind::Answer, "y"),
        answer("events", Kind::Approved, ""),
    ];
    let duplicate = [three.clone(), vec![answer("store", Kind::Approved, "")]].concat();

    assert_eq!(check_answers(&round, three), Err(AnswerError::Count));
    assert_eq!(check_answers(&round, duplicate), Err(AnswerError::UnknownId("store".into())));
}

#[test]
fn a_question_without_a_suggestion_cant_be_approved() {
    let round = example();
    let answers = vec![
        answer("store", Kind::Approved, ""),
        answer("flow", Kind::Answer, "y"),
        answer("events", Kind::Approved, ""),
        answer("logout", Kind::Approved, ""),
    ];

    assert_eq!(check_answers(&round, answers), Err(AnswerError::NothingToApprove("logout".into())));
}

#[test]
fn a_typed_answer_cant_be_blank() {
    let round = example();
    let answers = vec![
        answer("store", Kind::Approved, ""),
        answer("flow", Kind::Answer, "y"),
        answer("events", Kind::Approved, ""),
        answer("logout", Kind::Answer, "  "),
    ];

    assert_eq!(check_answers(&round, answers), Err(AnswerError::EmptyText("logout".into())));
}

#[test]
fn selections_come_back_with_their_trimmed_note() {
    let round = choices();

    let out =
        check_answers(&round, vec![selected("one", &["b"], " note "), selected("many", &["a", "c"], "")]).unwrap();

    assert_eq!(out.answers, vec![selected("one", &["b"], "note"), selected("many", &["a", "c"], "")]);
}

#[test]
fn a_selection_must_be_one_of_the_options_and_respect_single_select() {
    let round = choices();
    let check = |one: Answer| check_answers(&round, vec![one, selected("many", &["a"], "")]);
    let invalid = Err(AnswerError::InvalidSelection("one".into()));

    assert_eq!(check(selected("one", &[], "")), invalid);
    assert_eq!(check(selected("one", &["a", "b"], "")), invalid);
    assert_eq!(check(selected("one", &["z"], "")), invalid);
}

#[test]
fn a_multiple_selection_cant_pick_an_option_twice() {
    let round = choices();

    let out = check_answers(&round, vec![selected("one", &["a"], ""), selected("many", &["a", "a"], "")]);

    assert_eq!(out, Err(AnswerError::InvalidSelection("many".into())));
}

#[test]
fn a_question_without_options_cant_be_selected() {
    let round = example();
    let answers = vec![
        selected("store", &["a"], ""),
        answer("flow", Kind::Answer, "y"),
        answer("logout", Kind::Answer, "y"),
        answer("events", Kind::Answer, "y"),
    ];

    assert_eq!(check_answers(&round, answers), Err(AnswerError::NoOptions("store".into())));
}

#[test]
fn a_typed_answer_still_works_on_a_question_with_options() {
    let round = choices();

    let out = check_answers(&round, vec![answer("one", Kind::Answer, "neither"), selected("many", &["b"], "")]);

    assert!(out.is_ok(), "{out:?}");
}
