//! Composer: builds packages from project documents.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use chrono::{DateTime, FixedOffset};

use crate::package::{Header, Package, content_hash, render};

pub const GLOSSARY_NAME: &str = "Глоссарий домена";
const GLOSSARY_FILE: &str = "CONTEXT.md";
const GLOSSARY_CONTENTS: &str = "глоссарий предметной области (CONTEXT.md)";
const BYTE_ORDER_MARK: char = '\u{feff}';

pub struct BuildContext<'a> {
    pub root: &'a Path,
    pub project: &'a str,
    pub built_at: DateTime<FixedOffset>,
    /// Commit label for the given package source files (relative to `root`).
    pub commit_label: &'a dyn Fn(&[String]) -> String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageOutcome {
    Ready(Package),
    Skipped { name: String, reason: String },
    Failed { name: String, reason: String },
}

impl PackageOutcome {
    pub fn name(&self) -> &str {
        match self {
            Self::Ready(package) => &package.name,
            Self::Skipped { name, .. } | Self::Failed { name, .. } => name,
        }
    }
}

pub fn compose(ctx: &BuildContext) -> Vec<PackageOutcome> {
    vec![glossary(ctx)]
}

fn glossary(ctx: &BuildContext) -> PackageOutcome {
    let body = match read_document(ctx.root, GLOSSARY_FILE) {
        Ok(body) => body,
        Err(DocumentProblem::Missing) => {
            return PackageOutcome::Skipped {
                name: GLOSSARY_NAME.into(),
                reason: format!("нет {GLOSSARY_FILE}"),
            };
        }
        Err(DocumentProblem::Unreadable(reason)) => {
            return PackageOutcome::Failed {
                name: GLOSSARY_NAME.into(),
                reason,
            };
        }
    };
    let document_files = vec![GLOSSARY_FILE.to_string()];
    let commit = (ctx.commit_label)(&document_files);
    let header = Header {
        project: ctx.project,
        contents: GLOSSARY_CONTENTS,
        commit: &commit,
        built_at: ctx.built_at,
    };
    PackageOutcome::Ready(Package {
        name: GLOSSARY_NAME.into(),
        document_files,
        text: render(&header, &body),
        content_hash: content_hash(&body),
    })
}

enum DocumentProblem {
    Missing,
    Unreadable(String),
}

fn read_document(root: &Path, relative: &str) -> Result<String, DocumentProblem> {
    let bytes = fs::read(root.join(relative)).map_err(|error| match error.kind() {
        ErrorKind::NotFound => DocumentProblem::Missing,
        _ => DocumentProblem::Unreadable(format!("не удалось прочитать {relative}: {error}")),
    })?;
    let text = String::from_utf8(bytes)
        .map_err(|_| DocumentProblem::Unreadable(format!("{relative} не в кодировке UTF-8")))?;
    Ok(match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(rest) => rest.to_string(),
        None => text,
    })
}
