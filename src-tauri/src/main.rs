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
        .manage(inbox.clone())
        .invoke_handler(tauri::generate_handler![current_round, submit])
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
fn current_round(inbox: State<Arc<Inbox>>) -> Option<Round> {
    inbox.0.lock().unwrap().as_ref().map(|p| p.round.clone())
}

#[tauri::command]
fn submit(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String, answers: Vec<Answer>) -> Result<(), String> {
    let mut slot = inbox.0.lock().unwrap();
    let pending = slot.as_ref().filter(|p| p.round.id == round_id).ok_or("this round is no longer waiting for answers")?;
    let out = check_answers(&pending.round, answers)?;
    let _ = slot.take().unwrap().reply.send(Ok(out));
    set_badge(&app, 0);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    Ok(())
}

pub fn show_round(app: &AppHandle, questions: usize) {
    set_badge(app, questions);
    let _ = app.emit("round", ());
    show_window(app);
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn set_badge(app: &AppHandle, questions: usize) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_title((questions > 0).then(|| questions.to_string()));
    }
}
