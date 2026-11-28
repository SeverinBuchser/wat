//! Seam A: the menu bar's update item, which shows where self-update stands and what a click does.

use wat_core::update::{Action, Release, Status};

fn release(tag: &str) -> Release {
    Release { tag: tag.into(), version: tag.parse().unwrap(), assets: Vec::new() }
}

#[test]
fn before_any_lookup_the_item_checks_for_updates() {
    let status = Status::default();

    assert_eq!(status.label(), "Check for Updates");
    assert_eq!(status.action(), Action::Check);
}

#[test]
fn an_offered_release_is_named_and_installed_on_click() {
    let status = Status::Available(release("v0.2.0"));

    assert_eq!(status.label(), "Install wat 0.2.0");
    assert_eq!(status.action(), Action::Install(release("v0.2.0")));
}

#[test]
fn clicking_does_nothing_while_a_lookup_or_install_runs() {
    assert_eq!(Status::Checking.action(), Action::Wait);
    assert_eq!(Status::Installing("0.2.0".parse().unwrap()).action(), Action::Wait);
}

#[test]
fn an_installed_update_offers_the_restart() {
    let status = Status::Installed("0.2.0".parse().unwrap());

    assert_eq!(status.label(), "Restart to Run wat 0.2.0");
    assert_eq!(status.action(), Action::Restart);
}

#[test]
fn a_failure_lets_the_user_try_again() {
    let status = Status::Failed("offline".into());

    assert_eq!(status.action(), Action::Check);
}

#[test]
fn a_lookup_may_start_unless_one_runs_or_an_update_is_installing_or_installed() {
    assert!(Status::Idle.can_check());
    assert!(Status::Failed("offline".into()).can_check());
    assert!(Status::Available(release("v0.2.0")).can_check());
    assert!(!Status::Checking.can_check());
    assert!(!Status::Installing("0.2.0".parse().unwrap()).can_check());
    assert!(!Status::Installed("0.2.0".parse().unwrap()).can_check());
}

#[test]
fn a_lookup_finding_a_newer_release_offers_it() {
    let status = Status::Idle.after_lookup(Ok(Some(release("v0.2.0"))), true);

    assert_eq!(status, Status::Available(release("v0.2.0")));
}

#[test]
fn a_lookup_the_user_asked_for_says_when_wat_is_current_or_the_lookup_failed() {
    assert_eq!(Status::Idle.after_lookup(Ok(None), false), Status::Current);
    assert_eq!(Status::Idle.after_lookup(Err("offline".into()), false), Status::Failed("offline".into()));
}

#[test]
fn the_daily_lookup_leaves_the_item_as_it_was_when_it_finds_nothing_or_fails() {
    let before = Status::Available(release("v0.2.0"));

    assert_eq!(before.clone().after_lookup(Ok(None), true), before);
    assert_eq!(Status::Idle.after_lookup(Err("offline".into()), true), Status::Idle);
}

#[test]
fn an_install_ends_installed_or_failed() {
    let version: wat_core::update::Version = "0.2.0".parse().unwrap();

    assert_eq!(Status::after_install(version.clone(), Ok(())), Status::Installed(version.clone()));
    assert_eq!(Status::after_install(version, Err("disk full".into())), Status::Failed("disk full".into()));
}
