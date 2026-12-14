mod common;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};
use common::write;
use livingdocs_core::discussion::{FileDiscussionStore, read_discussion};
use livingdocs_core::document::ViewKind;
use livingdocs_core::feed::{
    FeedFolder, FeedItem, FeedKind, delete_feed_item, feed_folder, open_created, project_feed,
    rename_feed_item,
};
use livingdocs_core::media::MediaStore;
use livingdocs_core::store_file::project_key_name;
use livingdocs_core::sync::{SyncError, project_key};
use serde_json::json;

const REPORT: &str = "docs/mismatches/2026-12-09-1000.md";
const REPORT_JSON: &str = "docs/mismatches/2026-12-09-1000.json";
const SUMMARY: &str = "docs/summaries/2026-12-09-1100.md";
const DECISION: &str = "docs/decision.md";
const ADR: &str = "docs/adr/0002-feed.md";
const SUMMARY_TEXT: &str =
    "# Сводка проекта\n\n- Составлена: 2026-12-09 11:00 +02:00\n\nВсё сделано.\n";

/// A project with a report, a summary kept in chat 2, documents written from both chats and two
/// media files, each made at its own local time.
struct App {
    _dir: tempfile::TempDir,
    root: PathBuf,
    media: MediaStore,
    discussions: FileDiscussionStore,
    discussions_dir: PathBuf,
}

/// The machine's local time, as files of the feed are named by it.
fn local(time: &str) -> DateTime<FixedOffset> {
    let naive = NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M:%S").unwrap();
    Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap()
        .fixed_offset()
}

fn remark(kind: &str, text: &str, at: &str, file: Option<&str>) -> serde_json::Value {
    let mut remark = json!({
        "kind": kind,
        "text": text,
        "citations": [],
        "at": local(at).to_rfc3339(),
    });
    if let Some(file) = file {
        remark["file"] = json!(file);
    }
    remark
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(&root, "CONTEXT.md", "# Глоссарий\n");
    write(&root, REPORT, "# Отчёт о несоответствиях\n");
    write(&root, REPORT_JSON, "{}");
    write(&root, SUMMARY, SUMMARY_TEXT);
    write(&root, DECISION, "# Решение\n");
    write(&root, ADR, "# ADR\n");
    let data = dir.path().join("data");
    let media = MediaStore::new(data.join("media"));
    let discussions_dir = data.join("discussions");
    let app = App {
        media,
        discussions: FileDiscussionStore::new(&discussions_dir),
        discussions_dir,
        root,
        _dir: dir,
    };
    let folder = app.media_dir();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("video-2026-12-08-183000.mp4"), b"video").unwrap();
    fs::write(folder.join("podcast-2026-12-09-090000.m4a"), b"podcast").unwrap();
    app.write_chats(json!([
        {
            "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
            "archived": false,
            "remarks": [
                remark("question", "Что решили?", "2026-12-09T07:59:00", None),
                remark("document", DECISION, "2026-12-09T08:00:00", None),
            ]
        },
        {
            "id": "2", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
            "archived": true,
            "remarks": [
                remark("document", ADR, "2026-12-07T10:00:00", None),
                remark("summary", "Всё сделано [1].", "2026-12-09T11:00:00", Some(SUMMARY)),
            ]
        }
    ]));
    app
}

impl App {
    fn key(&self) -> PathBuf {
        project_key(&self.root).unwrap()
    }

    fn media_dir(&self) -> PathBuf {
        self.media.dir(&self.key())
    }

    fn media_path(&self, name: &str) -> String {
        self.media_dir().join(name).display().to_string()
    }

    fn write_chats(&self, chats: serde_json::Value) {
        let name = project_key_name(&self.key());
        fs::create_dir_all(&self.discussions_dir).unwrap();
        fs::write(
            self.discussions_dir.join(format!("{name}.chats.json")),
            serde_json::to_string(&json!({ "next_id": 2, "chats": chats })).unwrap(),
        )
        .unwrap();
    }

