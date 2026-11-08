mod commands;

use std::sync::Arc;

use commands::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Arc::new(AppState::default()))
        .invoke_handler(tauri::generate_handler![
            commands::default_project_root,
            commands::sync
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
