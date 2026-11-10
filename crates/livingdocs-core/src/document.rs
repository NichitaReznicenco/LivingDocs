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
    BuildContext, CODE_PACKAGE_PREFIX, DEFAULT_MAX_PACKAGE_BYTES, PackageOutcome, compose,
    read_document, reads_artifacts,
};
use crate::sync::{SyncError, project_key};

/// A quote longer than this is anchored by its start and end, so an edit in its middle still
/// leaves it found.
const ANCHOR_CHARS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    Docs,
    Code,
}

/// The file's text split around the marked fragment; `marked` is `None` when nothing is marked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentView {
    pub path: String,
    pub kind: DocumentKind,
    pub before: String,
    pub marked: Option<String>,
    pub after: String,
}

/// A catalog file with the package it goes to the notebook in.
struct CatalogFile {
    package: String,
    path: String,
}

pub fn open_file(
    root: &Path,
    artifacts: Option<&Path>,
    path: &str,
) -> Result<DocumentView, SyncError> {
    let file = catalog(root, artifacts)?
        .into_iter()
        .find(|file| file.path == path)
        .ok_or_else(|| SyncError::NotInNotebook(path.to_string()))?;
    let text = read(root, artifacts, &file)?;
    Ok(unmarked(file, text))
}

/// Opens the file of `package` that holds `cited_text`, marked; when none does any longer, the
/// package's first file unmarked.
pub fn open_citation(
    root: &Path,
    artifacts: Option<&Path>,
    package: &str,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    let files: Vec<CatalogFile> = catalog(root, artifacts)?
        .into_iter()
        .filter(|file| file.package == package)
        .collect();
    let mut first = None;
    for file in files {
        let text = read(root, artifacts, &file)?;
        if let Some((start, end)) = locate(&text, cited_text) {
            return Ok(DocumentView {
                path: file.path,
                kind: kind_of(package),
                before: text[..start].to_string(),
                marked: Some(text[start..end].to_string()),
                after: text[end..].to_string(),
            });
        }
        first.get_or_insert((file, text));
    }
    let (file, text) = first.ok_or_else(|| SyncError::NotInNotebook(package.to_string()))?;
    Ok(unmarked(file, text))
}

fn kind_of(package: &str) -> DocumentKind {
    if package.starts_with(CODE_PACKAGE_PREFIX) {
        DocumentKind::Code
    } else {
        DocumentKind::Docs
    }
}

fn unmarked(file: CatalogFile, text: String) -> DocumentView {
    DocumentView {
        kind: kind_of(&file.package),
        path: file.path,
        before: text,
        marked: None,
        after: String::new(),
    }
}

/// Every file of every ready package, the way a sync would compose them now.
fn catalog(root: &Path, artifacts: Option<&Path>) -> Result<Vec<CatalogFile>, SyncError> {
    project_key(root)?;
    let no_commit = |_: &[String]| String::new();
    let outcomes = compose(&BuildContext {
        repo: root,
        artifacts,
        project: "",
        built_at: DateTime::UNIX_EPOCH.fixed_offset(),
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        commit_label: &no_commit,
    });
    Ok(outcomes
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
        .collect())
}

fn read(root: &Path, artifacts: Option<&Path>, file: &CatalogFile) -> Result<String, SyncError> {
    let base = if reads_artifacts(&file.package) {
        artifacts.ok_or_else(|| SyncError::NotInNotebook(file.path.clone()))?
    } else {
        root
    };
    read_document(base, &file.path).map_err(|_| SyncError::NotInNotebook(file.path.clone()))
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
