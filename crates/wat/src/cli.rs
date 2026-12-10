//! The agent's command line: `wat <round.json | ->` sends a Round to the app, launching it if
//! needed, and prints the Answers, showing the Round as a Card in a Terminal of yap;
//! `wat update`, `wat install-yap-plugin`, `wat agent-help` and `wat --version` serve the human,
//! and `wat yap-backend` is the Backend yap runs beside each Card.

use std::io::Read;
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Context;
use wat_core::client::{self, ClientError, Outcome};
use wat_core::update::{Releases, Updater};

/// The agent skill `agent-help` prints, kept in the repo for agents that install skills.
const AGENT_HELP: &str = include_str!("../../../skills/wat/SKILL.md");

/// How long the CLI waits for an app it launched to start listening.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(15);

/// How often the CLI tries to reach an app it launched.
const LAUNCH_POLL: Duration = Duration::from_millis(250);

/// How often the CLI, waiting on a Card's Round, looks at the App and at yap: often enough that
/// the Card opens at once.
const CARD_POLL: Duration = Duration::from_millis(50);

/// How long the CLI waits for a Card's Round to reach the App before it opens the Card: far longer
/// than it takes, unless the App is older than Cards and doesn't know the commands it asks.
const ARRIVAL_TIMEOUT: Duration = Duration::from_secs(5);

/// What yap shows while the agent waits on the Card.
const WAITING: &str = "Answer the Round in wat's Card";

const USAGE: &str =
    "usage: wat <round.json | ->   send a Round of Questions to the wat app and print the Answers as JSON
       wat agent-help           print the guide for agents (an agent skill)
       wat update               install the newest release of wat in place of this one
       wat install-yap-plugin [--yes | --if-installed]
                                install wat's Plugin for yap, so agents in yap ask there;
                                --if-installed only updates one yap has, without asking
       wat --version            print the version";

