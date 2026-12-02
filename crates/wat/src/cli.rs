//! The agent's command line: `wat <round.json | ->` sends a Round to the app, launching it if
//! needed, and prints the Answers; `wat update`, `wat agent-help` and `wat --version` serve the
//! human.

use std::io::Read;
use std::net::TcpStream;
use std::process::{Command, Stdio};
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

const USAGE: &str =
    "usage: wat <round.json | ->   send a Round of Questions to the wat app and print the Answers as JSON
       wat agent-help           print the guide for agents (an agent skill)
       wat update               install the newest release of wat in place of this one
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
        [path] => ask(path),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// Sends the Round in the file at `path` (stdin for `-`) and prints how it ended.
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
    let port = crate::port();
    let mut stream = match connect(port) {
        Ok(stream) => stream,
        Err(e) => return fail(1, &e),
    };
    match client::send_round(&mut stream, port, &body) {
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
    let updater = Updater::new(Releases::from_env(), exe);
    let running = updater.running().clone();
    let Some(release) = updater.newer().context("can't look for a newer release")? else {
        println!("wat {running} is up to date");
        return Ok(());
    };
    println!("installing wat {}", release.version);
    updater.install(&release).with_context(|| format!("can't install wat {}", release.version))?;
    println!("updated wat {running} to {}", release.version);
    if client::notify_updated(crate::port(), &release.version.to_string()).is_ok() {
        println!("the running wat app now offers a restart in its menu");
    }
    Ok(())
}

fn fail(code: i32, message: &str) -> i32 {
    eprintln!("wat: {message}");
    code
}
