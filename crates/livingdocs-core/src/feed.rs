//! Feed: everything made in the project, gathered anew from where each kind is kept, so a file
//! deleted outside the app is simply no longer there: media in the app's data, mismatch reports
//! and summaries in the project, documents from the remarks of every chat.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, FixedOffset, Local};
use serde::{Deserialize, Serialize};

use crate::composer::stays_inside;
use crate::discussion::{FileDiscussionStore, RemarkKind};
use crate::document::{DocumentView, ViewKind};
use crate::media::MediaStore;
use crate::provider::MediaKind;
use crate::report_files::{self, REPORTS_DIR};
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
/// summary or a document came from, while that chat is there; `size` is the file's length in
/// bytes, left out when it cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedItem {
    pub kind: FeedKind,
    pub path: String,
    pub at: String,
    pub chat: Option<String>,
    pub deletable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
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
                size: size_of(&kept.path),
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
        for (at, path) in saved_in(root, dir, kind) {
            let chat = summary_chats.get(path.as_str()).map(ToString::to_string);
            items.push((
                at,
                FeedItem {
                    kind,
                    size: size_of(&root.join(&path)),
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
                size: size_of(&root.join(&path)),
                path,
                at: at.to_rfc3339(),
                chat: Some(chat),
                deletable: true,
            },
        ));
    }
    items.sort_by(|(left, _), (right, _)| right.cmp(left));
    Ok(items.into_iter().map(|(_, item)| item).collect())
}

/// The reports or summaries saved in `dir`, with the time each was made: named by its minute or
/// renamed in the feed. None when the folder is not there or leads outside the project.
fn saved_in(root: &Path, dir: &str, kind: FeedKind) -> Vec<(DateTime<FixedOffset>, String)> {
    if !stays_inside(root, dir) {
        return Vec::new();
    }
    let folder = root.join(dir);
    let Ok(entries) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".md")?;
            let at = match kind {
                FeedKind::Report => report_files::report_started(&folder, stem)?,
                _ => summary_files::asked_at(&entry.path())?,
            };
            Some((at, format!("{dir}/{name}")))
        })
        .collect()
}

/// The length of a plain file, read off the entry itself: a link is never followed.
fn size_of(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()
        .filter(fs::Metadata::is_file)
        .map(|metadata| metadata.len())
}

fn local_of(time: SystemTime) -> DateTime<FixedOffset> {
    DateTime::<Local>::from(time).fixed_offset()
}

const NOT_IN_FEED: &str = "Этого нет в ленте проекта";

