//! Fixtures for wat's tests, shared by seam A (the core), seam B (the CLI contract) and seam C
//! (the agents' endpoint, self-update). Nothing here knows about wat itself, so every seam can
//! use it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tempfile::TempDir;

/// A real, throwaway git repository on disk. Git runs with no global or system config, so tests
/// are hermetic.
pub struct TestRepo {
    _dir: TempDir,
    path: PathBuf,
}

impl TestRepo {
    /// A repository with one commit on `main`, in a directory named `name`.
    pub fn new(name: &str) -> Self {
        let dir = tempfile::Builder::new().prefix("watrepo").tempdir().expect("create repo dir");
        // Canonical, so it compares equal to what `git rev-parse --show-toplevel` reports
        // (macOS's /tmp is a symlink).
        let path = dir.path().canonicalize().expect("canonicalize repo dir").join(name);
        fs::create_dir(&path).expect("create the repo's own dir");
        let repo = TestRepo { _dir: dir, path };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.git(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "start",
        ]);
        repo
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Runs `git args` in the repository and returns its stdout, panicking when it fails.
    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.path)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }
}

/// A temporary directory for a throwaway install, config file or round file.
pub struct TestDirs {
    root: TempDir,
}

impl TestDirs {
    pub fn new() -> Self {
        let root = tempfile::Builder::new().prefix("wat").tempdir().expect("create temp dir");
        TestDirs { root }
    }

    pub fn path(&self) -> &Path {
        self.root.path()
    }

    /// The config file to pass as `WAT_CONFIG`, so wat never reads the user's own. Not created:
    /// wat uses its defaults when there is no such file.
    pub fn config(&self) -> PathBuf {
        self.root.path().join("config.toml")
    }
}

impl Default for TestDirs {
    fn default() -> Self {
        Self::new()
    }
}

/// Polls `check` until it returns `Some`, panicking with `what` after `timeout`.
pub fn wait_until<T>(timeout: Duration, what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A release a [`FakeReleases`] serves: its tag and its assets, with a `SHA256SUMS` listing them.
pub struct FakeRelease {
    tag: String,
    assets: Vec<(String, Vec<u8>)>,
    /// The hash `SHA256SUMS` lists for an asset instead of its own, by name.
    wrong_hashes: Vec<String>,
}

impl FakeRelease {
    pub fn new(tag: &str) -> Self {
        FakeRelease { tag: tag.to_owned(), assets: Vec::new(), wrong_hashes: Vec::new() }
    }

    /// Attaches the asset `name` holding `contents`.
    pub fn asset(mut self, name: &str, contents: Vec<u8>) -> Self {
        self.assets.push((name.to_owned(), contents));
        self
    }

    /// Lists a hash in `SHA256SUMS` for the asset `name` that isn't its own.
    pub fn wrong_hash_for(mut self, name: &str) -> Self {
        self.wrong_hashes.push(name.to_owned());
        self
    }
}

/// A fake GitHub REST API for one repository, serving its releases list and each release's
/// assets (`SHA256SUMS` included) from a local `mockito` server.
pub struct FakeReleases {
    server: mockito::ServerGuard,
    /// The releases list's mock, which counts the lookups.
    list: mockito::Mock,
}

impl FakeReleases {
    /// Serves `releases`, listed in the order given (GitHub lists the newest first).
    pub fn new(releases: Vec<FakeRelease>) -> Self {
        let mut server = mockito::Server::new();
        let url = server.url();
        let mut listed = Vec::new();
        for release in releases {
            let mut sums = String::new();
            let mut assets = Vec::new();
            for (name, contents) in &release.assets {
                let hash = if release.wrong_hashes.contains(name) { "f".repeat(64) } else { sha256_hex(contents) };
                sums.push_str(&format!("{hash}  {name}\n"));
                assets.push((name.clone(), contents.clone()));
            }
            assets.push(("SHA256SUMS".to_owned(), sums.into_bytes()));
            let mut listed_assets = Vec::new();
            for (name, contents) in assets {
                let path = format!("/download/{}/{name}", release.tag);
                server.mock("GET", path.as_str()).with_body(contents).create();
                listed_assets.push(serde_json::json!({ "name": name, "browser_download_url": format!("{url}{path}") }));
            }
            listed.push(serde_json::json!({ "tag_name": release.tag, "draft": false, "assets": listed_assets }));
        }
        let list = server
            .mock("GET", "/releases")
            .match_query(mockito::Matcher::Any)
            .with_body(serde_json::Value::Array(listed).to_string())
            // So `matched` says whether anything looked the releases up.
            .expect_at_least(1)
            .create();
        FakeReleases { server, list }
    }

    /// The fake repository's REST API base, to pass as `WAT_RELEASES_API`.
    pub fn api(&self) -> String {
        self.server.url()
    }

    /// Whether anything asked for the releases list.
    pub fn looked_up(&self) -> bool {
        self.list.matched()
    }
}

/// The SHA-256 of `bytes`, in lower-case hex, as `sha256sum` prints it.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A `.tar.gz` of the directory `root` holding `files` (paths relative to it, and contents),
/// as `tar` packs it.
pub fn tar_gz(root: &str, files: &[(&str, &str)]) -> Vec<u8> {
    pack(root, files, |dir, archive| {
        archiver(Command::new("tar").arg("-C").arg(dir).arg("-czf").arg(archive).arg(root));
    })
}

/// A `.zip` of the directory `root` holding `files` (paths relative to it, and contents), as
/// `zip` packs it.
pub fn zip(root: &str, files: &[(&str, &str)]) -> Vec<u8> {
    pack(root, files, |dir, archive| {
        archiver(Command::new("zip").arg("-qry").arg(archive).arg(root).current_dir(dir));
    })
}

/// Writes `files` under `root` in a scratch dir, then has `archive_to` pack `root` from it.
fn pack(root: &str, files: &[(&str, &str)], archive_to: impl FnOnce(&Path, &Path)) -> Vec<u8> {
    let dir = TestDirs::new();
    for (path, contents) in files {
        let path = dir.path().join(root).join(path);
        fs::create_dir_all(path.parent().expect("a file has a parent dir")).expect("create parent dirs");
        fs::write(path, contents).expect("write a file to pack");
    }
    // With an extension, so `zip` doesn't add `.zip` to it.
    let archive = dir.path().join("packed.archive");
    archive_to(dir.path(), &archive);
    fs::read(&archive).expect("read the packed archive")
}

/// Writes an executable file holding `contents` at `path`.
pub fn write_executable(path: &Path, contents: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, contents).expect("write the executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make it executable");
}

fn archiver(cmd: &mut Command) {
    let out = cmd.output().expect("run the archiver");
    assert!(out.status.success(), "{cmd:?} failed: {}", String::from_utf8_lossy(&out.stderr));
}
