//! The menu bar app: a thin Tauri shell around the core (ADR 0001). It shows the Inbox's Rounds
//! in one window, sends the user's Answers back to the Inbox, and offers self-update in its menu.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent, Wry};
use wat_core::server::{Notifier, Server};
use wat_core::update::{Action, Releases, Status, Updater};
use wat_core::{Answer, Inbox, MenuBarIcon, Round, Settings};

/// How often the app looks for a newer release while it runs (ADR 0004).
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How long the app tries to bind its port: after a restart, the old process may still hold it
/// for a moment while it exits.
const BIND_TIMEOUT: Duration = Duration::from_secs(5);

/// How often the app tries the port again within [`BIND_TIMEOUT`].
const BIND_RETRY: Duration = Duration::from_millis(100);

/// Starts the app and runs it until the user quits.
pub(crate) fn run() {
    let inbox = Arc::new(Inbox::new());
    // Resolved now: on Linux `/proc/self/exe` names a replaced binary "(deleted)".
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(inbox.clone())
        .invoke_handler(tauri::generate_handler![rounds, submit, close_round])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory); // menu bar only, no Dock icon

            let settings = Settings::load(&Settings::file_from_env()).unwrap_or_else(|e| {
                // Best-effort: a broken config must not keep the user from answering Rounds.
                eprintln!("wat: {e}; using the default settings");
                Settings::default()
            });

            let show = MenuItem::with_id(app, "show", "Show wat", true, None::<&str>)?;
            let update_item = MenuItem::with_id(app, "update", Status::default().label(), exe.is_some(), None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit wat", true, None::<&str>)?;
            let update = Arc::new(SelfUpdate {
                status: Mutex::new(Status::default()),
                updater: exe.map(|exe| Updater::new(Releases::from_env(), exe)),
                item: update_item.clone(),
            });
            app.manage(update.clone());
            TrayIconBuilder::with_id("main")
                .icon(tray_icon(settings.menu_bar_icon))
                .icon_as_template(true)
                .tooltip("wat")
                .menu(&Menu::with_items(app, &[&show, &update_item, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show_window(app),
                    "update" => clicked_update(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left, button_state: MouseButtonState::Up, ..
                    } = e
                    {
                        show_window(tray.app_handle());
                    }
                })
                .build(app)?;

            let server = bind()?;
            let notifier = Arc::new(AppNotifier { app: app.handle().clone() });
            std::thread::spawn(move || server.serve(inbox, notifier));

            if settings.check_for_updates {
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    loop {
                        check(&app, true);
                        std::thread::sleep(UPDATE_CHECK_INTERVAL);
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close(); // closing hides; the app keeps listening in the menu bar
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("wat: can't run the app: {e}");
            std::process::exit(1);
        });
}

/// The menu bar icon: on macOS a template the menu bar tints, so `_shade` doesn't matter.
#[cfg(target_os = "macos")]
fn tray_icon(_shade: MenuBarIcon) -> tauri::image::Image<'static> {
    tauri::include_image!("icons/tray.png")
}

/// The menu bar icon in the `shade` the user picked: the panel never tints it, and nothing tells
/// wat the panel's colour. It's drawn at real pixels, since GNOME's AppIndicator extension draws a
/// wide icon at its own size (`assets/make_tray.py`).
#[cfg(not(target_os = "macos"))]
fn tray_icon(shade: MenuBarIcon) -> tauri::image::Image<'static> {
    match shade {
        MenuBarIcon::Light => tauri::include_image!("icons/tray-linux-white.png"),
        MenuBarIcon::Dark => tauri::include_image!("icons/tray-linux-black.png"),
    }
}

/// Binds the agents' endpoint, trying again for a moment while the port is taken, as it is right
/// after a restart.
fn bind() -> Result<Server, wat_core::server::BindError> {
    let deadline = std::time::Instant::now() + BIND_TIMEOUT;
    loop {
        match Server::bind(crate::port()) {
            Ok(server) => return Ok(server),
            Err(_) if std::time::Instant::now() < deadline => std::thread::sleep(BIND_RETRY),
            Err(e) => return Err(e),
        }
    }
}

