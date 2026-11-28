// Local HTTP endpoint for agents: POST /round holds the request open until the user submits.
use crate::round::{parse_round, Answers, Round};
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use tauri::AppHandle;
use tiny_http::{Method, Request, Response, Server};

pub const PORT: u16 = 4777;

pub struct Pending {
    pub round: Round,
    pub reply: mpsc::Sender<Result<Answers, String>>,
}

/// Every round waiting for answers, oldest first. Each one is a tab in the window.
#[derive(Default)]
pub struct Inbox(pub Mutex<Vec<Pending>>);

pub fn serve(app: AppHandle, inbox: Arc<Inbox>) {
    let server = match Server::http(("127.0.0.1", PORT)) {
        Ok(s) => s,
        Err(e) => return eprintln!("wat: cannot listen on 127.0.0.1:{PORT}: {e}"),
    };
    for req in server.incoming_requests() {
        let (app, inbox) = (app.clone(), inbox.clone());
        std::thread::spawn(move || handle(req, &app, &inbox));
    }
}

fn handle(mut req: Request, app: &AppHandle, inbox: &Inbox) {
    let header = |name: &str| req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.to_string()).unwrap_or_default();
    let (host, content_type) = (header("Host"), header("Content-Type"));
    // Host check blocks DNS rebinding; requiring JSON forces a CORS preflight, so web pages can't post rounds.
    let (status, body) = if host != format!("127.0.0.1:{PORT}") && host != format!("localhost:{PORT}") {
        (403, "forbidden".to_string())
    } else if *req.method() != Method::Post || req.url() != "/round" {
        (404, "not found".to_string())
    } else if !content_type.starts_with("application/json") {
        (415, "expected application/json".to_string())
    } else {
        receive(&mut req, app, inbox)
    };
    let _ = req.respond(Response::from_string(body).with_status_code(status));
}

fn receive(req: &mut Request, app: &AppHandle, inbox: &Inbox) -> (u16, String) {
    let mut raw = String::new();
    if req.as_reader().take(1_000_000).read_to_string(&mut raw).is_err() {
        return (400, "body must be UTF-8".into());
    }
    let mut round = match parse_round(&raw) {
        Ok(r) => r,
        Err(e) => return (400, e),
    };
    // The time keeps ids (and the UI's saved drafts) unique across restarts; the counter, within one millisecond.
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    round.id = format!("{ms:x}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let (reply, answers) = mpsc::channel();
    inbox.0.lock().unwrap().push(Pending { round: round.clone(), reply });
    crate::show_round(app, &round);
    // shortcut: if the agent disconnects, its tab stays until the user answers or closes it; fine for one user.
    match answers.recv() {
        Ok(Ok(a)) => (200, serde_json::to_string_pretty(&a).unwrap()),
        Ok(Err(e)) => (409, e),
        Err(_) => (500, "wat app stopped".into()),
    }
}
