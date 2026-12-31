mod auto_sync;
mod background;
mod cli;
mod commands;
mod data_dir;
mod settings;
mod tray;

use std::path::Path;
use std::sync::Arc;

use background::HeadlessExit;
use cli::Launch;
use commands::{AppState, Reach};
use data_dir::DataDir;
use tauri::{Manager, WebviewWindowBuilder};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    launch(cli::parse(&command_line()), Reach::Changes)
}

/// Entry of the console binary `livingdocs-cli`: shells wait for it, so `sync` prints its
/// outcome and exit code where it was typed; it never opens the window. Typed by a person, its
/// `sync` looks at the notebook even with nothing changed.
pub fn run_without_window() {
    launch(cli::parse_without_window(&command_line()), Reach::Notebook)
}

fn command_line() -> Vec<std::ffi::OsString> {
    std::env::args_os().skip(1).collect()
}

fn launch(launch: Launch, reach: Reach) {
    let context = || tauri::generate_context!();
    match launch {
        Launch::Window => {
            let mut context = context();
            let data_dir = DataDir::of_launch(&context.config().identifier)
                .unwrap_or_else(|refusal| refuse_window(&refusal));
            data_dir.apply_to(context.config_mut());
            read_pdfs_in_child(data_dir.path());
            run_window(context, data_dir)
        }
        Launch::Sync { root } => {
            let exit = sync_without_window(&root, &context().config().identifier, reach);
            std::process::exit(exit.code())
        }
        Launch::PdfPages => {
            let served =
                livingdocs_core::pdf::serve_child(&mut std::io::stdin(), &mut std::io::stdout());
            std::process::exit(if served.is_ok() { 0 } else { 1 })
        }
        Launch::Usage => {
            eprintln!("{}", cli::USAGE);
            std::process::exit(HeadlessExit::Usage.code())
        }
    }
}

/// Client PDFs are read by this executable run as a child with a memory limit. Without a path
/// to it the child cannot start, and every PDF is refused rather than read in this process.
/// Refusals are remembered in `data_dir`.
fn read_pdfs_in_child(data_dir: &Path) {
    let exe = std::env::current_exe().unwrap_or_default();
    let reader = livingdocs_core::pdf::ChildReader::new(exe);
    livingdocs_core::pdf::read_in_child(reader.with_refusals(data_dir.join(PDF_REFUSALS_FILE)));
}

const PDF_REFUSALS_FILE: &str = "pdf-refusals.json";

