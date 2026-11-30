use std::path::Path;
use tauri::{webview::DownloadEvent, AppHandle, Manager, Webview, Wry};
use url::Url;

pub const PATH: &str = "/watch?report=1";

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
            crate::open_path(app, PATH);
        }
    });
    Ok(())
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
    fn only_report_blobs_from_the_active_watch_page_can_download() {
        let base = Url::parse("https://www.huayanpei.com/").unwrap();
        let page = base.join(PATH).unwrap();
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
}
