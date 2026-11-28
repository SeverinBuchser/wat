// `wat <round.json | ->`: send a round to the app (launching it if needed), print the answers.
use crate::server::PORT;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

pub fn run(args: &[String]) -> i32 {
    let [path] = args else { return usage() };
    if path == "-h" || path == "--help" {
        return usage();
    }
    let body = if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map(|_| s)
    } else {
        std::fs::read_to_string(path)
    };
    let body = match body {
        Ok(b) => b,
        Err(e) => return fail(2, &format!("cannot read {path}: {e}")),
    };
    let body = match serde_json::from_str(&body) {
        Ok(serde_json::Value::Object(mut round)) => {
            round.entry("source").or_insert_with(|| source().into());
            serde_json::Value::Object(round).to_string()
        }
        _ => body, // the app reports what's wrong with it
    };
    let mut stream = match connect() {
        Ok(s) => s,
        Err(e) => return fail(1, &e),
    };
    let request = format!(
        "POST /round HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut response = String::new();
    if let Err(e) = stream.write_all(request.as_bytes()).and_then(|_| stream.read_to_string(&mut response)) {
        return fail(1, &format!("lost connection to the app: {e}"));
    }
    let (head, answer) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    match head.split(' ').nth(1) {
        Some("200") => {
            println!("{answer}");
            0
        }
        Some("400") => fail(2, &format!("invalid questions: {answer}")),
        // The user closed the tab. Like akshually: exit 0, the first line says how it ended.
        Some("409") => {
            println!("Abandoned: {answer}");
            0
        }
        None => fail(1, "the wat app quit before the round was submitted"),
        _ => fail(1, answer),
    }
}

/// "repo · branch" of the current git checkout, or the folder name outside one.
fn source() -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).stderr(Stdio::null()).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    let dir = git(&["rev-parse", "--show-toplevel"]).map(std::path::PathBuf::from).or_else(|| std::env::current_dir().ok());
    let name = dir.and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "wat".into());
    match git(&["branch", "--show-current"]) {
        Some(branch) => format!("{name} · {branch}"),
        None => name,
    }
}

/// Connect to the running app, or launch it and wait up to 15 s for it to listen.
fn connect() -> Result<TcpStream, String> {
    let addr = ("127.0.0.1", PORT);
    if let Ok(s) = TcpStream::connect(addr) {
        return Ok(s);
    }
    launch().map_err(|e| format!("cannot start the wat app: {e}"))?;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(s) = TcpStream::connect(addr) {
            return Ok(s);
        }
    }
    Err(format!("the wat app did not start listening on port {PORT}"))
}

fn launch() -> std::io::Result<()> {
    let exe = std::fs::canonicalize(std::env::current_exe()?)?; // resolve a symlink such as ~/.local/bin/wat
    match exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
        Some(bundle) if cfg!(target_os = "macos") => Command::new("open").arg(bundle).status().map(drop),
        _ => Command::new(exe).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop),
    }
}

fn usage() -> i32 {
    eprintln!("usage: wat <round.json | ->\nSends a round of questions to the wat app and prints the answers as JSON.");
    2
}

fn fail(code: i32, msg: &str) -> i32 {
    eprintln!("wat: {msg}");
    code
}
