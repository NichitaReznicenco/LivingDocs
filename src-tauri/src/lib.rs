mod background;
mod cli;
mod commands;
mod settings;

use std::path::Path;
use std::sync::Arc;

use background::HeadlessExit;
use cli::Launch;
use commands::AppState;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let context = tauri::generate_context!();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match cli::parse(&args) {
        Launch::Window => run_window(context),
        Launch::Sync { root } => {
            let exit = sync_without_window(&root, &context.config().identifier);
            std::process::exit(exit.code())
        }
        Launch::Usage => {
            eprintln!("{}", cli::USAGE);
            std::process::exit(HeadlessExit::Usage.code())
        }
    }
}

fn run_window(context: tauri::Context<tauri::Wry>) {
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
            commands::project_files,
            commands::open_file,
            commands::open_citation,
            commands::last_background_sync,
            commands::ask,
            commands::analyze,
            commands::analysis_state,
            commands::latest_report,
            commands::infographic,
            commands::podcast,
            commands::video,
            commands::media_state,
            commands::media_supported,
            commands::get_consent,
            commands::set_consent,
            commands::get_settings,
            commands::save_settings
        ])
        .run(context)
        .expect("error while running tauri application");
}

/// Uses the window's data folder: Tauri's `app_data_dir` is the OS data folder plus the identifier.
fn sync_without_window(root: &Path, identifier: &str) -> HeadlessExit {
    let Some(data_dir) = dirs::data_dir().map(|dir| dir.join(identifier)) else {
        eprintln!("Папка данных приложения не найдена");
        return HeadlessExit::NotSynced;
    };
    let run = AppState::new(&data_dir).sync_in_background(root);
    if run.exit == HeadlessExit::Synced {
        println!("{}", run.report);
    } else {
        eprintln!("{}", run.report);
    }
    run.exit
}
