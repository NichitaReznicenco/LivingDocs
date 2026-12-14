//! Package: a themed text file with a header that becomes exactly one notebook source.

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const BUILT_AT_FORMAT: &str = "%Y-%m-%d %H:%M %:z";

/// Every code package is named `Код: <module>`.
pub const CODE_PACKAGE_PREFIX: &str = "Код: ";

/// The package of the client's documentation; its parts add ` (часть i из n)`.
pub const CLIENT_PACKAGE_NAME: &str = "Документация заказчика";

/// The package of the technical documentation that lies in none of the usual folders, made only
/// when the layers are marked; named in parts as the client's.
pub const TECH_DOCS_PACKAGE_NAME: &str = "Техническая документация";

/// Every journal package is named `История разработки <YYYY-MM>`.
pub const HISTORY_NAME: &str = "История разработки";

/// How the name of a part goes on after the package name: `<name> (часть i из n)`.
pub const PART_SUFFIX_START: &str = " (часть ";

/// Whose word a package is: the client's documents, the project's own documentation, or code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    #[default]
    Docs,
    Client,
    Code,
}

impl PackageKind {
    /// Told by the name alone, so a package that is only a manifest key still has a kind.
    pub fn of(package: &str) -> Self {
        if package.starts_with(CODE_PACKAGE_PREFIX) {
            Self::Code
        } else if is_whole_or_part(package, CLIENT_PACKAGE_NAME) {
            Self::Client
        } else {
            Self::Docs
        }
    }
}

/// Whether PDFs may lie in a package of this name, beside its text files.
pub(crate) fn may_hold_pdfs(package: &str) -> bool {
    [CLIENT_PACKAGE_NAME, TECH_DOCS_PACKAGE_NAME]
        .iter()
        .any(|name| is_whole_or_part(package, name))
}

fn is_whole_or_part(package: &str, name: &str) -> bool {
    package
        .strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(PART_SUFFIX_START))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header<'a> {
    pub project: &'a str,
    pub contents: &'a str,
    pub commit: &'a str,
    pub built_at: DateTime<FixedOffset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub document_files: Vec<String>,
    pub text: String,
    /// Hex SHA-256 of the body only, so a new build date or commit alone is not a change.
    pub content_hash: String,
    /// The header's commit and build date, kept so a citation can name the build it came from.
    pub commit: String,
    pub built_at: String,
    /// Files left out of the package and why, told in the sync summary; on the first part only.
    pub warnings: Vec<String>,
    /// The left-out files the warnings name, by path; on the first part only.
    pub left_out: Vec<String>,
}

/// Renders the front-matter header followed by the body verbatim.
pub fn render(header: &Header, body: &str) -> String {
    format!(
        "---\nпроект: {}\nсодержимое: {}\nкоммит: {}\nдата сборки: {}\n---\n\n{}",
        header.project,
        header.contents,
        header.commit,
        format_built_at(header.built_at),
        body
    )
}

/// The build date exactly as the header shows it.
pub fn format_built_at(built_at: DateTime<FixedOffset>) -> String {
    built_at.format(BUILT_AT_FORMAT).to_string()
}

/// The build date as `format_built_at` wrote it, to the minute; `None` for any other text.
pub(crate) fn parse_built_at(built_at: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_str(built_at, BUILT_AT_FORMAT).ok()
}

pub fn content_hash(body: &str) -> String {
    hex_sha256(body.as_bytes())
}

pub(crate) fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