    fn feed(&self) -> Vec<FeedItem> {
        project_feed(&self.root, &self.media, &self.discussions).unwrap()
    }

    /// The feed as (kind, path, chat, deletable).
    fn shown(&self) -> Vec<(FeedKind, String, Option<String>, bool)> {
        self.feed()
            .into_iter()
            .map(|item| (item.kind, item.path, item.chat, item.deletable))
            .collect()
    }

    fn delete(&self, kind: FeedKind, path: &str) -> Result<(), SyncError> {
        delete_feed_item(&self.root, &self.media, &self.discussions, kind, path)
    }

    fn rename(&self, kind: FeedKind, path: &str, name: &str) -> Result<String, SyncError> {
        rename_feed_item(
            &self.root,
            &self.media,
            &self.discussions,
            &[&self.discussions],
            kind,
            path,
            name,
        )
    }

    fn at_of(&self, path: &str) -> String {
        self.feed()
            .into_iter()
            .find(|item| item.path == path)
            .map(|item| item.at)
            .unwrap_or_else(|| panic!("{path} is not in the feed: {:?}", self.shown()))
    }

    fn remove(&self, relative: &str) {
        fs::remove_file(self.root.join(relative)).unwrap();
    }
}

fn chat(id: &str) -> Option<String> {
    Some(id.to_string())
}

#[test]
fn the_feed_gathers_media_reports_summaries_and_documents_of_every_chat_newest_first() {
    let app = app();

    assert_eq!(
        app.shown(),
        vec![
            (FeedKind::Summary, SUMMARY.to_string(), chat("2"), true),
            (FeedKind::Report, REPORT.to_string(), None, true),
            (
                FeedKind::Podcast,
                app.media_path("podcast-2026-12-09-090000.m4a"),
                None,
                true
            ),
            (FeedKind::Document, DECISION.to_string(), chat("1"), true),
            (
                FeedKind::Video,
                app.media_path("video-2026-12-08-183000.mp4"),
                None,
                true
            ),
            (FeedKind::Document, ADR.to_string(), chat("2"), true),
        ]
    );
    let times: Vec<String> = app.feed().into_iter().map(|item| item.at).collect();
    assert_eq!(times[0], local("2026-12-09T11:00:00").to_rfc3339());
    assert_eq!(times[1], local("2026-12-09T10:00:00").to_rfc3339());
    assert_eq!(times[4], local("2026-12-08T18:30:00").to_rfc3339());
}

#[test]
fn every_item_of_the_feed_carries_its_size_in_bytes() {
    let app = app();

    let sizes: Vec<(FeedKind, serde_json::Value)> = app
        .feed()
        .into_iter()
        .map(|item| {
            (
                item.kind,
                serde_json::to_value(&item).unwrap()["size"].clone(),
            )
        })
        .collect();

    assert_eq!(
        sizes,
        vec![
            (FeedKind::Summary, json!(SUMMARY_TEXT.len())),
            (FeedKind::Report, json!("# Отчёт о несоответствиях\n".len())),
            (FeedKind::Podcast, json!(7)),
            (FeedKind::Document, json!("# Решение\n".len())),
            (FeedKind::Video, json!(5)),
            (FeedKind::Document, json!("# ADR\n".len())),
        ]
    );
}

#[cfg(windows)]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(unix)]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// The feed never reaches a file through a link, so no size or deletion ever touches a target: a
/// link to a share would make Windows log in there.
#[test]
fn a_document_reached_through_a_link_is_left_out_of_the_feed() {
    let app = app();
    let link = "docs/linked.md";
    if let Err(error) = symlink_file(&app.root.join(DECISION), &app.root.join(link)) {
        eprintln!("skipped: no link could be made here: {error}");
        return;
    }
    app.write_chats(json!([{
        "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [remark("document", link, "2026-12-09T08:00:00", None)]
    }]));

    assert!(app.feed().iter().all(|item| item.path != link));
}

