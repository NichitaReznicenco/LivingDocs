//! Package: a themed text file with a header that becomes exactly one notebook source.

use chrono::{DateTime, FixedOffset};
use sha2::{Digest, Sha256};

const BUILT_AT_FORMAT: &str = "%Y-%m-%d %H:%M %:z";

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

pub fn content_hash(body: &str) -> String {
    hex_sha256(body.as_bytes())
}

pub(crate) fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
