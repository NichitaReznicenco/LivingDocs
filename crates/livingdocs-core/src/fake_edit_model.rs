//! An edit model for demos and tests, without network: three prepared edits of the mirror's
//! first document — one the app takes, one gone stale, one into the client's originals.

use std::fs;
use std::path::Path;

use crate::edits::{EditModel, EditModelError, SuggestedEdit};

#[derive(Debug, Default, Clone, Copy)]
pub struct FakeEditModel;

const DOCS_PREFIX: &str = "docs/";
const ORIGINALS_PREFIX: &str = "docs/client/originals/";
const ORIGINALS_DOCUMENT: &str = "docs/client/originals/brief.md";
const GONE_FRAGMENT: &str = "Фрагмент, которого в файле уже нет.";

impl EditModel for FakeEditModel {
    fn propose(&self, mirror: &Path, _request: &str) -> Result<Vec<SuggestedEdit>, EditModelError> {
        let mut edits = Vec::new();
        if let Some((path, line)) = first_document_line(mirror) {
            edits.push(SuggestedEdit {
                path: path.clone(),
                new_text: format!("{line} — по итогам обсуждения"),
                old_text: line,
                rationale: "Договорились уточнить начало документа".to_string(),
                remark: 1,
            });
            edits.push(SuggestedEdit {
                path,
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
        Ok(edits)
    }
}

/// The first non-empty line of the first Markdown file under `docs/`, by path, outside the
/// client's originals.
fn first_document_line(mirror: &Path) -> Option<(String, String)> {
    let mut files = Vec::new();
    collect(mirror, mirror, &mut files);
    files.sort();
    files
        .into_iter()
        .filter(|path| {
            path.starts_with(DOCS_PREFIX)
                && !path.starts_with(ORIGINALS_PREFIX)
                && path.ends_with(".md")
        })
        .find_map(|path| {
            let text = fs::read_to_string(mirror.join(&path)).ok()?;
            let line = text
                .lines()
                .find(|line| !line.trim().is_empty())?
                .to_string();
            Some((path, line))
        })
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
