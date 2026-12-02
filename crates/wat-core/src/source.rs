//! The default tab label of an agent's Round: where the agent runs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `repo · branch` of the git checkout at `dir`; the repo alone on a detached HEAD; the folder
/// name outside a checkout.
pub fn source(dir: &Path) -> String {
    let top = root(dir);
    let name = top.file_name().map_or_else(|| "wat".to_owned(), |n| n.to_string_lossy().into_owned());
    match git(dir, &["branch", "--show-current"]) {
        Some(branch) => format!("{name} · {branch}"),
        None => name,
    }
}

/// The top of the git checkout at `dir`, or `dir` itself outside a checkout.
pub(crate) fn root(dir: &Path) -> PathBuf {
    git(dir, &["rev-parse", "--show-toplevel"]).map_or_else(|| dir.to_owned(), PathBuf::from)
}

/// The trimmed stdout of `git args` run in `dir`; `None` when git fails or prints nothing.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()).filter(|s| !s.is_empty())
}
