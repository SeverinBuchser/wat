//! The menu bar app: a thin Tauri shell around the core (ADR 0001). It shows the Inbox's Rounds
//! in one window, sends the user's Answers back to the Inbox, and offers Sharing and self-update
//! in its menu.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent, Wry};
use wat_core::server::{Notifier, Server};
use wat_core::sharing::{Sharing, qr_svg};
use wat_core::update::{Action, Releases, Status, Updater};
use wat_core::{Answer, Change, Draft, Inbox, MenuBarIcon, Round, Settings};

/// How often the app looks for a newer release while it runs (ADR 0004).
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How long the app tries to bind its port: after a restart, the old process may still hold it
/// for a moment while it exits.
const BIND_TIMEOUT: Duration = Duration::from_secs(5);

/// How often the app tries the port again within [`BIND_TIMEOUT`].
const BIND_RETRY: Duration = Duration::from_millis(100);

/// How often the app looks for a change of network, so Sharing follows the machine and the menu
/// says when there is none: soon enough that a Remote can scan the new QR code right away.
const NETWORK_CHECK_INTERVAL: Duration = Duration::from_secs(5);

/// Starts the app and runs it until the user quits.
pub(crate) fn run() {
    let inbox = Arc::new(Inbox::new());
    let sharing = Arc::new(Sharing::new(Sharing::file_from_env(), inbox.clone(), crate::PAGE.to_owned()));
    // Resolved now: on Linux `/proc/self/exe` names a replaced binary "(deleted)".
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(inbox.clone())
        .manage(sharing.clone())
        .invoke_handler(tauri::generate_handler![
            rounds,
            drafts,
            save_draft,
            submit,
            close_round,
            sharing_link,
            stop_sharing
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory); // menu bar only, no Dock icon

            let settings = Settings::load(&Settings::file_from_env()).unwrap_or_else(|e| {
                // Best-effort: a broken config must not keep the user from answering Rounds.
                eprintln!("wat: {e}; using the default settings");
                Settings::default()
            });

            let show = MenuItem::with_id(app, "show", "Show wat", true, None::<&str>)?;
            let start_sharing = MenuItem::with_id(app, "start_sharing", "Start Sharing", true, None::<&str>)?;
            let show_qr = MenuItem::with_id(app, "show_qr", "Show QR Code…", true, None::<&str>)?;
            let stop_item = MenuItem::with_id(app, "stop_sharing", "Stop Sharing", true, None::<&str>)?;
            let update_item = MenuItem::with_id(app, "update", Status::default().label(), exe.is_some(), None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit wat", true, None::<&str>)?;
            let update = Arc::new(SelfUpdate {
                status: Mutex::new(Status::default()),
                updater: exe.map(|exe| Updater::new(Releases::from_env(), exe)),
                item: update_item.clone(),
            });
            app.manage(update.clone());
            let menu = Menu::with_items(app, &[&show, &update_item, &quit])?;
            app.manage(SharingMenu {
                menu: menu.clone(),
                start: start_sharing,
                show_qr,
                stop: stop_item,
                shown: Mutex::new(None),
            });
            set_sharing_menu(app.handle());
            TrayIconBuilder::with_id("main")
                .icon(tray_icon(settings.menu_bar_icon))
                .icon_as_template(true)
                .tooltip("wat")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show_window(app),
                    "start_sharing" => clicked_start_sharing(app),
                    "show_qr" => show_sharing(app),
                    "stop_sharing" => clicked_stop_sharing(app),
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

            follow_changes(app.handle(), &inbox);
            let server = bind()?;
            let notifier = Arc::new(AppNotifier { app: app.handle().clone() });
            std::thread::spawn(move || server.serve(inbox, notifier));

            let app_handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    if sharing.refresh() {
                        let _ = app_handle.emit("sharing", ());
                    }
                    set_sharing_menu(&app_handle);
                    std::thread::sleep(NETWORK_CHECK_INTERVAL);
                }
            });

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
        notify(&self.app, round);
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
                // The new `wat` brings its own Card, which yap must have before the App restarts.
                if let (Ok(()), Ok(exe)) = (&result, std::env::current_exe().and_then(std::fs::canonicalize)) {
                    crate::cli::refresh_yap_plugin(&exe);
                }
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
fn drafts(inbox: State<Arc<Inbox>>, round_id: String) -> HashMap<String, Draft> {
    inbox.drafts(&round_id)
}