#[test]
fn an_item_of_unknown_size_is_sent_without_one() {
    let item = FeedItem {
        kind: FeedKind::Video,
        path: "video.mp4".to_string(),
        at: local("2026-12-09T08:00:00").to_rfc3339(),
        chat: None,
        deletable: true,
        size: None,
    };

    assert_eq!(serde_json::to_value(&item).unwrap().get("size"), None);
}

#[test]
fn files_deleted_outside_the_app_leave_the_feed_without_an_error() {
    let app = app();
    app.remove(REPORT);
    app.remove(SUMMARY);
    app.remove(DECISION);
    fs::remove_file(app.media_dir().join("podcast-2026-12-09-090000.m4a")).unwrap();

    let kinds: Vec<FeedKind> = app.feed().into_iter().map(|item| item.kind).collect();

    assert_eq!(kinds, vec![FeedKind::Video, FeedKind::Document]);
}

#[test]
fn a_project_with_nothing_made_has_an_empty_feed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Empty");
    write(&root, "CONTEXT.md", "# Глоссарий\n");

    let feed = project_feed(
        &root,
        &MediaStore::new(dir.path().join("media")),
        &FileDiscussionStore::new(dir.path().join("discussions")),
    )
    .unwrap();

    assert_eq!(feed, Vec::new());
}

#[test]
fn a_document_written_twice_is_listed_once_at_its_latest() {
    let app = app();
    app.write_chats(json!([{
        "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [
            remark("document", DECISION, "2026-12-08T08:00:00", None),
            remark("document", DECISION, "2026-12-09T12:00:00", None),
        ]
    }]));

    let documents: Vec<FeedItem> = app
        .feed()
        .into_iter()
        .filter(|item| item.kind == FeedKind::Document)
        .collect();

    assert_eq!(documents.len(), 1, "{documents:?}");
    assert_eq!(documents[0].at, local("2026-12-09T12:00:00").to_rfc3339());
}

const RENAMED_SUMMARY: &str = "docs/summaries/Итоги недели.md";
const RENAMED_REPORT: &str = "docs/mismatches/Аудит.md";

fn item_of(app: &App, path: &str) -> Option<(FeedKind, String, Option<String>)> {
    app.feed()
        .into_iter()
        .find(|item| item.path == path)
        .map(|item| (item.kind, item.at, item.chat))
}

#[test]
fn a_renamed_summary_is_listed_at_the_time_written_in_it_with_its_chat() {
    let app = app();
    fs::rename(app.root.join(SUMMARY), app.root.join(RENAMED_SUMMARY)).unwrap();
    app.write_chats(json!([{
        "id": "2", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [remark("summary", "Всё сделано.", "2026-12-09T11:00:00", Some(RENAMED_SUMMARY))]
    }]));

    assert_eq!(
        item_of(&app, RENAMED_SUMMARY),
        Some((
            FeedKind::Summary,
            DateTime::parse_from_rfc3339("2026-12-09T11:00:00+02:00")
                .unwrap()
                .to_rfc3339(),
            chat("2")
        ))
    );
}

#[test]
fn a_renamed_summary_without_its_time_is_listed_at_its_file_time() {
    let app = app();
    write(
        &app.root,
        RENAMED_SUMMARY,
        "# Сводка проекта\n\nБез даты.\n",
    );
    let modified: DateTime<Local> = fs::metadata(app.root.join(RENAMED_SUMMARY))
        .unwrap()
        .modified()
        .unwrap()
        .into();

    let (kind, at, _) = item_of(&app, RENAMED_SUMMARY).unwrap();

    assert_eq!(kind, FeedKind::Summary);
    assert_eq!(at, modified.fixed_offset().to_rfc3339());
}

#[test]
fn a_renamed_report_is_listed_at_the_time_its_json_was_started() {
    let app = app();
    fs::rename(app.root.join(REPORT), app.root.join(RENAMED_REPORT)).unwrap();
    write(
        &app.root,
        "docs/mismatches/Аудит.json",
        r#"{"started_at": "2026-12-08T07:45:00+02:00"}"#,
    );

    assert_eq!(
        item_of(&app, RENAMED_REPORT),
        Some((
            FeedKind::Report,
            DateTime::parse_from_rfc3339("2026-12-08T07:45:00+02:00")
                .unwrap()
                .to_rfc3339(),
            None
        ))
    );
}

