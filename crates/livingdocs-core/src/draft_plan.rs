//! The plan of a document the notebook writes section by section (ADR 0009): the headings it
//! answers the plan question with, the intro of the file on disk, and each section's answer made
//! into the body the app puts under the heading itself.

use crate::citing;

/// The document's title, when the plan named one, and its second-level sections in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocumentPlan {
    pub title: Option<String>,
    pub sections: Vec<String>,
}

const SOURCES: &str = "Источники";

/// How the plan question asks the plan to be worded; the fake notebook tells the plan question by
/// it.
pub(crate) const PLAN_REPLY: &str = "Ответь только заголовками, каждый на своей строке: первой — \
                                     заголовок документа `# …`, затем заголовки разделов второго \
                                     уровня `## …` по порядку.";

impl DocumentPlan {
    /// The `# ` line before the first section as the title and every `## ` line as a section,
    /// footnotes cut out; the section of sources and every other line are not read. `None` when
    /// no section is left.
    pub fn read(answer: &str) -> Option<Self> {
        let mut title = None;
        let mut sections = Vec::new();
        for line in answer.lines().map(str::trim) {
            if let Some(heading) = line.strip_prefix("## ") {
                let heading = heading_text(heading);
                if !heading.is_empty() && heading != SOURCES {
                    sections.push(heading);
                }
            } else if let Some(heading) = line.strip_prefix("# ")
                && title.is_none()
                && sections.is_empty()
            {
                title = Some(heading_text(heading)).filter(|title| !title.is_empty());
            }
        }
        (!sections.is_empty()).then_some(Self { title, sections })
    }

    /// The headings as the plan question asked for them, a line each.
    pub fn outline(&self) -> String {
        self.title
            .iter()
            .map(|title| format!("# {title}"))
            .chain(self.sections.iter().map(|section| format!("## {section}")))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn heading_text(heading: &str) -> String {
    citing::without_footnotes(heading).trim().to_string()
}

/// The `# ` title of a Markdown text, when its first line that is not blank is one.
pub(crate) fn title_of(text: &str) -> Option<String> {
    let first = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    first
        .strip_prefix("# ")
        .map(heading_text)
        .filter(|title| !title.is_empty())
}

/// Whether the text says anything before its first `## ` section, past its `# ` title: that
/// intro is no section of the plan, so it is asked for apart. A text without sections has none:
/// the sections of the plan rewrite all of it, and an intro would say it again.
pub(crate) fn has_intro(text: &str) -> bool {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .peekable();
    if lines.peek().is_some_and(|line| line.starts_with("# ")) {
        lines.next();
    }
    lines.next().is_some_and(|line| !line.starts_with("## "))
        && lines.any(|line| line.starts_with("## "))
}

/// The `## ` sections of a Markdown text, as a plan reads its headings.
pub(crate) fn sections_of(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("## "))
        .map(heading_text)
        .collect()
}

/// The answer to a section's question as the body under the heading the app writes: without the
/// `#` and `##` headings it starts with, such as the document's title and the section's own
/// heading, and trimmed. Its section of sources is cut by the caller with the rest of the old
/// sources.
pub(crate) fn section_body(answer: &str) -> String {
    let mut rest = answer;
    loop {
        let trimmed = rest.trim_start();
        let first = trimmed.lines().next().unwrap_or("");
        if !(first.starts_with("# ") || first.starts_with("## ")) {
            return trimmed.trim_end().to_string();
        }
        rest = &trimmed[first.len()..];
    }
}
