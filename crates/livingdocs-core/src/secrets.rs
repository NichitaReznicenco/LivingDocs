//! Secret redaction applied to every document before it is packaged.
//!
//! Works line by line: a line that looks like it carries a credential is replaced whole, so a
//! partial match never leaves the rest of a token behind. Private key blocks collapse into one
//! marker; an unterminated block hides everything after it.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

pub(crate) const REDACTED_LINE: &str = "[строка вырезана: похожа на секрет]";

const SECRET_PATTERNS: &[&str] = &[
    r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}",
    r"\bgithub_pat_[A-Za-z0-9_]{22,}",
    r"\bAKIA[0-9A-Z]{16}\b",
    r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
    r"\bsk-(?:ant-)?[A-Za-z0-9_-]{20,}",
    r"\bAIza[0-9A-Za-z_-]{35}",
    r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{20,}",
    r"(?i)\b[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s/@]+@",
    r#"(?i)[a-z0-9_.-]*(?:key|secret|token|passw(?:or)?d|pwd)[a-z0-9_.-]*["']?\s*[:=]\s*["']?[A-Za-z0-9_\-/+=.]{16,}"#,
    // A password or secret name carries a credential of any length; the value shape tells it
    // apart from code and prose: a quoted ASCII literal, an unspaced `=` value that ends the
    // line or a connection-string / query segment, or a YAML scalar holding a non-letter.
    concat!(
        r#"(?i)\b[a-z0-9_.-]*(?:passw(?:or)?d|pwd|secret|passphrase)[a-z0-9_.-]*["']?"#,
        r#"(?:\s*[:=]\s*(?:"[ !#-~]+"|'[ -&(-~]+')"#,
        r#"|=[^\s,;&"']+(?:[;&"']|\s*$)"#,
        r#"|:[ \t]+[^\s,;"'#]*[^A-Za-z\s,;"'#][^\s,;"'#]*\s*(?:#.*)?$)"#,
    ),
];

static SECRET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&SECRET_PATTERNS.join("|")).expect("secret patterns are valid"));
static PRIVATE_KEY_BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----").expect("valid pattern")
});
static PRIVATE_KEY_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-----END [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----").expect("valid pattern")
});

/// A redacted text and the lines it kept, in order: each one's byte range in the original, its line
/// break included, and where it starts in the redacted text; `end` is where the last line of the
/// original ends.
pub(crate) struct Redacted {
    pub text: String,
    kept: Vec<(Range<usize>, usize)>,
    end: usize,
}

impl Redacted {
    /// Where `range` of the original, which lies within one line, stands in the redacted text;
    /// `None` when its line was cut out.
    pub(crate) fn place_of(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let after = self
            .kept
            .partition_point(|(line, _)| line.start <= range.start);
        let (line, start) = self.kept.get(after.checked_sub(1)?)?;
        let inside = range.start < line.end && range.end <= line.end;
        inside.then(|| start + range.start - line.start..start + range.end - line.start)
    }

    /// What `range` of the redacted text stands for in the original: one that begins or ends inside
    /// a mark of cut out lines takes in all of them.
    pub(crate) fn origin_of(&self, range: Range<usize>) -> Range<usize> {
        let lines_to = |at: usize| self.kept.partition_point(|(_, start)| *start <= at);
        let kept = |at: usize| {
            let (line, start) = &self.kept[lines_to(at).checked_sub(1)?];
            (at - start <= line.len()).then(|| line.start + at - start)
        };
        let start = kept(range.start).unwrap_or_else(|| {
            let before = lines_to(range.start).checked_sub(1);
            before.map_or(0, |line| self.kept[line].0.end)
        });
        let end = kept(range.end).unwrap_or_else(|| {
            let after = self.kept.get(lines_to(range.end));
            after.map_or(self.end, |(line, _)| line.start.saturating_sub(1))
        });
        start..end
    }
}

pub fn redact(text: &str) -> String {
    redact_keeping_lines(text).text
}

/// Which lines of `text` are cut out as secrets, from the first one on.
pub(crate) fn lines_cut_out(text: &str) -> Vec<bool> {
    let kept = redact_keeping_lines(text).kept;
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let start = at;
            at += line.len();
            kept.binary_search_by_key(&start, |(line, _)| line.start)
                .is_err()
        })
        .collect()
}

pub(crate) fn redact_keeping_lines(text: &str) -> Redacted {
    let mut redacted = String::with_capacity(text.len());
    let mut kept = Vec::new();
    let mut inside_private_key = false;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let (content, ending) = split_line_ending(line);
        if inside_private_key {
            inside_private_key = !PRIVATE_KEY_END.is_match(content);
            continue;
        }
        if PRIVATE_KEY_BEGIN.is_match(content) {
            inside_private_key = !PRIVATE_KEY_END.is_match(content);
        } else if !SECRET.is_match(content) {
            kept.push((start..at, redacted.len()));
            redacted.push_str(line);
            continue;
        }
        redacted.push_str(REDACTED_LINE);
        redacted.push_str(ending);
    }
    Redacted {
        text: redacted,
        kept,
        end: split_line_ending(text).0.len(),
    }
}

fn split_line_ending(line: &str) -> (&str, &str) {
    let content = line.trim_end_matches(['\r', '\n']);
    (content, &line[content.len()..])
}