/// Deletes one thing of the feed: a media file from the app's data, a report's two files, a
/// summary's or a document's file from the project. Anything the feed does not hold stays: the
/// path comes from the window.
pub fn delete_feed_item(
    root: &Path,
    media: &MediaStore,
    discussions: &FileDiscussionStore,
    kind: FeedKind,
    path: &str,
) -> Result<(), SyncError> {
    let key = project_key(root)?;
    if kind.is_media() {
        return media.delete(&key, Path::new(path));
    }
    match kind {
        FeedKind::Document => {
            let listed = project_feed(root, media, discussions)?
                .iter()
                .any(|item| item.kind == FeedKind::Document && item.path == path);
            held(root, path, listed && plain_relative(path))?;
            remove(root, path)
        }
        FeedKind::Report => {
            held(root, path, report_files::is_report(root, path))?;
            let json = report_json(path);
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

/// Symbols a name of the feed may not hold: Windows refuses most of them in a file name, and the
/// quotes would break the window's «…» around it.
const NOT_IN_NAME: [char; 11] = ['/', '\\', ':', '*', '?', '"', '«', '»', '<', '>', '|'];

/// Renames the file of one thing of the feed to `name` with its extension kept, in its own
/// folder: a report's `.json` goes with it, and the chats that name it follow in `every_chats`,
/// the records of every provider, since the project's files are theirs alike. `discussions` are
/// the chats the feed is read with. Returns its new path, as the feed gives paths. A name that is bad or taken in the folder, whatever its case,
/// is refused with the reason, and so is anything the feed does not hold; nothing changes then.
pub fn rename_feed_item(
    root: &Path,
    media: &MediaStore,
    discussions: &FileDiscussionStore,
    every_chats: &[&FileDiscussionStore],
    kind: FeedKind,
    path: &str,
    name: &str,
) -> Result<String, SyncError> {
    let key = project_key(root)?;
    let item = project_feed(root, media, discussions)?
        .into_iter()
        .find(|item| item.kind == kind && item.path == path)
        .filter(|_| kind.is_media() || (plain_relative(path) && stays_inside(root, path)))
        .ok_or_else(|| SyncError::Refused(NOT_IN_FEED.to_string()))?;
    let name = valid_name(name)?;
    let old = if kind.is_media() {
        PathBuf::from(path)
    } else {
        root.join(path)
    };
    let (Some(folder), Some(old_name)) =
        (old.parent(), old.file_name().and_then(|name| name.to_str()))
    else {
        return Err(SyncError::Refused(NOT_IN_FEED.to_string()));
    };
    let new_name = match old.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => format!("{name}.{extension}"),
        None => name.to_string(),
    };
    if new_name == old_name {
        return Ok(path.to_string());
    }
    let shown_folder = match Path::new(path).parent() {
        Some(parent) if !kind.is_media() => parent.to_string_lossy().replace('\\', "/"),
        _ => folder.display().to_string(),
    };
    let mut moves = vec![(old_name.to_string(), new_name.clone())];
    if kind == FeedKind::Report {
        let json = report_json(old_name);
        if !report_files::plain_file(&folder.join(&json)) {
            return Err(SyncError::Refused(format!(
                "У сверки нет файла {json} — без него её не переименовать"
            )));
        }
        moves.insert(0, (json, format!("{name}.json")));
    }
    for (from, to) in &moves {
        if taken(folder, from, to) {
            return Err(SyncError::Refused(format!(
                "В {shown_folder} уже есть «{name}» — выберите другое"
            )));
        }
    }
    if kind.is_media() {
        keep_made_at(&old, &item.at);
    }
    move_all(folder, &moves)?;
    let new_path = if kind.is_media() {
        folder.join(&new_name).display().to_string()
    } else if shown_folder.is_empty() {
        new_name.clone()
    } else {
        format!("{shown_folder}/{new_name}")
    };
    if kind.is_media() {
        return Ok(new_path);
    }
    for (done, chats) in every_chats.iter().enumerate() {
        if let Err(error) = chats.rebind_file(&key, path, &new_path) {
            for chats in &every_chats[..done] {
                let _ = chats.rebind_file(&key, &new_path, path);
            }
            let back: Vec<(String, String)> = moves
                .iter()
                .rev()
                .map(|(from, to)| (to.clone(), from.clone()))
                .collect();
            let _ = move_all(folder, &back);
            return Err(error.into());
        }
    }
    Ok(new_path)
}

/// The `.json` beside a report's Markdown file: one `.md` comes off, however its name ends.
fn report_json(markdown: &str) -> String {
    format!("{}.json", markdown.strip_suffix(".md").unwrap_or(markdown))
}

/// Media renamed is listed at the time its file was last written: that time becomes the one the
/// feed shows now, read off its old name, so the card stays where it was. A file that refuses it
/// keeps its own time.
fn keep_made_at(file: &Path, at: &str) {
    let Ok(at) = DateTime::parse_from_rfc3339(at) else {
        return;
    };
    if let Ok(opened) = fs::File::options().write(true).open(file) {
        let _ = opened.set_modified(at.into());
    }
}

/// The name as typed, without the spaces around it, or why it cannot name a file.
fn valid_name(name: &str) -> Result<&str, SyncError> {
    let name = name.trim();
    let refuse = |reason: String| Err(SyncError::Refused(reason));
    if name.is_empty() {
        return refuse("Введите название".to_string());
    }
    if let Some(symbol) = name.chars().find(|symbol| NOT_IN_NAME.contains(symbol)) {
        return refuse(format!("Название не может содержать {symbol}"));
    }
    if name.chars().any(char::is_control) {
        return refuse("Название не может содержать управляющие символы".to_string());
    }
    if name.ends_with('.') {
        return refuse("Название не может кончаться точкой".to_string());
    }
    Ok(name)
}

/// Whether another entry of `folder` already has the name `to`, whatever its case: the file
/// renamed (`from`) may take its own name in another case.
fn taken(folder: &Path, from: &str, to: &str) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    let to = to.to_lowercase();
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .any(|name| name != from && name.to_lowercase() == to)
}

/// Renames each file of `folder` in turn; on a failure the ones already renamed go back.
fn move_all(folder: &Path, moves: &[(String, String)]) -> Result<(), SyncError> {
    for (done, (from, to)) in moves.iter().enumerate() {
        if let Err(error) = fs::rename(folder.join(from), folder.join(to)) {
            for (from, to) in moves[..done].iter().rev() {
                let _ = fs::rename(folder.join(to), folder.join(from));
            }
            return Err(SyncError::Refused(format!(
                "{from} не переименован: {error}"
            )));
        }
    }
    Ok(())
}

/// A plain file of a folder; `size` is left out when it cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderFile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// The folder a thing of the feed lies in: its full path and its plain files by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedFolder {
    pub path: String,
    pub files: Vec<FolderFile>,
}

