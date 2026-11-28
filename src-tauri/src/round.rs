// The two data formats and their validation: the agent's round (in) and the user's answers (out).
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Round {
    #[serde(default)]
    pub id: String,
    /// The tab label, e.g. "wat · main". The CLI fills it from the agent's git repo when absent.
    pub source: Option<String>,
    pub title: Option<String>,
    pub intro: Option<String>,
    pub questions: Vec<Question>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub body: Option<String>,
    #[serde(default)]
    pub format: Format,
    pub suggestion: Option<String>,
    /// What the user said last round when this question is re-asked, shown above the agent's reply.
    pub previously: Option<String>,
    /// Choices shown as radio buttons, or checkboxes when `multiple` is set.
    pub options: Option<Vec<String>>,
    #[serde(default)]
    pub multiple: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Text,
    Html,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Approved,
    Answer,
    Selected,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Answer {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selected: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Answers {
    pub round: String,
    pub answers: Vec<Answer>,
}

pub fn parse_round(raw: &str) -> Result<Round, String> {
    let r: Round = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if r.questions.is_empty() {
        return Err("\"questions\" must be a non-empty array".into());
    }
    let mut ids = std::collections::HashSet::new();
    for (i, q) in r.questions.iter().enumerate() {
        if q.id.trim().is_empty() {
            return Err(format!("questions[{i}].id must be a non-empty string"));
        }
        if !ids.insert(&q.id) {
            return Err(format!("duplicate question id \"{}\"", q.id));
        }
        if q.title.trim().is_empty() {
            return Err(format!("questions[{i}].title must be a non-empty string"));
        }
        if let Some(opts) = &q.options {
            let unique: std::collections::HashSet<_> = opts.iter().collect();
            if opts.is_empty() || unique.len() != opts.len() || opts.iter().any(|o| o.trim().is_empty()) {
                return Err(format!("questions[{i}].options must be non-empty, unique, non-blank strings"));
            }
        } else if q.multiple {
            return Err(format!("questions[{i}].multiple needs options"));
        }
    }
    Ok(r)
}

pub fn check_answers(round: &Round, answers: Vec<Answer>) -> Result<Answers, String> {
    if answers.len() != round.questions.len() {
        return Err("every question needs exactly one answer".into());
    }
    let mut seen = std::collections::HashSet::new();
    let answers = answers
        .into_iter()
        .map(|a| {
            let q = round.questions.iter().find(|q| q.id == a.id).filter(|_| seen.insert(a.id.clone()));
            let q = q.ok_or(format!("unknown or duplicate answer id \"{}\"", a.id))?;
            let text = match a.kind {
                // take the text from the agent's round, not from the client
                Kind::Approved => q.suggestion.clone().ok_or(format!("answer \"{}\": nothing to approve", a.id))?,
                // the note is optional when something is selected
                Kind::Selected => {
                    let opts = q.options.as_ref().ok_or(format!("answer \"{}\": question has no options", a.id))?;
                    let unique: std::collections::HashSet<_> = a.selected.iter().collect();
                    let n = a.selected.len();
                    if n == 0 || (n > 1 && !q.multiple) || unique.len() != n || a.selected.iter().any(|s| !opts.contains(s)) {
                        return Err(format!("answer \"{}\": invalid selection", a.id));
                    }
                    a.text.trim().to_string()
                }
                _ if a.text.trim().is_empty() => return Err(format!("answer \"{}\": text is empty", a.id)),
                _ => a.text.trim().to_string(),
            };
            let selected = if a.kind == Kind::Selected { a.selected } else { vec![] };
            Ok(Answer { id: a.id, kind: a.kind, text, selected })
        })
        .collect::<Result<_, String>>()?;
    Ok(Answers { round: round.id.clone(), answers })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Round {
        let mut r = parse_round(include_str!("../../examples/round.json")).unwrap();
        r.id = "r1".into();
        r
    }
    fn a(id: &str, kind: Kind, text: &str) -> Answer {
        Answer { id: id.into(), kind, text: text.into(), selected: vec![] }
    }

    #[test]
    fn parse_round_rejects_bad_input() {
        let err = |s: &str| parse_round(s).unwrap_err();
        assert!(err(r#"{"questions":[]}"#).contains("non-empty"));
        assert!(err(r#"{"questions":[{"id":"a","title":"x"},{"id":"a","title":"y"}]}"#).contains("duplicate"));
        assert!(err(r#"{"questions":[{"id":"a"}]}"#).contains("title"));
        assert!(err(r#"{"questions":[{"id":"a","title":"x","format":"md"}]}"#).contains("unknown variant"));
        assert!(err(r#"{"questions":[{"id":"a","title":"x","options":["p","p"]}]}"#).contains("options"));
        assert!(err(r#"{"questions":[{"id":"a","title":"x","options":[]}]}"#).contains("options"));
        assert!(err(r#"{"questions":[{"id":"a","title":"x","multiple":true}]}"#).contains("needs options"));
    }

    #[test]
    fn approvals_take_the_suggestion_and_text_is_trimmed() {
        let r = example();
        let out = check_answers(&r, vec![a("store", Kind::Approved, "spoofed"), a("flow", Kind::Answer, " Why Lax? "), a("logout", Kind::Answer, "Yes"), a("events", Kind::Answer, "All")]).unwrap();
        assert_eq!(out.round, "r1");
        assert_eq!(out.answers, vec![
            a("store", Kind::Approved, r.questions[0].suggestion.as_deref().unwrap()),
            a("flow", Kind::Answer, "Why Lax?"),
            a("logout", Kind::Answer, "Yes"),
            a("events", Kind::Answer, "All"),
        ]);
    }

    #[test]
    fn rejects_incomplete_or_invalid_answers() {
        let r = example();
        let ok = || vec![a("store", Kind::Approved, ""), a("flow", Kind::Answer, "y"), a("events", Kind::Approved, "")];
        let with = |last: Answer| check_answers(&r, [ok(), vec![last]].concat()).unwrap_err();
        assert!(check_answers(&r, ok()).unwrap_err().contains("exactly one"));
        assert!(with(a("store", Kind::Approved, "")).contains("duplicate"));
        assert!(with(a("logout", Kind::Approved, "")).contains("nothing to approve"));
        assert!(with(a("logout", Kind::Answer, "  ")).contains("empty"));
    }

    #[test]
    fn selections_must_match_the_options() {
        let r = parse_round(r#"{"questions":[
            {"id":"one","title":"x","options":["a","b"]},
            {"id":"many","title":"y","options":["a","b","c"],"multiple":true}]}"#).unwrap();
        let sel = |id: &str, picked: &[&str], text: &str| Answer { selected: picked.iter().map(|s| s.to_string()).collect(), ..a(id, Kind::Selected, text) };
        let check = |one: Answer, many: Answer| check_answers(&r, vec![one, many]);
        let out = check(sel("one", &["b"], " note "), sel("many", &["a", "c"], "")).unwrap();
        assert_eq!(out.answers, vec![sel("one", &["b"], "note"), sel("many", &["a", "c"], "")]);
        let bad = |one: Answer| check(one, sel("many", &["a"], "")).unwrap_err();
        assert!(bad(sel("one", &[], "")).contains("invalid selection"));
        assert!(bad(sel("one", &["a", "b"], "")).contains("invalid selection"));
        assert!(bad(sel("one", &["z"], "")).contains("invalid selection"));
        assert!(check(sel("one", &["a"], ""), sel("many", &["a", "a"], "")).unwrap_err().contains("invalid selection"));
        let r = example();
        let err = check_answers(&r, vec![sel("store", &["a"], ""), a("flow", Kind::Answer, "y"), a("logout", Kind::Answer, "y"), a("events", Kind::Answer, "y")]).unwrap_err();
        assert!(err.contains("no options"));
        // a typed answer still works on a question with options
        assert!(check(a("one", Kind::Answer, "neither"), sel("many", &["b"], "")).is_ok());
    }
}
