//! Opening a project file for the window, as the notebook got it, with a cited fragment marked.
//!
//! Only files the composer puts into the notebook can be opened, read through the same
//! redaction. A citation is found by letters and digits alone: the notebook quotes its own
//! rendering of the source, without Markdown and with lines joined, so neither its text nor its
//! character offsets match the file byte for byte.

use std::path::Path;

use chrono::DateTime;
use serde::Serialize;

use crate::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, PackageOutcome, compose, read_document,
};
use crate::package::PackageKind;
use crate::sync::{SyncError, project_key};

/// A quote longer than this is anchored by its start and end, so an edit in its middle still
/// leaves it found.
const ANCHOR_CHARS: usize = 40;

/// The file's text split around the marked fragment; `marked` is `None` when nothing is marked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentView {
    pub path: String,
    pub kind: PackageKind,
    pub before: String,
    pub marked: Option<String>,
    pub after: String,
}

/// A catalog file with the package it goes to the notebook in.
struct CatalogFile {
    package: String,
    path: String,
}

/// A file of `package` read as the notebook got it, with the byte range of a cited fragment.
pub(crate) struct Found {
    pub path: String,
    pub file_text: String,
    pub start: usize,
    pub end: usize,
}

impl Found {
    /// First and last line of the fragment, 1-based; `end` is exclusive and never a line break,
    /// since a fragment ends on a letter or digit.
    pub(crate) fn lines(&self) -> (usize, usize) {
        let line_at = |at: usize| self.file_text[..at].matches('\n').count() + 1;
        (line_at(self.start), line_at(self.end))
    }
}

/// Every file of every ready package, the way a sync would compose them now; composed once and
/// searched for as many citations as needed.
pub(crate) struct Catalog<'a> {
    root: &'a Path,
    files: Vec<CatalogFile>,
}

impl<'a> Catalog<'a> {
    pub(crate) fn load(root: &'a Path) -> Result<Self, SyncError> {
        project_key(root)?;
        let no_commit = |_: &[String]| String::new();
        let outcomes = compose(&BuildContext {
            repo: root,
            project: "",
            built_at: DateTime::UNIX_EPOCH.fixed_offset(),
            max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
            commit_label: &no_commit,
        });
        let files = outcomes
            .into_iter()
            .filter_map(|outcome| match outcome {
                PackageOutcome::Ready(package) => Some(package),
                _ => None,
            })
            .flat_map(|package| {
                let name = package.name;
                package
                    .document_files
                    .into_iter()
                    .map(move |path| CatalogFile {
                        package: name.clone(),
                        path,
                    })
            })
            .collect();
        Ok(Self { root, files })
    }

    /// The first file of `package`, in catalog order, that holds `cited_text`.
    pub(crate) fn find(&self, package: &str, cited_text: &str) -> Result<Option<Found>, SyncError> {
        for file in self.files_of(package) {
            let text = self.read(file)?;
            if let Some((start, end)) = locate(&text, cited_text) {
                return Ok(Some(Found {
                    path: file.path.clone(),
                    file_text: text,
                    start,
                    end,
                }));
            }
        }
        Ok(None)
    }

    fn files_of<'s>(&'s self, package: &'s str) -> impl Iterator<Item = &'s CatalogFile> {
        self.files
            .iter()
            .filter(move |file| file.package == package)
    }

    fn read(&self, file: &CatalogFile) -> Result<String, SyncError> {
        read_document(self.root, &file.path)
            .map_err(|_| SyncError::NotInNotebook(file.path.clone()))
    }
}

pub fn open_file(root: &Path, path: &str) -> Result<DocumentView, SyncError> {
    let catalog = Catalog::load(root)?;
    let file = catalog
        .files
        .iter()
        .find(|file| file.path == path)
        .ok_or_else(|| SyncError::NotInNotebook(path.to_string()))?;
    Ok(unmarked(file, catalog.read(file)?))
}

/// Opens the file of `package` that holds `cited_text`, marked; when none does any longer, the
/// package's first file unmarked.
pub fn open_citation(
    root: &Path,
    package: &str,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    let catalog = Catalog::load(root)?;
    if let Some(found) = catalog.find(package, cited_text)? {
        return Ok(DocumentView {
            path: found.path,
            kind: PackageKind::of(package),
            before: found.file_text[..found.start].to_string(),
            marked: Some(found.file_text[found.start..found.end].to_string()),
            after: found.file_text[found.end..].to_string(),
        });
    }
    let file = catalog
        .files_of(package)
        .next()
        .ok_or_else(|| SyncError::NotInNotebook(package.to_string()))?;
    Ok(unmarked(file, catalog.read(file)?))
}

fn unmarked(file: &CatalogFile, text: String) -> DocumentView {
    DocumentView {
        kind: PackageKind::of(&file.package),
        path: file.path.clone(),
        before: text,
        marked: None,
        after: String::new(),
    }
}

/// Byte range in `text` of the fragment whose letters and digits are those of `cited`.
fn locate(text: &str, cited: &str) -> Option<(usize, usize)> {
    let (haystack, spans) = letters_and_digits(text);
    let (needle, _) = letters_and_digits(cited);
    if needle.is_empty() {
        return None;
    }
    if let Some(at) = find(&haystack, &needle, 0) {
        return Some((spans[at].0, spans[at + needle.len() - 1].1));
    }
    if needle.len() <= ANCHOR_CHARS * 2 {
        return None;
    }
    let head = &needle[..ANCHOR_CHARS];
    let tail = &needle[needle.len() - ANCHOR_CHARS..];
    let start = find(&haystack, head, 0)?;
    let tail_at = find(&haystack, tail, start + ANCHOR_CHARS)?;
    Some((spans[start].0, spans[tail_at + ANCHOR_CHARS - 1].1))
}

/// Lowercased letters and digits of `text`, each with its byte span in `text`.
fn letters_and_digits(text: &str) -> (Vec<char>, Vec<(usize, usize)>) {
    text.char_indices()
        .filter(|(_, ch)| ch.is_alphanumeric())
        .map(|(at, ch)| {
            (
                ch.to_lowercase().next().unwrap_or(ch),
                (at, at + ch.len_utf8()),
            )
        })
        .unzip()
}

fn find(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if from >= haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}
