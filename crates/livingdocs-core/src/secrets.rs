//! Secret redaction applied to every document before it is packaged.
//!
//! Works line by line: a line that looks like it carries a credential is replaced whole, so a
//! partial match never leaves the rest of a token behind. Private key blocks collapse into one
//! marker; an unterminated block hides everything after it. A password is hidden whatever it
//! looks like, for a kept one leaves the machine: a line of code or prose lost with it costs less.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

pub(crate) const REDACTED_LINE: &str = "[строка вырезана: похожа на секрет]";

/// What a token looks like by itself, whatever stands before it.
const TOKENS: &[&str] = &[
    r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36,}",
    r"\bgithub_pat_[A-Za-z0-9_]{22,}",
    r"\bAKIA[0-9A-Z]{16}\b",
    r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
    r"\bsk-(?:ant-)?[A-Za-z0-9_-]{20,}",
    r"\bAIza[0-9A-Za-z_-]{35}",
    r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    r"(?i:\bbearer\s+[A-Za-z0-9._~+/=-]{20,})",
    r"(?i:\b[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s/@]+@)",
];

/// A name whose value is a credential of any length: `db_password`, `client_secret`, and `pass`
/// alone or at the end of a name, so `compass` and `bypass` are none.
const PASSWORD_NAME: &str = concat!(
    r#"(?:\b[a-z0-9_.-]*(?:passw(?:or)?d|pwd|secret|passphrase)[a-z0-9_.-]*"#,
    r#"|(?:\b|_)pass|(?-i:[a-z0-9]Pass))["']?"#,
);

/// The value shapes that tell a credential after `PASSWORD_NAME` from code and prose: a quoted
/// ASCII literal, an unspaced `=` value that ends the line or a connection-string / query
/// segment, or a YAML scalar holding a non-letter.
const PASSWORD_VALUE: &str = concat!(
    r#"(?:\s*[:=]\s*(?:"[ !#-~]+"|'[ -&(-~]+')"#,
    r#"|=[^\s,;&"']+(?:[;&"']|\s*$)"#,
    r#"|:[ \t]+[^\s,;"'#]*[^A-Za-z\s,;"'#][^\s,;"'#]*\s*(?:#.*)?$)"#,
);

/// One value without a space that ends the line, after `PASSWORD_NAME`: a word in YAML,
/// `password: qwerty`, and anything in INI, `password = hunter2`, where a comment may follow.
const PASSWORD_WORD: &str = concat!(
    r"(?::[ \t]+([A-Za-z]+)|(?:[ \t]+=[ \t]*|=[ \t]+)(\S+?))",
    r"(?:\s*(?:#.*)?|\s+;.*)$",
);

/// A long value after a name that speaks of a key or a token.
const LONG_VALUE: &str = r#"(?i:([a-z0-9_.-]*(?:key|secret|token|passw(?:or)?d|pwd)[a-z0-9_.-]*)["']?\s*[:=]\s*["']?([A-Za-z0-9_\-/+=.]{16,}))"#;

/// Words after a password's name that name its type or stand in for it, whatever the case.
const NO_PASSWORD_WORDS: &[&str] = &[
    "any",
    "bool",
    "boolean",
    "char",
    "false",
    "int",
    "integer",
    "never",
    "nil",
    "no",
    "none",
    "null",
    "number",
    "object",
    "optional",
    "required",
    "str",
    "string",
    "text",
    "true",
    "undefined",
    "unknown",
    "varchar",
    "yes",
];

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("secret patterns are valid")
}

