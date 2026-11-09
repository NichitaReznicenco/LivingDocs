mod commands;
mod settings;

use std::sync::Arc;

use commands::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(Arc::new(AppState::new(&data_dir)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::default_project_root,
            commands::sync,
            commands::notebook_freshness,
            commands::ask,
            commands::infographic,
            commands::media_supported,
            commands::get_settings,
            commands::save_settings
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