#[tauri::command]
fn save_draft(
    inbox: State<Arc<Inbox>>,
    round_id: String,
    question_id: String,
    draft: Option<Draft>,
) -> Result<(), String> {
    inbox.save_draft(&round_id, &question_id, draft).map_err(|e| e.to_string())
}

#[tauri::command]
fn submit(app: AppHandle, inbox: State<Arc<Inbox>>, round_id: String, answers: Vec<Answer>) -> Result<(), String> {
    let left = inbox.submit(&round_id, answers).map_err(|e| e.to_string())?;
    if let Some(window) = app.get_webview_window("main").filter(|_| left == 0) {
        let _ = window.hide();
    }
    Ok(())
}

/// The user closed a tab without answering: the agent's `wat` call prints `Abandoned: …`.
#[tauri::command]
fn close_round(inbox: State<Arc<Inbox>>, round_id: String) {
    inbox.close(&round_id);
}

/// Sharing's link and its QR code, for the overlay.
#[derive(serde::Serialize)]
struct SharingLink {
    /// `None` while the machine has no network to share on.
    link: Option<String>,
    /// The QR code of `link`, as an SVG image.
    qr: Option<String>,
}

/// Sharing's link for the overlay; `None` while Sharing is off.
#[tauri::command]
fn sharing_link(sharing: State<Arc<Sharing>>) -> Option<SharingLink> {
    if !sharing.is_on() {
        return None;
    }
    let link = sharing.link();
    Some(SharingLink { qr: link.as_deref().map(qr_svg), link })
}

#[tauri::command]
fn stop_sharing(app: AppHandle) {
    clicked_stop_sharing(&app);
}

/// Hands every change to the Inbox to the window and the menu bar badge, on a thread of its own:
/// the Inbox calls its subscribers with its lock held (ADR 0005).
fn follow_changes(app: &AppHandle, inbox: &Inbox) {
    let (tx, rx) = mpsc::channel::<Change>();
    inbox.subscribe(move |change| tx.send(change.clone()).is_ok());
    let app = app.clone();
    std::thread::spawn(move || {
        for change in rx {
            set_badge(&app);
            let _ = app.emit("change", change);
        }
    });
}

/// The Sharing items of the tray menu, which change with Sharing's state.
struct SharingMenu {
    menu: Menu<Wry>,
    /// Shown while Sharing is off; disabled without a network.
    start: MenuItem<Wry>,
    /// Shown while Sharing is on.
    show_qr: MenuItem<Wry>,
    /// Shown while Sharing is on.
    stop: MenuItem<Wry>,
    /// Whether Sharing was on, and had a network, when the menu was last set; `None` before.
    shown: Mutex<Option<(bool, bool)>>,
}

/// Puts the Sharing items that fit its state after "Show wat". The menu is the only sign that
/// Sharing is on: the icon stays as it is.
fn set_sharing_menu(app: &AppHandle) {
    let (sharing, items) = (app.state::<Arc<Sharing>>(), app.state::<SharingMenu>());
    let (on, network) = (sharing.is_on(), sharing.has_network());
    let mut shown = items.shown.lock().unwrap_or_else(|e| e.into_inner());
    // Unchanged, so an open menu doesn't flicker on each network check.
    if *shown == Some((on, network)) {
        return;
    }
    *shown = Some((on, network));
    for item in [&items.start, &items.show_qr, &items.stop] {
        // Not every item is in the menu; removing one that isn't changes nothing.
        let _ = items.menu.remove(item);
    }
    if on {
        let _ = items.menu.insert_items(&[&items.show_qr, &items.stop], 1);
    } else {
        let _ = items.start.set_enabled(network);
        let _ = items.start.set_text(if network { "Start Sharing" } else { "Start Sharing (no network)" });
        let _ = items.menu.insert(&items.start, 1);
    }
}

fn clicked_start_sharing(app: &AppHandle) {
    if let Err(e) = app.state::<Arc<Sharing>>().start() {
        use tauri_plugin_notification::NotificationExt;
        let _ = app.notification().builder().title("wat").body(format!("Sharing didn't start: {e}")).show();
        return;
    }
    set_sharing_menu(app);
    show_sharing(app);
}

/// Shows the window with Sharing's QR code over it.
fn show_sharing(app: &AppHandle) {
    show_window(app);
    let _ = app.emit("show_sharing", ());
}

fn clicked_stop_sharing(app: &AppHandle) {
    app.state::<Arc<Sharing>>().stop();
    set_sharing_menu(app);
    let _ = app.emit("sharing", ());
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
