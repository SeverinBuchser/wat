//! Seam B: the CLI contract (what `wat` prints, its exit codes, and that it blocks until the user
//! acts), running the real binary against the core endpoint on a test port (`WAT_PORT`) with a
//! fake app standing in for the window.

use std::io::Write;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wat_core::server::{Notifier, Server};
use wat_core::{Answer, Inbox, Kind, Round, Term};
use wat_testkit::{TestDirs, TestRepo, wait_until};

const WAT: &str = env!("CARGO_BIN_EXE_wat");
const ROUND: &str = r#"{"questions":[{"id":"a","title":"Pick?","suggestion":"yes"}]}"#;

#[derive(Default)]
struct FakeApp {
    arrived: Mutex<Vec<Round>>,
}

impl Notifier for FakeApp {
    fn round_arrived(&self, round: &Round) {
        self.arrived.lock().unwrap().push(round.clone());
    }

    fn update_installed(&self, _version: &str) {}
}

struct Running {
    port: u16,
    inbox: Arc<Inbox>,
    app: Arc<FakeApp>,
}

fn start() -> Running {
    let server = Server::bind(0).unwrap();
    let port = server.port();
    let (inbox, app) = (Arc::new(Inbox::new()), Arc::new(FakeApp::default()));
    let (i, a) = (inbox.clone(), app.clone());
    std::thread::spawn(move || server.serve(i, a));
    Running { port, inbox, app }
}

impl Running {
    /// Closes every waiting Round and waits for `wat`, which asked one of them, to exit.
    fn end(&self, wat: Child) {
        for round in self.inbox.rounds() {
            self.inbox.close(&round.id);
        }
        wat.wait_with_output().unwrap();
    }

    /// The Round once it has reached the app.
    fn arrived(&self) -> Round {
        wait_until(Duration::from_secs(10), "the Round to arrive", || self.app.arrived.lock().unwrap().first().cloned())
    }
}

/// `wat` with `args`, isolated from the user's config and app, run in `dir`.
fn wat(port: u16, dir: &std::path::Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(WAT);
    cmd.args(args)
        .current_dir(dir)
        .env("WAT_PORT", port.to_string())
        .env("WAT_CONFIG", dir.join("config.toml"))
        // Tests may run in a Terminal of yap themselves; those that ask in yap set it again.
        .env_remove("YAP_TERMINAL")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

/// Writes `round` to a file in `dirs` and starts `wat` on it.
fn ask(running: &Running, dir: &std::path::Path, round: &str) -> Child {
    let file = dir.join("round.json");
    std::fs::write(&file, round).unwrap();
    wat(running.port, dir, &[file.to_str().unwrap()]).spawn().unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn approve(id: &str) -> Answer {
    Answer { id: id.into(), kind: Kind::Approved, text: String::new(), selected: vec![] }
}

#[test]
fn submitting_prints_the_answers_as_json_and_exits_0() {
    let running = start();
    let dirs = TestDirs::new();
    let child = ask(&running, dirs.path(), ROUND);
    let round = running.arrived();

    running.inbox.submit(&round.id, vec![approve("a")]).unwrap();

    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let answers: wat_core::Answers = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(answers.answers, vec![Answer { text: "yes".into(), ..approve("a") }]);
}

#[test]
fn wat_blocks_until_the_user_acts() {
    let running = start();
    let dirs = TestDirs::new();
    let mut child = ask(&running, dirs.path(), ROUND);
    let round = running.arrived();

    // A short wait is fine here: it proves `wat` does *not* return on its own.
    std::thread::sleep(Duration::from_millis(200));

    assert!(child.try_wait().unwrap().is_none(), "wat returned before the user acted");
    running.inbox.close(&round.id);
    child.wait().unwrap();
}

#[test]
fn closing_the_round_prints_abandoned_and_exits_0() {
    let running = start();
    let dirs = TestDirs::new();
    let child = ask(&running, dirs.path(), ROUND);
    let round = running.arrived();

    running.inbox.close(&round.id);

    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout(&out), "Abandoned: the user closed this Round without answering\n");
}

#[test]
fn an_invalid_round_exits_2_with_the_reason() {
    let running = start();
    let dirs = TestDirs::new();

    let out = ask(&running, dirs.path(), r#"{"questions":[]}"#).wait_with_output().unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("\"questions\" must be a non-empty array"), "{}", stderr(&out));
}

#[test]
fn a_missing_file_exits_2() {
    let running = start();
    let dirs = TestDirs::new();

    let out = wat(running.port, dirs.path(), &["nope.json"]).output().unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("can't read nope.json"), "{}", stderr(&out));
}

#[test]
fn a_round_can_come_from_stdin() {
    let running = start();
    let dirs = TestDirs::new();
    let mut child = wat(running.port, dirs.path(), &["-"]).stdin(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(ROUND.as_bytes()).unwrap();
    let round = running.arrived();

    running.inbox.close(&round.id);

    assert_eq!(child.wait().unwrap().code(), Some(0));
}

#[test]
fn the_round_is_labelled_with_the_agents_repo_and_branch() {
    let running = start();
    let repo = TestRepo::new("shop");
    let child = ask(&running, repo.path(), ROUND);

    let round = running.arrived();

    assert_eq!(round.source.as_deref(), Some("shop · main"));
    running.inbox.close(&round.id);
    child.wait_with_output().unwrap();
}

#[test]
fn the_round_carries_the_glossary_of_the_agents_repo() {
    let running = start();
    let repo = TestRepo::new("shop");
    std::fs::write(repo.path().join("GLOSSARY.md"), "**Order**:\nWhat a customer buys.\n").unwrap();
    let child = ask(&running, repo.path(), ROUND);

    let round = running.arrived();

    assert_eq!(round.glossary, vec![Term { term: "Order".into(), definition: "What a customer buys.".into() }]);
    running.inbox.close(&round.id);
    child.wait_with_output().unwrap();
}

#[test]
fn without_a_glossary_stderr_stays_empty() {
    let running = start();
    let repo = TestRepo::new("shop");
    let child = ask(&running, repo.path(), ROUND);

    let round = running.arrived();
    running.inbox.close(&round.id);
    let out = child.wait_with_output().unwrap();

    assert_eq!(stderr(&out), "");
}

#[test]
fn version_prints_the_crate_version() {
    let dirs = TestDirs::new();

    let out = wat(0, dirs.path(), &["--version"]).output().unwrap();

    assert_eq!(stdout(&out), format!("wat {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn agent_help_prints_the_skill_kept_in_the_repo() {
    let dirs = TestDirs::new();

    let out = wat(0, dirs.path(), &["agent-help"]).output().unwrap();

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout(&out), include_str!("../../../skills/wat/SKILL.md"));
}

#[test]
fn extra_arguments_print_the_usage_and_exit_2() {
    let dirs = TestDirs::new();

    let out = wat(0, dirs.path(), &["a.json", "b.json"]).output().unwrap();

    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("usage: wat"), "{}", stderr(&out));
}

#[test]
fn update_on_the_newest_release_says_it_is_up_to_date() {
    let dirs = TestDirs::new();
    let github = wat_testkit::FakeReleases::new(vec![wat_testkit::FakeRelease::new("v0.0.1")]);

    let out = wat(0, dirs.path(), &["update"]).env("WAT_RELEASES_API", github.api()).output().unwrap();

    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("wat {} is up to date\n", env!("CARGO_PKG_VERSION")));
    assert!(github.looked_up());
}

#[test]
fn update_without_github_exits_1_with_the_reason() {
    let dirs = TestDirs::new();

    let out = wat(0, dirs.path(), &["update"]).env("WAT_RELEASES_API", "http://127.0.0.1:9").output().unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).starts_with("wat: can't look for a newer release"), "{}", stderr(&out));
}

