//! Syntax errors of a code file, told by its tree-sitter grammar: a parser recovers from an error and
//! reads on, so one pass finds them all, though it seldom knows more than what symbol is missing.
//!
//! A grammar may lag behind its language. What is known to be valid and still refused is either
//! masked before parsing (`MASKED`) or dropped from the errors (`is_known_gap`).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use tree_sitter::{Language, Node, Parser, Tree};

/// `range` is in bytes of the checked text, never empty and within one line; `missing` is the
/// symbol the parser expected right after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyntaxError {
    pub range: Range<usize>,
    pub missing: Option<String>,
}

/// An HTML comment, so that a script inside it is passed over, or a whole script element: its
/// attributes, quoted ones with any `>` in them, then its code.
static SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<!--.*?-->|<script\b((?:"[^"]*"|'[^']*'|[^>"'])*)>(.*?)</script\s*>"#)
        .expect("valid script pattern")
});
static SCRIPT_LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:^|\s)lang\s*=\s*["']?([a-z]+)"#).expect("valid language pattern")
});
static SCRIPT_TYPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:^|\s)type\s*=\s*["']?([^"'\s>]+)"#).expect("valid type pattern")
});

/// Valid code the grammar does not know, by extension: each first group is parsed as the byte given,
/// repeated over it. A bare `&` breaks the text of JSX, and `|` may stand wherever `&` may. In Java
/// `super(` is read as a call of any other method, and a name before `(` needs no qualifier.
static MASKED: LazyLock<Vec<(&[&str], Regex, &str)>> = LazyLock::new(|| {
    let masked: [(&[&str], &str, &str); 11] = [
        (&["js", "jsx", "ts", "tsx"], r"(&)", "|"),
        (&["ts", "tsx"], r"[<,]\s*((?:in\s+out|in|out)\s+)[A-Z]", " "),
        (&["rs"], r"\b(safe\s+)(?:fn|static)\b", " "),
        (&["kt"], r"\b(fun\s+)interface\b", " "),
        (&["kt"], r"\binterface\b[^{}\n]*\{[^{}\n]*\S( )\}", ";"),
        (&["java"], r"\bimport\s+(module)\s+[\w.]+\s*;", " "),
        (&["java"], r"(?m)(?:^|[^>\s])[ \t]*\b(super|this)\s*\(", "s"),
        (&["java"], r"\b((?:\w+\.)+)[A-Z]\w*\s*\(", " "),
        (
            &["java"],
            r"\bcase\s+((?:[\w.]+(?:<[^()\n]*>)?(?:\[\])*(?:\s+_|\s*\([\w\s.,<>?\[\]]*\))\s*,\s*)+)\w",
            " ",
        ),
        (&["css"], r#"(?i)\burl\(\s*([^"'()\s][^"'()]*)\)"#, "u"),
        (
            &["css"],
            r"@container\s+([\w-]+\s+)(?:\(|not\b|style\()",
            " ",
        ),
    ];
    masked
        .into_iter()
        .map(|(extensions, pattern, byte)| {
            (extensions, Regex::new(pattern).expect("valid mask"), byte)
        })
        .collect()
});

const VUE: &str = "vue";
const SVELTE: &str = "svelte";
const JAVASCRIPT_TYPES: [&str; 5] = [
    "module",
    "text/javascript",
    "application/javascript",
    "text/ecmascript",
    "text/babel",
];

/// Whether a file of this extension has any of its code checked.
pub(crate) fn is_checked(path: &str) -> bool {
    let extension = extension_of(path);
    extension == VUE || language(extension).is_some()
}

/// Whether only the scripts of such a file are checked: no grammar for its template is good enough.
pub(crate) fn is_script_only(path: &str) -> bool {
    extension_of(path) == VUE
}

/// The syntax errors of `text`, the source of the file at `path`, in no set order.
pub(crate) fn errors_of(path: &str, text: &str) -> Vec<SyntaxError> {
    let extension = extension_of(path);
    let mut errors = check(extension, text);
    if takes_trailing_commas(path) {
        errors.retain(|error| &text[error.range.clone()] != ",");
    }
    if ![VUE, SVELTE].contains(&extension) {
        return errors;
    }
    for script in SCRIPT.captures_iter(text) {
        let (Some(attributes), Some(code)) = (script.get(1), script.get(2)) else {
            continue;
        };
        let named = |pattern: &Regex| {
            let found = pattern.captures(attributes.as_str())?;
            Some(found[1].to_lowercase())
        };
        if named(&SCRIPT_TYPE).is_some_and(|kind| !JAVASCRIPT_TYPES.contains(&kind.as_str())) {
            continue;
        }
        let name = named(&SCRIPT_LANGUAGE).unwrap_or_else(|| "js".to_string());
        errors.extend(check(&name, code.as_str()).into_iter().map(|error| {
            let range = code.start() + error.range.start..code.start() + error.range.end;
            SyntaxError { range, ..error }
        }));
    }
    errors
}

fn extension_of(path: &str) -> &str {
    path.rsplit_once('.').map_or("", |(_, extension)| extension)
}

/// The TypeScript compiler reads its own settings with trailing commas, unlike other JSON.
fn takes_trailing_commas(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".json") && (name.starts_with("tsconfig") || name.starts_with("jsconfig"))
}

