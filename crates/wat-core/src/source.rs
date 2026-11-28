//! The default tab label of an agent's Round: where the agent runs.

use std::path::Path;
use std::process::{Command, Stdio};

/// `repo · branch` of the git checkout at `dir`; the repo alone on a detached HEAD; the folder
/// name outside a checkout.
pub fn source(dir: &Path) -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|s| !s.is_empty())
    };
    let top = git(&["rev-parse", "--show-toplevel"]).map(std::path::PathBuf::from);
    let top = top.as_deref().unwrap_or(dir);
    let name = top.file_name().map_or_else(|| "wat".to_owned(), |n| n.to_string_lossy().into_owned());
    match git(&["branch", "--show-current"]) {
        Some(branch) => format!("{name} · {branch}"),
        None => name,
    }
}
