#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod cli;
mod round;
mod server;

use round::{check_answers, Answer, Round};
use server::Inbox;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args)); // the same binary is the agent's command-line client
    }

    let inbox = Arc::new(Inbox::default());
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(inbox.clone())
        .invoke_handler(tauri::generate_handler![rounds, submit, close_round])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory); // menu bar only, no Dock icon

            let show = MenuItem::with_id(app, "show", "Show wat", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit wat", true, None::<&str>)?;
            TrayIconBuilder::with_id("main")
                .icon(tauri::include_image!("icons/tray.png"))
                .icon_as_template(true)
                .tooltip("wat")
                .menu(&Menu::with_items(app, &[&show, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        show_window(tray.app_handle());
                    }
                })
                .build(app)?;

            let handle = app.handle().clone();
            std::thread::spawn(move || server::serve(handle, inbox));
            Ok(())
        })
        .on_window_event(|window, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close(); // closing hides; the app keeps listening in the menu bar
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running wat");
}

#[tauri::command]
fn rounds(inbox: State<Arc<Inbox>>) -> Vec<Round> {
    inbox.0.lock().unwrap().iter().map(|p| p.round.clone()).collect()
}

#[tauri::command]
fn submit(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String, answers: Vec<Answer>) -> Result<(), String> {
    let mut list = inbox.0.lock().unwrap();
    let i = list.iter().position(|p| p.round.id == round_id).ok_or("this round is no longer waiting for answers")?;
    let out = check_answers(&list[i].round, answers)?;
    let _ = list.remove(i).reply.send(Ok(out));
    let empty = list.is_empty();
    drop(list); // set_badge locks the inbox too
    set_badge(&app);
    if let Some(w) = app.get_webview_window("main").filter(|_| empty) {
        let _ = w.hide();
    }
    Ok(())
}

/// The user closed a tab without answering: the agent's `wat` call prints `Abandoned: …`.
#[tauri::command]
fn close_round(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String) {
    let mut list = inbox.0.lock().unwrap();
    if let Some(i) = list.iter().position(|p| p.round.id == round_id) {
        let _ = list.remove(i).reply.send(Err("the user closed this Round without answering".into()));
    }
    drop(list);
    set_badge(&app);
}

pub fn show_round(app: &AppHandle, round: &Round) {
    set_badge(app);
    notify(app, round);
    let _ = app.emit("round", ());
    show_window(app);
}

/// A round showing up behind your editor is easy to miss, so ping unless wat already has focus.
fn notify(app: &AppHandle, round: &Round) {
    use tauri_plugin_notification::NotificationExt;
    if app.get_webview_window("main").and_then(|w| w.is_focused().ok()).unwrap_or(false) {
        return;
    }
    let n = round.questions.len();
    let title = round.source.as_deref().or(round.title.as_deref()).unwrap_or("wat");
    let body = format!("{n} question{} waiting", if n == 1 { "" } else { "s" });
    let _ = app.notification().builder().title(title).body(body).sound("Ping").show();
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The tray shows how many questions are open across all rounds.
fn set_badge(app: &AppHandle) {
    let questions: usize = app.state::<Arc<Inbox>>().0.lock().unwrap().iter().map(|p| p.round.questions.len()).sum();
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_title((questions > 0).then(|| questions.to_string()));
    }
}
