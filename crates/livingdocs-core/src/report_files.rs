//! Mismatch reports kept in the project: `docs/mismatches/<YYYY-MM-DD-HHMM>.md` for people and
//! a `.json` of the same name for the window, both written whole or not at all. Renamed in the
//! feed, the pair keeps one name and the `.json` tells when the report was started.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone, Timelike};

use crate::analysis::{MismatchKind, MismatchReport, PairState, Place, SavedReport};
use crate::citing;
use crate::composer::stays_inside;
use crate::document::{self, DocumentView};
use crate::git::{OUTSIDE_GIT, UNCOMMITTED_SUFFIX};
use crate::store_file::write_new;
use crate::sync::{SyncError, project_key};

pub const REPORTS_DIR: &str = "docs/mismatches";
/// A report is named by the minute its analysis started: "2026-11-08-0346"; a summary by the
/// minute it was asked.
pub(crate) const MINUTE_NAME: &str = "%Y-%m-%d-%H%M";
const MINUTE_NAME_LEN: usize = "2026-11-08-0346".len();
/// The second report of a minute is "-2"; the first has no suffix.
const FIRST_SUFFIX: u32 = 2;

/// Writes both files under a name no report has yet and returns the Markdown file's path,
/// relative to the root. Both go to temp files first and are renamed only once both are written,
/// so a failure leaves no new report and touches no earlier one.
pub(crate) fn save(
    root: &Path,
    report: &MismatchReport,
    started_at: DateTime<FixedOffset>,
) -> Result<String, SyncError> {
    write_pair(root, report, started_at).map_err(SyncError::ReportNotSaved)
}

fn write_pair(
    root: &Path,
    report: &MismatchReport,
    started_at: DateTime<FixedOffset>,
) -> io::Result<String> {
    if !stays_inside(root, REPORTS_DIR) {
        return Err(io::Error::other(format!(
            "{REPORTS_DIR} ведёт по ссылке за пределы проекта"
        )));
    }
    let dir = root.join(REPORTS_DIR);
    fs::create_dir_all(&dir)?;
    let json = serde_json::to_string_pretty(report).map_err(io::Error::other)?;
    let markdown = markdown(report, started_at);
    let name = free_stem(
        &dir,
        &started_at.format(MINUTE_NAME).to_string(),
        &["md", "json"],
    );
    let (json_path, md_path) = (
        dir.join(format!("{name}.json")),
        dir.join(format!("{name}.md")),
    );
    let (json_temp, md_temp) = (
        dir.join(format!("{name}.json.tmp")),
        dir.join(format!("{name}.md.tmp")),
    );
    let forget_temps = || {
        let _ = fs::remove_file(&json_temp);
        let _ = fs::remove_file(&md_temp);
    };
    write_new(&json_temp, json.as_bytes())
        .and_then(|()| write_new(&md_temp, markdown.as_bytes()))
        .and_then(|()| fs::rename(&json_temp, &json_path))
        .inspect_err(|_| forget_temps())?;
    fs::rename(&md_temp, &md_path).inspect_err(|_| {
        let _ = fs::remove_file(&json_path);
        forget_temps();
    })?;
    Ok(format!("{REPORTS_DIR}/{name}.md"))
}

/// `base`, or `base-2`, `base-3`… when a file of that minute is already there with any of
/// `extensions`.
pub(crate) fn free_stem(dir: &Path, base: &str, extensions: &[&str]) -> String {
    let taken = |name: &str| {
        extensions
            .iter()
            .any(|extension| fs::symlink_metadata(dir.join(format!("{name}.{extension}"))).is_ok())
    };
    if !taken(base) {
        return base.to_string();
    }
    (FIRST_SUFFIX..)
        .map(|suffix| format!("{base}-{suffix}"))
        .find(|name| !taken(name))
        .expect("some suffix is free")
}

const NO_KIND: &str = "Вид не определён";

/// The commit, marked as package headers mark theirs when the notebook got uncommitted edits.
fn commit_line(report: &MismatchReport) -> String {
    match &report.commit {
        None => OUTSIDE_GIT.to_string(),
        Some(sha) if report.uncommitted => format!("{sha}{UNCOMMITTED_SUFFIX}"),
        Some(sha) => sha.clone(),
    }
}

/// The report as people read it without the app: when and on which commit it ran, then every
/// pair of layers with its items and their exact lines.
fn markdown(report: &MismatchReport, started_at: DateTime<FixedOffset>) -> String {
    markdown_started(report, &started_at.format(STARTED_FORMAT).to_string())
}

const STARTED_FORMAT: &str = "%Y-%m-%d %H:%M %:z";

