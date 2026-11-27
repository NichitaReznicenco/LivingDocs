//! Secret redaction applied to every document before it is packaged.
//!
//! Works line by line: a line that looks like it carries a credential is replaced whole, so a
//! partial match never leaves the rest of a token behind. Private key blocks collapse into one
//! marker; an unterminated block hides everything after it.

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

pub fn redact(text: &str) -> String {
    let mut redacted = String::with_capacity(text.len());
    let mut inside_private_key = false;
    for line in text.split_inclusive('\n') {
        let (content, ending) = split_line_ending(line);
        if inside_private_key {
            inside_private_key = !PRIVATE_KEY_END.is_match(content);
            continue;
        }
        if PRIVATE_KEY_BEGIN.is_match(content) {
            inside_private_key = !PRIVATE_KEY_END.is_match(content);
        } else if !SECRET.is_match(content) {
            redacted.push_str(line);
            continue;
        }
        redacted.push_str(REDACTED_LINE);
        redacted.push_str(ending);
    }
    redacted
}

fn split_line_ending(line: &str) -> (&str, &str) {
    let content = line.trim_end_matches(['\r', '\n']);
    (content, &line[content.len()..])
}
