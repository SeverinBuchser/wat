//! The Glossary: the terms of the repo's `GLOSSARY.md`, which the App explains when the user
//! hovers them in a Round.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// One entry of the Glossary.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Term {
    /// The term as the Glossary writes it, capitalised, such as `Round`.
    pub term: String,
    /// What it means, on one line; never the entry's `_Avoid_` line.
    pub definition: String,
}

/// The terms of the `GLOSSARY.md` at the top of the git checkout at `dir` (at `dir` outside a
/// checkout), in the file's order. Empty when there is no such file or it can't be read, since
/// a Round without hovers is still a Round.
pub fn glossary(dir: &Path) -> Vec<Term> {
    std::fs::read_to_string(crate::source::root(dir).join("GLOSSARY.md"))
        .map_or_else(|_| Vec::new(), |text| parse(&text))
}

/// The entries of a Glossary's `text`: a `**Term**:` line, then its definition up to a blank
/// line or a heading, skipping the `_Avoid_:` line. An entry with no definition is left out.
fn parse(text: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let mut entry: Option<(String, Vec<&str>)> = None;
    let mut finish = |entry: &mut Option<(String, Vec<&str>)>| {
        if let Some((term, lines)) = entry.take().filter(|(_, lines)| !lines.is_empty()) {
            terms.push(Term { term, definition: lines.join(" ") });
        }
    };
    for line in text.lines().map(str::trim) {
        if let Some(term) = line.strip_prefix("**").and_then(|l| l.strip_suffix("**:")) {
            finish(&mut entry);
            entry = Some((term.trim().to_owned(), Vec::new())).filter(|(t, _)| !t.is_empty() && !t.contains("**"));
        } else if line.is_empty() || line.starts_with('#') {
            finish(&mut entry);
        } else if let Some((_, lines)) = &mut entry
            && !line.starts_with("_Avoid_")
        {
            lines.push(line);
        }
    }
    finish(&mut entry);
    terms
}
