fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "store_session_token",
            "clear_session",
            "family_changed",
            "load_daily_report",
            "export_daily_report",
        ]),
    ))
    .expect("failed to run tauri-build");
}
