//! An edit model for demos and tests, without network: three edits the app takes — two lines of
//! the mirror's first document and one of its second — then one gone stale, one into the client's
//! originals, another wording of the first line of the first document, which overlaps the first
//! edit, and, when the mirror has code with `//` comments, a comment on its first line.

use std::fs;
use std::path::Path;

use crate::edits::{EditModel, EditModelError, SuggestedEdit};

#[derive(Debug, Default, Clone, Copy)]
pub struct FakeEditModel {
    prepared: Option<&'static [PreparedEdit]>,
}

/// An edit written ahead for one project, proposed on the first remark.
#[derive(Debug)]
pub struct PreparedEdit {
    pub path: &'static str,
    pub old_text: &'static str,
    pub new_text: &'static str,
    pub rationale: &'static str,
}

impl FakeEditModel {
    /// Proposes `prepared` instead of the edits it makes up for any project.
    pub const fn prepared(prepared: &'static [PreparedEdit]) -> Self {
        Self {
            prepared: Some(prepared),
        }
    }
}

const DOCS_PREFIX: &str = "docs/";
const ORIGINALS_PREFIX: &str = "docs/client/originals/";
const ORIGINALS_DOCUMENT: &str = "docs/client/originals/brief.md";
const GONE_FRAGMENT: &str = "Фрагмент, которого в файле уже нет.";

impl EditModel for FakeEditModel {
    fn propose(&self, mirror: &Path, _request: &str) -> Result<Vec<SuggestedEdit>, EditModelError> {
        if let Some(prepared) = self.prepared {
            return Ok(prepared
                .iter()
                .map(|edit| SuggestedEdit {
                    path: edit.path.to_string(),
                    old_text: edit.old_text.to_string(),
                    new_text: edit.new_text.to_string(),
                    rationale: edit.rationale.to_string(),
                    remark: 1,
                })
                .collect());
        }
        let documents = files(mirror, is_document);
        let mut edits = Vec::new();
        if let Some((first, lines)) = documents.first() {
            for line in lines.iter().take(2) {
                edits.push(clarified(first, line));
            }
        }
        if let Some((second, lines)) = documents.get(1)
            && let Some(line) = lines.first()
        {
            edits.push(clarified(second, line));
        }
        if let Some((first, _)) = documents.first() {
            edits.push(SuggestedEdit {
                path: first.clone(),
                old_text: GONE_FRAGMENT.to_string(),
                new_text: "Новый текст на месте ушедшего фрагмента.".to_string(),
                rationale: "Договорились заменить фрагмент, который с тех пор исчез".to_string(),
                remark: 1,
            });
        }
        edits.push(SuggestedEdit {
            path: ORIGINALS_DOCUMENT.to_string(),
            old_text: "Исходный текст заказчика.".to_string(),
            new_text: "Исправленный текст заказчика.".to_string(),
            rationale: "Договорились поправить бриф заказчика".to_string(),
            remark: 1,
        });
        if let Some((first, lines)) = documents.first()
            && let Some(line) = lines.first()
        {
            edits.push(SuggestedEdit {
                path: first.clone(),
                old_text: line.clone(),
                new_text: format!("{line} — другой вариант"),
                rationale: "Другой вариант той же договорённости о начале документа".to_string(),
                remark: 1,
            });
        }
        if let Some((code, lines)) = files(mirror, is_commented_code).first()
            && let Some(line) = lines.first()
        {
            edits.push(SuggestedEdit {
                path: code.clone(),
                old_text: line.clone(),
                new_text: format!("{line} // по итогам обсуждения"),
                rationale: "Договорились отметить в коде итог обсуждения".to_string(),
                remark: 1,
            });
        }
        Ok(edits)
    }
}

/// Code whose language comments a line with `//`, so the demo edit keeps it building.
const LINE_COMMENT_EXTENSIONS: [&str; 9] =
    ["rs", "ts", "tsx", "js", "jsx", "cs", "java", "go", "kt"];

fn is_commented_code(path: &str) -> bool {
    !path.starts_with(DOCS_PREFIX)
        && path
            .rsplit_once('.')
            .is_some_and(|(_, extension)| LINE_COMMENT_EXTENSIONS.contains(&extension))
}

/// A Markdown file under `docs/`, outside the client's originals.
fn is_document(path: &str) -> bool {
    path.starts_with(DOCS_PREFIX) && !path.starts_with(ORIGINALS_PREFIX) && path.ends_with(".md")
}

fn clarified(path: &str, line: &str) -> SuggestedEdit {
    SuggestedEdit {
        path: path.to_string(),
        old_text: line.to_string(),
        new_text: format!("{line} — по итогам обсуждения"),
        rationale: "Договорились уточнить начало документа".to_string(),
        remark: 1,
    }
}

/// The files of the mirror that `wanted` takes, by path, each with its non-empty lines.
fn files(mirror: &Path, wanted: fn(&str) -> bool) -> Vec<(String, Vec<String>)> {
    let mut files = Vec::new();
    collect(mirror, mirror, &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|path| wanted(path))
        .filter_map(|path| {
            let text = fs::read_to_string(mirror.join(&path)).ok()?;
            let lines: Vec<String> = text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(str::to_string)
                .collect();
            (!lines.is_empty()).then_some((path, lines))
        })
        .collect()
}

fn collect(base: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect(base, &path, files);
        } else if let Some(relative) = path.strip_prefix(base).ok().and_then(Path::to_str) {
            files.push(relative.replace('\\', "/"));
        }
    }
}
