//! Package: a themed text file with a header that becomes exactly one notebook source.

use chrono::{DateTime, FixedOffset};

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
}

/// Renders the front-matter header followed by the body verbatim.
pub fn render(header: &Header, body: &str) -> String {
    format!(
        "---\nпроект: {}\nсодержимое: {}\nкоммит: {}\nдата сборки: {}\n---\n\n{}",
        header.project,
        header.contents,
        header.commit,
        header.built_at.format(BUILT_AT_FORMAT),
        body
    )
}
