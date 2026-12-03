//! Local report preview. Session tokens never enter the report webview.
//! The website no longer renders this page (ADR-048); the menu opens this window.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use glance_core::{page_url, HouseholdScope};
use serde::Serialize;
use serde_json::Value;
use tauri::{
    webview::DownloadEvent, AppHandle, Emitter, Manager, Webview, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Wry,
};
use url::Url;

/// Legacy watch-page export. The site no longer opens a report here; a blob PNG
/// with the report file name is still the only download the main window accepts.
pub const WATCH_REPORT_PATH: &str = "/watch?report=1";

use crate::AppState;

#[derive(Clone)]
pub struct ReportLease {
    generation: u64,
    base: String,
    scope: HouseholdScope,
    revision: String,
    date: String,
}

pub type ReportState = Mutex<Option<ReportLease>>;
static REQUEST: AtomicU64 = AtomicU64::new(0);

pub fn install_menu(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, Submenu};
    let menu = Menu::default(app)?;
    let item = MenuItem::with_id(
        app,
        "daily-report",
        "投资日报…",
        true,
        Some("CmdOrCtrl+Shift+D"),
    )?;
    menu.append(&Submenu::with_items(app, "工具", true, &[&item])?)?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id().as_ref() == "daily-report" {
            show(app);
        }
    });
    Ok(())
}

pub fn show(app: &AppHandle) {
    crate::panel::hide();
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("daily-report") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = window.emit("report-reload", ());
    } else {
        if let Ok(window) =
            WebviewWindowBuilder::new(app, "daily-report", WebviewUrl::App("report.html".into()))
                .title("投资日报 · 复利生活")
                .inner_size(780.0, 960.0)
                .min_inner_size(540.0, 620.0)
                .build()
        {
            let handle = app.clone();
            window.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    REQUEST.fetch_add(1, Ordering::SeqCst);
                    *handle
                        .state::<ReportState>()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = None;
                    #[cfg(target_os = "macos")]
                    if handle
                        .get_webview_window("main")
                        .is_none_or(|main| !main.is_visible().unwrap_or(false))
                    {
                        let _ = handle.set_activation_policy(tauri::ActivationPolicy::Accessory);
                    }
                }
            });
        }
    }
    crate::macos::activate();
}

pub fn sync_scope(app: &AppHandle) {
    let state = app.state::<AppState>();
    let session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let reports = app.state::<ReportState>();
    let mut lease = reports.lock().unwrap_or_else(|e| e.into_inner());
    if lease
        .as_ref()
        .is_some_and(|lease| !lease_matches(lease, &session))
    {
        *lease = None;
        let _ = app.emit_to("daily-report", "report-invalidated", ());
    }
}

fn lease_matches(lease: &ReportLease, session: &crate::session::SessionState) -> bool {
    session.token.is_some()
        && !session.logging_out
        && !session.logout_failed
        && session.generation == lease.generation
        && session.base_url == lease.base
        && session
            .scope
            .as_ref()
            .is_none_or(|scope| scope == &lease.scope)
        && session
            .expected_family
            .as_ref()
            .is_none_or(|family| family == &lease.scope.family_id)
}

