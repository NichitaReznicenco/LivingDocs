mod commands;

use std::sync::Arc;

use commands::AppState;
use tauri::Manager;

const MANIFEST_DIR: &str = "manifests";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let manifest_dir = app.path().app_data_dir()?.join(MANIFEST_DIR);
            app.manage(Arc::new(AppState::new(manifest_dir)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::default_project_root,
            commands::sync,
            commands::notebook_freshness
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