/// The folder of a thing the feed holds, read off its entries: links and folders in it are left
/// out and never followed. Anything else is refused, as the path comes from the window.
pub fn feed_folder(
    root: &Path,
    media: &MediaStore,
    discussions: &FileDiscussionStore,
    kind: FeedKind,
    path: &str,
) -> Result<FeedFolder, SyncError> {
    let listed = project_feed(root, media, discussions)?
        .iter()
        .any(|item| item.kind == kind && item.path == path);
    if !(listed && (kind.is_media() || plain_relative(path))) {
        return Err(SyncError::Refused(NOT_IN_FEED.to_string()));
    }
    let parent = Path::new(path)
        .parent()
        .ok_or_else(|| SyncError::Refused(NOT_IN_FEED.to_string()))?;
    let folder = if kind.is_media() {
        parent.to_path_buf()
    } else {
        parent
            .components()
            .fold(root.to_path_buf(), |folder, part| folder.join(part))
    };
    let entries = fs::read_dir(&folder).map_err(|error| {
        SyncError::Refused(format!("{} не прочитана: {error}", folder.display()))
    })?;
    let mut files: Vec<FolderFile> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            Some(FolderFile {
                name: entry.file_name().into_string().ok()?,
                size: entry.metadata().ok().map(|metadata| metadata.len()),
            })
        })
        .collect();
    files.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(FeedFolder {
        path: folder.display().to_string(),
        files,
    })
}

/// The summary at `path` as saved, whole and unmarked. A report is not opened here: the window
/// shows it as a comparison (`report_comparison`).
pub fn open_created(root: &Path, kind: FeedKind, path: &str) -> Result<DocumentView, SyncError> {
    project_key(root)?;
    let text = match kind {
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

/// A path of names only: no root, drive or `..` that could lead out of the project.
fn plain_relative(path: &str) -> bool {
    Path::new(path)
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
}

fn remove(root: &Path, path: &str) -> Result<(), SyncError> {
    fs::remove_file(root.join(path)).map_err(|error| not_deleted(path, &error))
}

fn not_deleted(path: &str, error: &io::Error) -> SyncError {
    SyncError::Refused(format!("{path} не удалён: {error}"))
}
