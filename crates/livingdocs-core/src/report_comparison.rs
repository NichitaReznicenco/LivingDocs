//! A saved mismatch report with the files its places quote, as they read now, so the window can
//! show every item as a comparison of both sides.

use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::analysis::{MismatchReport, PairState, Place};
use crate::composer::stays_inside;
use crate::discussion::{ChatStore, read_discussion};
use crate::document::{Catalog, Found};
use crate::mismatches::{Mismatch, Verdict, mismatches_of};
use crate::sync::SyncError;
use crate::{draft_path, report_files};

/// The report at `path` with `files`, the text of every file (a PDF: every page) its places stand
/// in, each once, and `places_now`, where each place stands now: by pair, item and place, in the
/// report's order; a pair with no items has none. `mismatches` are its items gathered, the same
/// thing told of several pairs once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportComparison {
    pub path: String,
    pub report: MismatchReport,
    pub files: Vec<ComparedFile>,
    pub places_now: Vec<Vec<Vec<PlaceNow>>>,
    pub mismatches: Vec<ComparedMismatch>,
}

/// A mismatch, where each of its own places stands now, in their order, and the word standing on it
/// in the chat the report is opened from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComparedMismatch {
    pub mismatch: Mismatch,
    pub places_now: Vec<PlaceNow>,
    pub verdict: Option<Verdict>,
}

/// A file as the notebook gets it; for a PDF, `text` is the text of `page` alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComparedFile {
    pub path: String,
    pub page: Option<u32>,
    pub text: String,
}

/// Where a place's quote stands now. `Found` names its file in `files`, its lines, 1-based and
/// inclusive, and the quote's span in UTF-16 units of the file's text, as the window counts them;
/// `moved_from` keeps the saved lines when the quote stands elsewhere now. `Changed`: the file is
/// there but holds the quote no longer; `NotSent`: the file lies in the project, but no package
/// sends it now (its package did not build, or it could not be read); `Gone`: it is no longer in
/// the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PlaceNow {
    Found {
        file: usize,
        line_from: usize,
        line_to: usize,
        mark_from: usize,
        mark_to: usize,
        moved_from: Option<(usize, usize)>,
    },
    Changed,
    NotSent,
    Gone,
}

pub fn compare_report(root: &Path, path: &str) -> Result<ReportComparison, SyncError> {
    let report = report_files::saved_report(root, path)?;
    let catalog = Catalog::load(root)?;
    let mut files = Vec::new();
    let mut places_now = Vec::new();
    for pair in &report.pairs {
        let mut items_now = Vec::new();
        if let PairState::Checked { items } = &pair.state {
            for item in items {
                let mut item_now = Vec::new();
                for place in &item.places {
                    item_now.push(place_now(root, &catalog, place, &mut files));
                }
                items_now.push(item_now);
            }
        }
        places_now.push(items_now);
    }
    let mismatches = mismatches_of(&report)
        .into_iter()
        .map(|mismatch| ComparedMismatch {
            places_now: mismatch
                .places
                .iter()
                .map(|place| place_now(root, &catalog, place, &mut files))
                .collect(),
            mismatch,
            verdict: None,
        })
        .collect();
    Ok(ReportComparison {
        path: path.to_string(),
        report,
        files,
        places_now,
        mismatches,
    })
}

/// As `compare_report`, with what the chat has decided on each mismatch. A chat that cannot be read
/// leaves them undecided: it tells of its damage itself.
pub fn compare_report_in_chat(
    root: &Path,
    path: &str,
    chat: &ChatStore<'_>,
) -> Result<ReportComparison, SyncError> {
    let mut comparison = compare_report(root, path)?;
    if let Ok(discussion) = read_discussion(root, chat) {
        for compared in &mut comparison.mismatches {
            compared.verdict = discussion.verdict_on(&compared.mismatch).cloned();
        }
    }
    Ok(comparison)
}

/// Looked for in the file at the place's path, in whatever package sends it now; a file that
/// cannot be read now spoils only its own place.
fn place_now(
    root: &Path,
    catalog: &Catalog,
    place: &Place,
    files: &mut Vec<ComparedFile>,
) -> PlaceNow {
    let Some(package) = catalog.package_of(&place.path) else {
        return absent(root, &place.path);
    };
    let found = match catalog.find_place(package, place) {
        Ok(Some(found)) => found,
        Ok(None) => return PlaceNow::Changed,
        Err(_) => return absent(root, &place.path),
    };
    let (line_from, line_to) = found.lines();
    let utf16 = |at: usize| found.file_text[..at].encode_utf16().count();
    let (mark_from, mark_to) = (utf16(found.start), utf16(found.end));
    let moved = (found.page, line_from, line_to) != (place.page, place.line_from, place.line_to);
    let moved_from = moved.then_some((place.line_from, place.line_to));
    PlaceNow::Found {
        file: file_index(files, found),
        line_from,
        line_to,
        mark_from,
        mark_to,
        moved_from,
    }
}

/// A place no package sends now: `NotSent` while a plain file still lies at its path in the
/// project, looked at as it is, never through a link and never outside the root; `Gone` otherwise.
fn absent(root: &Path, path: &str) -> PlaceNow {
    let on_disk = draft_path::plain_relative(path)
        .ok()
        .filter(|relative| stays_inside(root, relative))
        .is_some_and(|relative| {
            fs::symlink_metadata(root.join(relative)).is_ok_and(|metadata| metadata.is_file())
        });
    if on_disk {
        PlaceNow::NotSent
    } else {
        PlaceNow::Gone
    }
}

/// The index of the found file (a PDF: its page) in `files`, added there when it is not yet.
fn file_index(files: &mut Vec<ComparedFile>, found: Found) -> usize {
    if let Some(at) = files
        .iter()
        .position(|file| file.path == found.path && file.page == found.page)
    {
        return at;
    }
    files.push(ComparedFile {
        path: found.path,
        page: found.page,
        text: found.file_text,
    });
    files.len() - 1
}
