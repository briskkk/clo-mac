mod macos;
mod panel;
mod poll;
mod report;
mod secret;
mod session;
mod tray;

use std::path::PathBuf;
use std::sync::Mutex;

use glance_core::{
    page_url, BarState, HouseholdScope, TaskSnap, DEFAULT_BASE_URL, LOCAL_BASE_URL, OVERVIEW_LINKS,
};
use serde::{Deserialize, Serialize};
use session::SessionState;
#[cfg(target_os = "macos")]
use tauri::RunEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc::{channel, Sender};

struct AppState {
    http: reqwest::Client,
    session: Mutex<SessionState>,
    baselines: Mutex<Vec<ReminderBaseline>>,
    bar: Mutex<BarState>,
    poll_tx: Sender<()>,
}

#[derive(Serialize, Deserialize)]
struct ConfigFile {
    base_url: String,
    #[serde(default)]
    baselines: Vec<ReminderBaseline>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ReminderBaseline {
    base_url: String,
    scope: HouseholdScope,
    tasks: Vec<TaskSnap>,
}

pub fn run() {
    let (poll_tx, poll_rx) = channel(1);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .manage(AppState {
            http: reqwest::Client::builder()
                .user_agent(concat!("FamilyWealthTerminal/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(20))
                .build()
                .expect("http client"),
            session: Mutex::new(SessionState::new()),
            baselines: Mutex::new(Vec::new()),
            bar: Mutex::new(BarState::SignedOut),
            poll_tx,
        })
        .manage(report::ReportState::new(None))
        .invoke_handler(tauri::generate_handler![
            session::store_session_token,
            session::clear_session,
            session::family_changed,
            report::load_daily_report,
            report::export_daily_report
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            load_startup(&handle);
            let base = session::current_base(&handle);
            let start = page_url(&base, "/").unwrap_or_else(|_| format!("{DEFAULT_BASE_URL}/"));
            let url = url::Url::parse(&start).expect("base url");
            let window = WebviewWindowBuilder::new(&handle, "main", WebviewUrl::External(url))
                .title("Compound Life · 家庭财富终端")
                .inner_size(1280.0, 840.0)
                .min_inner_size(960.0, 640.0)
                .visible(false)
                .initialization_script(glance_core::SESSION_HOOK)
                .on_download(report::handle_download)
                .build()?;
            let _ = window.hide();
            let app_handle = handle.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if let Some(window) = app_handle.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    #[cfg(target_os = "macos")]
                    if app_handle
                        .get_webview_window("daily-report")
                        .is_none_or(|report| !report.is_visible().unwrap_or(false))
                    {
                        let _ =
                            app_handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
                    }
                }
            });
            tray::create(&handle)?;
            report::install_menu(&handle)?;
            tray::apply(&handle);
            let notify_handle = handle.clone();
            let _ = handle.notification().on_action(move |action| {
                if action.action_id() != "tap" {
                    return;
                }
                let Some(notification) = action.notification() else {
                    return;
                };
                let extra = notification.extra();
                let Some(href) = extra.get("href").and_then(|value| value.as_str()) else {
                    return;
                };
                let state = notify_handle.state::<AppState>();
                let session = state.session.lock().unwrap_or_else(|err| err.into_inner());
                let base = extra.get("base").and_then(|value| value.as_str());
                let scope = extra
                    .get("scope")
                    .and_then(|value| serde_json::from_value::<HouseholdScope>(value.clone()).ok());
                let same_scope = match (&scope, &session.scope) {
                    (Some(sent), Some(current)) => sent == current,
                    (None, None) => {
                        extra.get("generation").and_then(|value| value.as_u64())
                            == Some(session.generation)
                    }
                    _ => false,
                };
                let matches = session.token.is_some()
                    && base == Some(&session.base_url)
                    && !session.logging_out
                    && !session.logout_failed
                    && same_scope;
                drop(session);
                if matches {
                    open_path(&notify_handle, href);
                }
            });
            poll::spawn_poll(handle, poll_rx);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("启动家庭财富终端失败")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = event {
                show_main(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

fn load_startup(app: &AppHandle) {
    let saved = read_config(app);
    let base = std::env::var("CLO_BASE_URL")
        .ok()
        .and_then(|value| glance_core::normalize_base_url(&value).ok())
        .or_else(|| {
            saved
                .as_ref()
                .and_then(|config| glance_core::normalize_base_url(&config.base_url).ok())
        })
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    let token = secret::load_token(&base);
    session.base_url = base;
    if let Some(config) = saved {
        *state
            .baselines
            .lock()
            .unwrap_or_else(|err| err.into_inner()) = config.baselines;
    }
    if token.is_some() {
        *state.bar.lock().unwrap_or_else(|err| err.into_inner()) = BarState::Syncing;
    }
    session.token = token;
    drop(session);
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

pub fn show_main(app: &AppHandle) {
    panel::hide();
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    macos::activate();
}

pub fn handle_menu(app: &AppHandle, id: &str) {
    if let Some(link) = OVERVIEW_LINKS.iter().find(|link| link.id == id) {
        open_path(app, link.path);
        return;
    }
    match id {
        "open" => show_main(app),
        "daily-report" => report::show(app),
        "refresh" => {
            let _ = app.state::<AppState>().poll_tx.try_send(());
        }
        "server-prod" => session::switch_server(app, DEFAULT_BASE_URL),
        "server-local" => session::switch_server(app, LOCAL_BASE_URL),
        "logout" => session::logout(app),
        "quit" => app.exit(0),
        id if id.starts_with("task:") => {
            let key = &id["task:".len()..];
            if let Some(href) = task_href(app, key) {
                open_path(app, &href);
            }
        }
        _ => {}
    }
}

fn task_href(app: &AppHandle, key: &str) -> Option<String> {
    let bar = app
        .state::<AppState>()
        .bar
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    let tasks = match bar {
        BarState::Ready { tasks, .. } | BarState::Unavailable(tasks) => tasks,
        _ => return None,
    };
    let snaps = match tasks {
        glance_core::TaskSource::Engine(items) => items,
        glance_core::TaskSource::FundFallback {
            pending_purchase_count,
        } if key == "FUND_CONFIRMATION" && pending_purchase_count > 0 => {
            return Some("/fund-confirmations".to_string());
        }
        _ => return None,
    };
    snaps
        .into_iter()
        .find(|item| item.key == key)
        .map(|item| item.href)
}

fn open_path(app: &AppHandle, path: &str) {
    let base = session::current_base(app);
    let Ok(target) = page_url(&base, path) else {
        return;
    };
    let Ok(url) = url::Url::parse(&target) else {
        return;
    };
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.navigate(url);
    }
    show_main(app);
}

pub fn save_config(app: &AppHandle) {
    let Some(path) = config_path(app) else { return };
    let state = app.state::<AppState>();
    let config = ConfigFile {
        base_url: session::current_base(app),
        baselines: state
            .baselines
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone(),
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(body) = serde_json::to_string_pretty(&config) {
        let temp = path.with_extension("tmp");
        if std::fs::write(&temp, body).is_ok() {
            let _ = std::fs::rename(temp, path);
        }
    }
}

fn read_config(app: &AppHandle) -> Option<ConfigFile> {
    let path = config_path(app)?;
    let body = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&body).ok()
}

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("config.json"))
}
