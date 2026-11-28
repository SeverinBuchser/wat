//! Seam A: the default tab label of a Round, from where the agent runs, against real git
//! repositories.

use wat_core::source;
use wat_testkit::{TestDirs, TestRepo};

#[test]
fn inside_a_checkout_the_label_is_the_repo_and_branch() {
    let repo = TestRepo::new("shop");
    repo.git(&["switch", "--quiet", "-c", "auth"]);

    assert_eq!(source(repo.path()), "shop · auth");
}

#[test]
fn in_a_subfolder_the_label_still_names_the_repo() {
    let repo = TestRepo::new("shop");
    let sub = repo.path().join("src");
    std::fs::create_dir(&sub).unwrap();

    assert_eq!(source(&sub), "shop · main");
}

#[test]
fn on_a_detached_head_the_label_is_the_repo_alone() {
    let repo = TestRepo::new("shop");
    repo.git(&["checkout", "--quiet", "--detach"]);

    assert_eq!(source(repo.path()), "shop");
}

#[test]
fn outside_a_checkout_the_label_is_the_folder_name() {
    let dirs = TestDirs::new();
    let dir = dirs.path().join("notes");
    std::fs::create_dir(&dir).unwrap();

    assert_eq!(source(&dir), "notes");
}
