//! Feed: everything made in the project, gathered anew from where each kind is kept, so a file
//! deleted outside the app is simply no longer there: media in the app's data, mismatch reports
//! and summaries in the project, documents from the remarks of every chat.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::composer::stays_inside;
use crate::discussion::{FileDiscussionStore, RemarkKind};
use crate::document::{DocumentView, ViewKind};
use crate::media::MediaStore;
use crate::provider::MediaKind;
use crate::report_files::{self, REPORTS_DIR, minute_order};
use crate::summary_files::{self, SUMMARIES_DIR};
use crate::sync::{SyncError, project_key};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedKind {
    Infographic,
    Podcast,
    Video,
    Report,
    Summary,
    Document,
}

impl From<MediaKind> for FeedKind {
    fn from(kind: MediaKind) -> Self {
        match kind {
            MediaKind::Infographic => Self::Infographic,
            MediaKind::Podcast => Self::Podcast,
            MediaKind::Video => Self::Video,
        }
    }
}

impl FeedKind {
    fn is_media(self) -> bool {
        matches!(self, Self::Infographic | Self::Podcast | Self::Video)
    }
}

/// One thing made in the project. `path` is the media file's own path, or the file's path
/// relative to the project; `at` is when it was made (RFC 3339, local time); `chat` is the chat a
/// summary or a document came from, while that chat is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedItem {
    pub kind: FeedKind,
    pub path: String,
    pub at: String,
    pub chat: Option<String>,
    pub deletable: bool,
}

/// Everything made in the project, newest first. A record of chats that cannot be read leaves out
/// the documents and the chats of summaries, not the rest: the chat tells of the damage itself.
pub fn project_feed(
    root: &Path,
    media: &MediaStore,
    discussions: &FileDiscussionStore,
) -> Result<Vec<FeedItem>, SyncError> {
    let key = project_key(root)?;
    let chats = discussions.chat_remarks(&key).unwrap_or_default();
    let summary_chats: HashMap<&str, &str> = chats
        .iter()
        .flat_map(|(id, remarks)| {
            remarks
                .iter()
                .filter(|remark| remark.kind == RemarkKind::Summary)
                .filter_map(move |remark| Some((remark.file.as_deref()?, id.as_str())))
        })
        .collect();

    let mut items: Vec<(DateTime<FixedOffset>, FeedItem)> = Vec::new();
    for kept in media.list(&key) {
        let at = local_of(kept.made_at);
        items.push((
            at,
            FeedItem {
                kind: kept.kind.into(),
                path: kept.path.display().to_string(),
                at: at.to_rfc3339(),
                chat: None,
                deletable: true,
            },
        ));
    }
    for (dir, kind) in [
        (REPORTS_DIR, FeedKind::Report),
        (SUMMARIES_DIR, FeedKind::Summary),
    ] {
        for (at, path) in saved_in(root, dir) {
            let chat = summary_chats.get(path.as_str()).map(ToString::to_string);
            items.push((
                at,
                FeedItem {
                    kind,
                    path,
                    at: at.to_rfc3339(),
                    chat,
                    deletable: true,
                },
            ));
        }
    }
    let mut documents: HashMap<String, (DateTime<FixedOffset>, String)> = HashMap::new();
    for (id, remarks) in &chats {
        for remark in remarks
            .iter()
            .filter(|remark| remark.kind == RemarkKind::Document)
        {
            let Ok(at) = DateTime::parse_from_rfc3339(&remark.at) else {
                continue;
            };
            let later = documents
                .get(&remark.text)
                .is_none_or(|(earlier, _)| at > *earlier);
            if later {
                documents.insert(remark.text.clone(), (at, id.clone()));
            }
        }
    }
    for (path, (at, chat)) in documents {
        if !stays_inside(root, &path) || !root.join(&path).is_file() {
            continue;
        }
        items.push((
            at,
            FeedItem {
                kind: FeedKind::Document,
                path,
                at: at.to_rfc3339(),
                chat: Some(chat),
                deletable: false,
            },
        ));
    }
    items.sort_by(|(left, _), (right, _)| right.cmp(left));
    Ok(items.into_iter().map(|(_, item)| item).collect())
}

/// The Markdown files saved under minute names in `dir`, with the minute each is named by; none
/// when the folder is not there or leads outside the project.
fn saved_in(root: &Path, dir: &str) -> Vec<(DateTime<FixedOffset>, String)> {
    if !stays_inside(root, dir) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root.join(dir)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".md")?;
            let (minute, _) = minute_order(stem)?;
            Some((local_minute(minute)?, format!("{dir}/{name}")))
        })
        .collect()
}

fn local_minute(minute: NaiveDateTime) -> Option<DateTime<FixedOffset>> {
    Local
        .from_local_datetime(&minute)
        .earliest()
        .map(|at| at.fixed_offset())
}

fn local_of(time: SystemTime) -> DateTime<FixedOffset> {
    DateTime::<Local>::from(time).fixed_offset()
}

const NOT_IN_FEED: &str = "Этого нет в ленте проекта";
const DOCUMENT_STAYS: &str = "Документ из ленты не удаляется — он часть проекта";

/// Deletes one thing of the feed: a media file from the app's data, a report's two files or a
/// summary's file from the project. A document stays, and so does anything the feed does not
/// hold: the path comes from the window.
pub fn delete_feed_item(
    root: &Path,
    media: &MediaStore,
    kind: FeedKind,
    path: &str,
) -> Result<(), SyncError> {
    let key = project_key(root)?;
    if kind.is_media() {
        return media.delete(&key, Path::new(path));
    }
    match kind {
        FeedKind::Document => Err(SyncError::Refused(DOCUMENT_STAYS.to_string())),
        FeedKind::Report => {
            held(root, path, report_files::is_report(path))?;
            let json = format!("{}.json", path.trim_end_matches(".md"));
            match fs::remove_file(root.join(&json)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(not_deleted(&json, &error));
                }
                _ => {}
            }
            remove(root, path)
        }
        _ => {
            held(root, path, summary_files::is_summary(path))?;
            remove(root, path)
        }
    }
}

/// The report or summary at `path` as saved, whole and unmarked.
pub fn open_created(root: &Path, kind: FeedKind, path: &str) -> Result<DocumentView, SyncError> {
    project_key(root)?;
    let text = match kind {
        FeedKind::Report => {
            held(root, path, report_files::is_report(path))?;
            report_files::report_markdown(root, path)?
        }
        FeedKind::Summary => {
            held(root, path, summary_files::is_summary(path))?;
            fs::read_to_string(root.join(path))
                .map_err(|error| SyncError::Refused(format!("{path} не прочитан: {error}")))?
                .trim_start_matches('\u{feff}')
                .to_string()
        }
        _ => return Err(SyncError::Refused(NOT_IN_FEED.to_string())),
    };
    Ok(DocumentView {
        path: path.to_string(),
        kind: ViewKind::Report,
        page: None,
        before: text,
        marked: None,
        after: String::new(),
    })
}

/// Refuses a path that is not named as the feed's files of its kind are, or is reached through a
/// link out of the project.
fn held(root: &Path, path: &str, named_so: bool) -> Result<(), SyncError> {
    if named_so && stays_inside(root, path) {
        Ok(())
    } else {
        Err(SyncError::Refused(NOT_IN_FEED.to_string()))
    }
}

fn remove(root: &Path, path: &str) -> Result<(), SyncError> {
    fs::remove_file(root.join(path)).map_err(|error| not_deleted(path, &error))
}

fn not_deleted(path: &str, error: &io::Error) -> SyncError {
    SyncError::Refused(format!("{path} не удалён: {error}"))
}
