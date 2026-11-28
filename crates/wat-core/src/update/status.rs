//! Where the app's self-update stands, which its menu bar menu shows as one item.

use super::{Release, Version};

/// Where the app's self-update stands. The app moves it along; the menu shows [`Status::label`]
/// and clicking the item does what [`Status::action`] says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing looked up yet, or the lookup found nothing newer.
    #[default]
    Idle,
    /// Looking for a newer release.
    Checking,
    /// The running version is the newest one this install is offered.
    Current,
    /// This release is offered.
    Available(Release),
    /// This release is being downloaded and installed.
    Installing(Version),
    /// This version replaced the install; a restart runs it.
    Installed(Version),
    /// The last lookup or install failed, with the reason.
    Failed(String),
}

/// What clicking the update item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Look for a newer release.
    Check,
    /// Install this release.
    Install(Release),
    /// Relaunch into the installed version.
    Restart,
    /// Nothing while work is under way.
    Wait,
}

impl Status {
    /// The menu item's text.
    pub fn label(&self) -> String {
        match self {
            Status::Idle => "Check for Updates".to_owned(),
            Status::Checking => "Checking for Updates…".to_owned(),
            Status::Current => "wat is up to date".to_owned(),
            Status::Available(release) => format!("Install wat {}", release.version),
            Status::Installing(version) => format!("Installing wat {version}…"),
            Status::Installed(version) => format!("Restart to Run wat {version}"),
            Status::Failed(_) => "Update Failed: Try Again".to_owned(),
        }
    }

    /// What clicking the item does now.
    pub fn action(&self) -> Action {
        match self {
            Status::Idle | Status::Current | Status::Failed(_) => Action::Check,
            Status::Available(release) => Action::Install(release.clone()),
            Status::Installed(_) => Action::Restart,
            Status::Checking | Status::Installing(_) => Action::Wait,
        }
    }
    /// Whether a lookup may start now: not while one runs, nor while an update is installing or
    /// waits for its restart.
    pub fn can_check(&self) -> bool {
        !matches!(self, Status::Checking | Status::Installing(_) | Status::Installed(_))
    }

    /// The status after a lookup that started at `self` returned `found` (the release offered,
    /// or the error's message). A lookup the user didn't ask for (`quietly`, the daily check)
    /// that finds nothing or fails leaves the item as it was, so it never shows an error unasked.
    pub fn after_lookup(self, found: Result<Option<Release>, String>, quietly: bool) -> Status {
        match found {
            Ok(Some(release)) => Status::Available(release),
            Ok(None) | Err(_) if quietly => self,
            Ok(None) => Status::Current,
            Err(message) => Status::Failed(message),
        }
    }

    /// The status after installing `version` ended with `result` (the error's message on failure).
    pub fn after_install(version: Version, result: Result<(), String>) -> Status {
        match result {
            Ok(()) => Status::Installed(version),
            Err(message) => Status::Failed(message),
        }
    }
}