/// The report read back, worded as it was saved; a start that is not RFC 3339 is shown as kept.
pub(crate) fn saved_markdown(report: &MismatchReport) -> String {
    let started = DateTime::parse_from_rfc3339(&report.started_at).map_or_else(
        |_| report.started_at.clone(),
        |started| started.format(STARTED_FORMAT).to_string(),
    );
    markdown_started(report, &started)
}

fn markdown_started(report: &MismatchReport, started: &str) -> String {
    let mut out = String::from("# Отчёт о несоответствиях\n\n");
    let _ = writeln!(out, "- Запуск: {started}");
    let _ = writeln!(out, "- Коммит: {}", commit_line(report));
    if !report.warnings.is_empty() {
        out.push_str("\n## Предупреждения синхронизации\n\n");
        for warning in &report.warnings {
            let _ = writeln!(out, "- «{}»: {}", warning.package, warning.text);
        }
    }
    for pair in &report.pairs {
        let layers = format!("{} ↔ {}", pair.left.name(), pair.right.name());
        let _ = write!(out, "\n## {}\n\n", capitalized(&layers));
        match &pair.state {
            PairState::NoMismatches => out.push_str("Несоответствий нет.\n"),
            PairState::NotChecked { missing } => {
                let _ = writeln!(out, "Не проверена: {}.", missing.missing());
            }
            PairState::PackageFailed {
                package, reason, ..
            } => {
                let _ = writeln!(out, "Не проверена: пакет «{package}» не собран — {reason}.");
            }
            PairState::Checked { items } => {
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push('\n');
                    }
                    let kind = item.kind.map_or(NO_KIND, MismatchKind::label);
                    let _ = write!(
                        out,
                        "### {}. {kind}\n\nСлои: {layers}\n\n{}\n\n",
                        item.number, item.text
                    );
                    if item.places.is_empty() && item.unplaced.is_empty() {
                        out.push_str("Без точных строк.\n");
                        continue;
                    }
                    out.push_str("Точные строки:\n");
                    for place in &item.places {
                        let _ = writeln!(
                            out,
                            "- {}`{}` — {}",
                            footnote_marks(place),
                            place_label(place),
                            place.layer.name()
                        );
                    }
                    for layer in &item.unplaced {
                        let _ = writeln!(out, "- {}: место цитаты не найдено", layer.name());
                    }
                }
            }
        }
    }
    out
}

fn place_label(place: &Place) -> String {
    citing::lines_label(&place.path, place.line_from, place.line_to, place.page)
}

/// `[2, 5] ` for the footnotes of the item's text that led to `place`, so the numbers in the text
/// can be read without the window; nothing when there are none.
fn footnote_marks(place: &Place) -> String {
    if place.footnotes.is_empty() {
        return String::new();
    }
    let numbers: Vec<String> = place.footnotes.iter().map(u32::to_string).collect();
    format!("[{}] ", numbers.join(", "))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The newest report saved in the project, by the minute and suffix in its name rather than by
/// sorting names (`-2` sorts before `.json`), or, for a report renamed in the feed, by the start
/// its `.json` holds; other files are not reports. A report named by its minute that cannot be
/// read is an error naming its file, never skipped for an older one.
pub fn latest_report(root: &Path) -> Result<Option<SavedReport>, SyncError> {
    let dir = root.join(REPORTS_DIR);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(REPORTS_DIR.to_string(), error)),
    };
    let newest = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| {
            let stem = name.strip_suffix(".json")?;
            let started = match minute_order(stem) {
                Some((minute, suffix)) => (local_minute(minute)?, suffix),
                None if plain_file(&dir.join(format!("{stem}.md"))) => {
                    (started_at_of(&dir, stem)?, 0)
                }
                None => return None,
            };
            Some((started, stem.to_string()))
        })
        .max();
    let Some((_, stem)) = newest else {
        return Ok(None);
    };
    let json_path = format!("{REPORTS_DIR}/{stem}.json");
    if !stays_inside(root, &json_path) {
        return Err(unreadable(json_path, "это ссылка за пределы проекта"));
    }
    let text = fs::read_to_string(root.join(&json_path))
        .map_err(|error| unreadable(json_path.clone(), error))?;
    let report = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| unreadable(json_path, error))?;
    Ok(Some(SavedReport {
        path: format!("{REPORTS_DIR}/{stem}.md"),
        report,
    }))
}

/// Opens the report's Markdown file at `path`, as saved, with the fragment holding `cited_text`
/// marked; the whole report unmarked when it no longer holds it. A path that names no saved
/// report, or is reached through a link, is refused.
pub fn open_report_citation(
    root: &Path,
    path: &str,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    project_key(root)?;
    let text = report_markdown(root, path)?;
    Ok(document::report_view(path, text, cited_text))
}