fn language(extension: &str) -> Option<Language> {
    Some(match extension {
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "ts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "js" | "jsx" => tree_sitter_javascript::LANGUAGE.into(),
        "py" => tree_sitter_python::LANGUAGE.into(),
        "cs" => tree_sitter_c_sharp::LANGUAGE.into(),
        "java" => tree_sitter_java::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "kt" => tree_sitter_kotlin_ng::LANGUAGE.into(),
        "css" => tree_sitter_css::LANGUAGE.into(),
        "toml" => tree_sitter_toml_ng::LANGUAGE.into(),
        "json" => tree_sitter_json::LANGUAGE.into(),
        SVELTE => tree_sitter_svelte_ng::LANGUAGE.into(),
        _ => return None,
    })
}

fn check(extension: &str, text: &str) -> Vec<SyntaxError> {
    let mut parser = Parser::new();
    let ready = language(extension).is_some_and(|language| parser.set_language(&language).is_ok());
    if !ready {
        return Vec::new();
    }
    let parsed = parser.parse(masked(extension, text), None);
    parsed.map_or_else(Vec::new, |tree| errors_in(&tree, extension, text))
}

/// `text` with what the grammar does not know masked, every other byte in its place.
fn masked(extension: &str, text: &str) -> String {
    let mut masked = text.to_string();
    for (extensions, pattern, byte) in MASKED.iter() {
        if !extensions.contains(&extension) {
            continue;
        }
        for found in pattern.captures_iter(text) {
            let word = found.get(1).expect("a mask has its word").range();
            masked.replace_range(word.clone(), &byte.repeat(word.len()));
        }
    }
    masked
}

/// The outermost errors of the tree: what lies inside one is the same trouble told again. Walked
/// by a cursor, not by recursion: code may be nested deeper than a thread's stack.
fn errors_in(tree: &Tree, extension: &str, text: &str) -> Vec<SyntaxError> {
    let mut errors = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        let told = node.is_error() || node.is_missing();
        if told {
            if !is_known_gap(node, extension, text) {
                errors.extend(error_at(node, text));
            }
        } else if node.has_error() {
            if holds_error_itself(node) {
                errors.extend(unseen_gap(node, text));
            } else if cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return errors;
            }
        }
    }
}

fn error_at(node: Node, text: &str) -> Option<SyntaxError> {
    if node.is_missing() {
        return before(text, node.start_byte()).map(|range| SyntaxError {
            range,
            missing: (!node.is_named()).then(|| node.kind().to_string()),
        });
    }
    first_line(text, node.byte_range()).map(|range| SyntaxError {
        range,
        missing: None,
    })
}

/// Whether the trouble of `node` is in none of its children: the parser put in a symbol the tree
/// does not show, such as the line break between two statements.
fn holds_error_itself(node: Node) -> bool {
    let mut cursor = node.walk();
    !node
        .children(&mut cursor)
        .any(|child| child.has_error() || child.is_error() || child.is_missing())
}

/// The last child of `node` that stands on one line with the child before it, where a line break
/// was expected; the first line of `node` when there is none.
fn unseen_gap(node: Node, text: &str) -> Option<SyntaxError> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let crowded = children
        .windows(2)
        .rev()
        .find(|pair| pair[0].end_position().row == pair[1].start_position().row)
        .map(|pair| pair[1].byte_range());
    first_line(text, crowded.unwrap_or_else(|| node.byte_range())).map(|range| SyntaxError {
        range,
        missing: None,
    })
}

/// Whether the error is one the grammar is known to raise on valid code: the head of a CSS at-rule,
/// whose queries it half knows.
fn is_known_gap(node: Node, extension: &str, text: &str) -> bool {
    if extension != "css" {
        return false;
    }
    let before = &text[..node.start_byte()];
    let head = before.rfind(['{', '}', ';']).map_or(0, |at| at + 1);
    before[head..].contains('@') || text[node.byte_range()].trim_start().starts_with('@')
}

/// The word that ends at `at` or before it: a missing symbol takes no room of its own.
fn before(text: &str, at: usize) -> Option<Range<usize>> {
    let word = text[..at].trim_end();
    let start = word
        .char_indices()
        .rev()
        .find(|(_, ch)| ch.is_whitespace())
        .map_or(0, |(space, ch)| space + ch.len_utf8());
    (start < word.len()).then_some(start..word.len())
}

/// The part of `range` on its first line with anything on it: an error may run to the file's end.
fn first_line(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let within = &text[range.clone()];
    let skipped = within.len() - within.trim_start().len();
    let line = within.trim_start().lines().next()?.trim_end();
    let start = range.start + skipped;
    (!line.is_empty()).then(|| start..start + line.len())
}
