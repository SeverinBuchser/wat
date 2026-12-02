//! Seam A: the Glossary the CLI sends with a Round, read from the `GLOSSARY.md` of real git
//! repositories.

use wat_core::{Term, glossary};
use wat_testkit::TestRepo;

const GLOSSARY: &str = "# shop

A shop that sells things.

## Selling

**Order**:
What a customer buys in one checkout.
_Avoid_: Purchase, basket

**Cart**:
What a customer collects
before checking out.
";

fn term(term: &str, definition: &str) -> Term {
    Term { term: term.into(), definition: definition.into() }
}

#[test]
fn each_entry_gives_a_term_and_its_definition_without_the_avoid_line() {
    let repo = TestRepo::new("shop");
    std::fs::write(repo.path().join("GLOSSARY.md"), GLOSSARY).unwrap();

    let terms = glossary(repo.path());

    assert_eq!(
        terms,
        vec![
            term("Order", "What a customer buys in one checkout."),
            term("Cart", "What a customer collects before checking out.")
        ]
    );
}

#[test]
fn in_a_subfolder_the_glossary_comes_from_the_top_of_the_checkout() {
    let repo = TestRepo::new("shop");
    std::fs::write(repo.path().join("GLOSSARY.md"), GLOSSARY).unwrap();
    let sub = repo.path().join("src");
    std::fs::create_dir(&sub).unwrap();

    let terms = glossary(&sub);

    assert_eq!(terms.len(), 2, "{terms:?}");
}

#[test]
fn without_a_glossary_there_are_no_terms() {
    let repo = TestRepo::new("shop");

    let terms = glossary(repo.path());

    assert_eq!(terms, vec![]);
}

#[test]
fn a_bold_line_with_text_after_it_is_not_an_entry() {
    let repo = TestRepo::new("shop");
    std::fs::write(repo.path().join("GLOSSARY.md"), "**Note**: terms are capitalised.\n").unwrap();

    let terms = glossary(repo.path());

    assert_eq!(terms, vec![]);
}

#[test]
fn an_entry_without_a_definition_gives_no_term() {
    let repo = TestRepo::new("shop");
    std::fs::write(repo.path().join("GLOSSARY.md"), "**Empty**:\n\n## Next\n").unwrap();

    let terms = glossary(repo.path());

    assert_eq!(terms, vec![]);
}