/// Ends a launch of the window that has no folder for its data. The release build has no console,
/// so the reason is shown in a system message as well.
fn refuse_window(refusal: &str) -> ! {
    eprintln!("{refusal}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("LivingDocs не запущен")
        .set_description(refusal)
        .show();
    std::process::exit(HeadlessExit::NotSynced.code())
}

/// Opens the configured windows with their profile in a chosen data folder; the usual profile
/// Tauri gives them itself.
fn open_windows(app: &tauri::App, profile: &Path) -> tauri::Result<()> {
    for window in &app.config().app.windows {
        WebviewWindowBuilder::from_config(app, window)?
            .data_directory(profile.to_path_buf())
            .build()?;
    }
    Ok(())
}

fn run_window(context: tauri::Context<tauri::Wry>, data_dir: DataDir) {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let state = Arc::new(AppState::new(data_dir.path()));
            AppState::run_auto_sync(Arc::clone(&state));
            AppState::run_keepalive(Arc::clone(&state));
            app.manage(state);
            app.manage(tray::TrayState::default());
            if let Some(profile) = data_dir.window_profile() {
                open_windows(app, profile)?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::default_project_root,
            commands::open_test_project,
            commands::reset_test_project,
            commands::running_operation,
            commands::remember_project,
            commands::open_project,
            commands::knowledge_status,
            commands::accounts,
            commands::check_login,
            commands::restore_login,
            commands::log_in_notebook,
            commands::sync,
            commands::notebook_freshness,
            commands::project_files,
            commands::open_file,
            commands::document_source,
            commands::readable_text,
            commands::format_settings,
            commands::document_changes,
            commands::save_document,
            commands::original_versions,
            commands::version_changes,
            commands::restore_version,
            commands::open_citation,
            commands::open_place,
            commands::compare_report,
            commands::file_problems,
            commands::last_background_sync,
            commands::discussion,
            commands::ask_in_discussion,
            commands::chat_question,
            commands::keep_decisions,
            commands::chats,
            commands::create_chat,
            commands::rename_chat,
            commands::archive_chat,
            commands::delete_chat,
            commands::start_chats_over,
            commands::changed_files,
            commands::summarize_project,
            commands::discussion_step,
            commands::draft_document,
            commands::draftable_documents,
            commands::write_draft,
            commands::propose_edits,
            commands::propose_task_edits,
            commands::cancel_edits,
            commands::write_edits,
            commands::analyze,
            commands::analysis_state,
            commands::infographic,
            commands::podcast,
            commands::video,
            commands::media_state,
            commands::media_generating,
            commands::media_failure,
            commands::media_supported,
            commands::project_feed,
            commands::delete_feed_item,
            commands::cancel_creation,
            commands::creations_running,
            commands::finished_draft,
            commands::forget_draft,
            commands::summary_failure,
            commands::draft_failure,
            commands::rename_feed_item,
            commands::feed_folder,
            commands::open_created,
            commands::get_consent,
            commands::set_consent,
            commands::get_edit_model_consent,
            commands::set_edit_model_consent,
            commands::project_layers,
            commands::set_files_layer,
            commands::mark_layers_again,
            commands::get_settings,
            commands::save_settings,
            tray::hide_to_tray,
            tray::tray_podcast_state,
            tray::show_window
        ])
        .run(context)
        .expect("error while running tauri application");
}

fn sync_without_window(root: &Path, identifier: &str, reach: Reach) -> HeadlessExit {
    let data_dir = match DataDir::of_launch(identifier) {
        Ok(data_dir) => data_dir,
        Err(refusal) => {
            eprintln!("{refusal}");
            return HeadlessExit::NotSynced;
        }
    };
    read_pdfs_in_child(data_dir.path());
    let run = AppState::new(data_dir.path()).sync_in_background(root, reach);
    if run.exit == HeadlessExit::Synced {
        println!("{}", run.report);
    } else {
        eprintln!("{}", run.report);
    }
    run.exit
}

#[cfg(test)]
mod tests {
    use std::fs;

    use livingdocs_core::composer::{
        BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome, compose,
    };

    use super::read_pdfs_in_child;

    /// The child is this test binary, which does not answer as the app does: a refused brief
    /// shows it was sent to a child of this executable instead of being read here, and the
    /// refusal is remembered in the data folder given, never in the real one.
    #[test]
    fn client_pdfs_are_sent_to_a_child_of_this_executable() {
        let project = tempfile::tempdir().unwrap();
        let data_dir = tempfile::tempdir().unwrap();
        let originals = project.path().join("docs/client/originals");
        fs::create_dir_all(&originals).unwrap();
        fs::write(
            project.path().join("docs/client/project.md"),
            "# Общие требования\n",
        )
        .unwrap();
        fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.pdf"
            ),
            originals.join("brief.pdf"),
        )
        .unwrap();

        read_pdfs_in_child(data_dir.path());
        let outcomes = compose(&BuildContext {
            repo: project.path(),
            project: "LivingDocs",
            built_at: chrono::Local::now().fixed_offset(),
            max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
            max_pdf_reading: DEFAULT_MAX_PDF_READING,
            commit_label: &|_| "abc1234".into(),
        });

        let warnings: Vec<_> = outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                PackageOutcome::Ready(package) if package.name == "Документация заказчика" => {
                    Some(package.warnings.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            warnings,
            vec![vec![
                "docs/client/originals/brief.pdf — чтение прервано: файл исчерпал память или \
                 стек, файл пропущен"
                    .to_string()
            ]]
        );
        let refusals = fs::read_to_string(data_dir.path().join("pdf-refusals.json"))
            .expect("the brief's refusal is not remembered in the data folder");
        assert!(refusals.contains("\"Exhausted\""), "{refusals}");
    }
}