#[test]
fn markdown_without_its_json_among_reports_is_not_a_report() {
    let app = app();
    write(&app.root, "docs/mismatches/README.md", "# Отчёты\n");
    write(&app.root, "docs/mismatches/Битый.md", "# Отчёт\n");
    write(&app.root, "docs/mismatches/Битый.json", "{не json");

    assert_eq!(item_of(&app, "docs/mismatches/README.md"), None);
    assert_eq!(item_of(&app, "docs/mismatches/Битый.md"), None);
}

#[test]
fn deleting_a_report_removes_both_of_its_files() {
    let app = app();

    app.delete(FeedKind::Report, REPORT).unwrap();

    assert!(!app.root.join(REPORT).exists());
    assert!(!app.root.join(REPORT_JSON).exists());
    assert!(app.feed().iter().all(|item| item.kind != FeedKind::Report));
}

#[test]
fn deleting_a_summary_removes_its_file_and_its_remark_is_marked() {
    let app = app();

    app.delete(FeedKind::Summary, SUMMARY).unwrap();

    assert!(!app.root.join(SUMMARY).exists());
    let remarks = read_discussion(&app.root, &app.discussions.chat("2"))
        .unwrap()
        .remarks;
    let summary = remarks.last().unwrap();
    assert_eq!(summary.text, "Всё сделано [1].");
    assert!(summary.file_deleted);
}

#[test]
fn deleting_media_removes_its_file_from_the_app_data() {
    let app = app();
    let video = app.media_path("video-2026-12-08-183000.mp4");

    app.delete(FeedKind::Video, &video).unwrap();

    assert!(!Path::new(&video).exists());
    assert!(app.feed().iter().all(|item| item.kind != FeedKind::Video));
}

#[test]
fn a_document_of_the_feed_is_deleted_from_the_project() {
    let app = app();

    app.delete(FeedKind::Document, DECISION).unwrap();

    assert!(!app.root.join(DECISION).exists());
    assert!(app.feed().iter().all(|item| item.path != DECISION));
    assert!(app.root.join(ADR).is_file());
}

#[test]
fn a_document_the_feed_does_not_hold_or_outside_the_project_is_refused() {
    let app = app();
    let outside = app.root.parent().unwrap().join("outside.md");
    fs::write(&outside, "# Чужой файл\n").unwrap();
    app.write_chats(json!([{
        "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [
            remark("document", DECISION, "2026-12-09T08:00:00", None),
            remark("document", "../outside.md", "2026-12-09T08:01:00", None),
        ]
    }]));

    for path in ["CONTEXT.md", "docs/../CONTEXT.md", "../outside.md"] {
        let result = app.delete(FeedKind::Document, path);
        assert!(
            matches!(result, Err(SyncError::Refused(_))),
            "{path}: {result:?}"
        );
    }
    assert!(app.root.join("CONTEXT.md").is_file());
    assert!(outside.is_file());
}

#[test]
fn deleting_what_the_feed_does_not_hold_is_refused_and_touches_nothing() {
    let app = app();

    for (kind, path) in [
        (FeedKind::Summary, DECISION),
        (FeedKind::Report, "CONTEXT.md"),
        (FeedKind::Summary, "docs/summaries/../../CONTEXT.md"),
        (FeedKind::Report, "docs/mismatches/../decision.md"),
        (FeedKind::Video, "CONTEXT.md"),
    ] {
        let result = app.delete(kind, path);
        assert!(
            matches!(result, Err(SyncError::Refused(_))),
            "{kind:?} {path}: {result:?}"
        );
    }
    assert!(app.root.join("CONTEXT.md").is_file());
    assert!(app.root.join(DECISION).is_file());
}