/// The text of the report's Markdown file at `path`, relative to the project: only a report of
/// `REPORTS_DIR`, reached through no link, since the path may come from the window.
pub(crate) fn report_markdown(root: &Path, path: &str) -> Result<String, SyncError> {
    if !is_report(root, path) {
        return Err(unreadable(
            path.to_string(),
            "это не отчёт о несоответствиях",
        ));
    }
    if !stays_inside(root, path) {
        return Err(unreadable(
            path.to_string(),
            "это ссылка за пределы проекта",
        ));
    }
    let text =
        fs::read_to_string(root.join(path)).map_err(|error| unreadable(path.to_string(), error))?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

/// The report saved beside its Markdown file at `path`, as its `.json` holds it: only a report of
/// `REPORTS_DIR`, reached through no link, since the path comes from the window.
pub(crate) fn saved_report(root: &Path, path: &str) -> Result<MismatchReport, SyncError> {
    if !is_report(root, path) {
        return Err(unreadable(
            path.to_string(),
            "это не отчёт о несоответствиях",
        ));
    }
    let json_path = format!("{}.json", path.trim_end_matches(".md"));
    if !stays_inside(root, &json_path) {
        return Err(unreadable(json_path, "это ссылка за пределы проекта"));
    }
    let text = fs::read_to_string(root.join(&json_path))
        .map_err(|error| unreadable(json_path.clone(), error))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| unreadable(json_path, error))
}

/// Whether `path`, relative to the project, is a report's Markdown file: named by its minute, or
/// renamed in the feed with its `.json` beside it telling when it was started.
pub(crate) fn is_report(root: &Path, path: &str) -> bool {
    let dir = root.join(REPORTS_DIR);
    saved_stem(path, REPORTS_DIR).is_some_and(|stem| {
        minute_order(stem).is_some()
            || (plain_file(&dir.join(format!("{stem}.md"))) && started_at_of(&dir, stem).is_some())
    })
}

/// When the report of `stem` in `dir` was started: by its name, else by its `.json`, which a
/// report renamed in the feed needs beside it.
pub(crate) fn report_started(dir: &Path, stem: &str) -> Option<DateTime<FixedOffset>> {
    match minute_order(stem) {
        Some((minute, _)) => local_minute(minute),
        None => started_at_of(dir, stem),
    }
}

/// The minute of the start the report's `.json` holds, as a name by the minute tells it, so the
/// two order alike; `None` when it is not there or does not read as one.
fn started_at_of(dir: &Path, stem: &str) -> Option<DateTime<FixedOffset>> {
    #[derive(serde::Deserialize)]
    struct Started {
        started_at: String,
    }
    let json = dir.join(format!("{stem}.json"));
    if !plain_file(&json) {
        return None;
    }
    let text = fs::read_to_string(json).ok()?;
    let started: Started = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    DateTime::parse_from_rfc3339(&started.started_at)
        .ok()?
        .with_second(0)?
        .with_nanosecond(0)
}

/// The stem of a Markdown file right in `dir`, relative to the project: one plain name, nothing
/// that leads into another folder or out of this one.
pub(crate) fn saved_stem<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    let name = path.strip_prefix(dir)?.strip_prefix('/')?;
    let plain = !name.contains(['/', '\\']) && !matches!(name, "." | "..");
    name.strip_suffix(".md")
        .filter(|stem| plain && !stem.is_empty())
}

/// A plain file, told by its own entry: a link is never followed, since its target may be a share
/// Windows would log in to.
pub(crate) fn plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// A minute of a file's name as the machine's local time it was named by.
pub(crate) fn local_minute(minute: NaiveDateTime) -> Option<DateTime<FixedOffset>> {
    Local
        .from_local_datetime(&minute)
        .earliest()
        .map(|at| at.fixed_offset())
}

fn unreadable(path: String, reason: impl std::fmt::Display) -> SyncError {
    SyncError::ReportUnreadable {
        path,
        reason: reason.to_string(),
    }
}

/// "2026-11-08-0346" → (that minute, 1), "2026-11-08-0346-2" → (that minute, 2); `None` for a
/// name no report or summary is saved under.
pub(crate) fn minute_order(stem: &str) -> Option<(NaiveDateTime, u32)> {
    let minute = stem.get(..MINUTE_NAME_LEN)?;
    let started = NaiveDateTime::parse_from_str(minute, MINUTE_NAME).ok()?;
    let suffix = match &stem[MINUTE_NAME_LEN..] {
        "" => FIRST_SUFFIX - 1,
        rest => {
            let digits = rest.strip_prefix('-')?;
            if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            digits
                .parse()
                .ok()
                .filter(|&suffix| suffix >= FIRST_SUFFIX)?
        }
    };
    Some((started, suffix))
}
