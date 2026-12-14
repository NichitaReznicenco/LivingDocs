mod common;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};
use common::write;
use livingdocs_core::discussion::{FileDiscussionStore, read_discussion};
use livingdocs_core::document::ViewKind;
use livingdocs_core::feed::{
    FeedFolder, FeedItem, FeedKind, delete_feed_item, feed_folder, open_created, project_feed,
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