fn folder_of(app: &App, kind: FeedKind, path: &str) -> Result<FeedFolder, SyncError> {
    feed_folder(&app.root, &app.media, &app.discussions, kind, path)
}

fn files_of(folder: &FeedFolder) -> Vec<(&str, Option<u64>)> {
    folder
        .files
        .iter()
        .map(|file| (file.name.as_str(), file.size))
        .collect()
}

#[test]
fn the_folder_of_an_item_lists_its_plain_files_with_sizes_by_name() {
    let app = app();
    write(&app.root, "docs/summaries/notes.txt", "abc");
    write(
        &app.root,
        "docs/summaries/old/2026-12-01-0900.md",
        "# Старая\n",
    );

    let summaries = folder_of(&app, FeedKind::Summary, SUMMARY).unwrap();
    let podcast = app.media_path("podcast-2026-12-09-090000.m4a");
    let media = folder_of(&app, FeedKind::Podcast, &podcast).unwrap();

    assert_eq!(
        summaries.path,
        app.root
            .join("docs")
            .join("summaries")
            .display()
            .to_string()
    );
    assert_eq!(
        files_of(&summaries),
        vec![
            ("2026-12-09-1100.md", Some(SUMMARY_TEXT.len() as u64)),
            ("notes.txt", Some(3)),
        ]
    );
    assert_eq!(media.path, app.media_dir().display().to_string());
    assert_eq!(
        files_of(&media),
        vec![
            ("podcast-2026-12-09-090000.m4a", Some(7)),
            ("video-2026-12-08-183000.mp4", Some(5)),
        ]
    );
}

#[test]
fn the_folder_of_what_the_feed_does_not_hold_is_refused() {
    let app = app();

    for (kind, path) in [
        (FeedKind::Summary, DECISION),
        (FeedKind::Document, "CONTEXT.md"),
        (FeedKind::Video, "CONTEXT.md"),
    ] {
        let result = folder_of(&app, kind, path);
        assert!(
            matches!(result, Err(SyncError::Refused(_))),
            "{kind:?} {path}: {result:?}"
        );
    }
}

#[test]
fn the_folder_of_a_document_named_out_of_the_project_is_refused() {
    let app = app();
    fs::write(app.root.parent().unwrap().join("outside.md"), "# Чужой\n").unwrap();
    app.write_chats(json!([{
        "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [remark("document", "../outside.md", "2026-12-09T08:00:00", None)]
    }]));

    let result = folder_of(&app, FeedKind::Document, "../outside.md");

    assert!(matches!(result, Err(SyncError::Refused(_))), "{result:?}");
}

#[test]
fn a_summary_opens_whole() {
    let app = app();

    let summary = open_created(&app.root, FeedKind::Summary, SUMMARY).unwrap();

    assert_eq!(summary.path, SUMMARY);
    assert_eq!(summary.kind, ViewKind::Report);
    assert_eq!(summary.before, SUMMARY_TEXT);
    assert_eq!(summary.marked, None);
}

#[test]
fn a_report_is_not_opened_as_a_document_since_the_window_compares_it() {
    let app = app();

    let result = open_created(&app.root, FeedKind::Report, REPORT);

    assert!(matches!(result, Err(SyncError::Refused(_))), "{result:?}");
}

#[test]
fn opening_a_file_that_is_not_a_summary_is_refused() {
    let app = app();

    let result = open_created(&app.root, FeedKind::Summary, DECISION);

    assert!(matches!(result, Err(SyncError::Refused(_))), "{result:?}");
}

fn citation_of_report(path: &str) -> serde_json::Value {
    json!({
        "number": 1, "package": null, "kind": null, "commit": null, "built_at": null,
        "cited_text": "пункт 1", "page": null, "report": { "path": path, "lines": null }
    })
}

