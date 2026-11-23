use glance_core::{
    accept_session_token, normalize_base_url, page_url, BarState, HouseholdScope, TaskSnap,
    DEFAULT_BASE_URL,
};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::{open_path, save_config, secret, show_main, tray, AppState};

pub struct SessionState {
    pub base_url: String,
    pub token: Option<String>,
    pub generation: u64,
    pub expected_family: Option<String>,
    pub scope: Option<HouseholdScope>,
    pub logging_out: bool,
    pub logout_failed: bool,
    pub legacy_baseline: Option<Vec<TaskSnap>>,
}

impl SessionState {
    pub fn new() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.into(),
            token: None,
            generation: 0,
            expected_family: None,
            scope: None,
            logging_out: false,
            logout_failed: false,
            legacy_baseline: None,
        }
    }

    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scope = None;
        self.legacy_baseline = None;
    }
}

pub fn current_base(app: &AppHandle) -> String {
    app.state::<AppState>()
        .session
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .base_url
        .clone()
}

fn is_current_origin(window: &WebviewWindow, base: &str) -> bool {
    let Ok(base) = url::Url::parse(base) else {
        return false;
    };
    window.label() == "main" && window.url().is_ok_and(|url| url.origin() == base.origin())
}

#[tauri::command]
pub fn store_session_token(app: AppHandle, window: WebviewWindow, token: String) {
    let Ok(token) = accept_session_token(&token) else {
        return;
    };
    let base = current_base(&app);
    if !is_current_origin(&window, &base) {
        return;
    }
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if session.logging_out || session.base_url != base {
        return;
    }
    secret::save_token(&base, &token);
    session.token = Some(token);
    session.logout_failed = false;
    session.expected_family = None;
    session.invalidate();
    set_bar(&state, BarState::Syncing);
    drop(session);
    tray::apply(&app);
    let _ = state.poll_tx.try_send(());
}

#[tauri::command]
pub fn clear_session(app: AppHandle, window: WebviewWindow) {
    let base = current_base(&app);
    if !is_current_origin(&window, &base) {
        return;
    }
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if session.logging_out || session.base_url != base {
        return;
    }
    clear(&state, &mut session);
    drop(session);
    tray::apply(&app);
}

#[tauri::command]
pub fn family_changed(app: AppHandle, window: WebviewWindow, family_id: String) {
    let base = current_base(&app);
    if !is_current_origin(&window, &base) || family_id.is_empty() || family_id.len() > 128 {
        return;
    }
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if session.base_url != base || session.logging_out || session.token.is_none() {
        return;
    }
    session.expected_family = Some(family_id);
    session.invalidate();
    set_bar(&state, BarState::Syncing);
    drop(session);
    tray::apply(&app);
    let _ = state.poll_tx.try_send(());
}

pub fn clear(state: &AppState, session: &mut SessionState) {
    let cleared = secret::clear_token(&session.base_url);
    session.token = None;
    session.expected_family = None;
    session.logging_out = false;
    session.logout_failed = !cleared;
    session.invalidate();
    set_bar(
        state,
        if cleared {
            BarState::SignedOut
        } else {
            BarState::LogoutFailed
        },
    );
}

pub fn set_bar(state: &AppState, bar: BarState) {
    *state.bar.lock().unwrap_or_else(|err| err.into_inner()) = bar;
}

pub fn switch_server(app: &AppHandle, base: &str) {
    let Ok(base) = normalize_base_url(base) else {
        return;
    };
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if session.logging_out {
        return;
    }
    if session.base_url == base {
        drop(session);
        show_main(app);
        return;
    }
    session.token = secret::load_token(&base);
    session.logout_failed = false;
    session.base_url = base;
    session.expected_family = None;
    session.invalidate();
    set_bar(
        &state,
        if session.token.is_some() {
            BarState::Syncing
        } else {
            BarState::SignedOut
        },
    );
    drop(session);
    save_config(app);
    open_path(app, "/");
    tray::apply(app);
    let _ = state.poll_tx.try_send(());
}

pub fn logout(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
    if session.logging_out {
        return;
    }
    session.logging_out = true;
    session.invalidate();
    let (base, token) = (session.base_url.clone(), session.token.clone());
    set_bar(&state, BarState::LoggingOut);
    drop(session);
    tray::apply(app);

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = revoke_web_sessions(&app, &base, token).await;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let state = handle.state::<AppState>();
            let mut session = state.session.lock().unwrap_or_else(|err| err.into_inner());
            if result.is_ok() {
                clear(&state, &mut session);
            } else {
                session.logging_out = false;
                session.logout_failed = true;
                set_bar(&state, BarState::LogoutFailed);
            }
            drop(session);
            tray::apply(&handle);
            if result.is_ok() {
                open_path(&handle, "/");
            }
        });
    });
}

async fn revoke_web_sessions(app: &AppHandle, base: &str, token: Option<String>) -> Result<(), ()> {
    let url = page_url(base, "/api/auth/logout").map_err(|_| ())?;
    let parsed_url = url::Url::parse(&url).map_err(|_| ())?;
    let host = parsed_url.host_str().ok_or(())?;
    let window = app.get_webview_window("main").ok_or(())?;
    // Wry's URL filter misses IP literals and parent-domain cookies on macOS.
    let is_session_cookie = |cookie: &tauri::webview::Cookie<'_>| {
        cookie.name() == "fw_session"
            && cookie
                .domain()
                .is_some_and(|domain| cookie_matches_host(domain, host))
    };
    let session_cookies: Vec<_> = window
        .cookies()
        .map_err(|_| ())?
        .into_iter()
        .filter(is_session_cookie)
        .collect();
    let mut tokens: Vec<String> = token.into_iter().collect();
    for cookie in &session_cookies {
        if let Ok(token) = accept_session_token(cookie.value()) {
            if !tokens.contains(&token) {
                tokens.push(token);
            }
        }
    }
    let state = app.state::<AppState>();
    for token in tokens {
        let response = state
            .http
            .post(&url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() && response.status().as_u16() != 401 {
            return Err(());
        }
    }
    for cookie in session_cookies {
        window.delete_cookie(cookie).map_err(|_| ())?;
    }
    if window
        .cookies()
        .map_err(|_| ())?
        .iter()
        .any(is_session_cookie)
    {
        return Err(());
    }
    Ok(())
}

fn cookie_matches_host(domain: &str, host: &str) -> bool {
    let domain = domain.to_ascii_lowercase();
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if let Some(parent) = domain.strip_prefix('.') {
        host == parent
            || host
                .strip_suffix(parent)
                .is_some_and(|prefix| prefix.ends_with('.'))
    } else {
        host == domain.trim_matches(['[', ']'])
    }
}

#[cfg(test)]
mod tests {
    use super::cookie_matches_host;

    #[test]
    fn logout_cookie_selection_supports_loopback_and_domain_cookies() {
        assert!(cookie_matches_host("127.0.0.1", "127.0.0.1"));
        assert!(cookie_matches_host("::1", "[::1]"));
        assert!(cookie_matches_host(".example.com", "app.example.com"));
        assert!(!cookie_matches_host("example.com", "app.example.com"));
        assert!(!cookie_matches_host(".example.com", "otherexample.com"));
    }
}