/// Runs the CLI with `args` (without the program name) and returns the exit code.
pub(crate) fn run(args: &[String]) -> i32 {
    match args {
        [flag] if flag == "-h" || flag == "--help" => {
            println!("{USAGE}");
            0
        }
        [flag] if flag == "-V" || flag == "--version" => {
            println!("wat {}", env!("CARGO_PKG_VERSION"));
            0
        }
        [command] if command == "agent-help" => {
            print!("{AGENT_HELP}");
            0
        }
        [command] if command == "update" => match update() {
            Ok(()) => 0,
            Err(e) => fail(1, &format!("{e:#}")),
        },
        [command] if command == "yap-backend" => {
            let input = std::io::BufReader::new(std::io::stdin());
            match wat_core::run_backend(crate::port(), input, std::io::stdout()) {
                Ok(()) => 0,
                Err(e) => fail(1, &e.to_string()),
            }
        }
        [command, flags @ ..]
            if command == "install-yap-plugin"
                && flags.len() <= 1
                && flags.iter().all(|f| f == "--yes" || f == "--if-installed") =>
        {
            match install_yap_plugin(flags.first().map(String::as_str)) {
                Ok(()) => 0,
                Err(e) => fail(1, &format!("{e:#}")),
            }
        }
        [path] => ask(path),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// Sends the Round in the file at `path` (stdin for `-`) and prints how it ended. In a Terminal of
/// yap, a Card shows the Round there (ADR 0006).
fn ask(path: &str) -> i32 {
    let raw = if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map(|_| s)
    } else {
        std::fs::read_to_string(path)
    };
    let raw = match raw {
        Ok(raw) => raw,
        Err(e) => return fail(2, &format!("can't read {path}: {e}")),
    };
    let here = std::env::current_dir().unwrap_or_default();
    let body = client::with_source(&raw, &wat_core::source(&here));
    let body = client::with_glossary(&body, &wat_core::glossary(&here));
    let card = std::env::var_os("YAP_TERMINAL").is_some_and(|t| !t.is_empty()).then(client::card_id);
    let body = client::with_card(&body, card.as_deref());
    let port = crate::port();
    let mut stream = match connect(port) {
        Ok(stream) => stream,
        Err(e) => return fail(1, &e),
    };
    let Some(id) = card else { return ended(client::send_round(&mut stream, port, &body)) };
    let (tx, outcome) = mpsc::channel();
    std::thread::spawn(move || tx.send(client::send_round(&mut stream, port, &body)));
    ended(in_yap(port, &id, &outcome))
}

/// Shows the Card's Round `id` in yap while the App holds it, and returns how it ended, which the
/// App says on `outcome`. When yap can't open the Card, or quits, the App shows the Round instead.
fn in_yap(port: u16, id: &str, outcome: &mpsc::Receiver<Result<Outcome, ClientError>>) -> Result<Outcome, ClientError> {
    // Opened only once the Round waits in the App, since a Card whose Round isn't there closes.
    let deadline = Instant::now() + ARRIVAL_TIMEOUT;
    loop {
        match outcome.recv_timeout(CARD_POLL) {
            Ok(ended) => return ended,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(ClientError::AppQuit),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if waiting(port, id) {
            break;
        }
        // An App older than Cards shows the Round itself.
        if Instant::now() > deadline {
            return outcome.recv().unwrap_or(Err(ClientError::AppQuit));
        }
    }
    let mut yap = match open_card(id) {
        Ok(yap) => Some(yap),
        Err(e) => {
            eprintln!("wat: can't open the Round in yap, so the wat app shows it: {e}");
            show(port, id);
            None
        }
    };
    loop {
        match outcome.recv_timeout(CARD_POLL) {
            Ok(ended) => {
                if let Some(mut yap) = yap {
                    // It ends by itself as the Card closes; this only makes sure.
                    let _ = yap.kill();
                    let _ = yap.wait();
                }
                return ended;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(ClientError::AppQuit),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let Some(status) = yap.as_mut().and_then(|y| y.try_wait().ok().flatten()) else { continue };
        yap = None;
        // A Card that closed ends its Round in the App, which `outcome` says. Failing means yap
        // couldn't open it, or quit.
        if !status.success() {
            show(port, id);
        }
    }
}

/// Whether the Round `id` waits in the App.
fn waiting(port: u16, id: &str) -> bool {
    client::call(port, "rounds", &serde_json::json!({}))
        .is_ok_and(|rounds| rounds.as_array().is_some_and(|r| r.iter().any(|r| r["id"] == id)))
}

/// Runs `yap plugin open wat`, which opens the Card and shows the agent as blocked in yap until
/// it closes. It runs in a process group of its own, so Ctrl+C on the agent leaves the Card open,
/// as the window keeps a Round whose agent went away.
fn open_card(id: &str) -> std::io::Result<Child> {
    use std::os::unix::process::CommandExt;
    let input = serde_json::json!({ "round": id }).to_string();
    yap()
        .args(["plugin", "open", "wat", "--input", &input, "--wait", "--message", WAITING])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
}

/// The `yap` command: `WAT_YAP` (for tests), else `yap`, looked up also where yap's install script
/// and Homebrew put it, since the App started from the Dock or a launcher gets a short `PATH`.
fn yap() -> Command {
    if let Some(yap) = std::env::var_os("WAT_YAP") {
        return Command::new(yap);
    }
    let mut paths: Vec<_> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    paths.extend(dirs::home_dir().map(|home| home.join(".local/bin")));
    paths.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from));
    let mut yap = Command::new("yap");
    if let Ok(path) = std::env::join_paths(paths) {
        yap.env("PATH", path);
    }
    yap
}

/// Asks the App to show the Round `id` in its window after all.
fn show(port: u16, id: &str) {
    // The Round may have just ended; then there is nothing left to show.
    if let Err(e) = client::show(port, id) {
        eprintln!("wat: can't show the Round in the wat app: {e}");
    }
}

/// Prints how the Round ended, and returns the exit code.
fn ended(outcome: Result<Outcome, ClientError>) -> i32 {
    match outcome {
        Ok(Outcome::Answered(answers)) => {
            println!("{answers}");
            0
        }
        // Like akshually: exit 0, and the first line says how it ended.
        Ok(Outcome::Abandoned(reason)) => {
            println!("Abandoned: {reason}");
            0
        }
        Err(e @ ClientError::Invalid(_)) => fail(2, &e.to_string()),
        Err(e) => fail(1, &e.to_string()),
    }
}

/// Connects to the running app, or launches it and waits for it to listen.
fn connect(port: u16) -> Result<TcpStream, String> {
    let addr = ("127.0.0.1", port);
    if let Ok(stream) = TcpStream::connect(addr) {
        return Ok(stream);
    }
    launch().map_err(|e| format!("can't start the wat app: {e}"))?;
    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    while Instant::now() < deadline {
        std::thread::sleep(LAUNCH_POLL);
        if let Ok(stream) = TcpStream::connect(addr) {
            return Ok(stream);
        }
    }
    Err(format!("the wat app didn't start listening on port {port}"))
}

/// Starts the app this binary belongs to: its macOS bundle through `open`, else the binary itself
/// with no arguments.
fn launch() -> std::io::Result<()> {
    // Resolves a symlink such as `~/.local/bin/wat`.
    let exe = std::fs::canonicalize(std::env::current_exe()?)?;
    match exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
        Some(bundle) if cfg!(target_os = "macos") => Command::new("open").arg(bundle).status().map(drop),
        _ => Command::new(exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop),
    }
}

/// `wat update`: installs the release this install is offered, and tells a running app, whose
/// menu then offers the restart.
fn update() -> anyhow::Result<()> {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).context("can't find the running wat")?;
    let updater = Updater::new(Releases::from_env(), exe.clone());
    let running = updater.running().clone();
    let Some(release) = updater.newer().context("can't look for a newer release")? else {
        println!("wat {running} is up to date");
        return Ok(());
    };
    println!("installing wat {}", release.version);
    updater.install(&release).with_context(|| format!("can't install wat {}", release.version))?;
    println!("updated wat {running} to {}", release.version);
    refresh_yap_plugin(&exe);
    if client::notify_updated(crate::port(), &release.version.to_string()).is_ok() {
        println!("the running wat app now offers a restart in its menu");
    }
    Ok(())
}