fn local_report(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "daily-report" {
        return Err("此操作只能从投资日报窗口发起".into());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct ReportResponse {
    report: Value,
    revision: String,
}

#[tauri::command]
pub async fn load_daily_report(
    app: AppHandle,
    window: WebviewWindow,
    date: Option<String>,
) -> Result<ReportResponse, String> {
    local_report(&window)?;
    if date.as_deref().is_some_and(|date| !valid_date(date)) {
        return Err("请选择有效日期".into());
    }
    let request = REQUEST.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    let state = app.state::<AppState>();
    let (base, token, generation) = {
        let session = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.logging_out || session.logout_failed {
            return Err("登录状态已变化，请重新登录后打开日报".into());
        }
        (
            session.base_url.clone(),
            session.token.clone().ok_or("请先在工作台登录")?,
            session.generation,
        )
    };
    let path = if date.is_some() {
        "/api/desktop/daily-report-snapshot"
    } else {
        "/api/desktop/daily-report"
    };
    let endpoint = page_url(&base, path).map_err(|_| "服务器地址无效")?;
    let mut endpoint = url::Url::parse(&endpoint).map_err(|_| "服务器地址无效")?;
    if let Some(date) = &date {
        endpoint.query_pairs_mut().append_pair("date", date);
    }
    let response = state
        .http
        .get(endpoint)
        .timeout(std::time::Duration::from_secs(60))
        .bearer_auth(token)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| "日报读取失败，请检查网络后重试")?;
    match response.status().as_u16() {
        401 | 403 => return Err("登录已失效，请在工作台重新登录".into()),
        400 if date.is_some() => return Err("请选择有效的当前或历史日期".into()),
        404 | 501 if date.is_some() => return Err("当前服务器尚未提供自选日期的日报快照".into()),
        404 | 501 => return Err("服务器尚未提供投资日报，请先更新 CLO WEB 服务".into()),
        _ if !response.status().is_success() => {
            return Err("服务器暂时无法生成日报，请稍后重试".into())
        }
        _ => {}
    }
    let body = response.text().await.map_err(|_| "日报响应读取失败")?;
    if body.len() > 4_000_000 {
        return Err("日报数据超出大小限制".into());
    }
    let value: Value = serde_json::from_str(&body).map_err(|_| "日报响应无法解析")?;
    if value["ok"] != true {
        return Err("服务器未返回有效日报".into());
    }
    let scope: HouseholdScope =
        serde_json::from_value(value["scope"].clone()).map_err(|_| "日报缺少家庭上下文")?;
    let report = value[if date.is_some() { "snapshot" } else { "report" }].clone();
    let resolved_date = report["date"]
        .as_str()
        .filter(|date| valid_date(date))
        .ok_or("日报日期无效")?
        .to_string();
    if date.as_ref().is_some_and(|date| date != &resolved_date) {
        return Err("返回的快照日期与所选日期不一致".into());
    }
    let revision = format!(
        "{}-{}",
        generation,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let lease = ReportLease {
        generation,
        base,
        scope,
        revision: revision.clone(),
        date: resolved_date,
    };
    // Never apply an in-flight response from a previous login, server or family.
    let session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if REQUEST.load(Ordering::SeqCst) != request || !lease_matches(&lease, &session) {
        return Err("家庭或登录状态已变化，请重新生成日报".into());
    }
    *app.state::<ReportState>()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(lease);
    Ok(ReportResponse { report, revision })
}

fn valid_date(date: &str) -> bool {
    date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn verify_export(app: &AppHandle, revision: &str) -> Result<String, String> {
    let state = app.state::<AppState>();
    let session = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let reports = app.state::<ReportState>();
    let lease = reports.lock().unwrap_or_else(|e| e.into_inner());
    let lease = lease
        .as_ref()
        .filter(|lease| lease.revision == revision && lease_matches(lease, &session))
        .ok_or("日报已失效，请重新生成后导出")?;
    Ok(lease.date.clone())
}

fn validate_png(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 33
        || bytes.len() > 16_000_000
        || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
        || &bytes[12..16] != b"IHDR"
    {
        return Err("导出的图片不是有效 PNG".into());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width != 1080 || !(1440..=16000).contains(&height) {
        return Err("日报图片尺寸无效".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn export_daily_report(
    app: AppHandle,
    window: WebviewWindow,
    revision: String,
    png: Vec<u8>,
    copy: bool,
) -> Result<bool, String> {
    local_report(&window)?;
    validate_png(&png)?;
    verify_export(&app, &revision)?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = verify_export(&handle, &revision)
            .and_then(|date| native_export(&handle, &revision, &png, copy, &date));
        let _ = sender.send(result);
    })
    .map_err(|_| "无法打开图片导出")?;
    receiver.await.map_err(|_| "图片导出已中断")?
}

#[cfg(target_os = "macos")]
fn native_export(
    app: &AppHandle,
    revision: &str,
    png: &[u8],
    copy: bool,
    date: &str,
) -> Result<bool, String> {
    use cocoa::base::{id, nil, NO};
    use cocoa::foundation::NSString;
    use objc::{class, msg_send, sel, sel_impl};
    use std::ffi::CStr;
    unsafe {
        if copy {
            let data: id = msg_send![class!(NSData), dataWithBytes: png.as_ptr() length: png.len()];
            let board: id = msg_send![class!(NSPasteboard), generalPasteboard];
            let kind = NSString::alloc(nil).init_str("public.png");
            let _: isize = msg_send![board, clearContents];
            let written: bool = msg_send![board, setData: data forType: kind];
            let _: () = msg_send![kind, release];
            return if written {
                Ok(true)
            } else {
                Err("复制图片失败，请重试".into())
            };
        }
        let panel: id = msg_send![class!(NSSavePanel), savePanel];
        let filename = NSString::alloc(nil).init_str(&format!("复利生活-投资日报-{date}.png"));
        let ext = NSString::alloc(nil).init_str("png");
        let allowed: id = msg_send![class!(NSArray), arrayWithObject: ext];
        let _: () = msg_send![panel, setNameFieldStringValue: filename];
        let _: () = msg_send![panel, setAllowedFileTypes: allowed];
        let _: () = msg_send![panel, setAllowsOtherFileTypes: NO];
        let accepted: isize = msg_send![panel, runModal];
        let _: () = msg_send![filename, release];
        let _: () = msg_send![ext, release];
        if accepted != 1 {
            return Ok(false);
        }
        // A save sheet can stay open while the session/family changes.
        verify_export(app, revision)?;
        let url: id = msg_send![panel, URL];
        if url.is_null() {
            return Err("未选择保存位置".into());
        }
        let path: *const i8 = msg_send![url, fileSystemRepresentation];
        if path.is_null() {
            return Err("保存位置无效".into());
        }
        let path = CStr::from_ptr(path)
            .to_str()
            .map_err(|_| "保存路径无法读取")?;
        std::fs::write(path, png).map_err(|_| "保存失败，请选择可写的位置")?;
        Ok(true)
    }
}

#[cfg(not(target_os = "macos"))]
fn native_export(_: &AppHandle, _: &str, _: &[u8], _: bool, _: &str) -> Result<bool, String> {
    Err("图片导出目前支持 macOS".into())
}

pub fn handle_download(webview: Webview<Wry>, event: DownloadEvent<'_>) -> bool {
    match event {
        DownloadEvent::Requested { url, destination } => {
            let Ok(page) = webview.url() else {
                return false;
            };
            let Ok(downloads) = webview.app_handle().path().download_dir() else {
                return false;
            };
            let base = crate::session::current_base(webview.app_handle());
            let Ok(base) = Url::parse(&base) else {
                return false;
            };
            allow_download(&page, &base, &url, destination, &downloads)
        }
        _ => true,
    }
}

fn allow_download(page: &Url, base: &Url, url: &Url, path: &Path, downloads: &Path) -> bool {
    page.path() == "/watch"
        && page.origin() == base.origin()
        && url.scheme() == "blob"
        && url.origin() == base.origin()
        && path.parent() == Some(downloads)
        && path
            .file_stem()
            .and_then(|name| name.to_str())
            .is_some_and(is_report_name)
        && path.extension().is_some_and(|ext| ext == "png")
}

fn is_report_name(stem: &str) -> bool {
    let Some(suffix) = stem.strip_prefix("复利生活-投资日报-") else {
        return false;
    };
    let Some(date) = suffix.get(..10) else {
        return false;
    };
    if !date.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    }) {
        return false;
    }
    let duplicate = &suffix[10..];
    duplicate.is_empty()
        || duplicate
            .strip_prefix(" (")
            .and_then(|count| count.strip_suffix(')'))
            .is_some_and(|count| !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_or_oversized_images_are_rejected() {
        assert!(validate_png(&[]).is_err());
        let mut bytes = vec![0; 33];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&1080u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&1440u32.to_be_bytes());
        assert!(validate_png(&bytes).is_ok());
        bytes[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(validate_png(&bytes).is_err());
    }
    #[test]
    fn only_report_blobs_from_the_active_watch_page_can_download() {
        let base = Url::parse("https://www.huayanpei.com/").unwrap();
        let page = base.join(WATCH_REPORT_PATH).unwrap();
        let blob = Url::parse("blob:https://www.huayanpei.com/42").unwrap();
        let downloads = Path::new("/home/user/Downloads");
        let report = downloads.join("复利生活-投资日报-2026-11-27 (2).png");
        assert!(allow_download(&page, &base, &blob, &report, downloads));
        assert!(!allow_download(
            &page,
            &base,
            &base.join("/report.png").unwrap(),
            &report,
            downloads,
        ));
        assert!(!allow_download(
            &base.join("/settings").unwrap(),
            &base,
            &blob,
            &report,
            downloads,
        ));
        assert!(!allow_download(
            &page,
            &base,
            &Url::parse("blob:https://foreign.example/42").unwrap(),
            &report,
            downloads,
        ));
        assert!(!allow_download(
            &page,
            &base,
            &blob,
            &downloads.join("other.png"),
            downloads,
        ));
        assert!(!allow_download(
            &page,
            &base,
            &blob,
            &report,
            Path::new("/tmp"),
        ));
    }
    #[test]
    fn export_lease_is_bound_to_login_server_and_family() {
        let scope = HouseholdScope {
            user_id: "u".into(),
            family_id: "f".into(),
        };
        let lease = ReportLease {
            generation: 5,
            base: "https://example.com".into(),
            scope: scope.clone(),
            revision: "r".into(),
            date: "2026-11-27".into(),
        };
        let mut session = crate::session::SessionState::new();
        session.base_url = lease.base.clone();
        session.token = Some("token".into());
        session.generation = 5;
        session.scope = Some(scope);
        assert!(lease_matches(&lease, &session));
        session.expected_family = Some("other".into());
        assert!(!lease_matches(&lease, &session));
        session.expected_family = None;
        session.generation = 6;
        assert!(!lease_matches(&lease, &session));
        session.generation = 5;
        session.logging_out = true;
        assert!(!lease_matches(&lease, &session));
    }
}