/// A fake `yap` for `wat` in a Terminal of yap: it writes its arguments to `args`, one per line,
/// then runs `then`, a shell command such as `exec sleep 30` (the Card stays open) or `exit 1`
/// (yap can't open it).
fn fake_yap(dir: &std::path::Path, then: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let yap = dir.join("yap");
    let args = dir.join("args");
    std::fs::write(&yap, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{then}\n", args.display())).unwrap();
    std::fs::set_permissions(&yap, std::fs::Permissions::from_mode(0o755)).unwrap();
    yap
}

/// Starts `wat` on `round` as an agent in a Terminal of yap does, with `yap` as yap.
fn ask_in_yap(running: &Running, dir: &std::path::Path, round: &str, yap: &std::path::Path) -> Child {
    let file = dir.join("round.json");
    std::fs::write(&file, round).unwrap();
    wat(running.port, dir, &[file.to_str().unwrap()]).env("YAP_TERMINAL", "1").env("WAT_YAP", yap).spawn().unwrap()
}

/// The arguments the fake yap was run with, once it has been.
fn yap_args(dir: &std::path::Path) -> Vec<String> {
    wait_until(Duration::from_secs(10), "wat to run yap", || {
        let args = std::fs::read_to_string(dir.join("args")).ok()?;
        Some(args.lines().map(str::to_owned).collect())
    })
}

#[test]
fn in_a_terminal_of_yap_the_round_opens_as_a_card_on_its_own_id() {
    let running = start();
    let dirs = TestDirs::new();
    let yap = fake_yap(dirs.path(), "exec sleep 30");

    let child = ask_in_yap(&running, dirs.path(), ROUND, &yap);

    let args = yap_args(dirs.path());
    let round = running.inbox.rounds().pop().expect("the Round waits in the App");
    assert!(round.card);
    let input = format!(r#"{{"round":"{}"}}"#, round.id);
    assert_eq!(args[..6], ["plugin", "open", "wat", "--input", input.as_str(), "--wait"]);
    running.end(child);
}

#[test]
fn in_a_terminal_of_yap_the_app_leaves_its_window_closed() {
    let running = start();
    let dirs = TestDirs::new();
    let yap = fake_yap(dirs.path(), "exec sleep 30");

    let child = ask_in_yap(&running, dirs.path(), ROUND, &yap);

    yap_args(dirs.path());
    assert!(running.app.arrived.lock().unwrap().is_empty(), "the App showed the Card's Round");
    running.end(child);
}

#[test]
fn in_a_terminal_of_yap_the_answers_still_come_from_the_app() {
    let running = start();
    let dirs = TestDirs::new();
    let yap = fake_yap(dirs.path(), "exec sleep 30");
    let child = ask_in_yap(&running, dirs.path(), ROUND, &yap);
    yap_args(dirs.path());
    let round = running.inbox.rounds().pop().unwrap();

    running.inbox.submit(&round.id, vec![approve("a")]).unwrap();

    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let answers: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(answers["round"], round.id.as_str());
}

#[test]
fn when_yap_cant_open_the_card_the_app_shows_the_round() {
    let running = start();
    let dirs = TestDirs::new();
    let yap = fake_yap(dirs.path(), "exit 1");

    let child = ask_in_yap(&running, dirs.path(), ROUND, &yap);

    assert!(running.arrived().card);
    running.end(child);
}

#[test]
fn outside_yap_an_agents_file_cant_make_its_round_a_card() {
    let running = start();
    let dirs = TestDirs::new();

    let child = ask(&running, dirs.path(), r#"{"card":true,"questions":[{"id":"a","title":"Pick?"}]}"#);

    assert!(!running.arrived().card);
    running.end(child);
}

/// A fake `yap` for `wat install-yap-plugin`: `yap plugin list` prints `listed`, and
/// `yap plugin install <dir> …` copies `<dir>` to `installed` and writes its arguments to `args`.
fn fake_yap_plugins(dir: &std::path::Path, listed: &str) -> std::path::PathBuf {
    let then = format!(
        "case \"$2\" in list) printf '%s\\n' '{listed}' ;; install) cp -R \"$3\" '{}' ;; esac",
        dir.join("installed").display()
    );
    fake_yap(dir, &then)
}

fn install_yap_plugin(dir: &std::path::Path, yap: &std::path::Path, args: &[&str]) -> Output {
    let mut all = vec!["install-yap-plugin"];
    all.extend(args);
    wat(0, dir, &all).env("WAT_YAP", yap).output().unwrap()
}

#[test]
fn install_yap_plugin_hands_yap_the_plugin_with_this_wat_as_its_backend() {
    let dirs = TestDirs::new();
    let yap = fake_yap_plugins(dirs.path(), "");

    let out = install_yap_plugin(dirs.path(), &yap, &[]);

    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(yap_args(dirs.path())[..2], ["plugin", "install"]);
    let manifest = std::fs::read_to_string(dirs.path().join("installed/plugin.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let wat = std::fs::canonicalize(WAT).unwrap();
    assert_eq!(manifest["backend"], serde_json::json!([wat.to_str().unwrap(), "yap-backend"]));
    assert!(std::fs::read_to_string(dirs.path().join("installed/plugin.js")).unwrap().contains("yap.register"));
}

#[test]
fn reinstalling_after_an_update_skips_a_yap_without_the_plugin() {
    let dirs = TestDirs::new();
    let yap = fake_yap_plugins(dirs.path(), "docker  (built in)");

    let out = install_yap_plugin(dirs.path(), &yap, &["--if-installed"]);

    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(yap_args(dirs.path()), ["plugin", "list"]);
    assert!(!dirs.path().join("installed").exists(), "the Plugin was installed");
}

#[test]
fn reinstalling_after_an_update_replaces_an_installed_plugin_without_asking() {
    let dirs = TestDirs::new();
    let yap = fake_yap_plugins(dirs.path(), "wat  (Backend: /old/wat yap-backend)");

    let out = install_yap_plugin(dirs.path(), &yap, &["--if-installed"]);

    assert!(out.status.success(), "{}", stderr(&out));
    let args = yap_args(dirs.path());
    assert_eq!(args[..2], ["plugin", "install"]);
    assert_eq!(args.last().map(String::as_str), Some("--yes"));
    assert!(dirs.path().join("installed/plugin.json").exists());
}

#[test]
fn the_backend_of_a_card_whose_round_is_gone_exits_0() {
    let running = start();
    let dirs = TestDirs::new();
    let mut backend = wat(running.port, dirs.path(), &["yap-backend"]).stdin(Stdio::piped()).spawn().unwrap();

    writeln!(backend.stdin.as_mut().unwrap(), r#"{{"from":"input","message":{{"round":"gone"}}}}"#).unwrap();

    let out = backend.wait_with_output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
}

#[test]
fn the_backend_of_a_card_that_names_no_round_exits_1_with_the_reason() {
    let running = start();
    let dirs = TestDirs::new();
    let mut backend = wat(running.port, dirs.path(), &["yap-backend"]).stdin(Stdio::piped()).spawn().unwrap();

    writeln!(backend.stdin.as_mut().unwrap(), r#"{{"from":"input","message":null}}"#).unwrap();

    let out = backend.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("names no Round"), "{}", stderr(&out));
}