/// `wat install-yap-plugin`: writes wat's Plugin for yap, with this `wat` as its Backend, and
/// hands it to `yap plugin install`, which asks first, since the Plugin runs a program.
/// `--yes` installs without asking; `--if-installed` replaces only an installed Plugin, without
/// asking, as after an update.
fn install_yap_plugin(flag: Option<&str>) -> anyhow::Result<()> {
    if flag == Some("--if-installed") {
        let listed = yap().args(["plugin", "list"]).output().context("can't run yap")?;
        if !wat_core::yap_lists_plugin(&String::from_utf8_lossy(&listed.stdout)) {
            return Ok(());
        }
    }
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).context("can't find the running wat")?;
    let dir = tempfile::tempdir().context("can't make a folder for the Plugin")?;
    wat_core::write_plugin(dir.path(), crate::PAGE, &exe).context("can't write the Plugin")?;
    let mut install = yap();
    install.args(["plugin", "install"]).arg(dir.path());
    if flag.is_some() {
        install.arg("--yes");
    }
    let status = install.status().context("can't run yap")?;
    anyhow::ensure!(status.success(), "yap didn't install the Plugin");
    Ok(())
}

/// Reinstalls wat's Plugin for yap from the `wat` at `exe`, which an update just replaced, if
/// yap has it, so the Card's page and its Backend come from the same `wat`.
pub(crate) fn refresh_yap_plugin(exe: &std::path::Path) {
    let refreshed = Command::new(exe).args(["install-yap-plugin", "--if-installed"]).stdin(Stdio::null()).status();
    // An old Card is still better than a failed update; the user can reinstall it.
    if !refreshed.is_ok_and(|s| s.success()) {
        eprintln!("wat: can't update wat's Plugin for yap; run `wat install-yap-plugin` to update it");
    }
}

fn fail(code: i32, message: &str) -> i32 {
    eprintln!("wat: {message}");
    code
}