#[test]
fn renaming_media_renames_its_file_and_keeps_its_time() {
    let app = app();
    let video = app.media_path("video-2026-12-08-183000.mp4");
    let before = app.at_of(&video);

    let renamed = app
        .rename(FeedKind::Video, &video, "Демо для заказчика")
        .unwrap();

    assert_eq!(renamed, app.media_path("Демо для заказчика.mp4"));
    assert!(!Path::new(&video).exists());
    assert_eq!(fs::read(&renamed).unwrap(), b"video");
    assert_eq!(app.at_of(&renamed), before);
}

#[test]
fn renaming_a_summary_renames_its_file_and_its_chat_follows() {
    let app = app();
    // The app writes the name and «Составлена:» from one moment; so does this summary, in the
    // machine's own zone, whatever it is.
    let text = format!(
        "# Сводка проекта\n\n- Составлена: {}\n\nВсё сделано.\n",
        local("2026-12-09T11:00:00").format("%Y-%m-%d %H:%M %:z")
    );
    write(&app.root, SUMMARY, &text);
    let before = app.at_of(SUMMARY);

    let renamed = app
        .rename(FeedKind::Summary, SUMMARY, "Итоги недели")
        .unwrap();

    assert_eq!(renamed, RENAMED_SUMMARY);
    assert!(!app.root.join(SUMMARY).exists());
    assert_eq!(
        fs::read_to_string(app.root.join(RENAMED_SUMMARY)).unwrap(),
        text
    );
    assert_eq!(app.at_of(RENAMED_SUMMARY), before);
    assert_eq!(
        item_of(&app, RENAMED_SUMMARY).unwrap().2,
        chat("2"),
        "the feed still finds the chat"
    );
    let remarks = read_discussion(&app.root, &app.discussions.chat("2"))
        .unwrap()
        .remarks;
    let summary = remarks.last().unwrap();
    assert_eq!(summary.file.as_deref(), Some(RENAMED_SUMMARY));
    assert!(!summary.file_deleted);
}

#[test]
fn renaming_a_report_renames_both_files_and_summaries_citing_it_follow() {
    let app = app();
    write(
        &app.root,
        REPORT_JSON,
        &json!({ "started_at": local("2026-12-09T10:00:00").to_rfc3339() }).to_string(),
    );
    let mut summary = remark(
        "summary",
        "Сверка нашла [1].",
        "2026-12-09T11:00:00",
        Some(SUMMARY),
    );
    summary["citations"] = json!([citation_of_report(REPORT)]);
    app.write_chats(json!([{
        "id": "2", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [summary]
    }]));
    let before = app.at_of(REPORT);

    let renamed = app.rename(FeedKind::Report, REPORT, "Аудит").unwrap();

    assert_eq!(renamed, RENAMED_REPORT);
    assert!(!app.root.join(REPORT).exists());
    assert!(!app.root.join(REPORT_JSON).exists());
    assert!(app.root.join("docs/mismatches/Аудит.json").is_file());
    assert_eq!(app.at_of(RENAMED_REPORT), before);
    let remarks = read_discussion(&app.root, &app.discussions.chat("2"))
        .unwrap()
        .remarks;
    let cited = remarks[0].citations[0].report.as_ref().unwrap();
    assert_eq!(cited.path, RENAMED_REPORT);
}

#[test]
fn renaming_a_document_renames_it_in_its_folder_and_its_chat_follows() {
    let app = app();

    let renamed = app
        .rename(FeedKind::Document, DECISION, "Решение по ленте")
        .unwrap();

    assert_eq!(renamed, "docs/Решение по ленте.md");
    assert!(!app.root.join(DECISION).exists());
    assert_eq!(
        fs::read_to_string(app.root.join(&renamed)).unwrap(),
        "# Решение\n"
    );
    assert_eq!(item_of(&app, &renamed).unwrap().2, chat("1"));
    let remarks = read_discussion(&app.root, &app.discussions.chat("1"))
        .unwrap()
        .remarks;
    assert_eq!(remarks[1].text, renamed);
}