static SURE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        "{}|(?i:{PASSWORD_NAME}{PASSWORD_VALUE})",
        TOKENS.join("|")
    ))
});
static WORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(&format!("(?i:({PASSWORD_NAME}){PASSWORD_WORD})")));
static LONG: LazyLock<Regex> = LazyLock::new(|| pattern(LONG_VALUE));
/// Everything the three look for, in one pass: nearly every line of a project ends here.
static SUSPECT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(&format!(
        "{}|(?i:{PASSWORD_NAME}(?:{PASSWORD_VALUE}|{PASSWORD_WORD}))|{LONG_VALUE}",
        TOKENS.join("|")
    ))
});
/// A type of a password, `SecretString`, as one follows a name in Rust, Python or TypeScript.
static PASSWORD_TYPE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:[A-Z][A-Za-z]*(?:Secret|Password)[A-Za-z]*|(?:Secret|Password)[A-Za-z]+)$")
});
static SPEAKS_OF_A_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| pattern("(?i:passw(?:or)?d|pwd|secret|passphrase)"));
/// Another place the password is in, named and not quoted: a variable or a slot to fill.
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"^(?:\$\{[A-Za-z_][A-Za-z0-9_.]*(?::-)?\}|\{\{[A-Za-z_][A-Za-z0-9_.]*\}\}",
        r"|%[A-Za-z_][A-Za-z0-9_]*%|<[\p{L}_-]+>)$",
    ))
});
/// A name that measures passwords: how long one is, how often it may be tried, how long it holds.
/// The measuring word is a part of its own, or `secret_message` would end in an age.
static MEASURES: LazyLock<Regex> = LazyLock::new(|| {
    let words = "length|len|size|limit|count|attempts|tries|rounds|iterations|age|ttl|timeout|days|hours|minutes|seconds";
    let capitalized: Vec<String> = words
        .split('|')
        .map(|word| word[..1].to_ascii_uppercase() + &word[1..])
        .collect();
    pattern(&format!(
        "(?:[_.-](?i:{words})|[a-z0-9](?:{}))$",
        capitalized.join("|")
    ))
});
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z_][A-Za-z0-9_.]*$"));
/// What follows the beginning of a called function's name: the rest of its path, then `(`.
static CALLED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?:::[A-Za-z0-9_]+)*(?:(?:::)?<[^<>]*>)?!?\("));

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
        } else if !is_secret(content) {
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

fn is_secret(line: &str) -> bool {
    SUSPECT.is_match(line)
        && (SURE.is_match(line) || holds_password_word(line) || holds_long_value(line))
}

/// Whether a password's name has one word for its value, other than a type, a stand-in, a reference
/// or a variable of the same name: `password = config.password`.
fn holds_password_word(line: &str) -> bool {
    WORD.captures(line).is_some_and(|found| {
        let name = found.get(1).expect("a match has its name");
        match (found.get(2), found.get(3)) {
            (Some(word), _) => !stands_in(word.as_str()) && !PASSWORD_TYPE.is_match(word.as_str()),
            (_, Some(value)) => {
                let before = &line[..value.start()];
                let value = value.as_str().trim_end_matches(['`', ';', ',']);
                /* `==` and `=>` are signs of code, a password that begins so stands apart. */
                !(before.ends_with('=') && value.starts_with(['=', '>']))
                    && !stands_in(value)
                    && !is_reference_or_code(value)
                    && !same_variable(path_at_the_end(&line[..name.end()]), value)
                    && !(MEASURES.is_match(name.as_str()) && is_number(value))
            }
            _ => false,
        }
    })
}

fn stands_in(word: &str) -> bool {
    NO_PASSWORD_WORDS
        .iter()
        .any(|plain| plain.eq_ignore_ascii_case(word))
}

/// Whether what follows a password's `=` says where the password comes from, or is code the line
/// breaks off: `${DB_PASSWORD}`, `getpass()`, `user.password_of(id)`, `{`. A bare word with numbers in
/// brackets is none: `hunter(2)`. A quoted text is judged with its quotes, by `PASSWORD_VALUE`.
fn is_reference_or_code(value: &str) -> bool {
    let quoted = value.len() > 1
        && ['"', '\'']
            .iter()
            .any(|quote| value.starts_with(*quote) && value.ends_with(*quote));
    let name = value.find('(').map_or(value, |at| &value[..at]);
    let call = &value[name.len()..];
    let called = is_function_name(name)
        && is_plain_call(call)
        && (name.contains('.') || call == "(" || call == "()");
    quoted
        || called
        || value.is_empty()
        || value == "{"
        || value == "["
        || REFERENCE.is_match(value)
}

fn is_number(value: &str) -> bool {
    value.chars().all(|ch| ch.is_ascii_digit() || ch == '_')
}

/// The name a line ends with, with the path before it: `self.password`.
fn path_at_the_end(line: &str) -> &str {
    line.trim_end_matches(['"', '\''])
        .rsplit(|ch: char| !(ch.is_ascii_alphanumeric() || "_.-$".contains(ch)))
        .next()
        .unwrap_or(line)
}

/// Whether one is a field of an object and both end in the same name, as code hands a password on.
fn same_variable(name: &str, value: &str) -> bool {
    let last = |path: &str| path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    (name.contains('.') || value.contains('.')) && last(name) == last(value)
}

/// Whether a key or a token has a value of its own rather than one a function called there gives.
/// What names a password is given no such benefit of the doubt.
fn holds_long_value(line: &str) -> bool {
    LONG.captures_iter(line).any(|found| {
        let value = found.get(2).expect("a match has its value");
        let given = !SPEAKS_OF_A_PASSWORD.is_match(&found[1])
            && is_function_name(value.as_str())
            && is_plain_call(&line[value.end()..]);
        !given
    })
}

/// A name with digits among its letters and nothing to part them reads as a token, not as code.
fn is_function_name(name: &str) -> bool {
    IDENTIFIER.is_match(name)
        && (name.contains(['_', '.']) || !name.contains(|ch: char| ch.is_ascii_digit()))
}

/// Whether a whole call goes on from a function's name, its arguments names, numbers and calls: a text
/// among them may be the secret itself, and any other sign is one of a password with a bracket in
/// it. A call broken off by the line's end has them on the lines below.
fn is_plain_call(after: &str) -> bool {
    let Some(opened) = CALLED.find(after) else {
        return false;
    };
    let arguments = &after[opened.end()..];
    let mut depth = 1;
    for (at, ch) in arguments.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if ch.is_ascii_alphanumeric() || " _.,:&*?<>[]=|+-/".contains(ch) => {}
            _ => return false,
        }
        if depth == 0 {
            let behind = &arguments[at + 1..];
            return !behind.contains(['"', '\'', '`'])
                && behind
                    .chars()
                    .next()
                    .is_none_or(|next| next.is_whitespace() || ";,).?:{}]".contains(next));
        }
    }
    arguments.trim().is_empty()
}

fn split_line_ending(line: &str) -> (&str, &str) {
    let content = line.trim_end_matches(['\r', '\n']);
    (content, &line[content.len()..])
}