/// What the endpoint tells the app, on the request's own thread.
struct AppNotifier {
    app: AppHandle,
}

impl Notifier for AppNotifier {
    fn round_arrived(&self, round: &Round) {
        set_badge(&self.app);
        notify(&self.app, round);
        let _ = self.app.emit("round", ());
        show_window(&self.app);
    }

    fn update_installed(&self, version: &str) {
        if let Ok(version) = version.parse() {
            set_status(&self.app, Status::Installed(version));
        }
    }
}

/// Self-update's state and the menu item that shows it.
struct SelfUpdate {
    status: Mutex<Status>,
    /// `None` when the running executable can't be found, so there is nothing to replace.
    updater: Option<Updater>,
    item: MenuItem<Wry>,
}

impl SelfUpdate {
    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn set_status(app: &AppHandle, status: Status) {
    let update = app.state::<Arc<SelfUpdate>>();
    let _ = update.item.set_text(status.label());
    *update.status() = status;
}

fn clicked_update(app: &AppHandle) {
    let action = app.state::<Arc<SelfUpdate>>().status().action();
    match action {
        Action::Check => {
            let app = app.clone();
            std::thread::spawn(move || check(&app, false));
        }
        Action::Install(release) => {
            let app = app.clone();
            std::thread::spawn(move || {
                let update = app.state::<Arc<SelfUpdate>>().inner().clone();
                let Some(updater) = &update.updater else { return };
                set_status(&app, Status::Installing(release.version.clone()));
                let result = updater.install(&release).map_err(|e| e.to_string());
                set_status(&app, Status::after_install(release.version, result));
            });
        }
        // Agents waiting on open Rounds lose their call and must run it again (ADR 0004).
        Action::Restart => app.restart(),
        Action::Wait => {}
    }
}

/// Looks for a newer release on this thread, and moves the menu item along. `quietly` for the
/// daily check, which never shows an error the user didn't ask for.
fn check(app: &AppHandle, quietly: bool) {
    let update = app.state::<Arc<SelfUpdate>>().inner().clone();
    let Some(updater) = &update.updater else { return };
    let before = update.status().clone();
    if !before.can_check() {
        return;
    }
    set_status(app, Status::Checking);
    let found = updater.newer().map_err(|e| e.to_string());
    match &found {
        Ok(Some(release)) => announce_update(app, &release.version.to_string()),
        // Best-effort: the daily check failing must not bother the user; the log says why.
        Err(e) if quietly => eprintln!("wat: can't look for updates: {e}"),
        _ => {}
    }
    set_status(app, before.after_lookup(found, quietly));
}

fn announce_update(app: &AppHandle, version: &str) {
    use tauri_plugin_notification::NotificationExt;
    let body = format!("wat {version} is available: install it from the menu bar icon");
    let _ = app.notification().builder().title("wat").body(body).show();
}

#[tauri::command]
fn rounds(inbox: State<Arc<Inbox>>) -> Vec<Round> {
    inbox.rounds()
}

#[tauri::command]
fn submit(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String, answers: Vec<Answer>) -> Result<(), String> {
    let left = inbox.submit(&round_id, answers).map_err(|e| e.to_string())?;
    set_badge(&app);
    if let Some(window) = app.get_webview_window("main").filter(|_| left == 0) {
        let _ = window.hide();
    }
    Ok(())
}

/// The user closed a tab without answering: the agent's `wat` call prints `Abandoned: …`.
#[tauri::command]
fn close_round(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String) {
    inbox.close(&round_id);
    set_badge(&app);
}

/// A Round showing up behind your editor is easy to miss, so ping unless wat already has focus.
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
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The tray shows how many Questions are open across all Rounds.
fn set_badge(app: &AppHandle) {
    let questions = app.state::<Arc<Inbox>>().questions();
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_title((questions > 0).then(|| questions.to_string()));
    }
}