#[test]
fn renaming_to_the_name_it_has_changes_nothing() {
    let app = app();

    let renamed = app
        .rename(FeedKind::Summary, SUMMARY, " 2026-12-09-1100 ")
        .unwrap();

    assert_eq!(renamed, SUMMARY);
    assert!(app.root.join(SUMMARY).is_file());
}

#[test]
fn a_name_that_differs_only_in_case_renames_the_file_itself() {
    let app = app();
    write(&app.root, "docs/summaries/Итоги.md", SUMMARY_TEXT);

    let renamed = app
        .rename(FeedKind::Summary, "docs/summaries/Итоги.md", "ИТОГИ")
        .unwrap();

    assert_eq!(renamed, "docs/summaries/ИТОГИ.md");
    assert!(item_of(&app, "docs/summaries/ИТОГИ.md").is_some());
}

fn refusal(result: Result<String, SyncError>) -> String {
    match result {
        Err(SyncError::Refused(message)) => message,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_bad_name_is_refused_with_its_reason_and_touches_nothing() {
    let app = app();
    let mut cases: Vec<(String, String)> = vec![
        (String::new(), "Введите название".to_string()),
        ("   ".to_string(), "Введите название".to_string()),
        (
            "Итоги.".to_string(),
            "Название не может кончаться точкой".to_string(),
        ),
    ];
    for symbol in ['/', '\\', ':', '*', '?', '"', '«', '»', '<', '>', '|'] {
        cases.push((
            format!("Итоги {symbol} неделя"),
            format!("Название не может содержать {symbol}"),
        ));
    }

    for (name, reason) in cases {
        assert_eq!(
            refusal(app.rename(FeedKind::Summary, SUMMARY, &name)),
            reason,
            "{name:?}"
        );
    }
    assert!(app.root.join(SUMMARY).is_file());
}

#[test]
fn a_name_taken_in_the_folder_is_refused_whatever_its_case() {
    let app = app();
    write(&app.root, "docs/summaries/Занято.md", "# Другая\n");
    write(&app.root, "docs/mismatches/Аудит.json", "{}");
    fs::write(app.media_dir().join("Демо.mp4"), b"other").unwrap();
    let video = app.media_path("video-2026-12-08-183000.mp4");

    for (kind, path, name, folder) in [
        (
            FeedKind::Summary,
            SUMMARY,
            "Занято",
            "docs/summaries".to_string(),
        ),
        (
            FeedKind::Summary,
            SUMMARY,
            "занято",
            "docs/summaries".to_string(),
        ),
        (
            FeedKind::Report,
            REPORT,
            "аудит",
            "docs/mismatches".to_string(),
        ),
        (
            FeedKind::Video,
            video.as_str(),
            "Демо",
            app.media_dir().display().to_string(),
        ),
    ] {
        assert_eq!(
            refusal(app.rename(kind, path, name)),
            format!("В {folder} уже есть «{name}» — выберите другое"),
            "{kind:?} {name}"
        );
    }
    assert!(app.root.join(SUMMARY).is_file());
    assert!(app.root.join(REPORT).is_file());
    assert!(app.root.join(REPORT_JSON).is_file());
    assert_eq!(fs::read(&video).unwrap(), b"video");
}

#[test]
fn renaming_what_the_feed_does_not_hold_is_refused_and_touches_nothing() {
    let app = app();

    for (kind, path) in [
        (FeedKind::Summary, DECISION),
        (FeedKind::Document, "CONTEXT.md"),
        (FeedKind::Report, "docs/mismatches/../decision.md"),
        (FeedKind::Video, "CONTEXT.md"),
    ] {
        assert_eq!(
            refusal(app.rename(kind, path, "Новое")),
            "Этого нет в ленте проекта",
            "{kind:?} {path}"
        );
    }
    assert!(app.root.join("CONTEXT.md").is_file());
    assert!(app.root.join(DECISION).is_file());
}

#[test]
fn renaming_follows_the_chats_of_every_provider() {
    let app = app();
    let other_dir = app
        .discussions_dir
        .parent()
        .unwrap()
        .join("other-discussions");
    let other = FileDiscussionStore::new(&other_dir);
    let name = project_key_name(&app.key());
    fs::create_dir_all(&other_dir).unwrap();
    fs::write(
        other_dir.join(format!("{name}.chats.json")),
        serde_json::to_string(&json!({ "next_id": 1, "chats": [{
            "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
            "archived": false,
            "remarks": [remark("summary", "Сводка другого провайдера.", "2026-12-09T11:00:00", Some(SUMMARY))]
        }] }))
        .unwrap(),
    )
    .unwrap();

    let renamed = rename_feed_item(
        &app.root,
        &app.media,
        &app.discussions,
        &[&app.discussions, &other],
        FeedKind::Summary,
        SUMMARY,
        "Итоги недели",
    )
    .unwrap();

    for store in [&app.discussions, &other] {
        let chat = if std::ptr::eq(store, &other) {
            "1"
        } else {
            "2"
        };
        let remarks = read_discussion(&app.root, &store.chat(chat))
            .unwrap()
            .remarks;
        assert_eq!(
            remarks.last().unwrap().file.as_deref(),
            Some(renamed.as_str())
        );
    }
}

#[test]
fn a_report_whose_name_ends_in_md_keeps_its_own_json_when_renamed_and_deleted() {
    let app = app();
    let started = json!({ "started_at": local("2026-12-08T07:45:00").to_rfc3339() }).to_string();
    write(&app.root, "docs/mismatches/Итоги.md.md", "# Отчёт\n");
    write(&app.root, "docs/mismatches/Итоги.md.json", &started);

    let renamed = app
        .rename(FeedKind::Report, "docs/mismatches/Итоги.md.md", "Аудит")
        .unwrap();

    assert_eq!(renamed, RENAMED_REPORT);
    assert!(app.root.join("docs/mismatches/Аудит.json").is_file());
    assert!(!app.root.join("docs/mismatches/Итоги.md.json").exists());

    app.rename(FeedKind::Report, RENAMED_REPORT, "Итоги.md")
        .unwrap();
    app.delete(FeedKind::Report, "docs/mismatches/Итоги.md.md")
        .unwrap();
    assert!(!app.root.join("docs/mismatches/Итоги.md.json").exists());
}

#[test]
fn a_report_named_by_its_minute_without_its_json_is_refused_with_its_reason() {
    let app = app();
    app.remove(REPORT_JSON);

    assert_eq!(
        refusal(app.rename(FeedKind::Report, REPORT, "Аудит")),
        "У сверки нет файла 2026-12-09-1000.json — без него её не переименовать"
    );
    assert!(app.root.join(REPORT).is_file());
}

#[test]
fn a_renamed_report_is_listed_at_the_minute_it_was_started() {
    let app = app();
    fs::rename(app.root.join(REPORT), app.root.join(RENAMED_REPORT)).unwrap();
    write(
        &app.root,
        "docs/mismatches/Аудит.json",
        r#"{"started_at": "2026-12-08T07:45:31.250+02:00"}"#,
    );

    assert_eq!(
        app.at_of(RENAMED_REPORT),
        DateTime::parse_from_rfc3339("2026-12-08T07:45:00+02:00")
            .unwrap()
            .to_rfc3339()
    );
}

#[test]
fn a_document_without_an_extension_is_renamed_as_typed() {
    let app = app();
    write(&app.root, "Dockerfile", "FROM rust\n");
    app.write_chats(json!([{
        "id": "1", "title": null, "created_at": local("2026-12-07T09:00:00").to_rfc3339(),
        "archived": false,
        "remarks": [remark("document", "Dockerfile", "2026-12-09T08:00:00", None)]
    }]));

    let renamed = app
        .rename(FeedKind::Document, "Dockerfile", "Dockerfile.dev")
        .unwrap();

    assert_eq!(renamed, "Dockerfile.dev");
    assert!(app.root.join("Dockerfile.dev").is_file());
    assert!(!app.root.join("Dockerfile").exists());
}
