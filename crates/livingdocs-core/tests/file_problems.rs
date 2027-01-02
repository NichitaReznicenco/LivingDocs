mod common;

use std::path::{Path, PathBuf};

use common::{pdf_fixture, write};
use livingdocs_core::analysis::Layer;
use livingdocs_core::document::{open_citation, open_file};
use livingdocs_core::problems::{
    FileLink, FileProblems, Note, Problem, ProblemSource, Severity, Side, file_problems,
};
use serde_json::{Value, json};

const CLIENT: &str = "docs/client/features/F-002.md";
const CODE: &str = "src/discount.ts";
const CLIENT_PACKAGE: &str = "Документация заказчика";
const CODE_PACKAGE: &str = "Код: src";

const CLIENT_TEXT: &str = "# Скидка\n\n| ID | Требование |\n|---|---|\n| **REQ-005** | Постоянный гость получает скидку 10% на весь заказ |\n";
const CODE_TEXT: &str = "// Discount.\n\nconst REGULAR_DISCOUNT = 0.15;\n";
const CLIENT_QUOTE: &str = "Постоянный гость получает скидку 10% на весь заказ";
const CODE_QUOTE: &str = "const REGULAR_DISCOUNT = 0.15";

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Cafe");
    write(&root, CLIENT, CLIENT_TEXT);
    write(&root, CODE, CODE_TEXT);
    (dir, root)
}

fn place(layer: &str, package: &str, path: &str, line: usize, cited: &str) -> Value {
    json!({
        "layer": layer,
        "package": package,
        "path": path,
        "line_from": line,
        "line_to": line,
        "cited_text": cited,
        "footnotes": [1],
    })
}

fn both_sides() -> Vec<Value> {
    vec![
        place("client", CLIENT_PACKAGE, CLIENT, 5, CLIENT_QUOTE),
        place("code", CODE_PACKAGE, CODE, 3, CODE_QUOTE),
    ]
}

/// Saves the latest report: client ↔ code, with one contradiction holding `places`.
fn save_report(root: &Path, places: Vec<Value>) {
    let report = json!({
        "started_at": "2026-12-12T12:00:00+02:00",
        "commit": "abc1234def5678",
        "pairs": [{
            "left": "client",
            "right": "code",
            "state": "checked",
            "items": [{
                "number": 1,
                "kind": "contradiction",
                "text": "**Слои говорят разное:** в заявке скидка 10% [1], а в коде 15% [2].",
                "places": places,
            }],
        }],
    });
    write(
        root,
        "docs/mismatches/2026-12-12-1200.json",
        &report.to_string(),
    );
    write(root, "docs/mismatches/2026-12-12-1200.md", "# Отчёт\n");
}

fn problems_of(root: &Path, path: &str) -> FileProblems {
    file_problems(root, path, None, None, &[]).unwrap()
}

fn only(found: &FileProblems) -> &Problem {
    assert_eq!(found.problems.len(), 1, "{:#?}", found.problems);
    &found.problems[0]
}

/// The text a problem underlines, cut out of the shown text in the units the window counts in.
fn underlined(found: &FileProblems, problem: &Problem) -> String {
    let spot = problem.spots.first().expect("the problem has a spot");
    let units: Vec<u16> = found.text.encode_utf16().collect();
    String::from_utf16(&units[spot.from..spot.to]).unwrap()
}

#[test]
fn a_mismatch_is_underlined_with_both_sides_quoted_this_file_first() {
    let (_dir, root) = project();
    save_report(&root, both_sides());

    let found = problems_of(&root, CODE);

    let problem = only(&found);
    assert_eq!(problem.source, ProblemSource::Analysis);
    assert_eq!(problem.severity, Severity::Error);
    assert_eq!(problem.title, "Слои говорят разное");
    assert_eq!(problem.text, "В заявке скидка 10%, а в коде 15%.");
    assert_eq!(underlined(&found, problem), CODE_QUOTE);
    assert_eq!(problem.spots[0].line, 3);
    assert_eq!(
        problem.sides,
        vec![
            Side {
                layer: Layer::Code,
                path: CODE.to_string(),
                page: None,
                line: 3,
                quote: CODE_QUOTE.to_string(),
                found: true,
            },
            Side {
                layer: Layer::Client,
                path: CLIENT.to_string(),
                page: None,
                line: 5,
                quote: CLIENT_QUOTE.to_string(),
                found: true,
            },
        ]
    );
    assert_eq!(found.text, open_file(&root, CODE).unwrap().before);
    assert!(found.notes.is_empty(), "{:?}", found.notes);
}

#[test]
fn the_spot_is_counted_as_the_window_counts_past_letters_of_two_units() {
    let (_dir, root) = project();
    write(
        &root,
        CODE,
        "// 🎂🎂 Discount.\n\nconst REGULAR_DISCOUNT = 0.15;\n",
    );
    save_report(&root, both_sides());

    let found = problems_of(&root, CODE);

    assert_eq!(underlined(&found, only(&found)), CODE_QUOTE);
}

#[test]
fn a_mismatch_is_told_without_its_kind_and_loses_nothing_else() {
    let (_dir, root) = project();
    save_report(&root, both_sides());
    let saved = root.join("docs/mismatches/2026-12-12-1200.json");
    let report = std::fs::read_to_string(&saved).unwrap();
    for (item, told) in [
        ("Слои говорят разное: 10% вместо 15%.", "10% вместо 15%."),
        ("Слои говорят разное — «скидка» иная.", "«скидка» иная."),
        ("Скидка в коде иная.", "Скидка в коде иная."),
    ] {
        let text = "**Слои говорят разное:** в заявке скидка 10% [1], а в коде 15% [2].";
        assert!(report.contains(text));
        std::fs::write(&saved, report.replace(text, item)).unwrap();

        assert_eq!(only(&problems_of(&root, CODE)).text, told);
    }
}

#[test]
fn a_project_without_an_analysis_has_no_mismatches() {
    let (_dir, root) = project();

    let found = problems_of(&root, CODE);

    assert!(found.problems.is_empty(), "{:?}", found.problems);
    assert!(found.notes.is_empty(), "{:?}", found.notes);
}

#[test]
fn a_moved_place_is_underlined_where_it_stands_now_on_both_sides() {
    let (_dir, root) = project();
    save_report(&root, both_sides());
    write(&root, CODE, &format!("// One more line.\n{CODE_TEXT}"));

    let code = problems_of(&root, CODE);
    let client = problems_of(&root, CLIENT);

    assert_eq!(only(&code).spots[0].line, 4);
    assert_eq!(underlined(&code, only(&code)), CODE_QUOTE);
    assert_eq!(only(&client).sides[1].line, 4);
}

#[test]
fn a_rewritten_place_stays_as_a_warning_without_a_spot() {
    let (_dir, root) = project();
    save_report(&root, both_sides());
    write(&root, CODE, "// Discount.\n\nconst SHARE = 0.1;\n");

    let found = problems_of(&root, CODE);

    let problem = only(&found);
    assert_eq!(problem.title, "Место изменилось после сверки");
    assert_eq!(
        problem.text,
        "Было: «const REGULAR_DISCOUNT = 0.15». Запустите сверку заново."
    );
    assert_eq!(problem.severity, Severity::Warning);
    assert_eq!(problem.source, ProblemSource::Analysis);
    assert!(problem.spots.is_empty());
}

#[test]
fn a_mismatch_of_one_side_has_that_side_alone() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![place("code", CODE_PACKAGE, CODE, 3, CODE_QUOTE)],
    );

    let found = problems_of(&root, CODE);

    assert_eq!(only(&found).sides.len(), 1);
    assert!(problems_of(&root, CLIENT).problems.is_empty());
}

#[test]
fn a_mismatch_of_several_places_in_a_file_is_one_problem_with_all_of_them() {
    let (_dir, root) = project();
    let after = "const REGULAR_AFTER = 3";
    write(&root, CODE, &format!("{CODE_TEXT}{after};\n"));
    let mut places = vec![place("code", CODE_PACKAGE, CODE, 4, after)];
    places.extend(both_sides());
    save_report(&root, places);

    let found = problems_of(&root, CODE);

    let problem = only(&found);
    let lines: Vec<usize> = problem.spots.iter().map(|spot| spot.line).collect();
    assert_eq!(lines, [3, 4]);
    let sides: Vec<(&str, usize)> = problem
        .sides
        .iter()
        .map(|side| (side.path.as_str(), side.line))
        .collect();
    assert_eq!(sides, [(CODE, 4), (CODE, 3), (CLIENT, 5)]);
}

#[test]
fn a_mismatch_with_one_of_its_places_rewritten_keeps_the_other_and_warns_of_that_one() {
    let (_dir, root) = project();
    let mut places = both_sides();
    places.push(place("code", CODE_PACKAGE, CODE, 9, "const GONE = 1"));
    save_report(&root, places);

    let found = problems_of(&root, CODE);

    let told: Vec<(&str, usize)> = found
        .problems
        .iter()
        .map(|problem| (problem.title.as_str(), problem.spots.len()))
        .collect();
    assert_eq!(
        told,
        [
            ("Слои говорят разное", 1),
            ("Место изменилось после сверки", 0)
        ]
    );
    let sides: Vec<(&str, bool)> = found.problems[0]
        .sides
        .iter()
        .map(|side| (side.quote.as_str(), side.found))
        .collect();
    assert_eq!(
        sides,
        [
            (CODE_QUOTE, true),
            ("const GONE = 1", false),
            (CLIENT_QUOTE, true)
        ]
    );
}

#[test]
fn a_place_in_a_pdf_is_underlined_on_its_page_shown_alone_and_in_the_whole_file() {
    const BRIEF: &str = "docs/client/originals/brief.pdf";
    let (_dir, root) = project();
    let brief = root.join(BRIEF);
    std::fs::create_dir_all(brief.parent().unwrap()).unwrap();
    std::fs::write(brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let cited = "Отчёт о несоответствиях пишется на русском";
    let mut in_brief = place("client", CLIENT_PACKAGE, BRIEF, 3, cited);
    in_brief["page"] = json!(2);
    save_report(&root, vec![in_brief]);

    let whole = problems_of(&root, BRIEF);
    let page = file_problems(&root, BRIEF, Some(2), None, &[]).unwrap();
    let other_page = file_problems(&root, BRIEF, Some(1), None, &[]).unwrap();

    let shown = "Отчёт о несоответствиях пишется на\nрусском";
    assert_eq!(whole.text, open_file(&root, BRIEF).unwrap().before);
    assert_eq!(underlined(&whole, only(&whole)), shown);
    assert_eq!(only(&whole).spots[0].page, Some(2));
    let view = open_citation(&root, CLIENT_PACKAGE, cited).unwrap();
    assert_eq!(
        page.text,
        view.before + view.marked.as_deref().unwrap() + &view.after
    );
    assert_eq!(underlined(&page, only(&page)), shown);
    assert_eq!(only(&page).spots[0].line, 3);
    assert!(other_page.problems.is_empty(), "{:?}", other_page.problems);
}

/// The titles and texts of the problems of `CLIENT` when it links to `address`.
fn problems_of_link(root: &Path, address: &str) -> Vec<(String, String)> {
    let links = [FileLink {
        address: address.to_string(),
        from: 2,
        to: 8,
    }];
    let found = file_problems(root, CLIENT, None, None, &links).unwrap();
    for problem in &found.problems {
        assert_eq!(problem.source, ProblemSource::Link);
        assert_eq!(problem.severity, Severity::Warning);
        assert_eq!(underlined(&found, problem), "Скидка");
        assert_eq!(problem.spots[0].line, 1);
    }
    let told = found.problems.into_iter();
    told.map(|problem| (problem.title, problem.text)).collect()
}

#[test]
fn a_link_to_a_file_that_is_not_there_is_underlined() {
    let (_dir, root) = project();

    assert_eq!(
        problems_of_link(&root, "../originals/letter.md#срок"),
        vec![(
            "Ссылка ведёт в никуда".to_string(),
            "Файла «../originals/letter.md» нет в проекте.".to_string()
        )]
    );
}

#[test]
fn a_link_to_what_is_there_or_cannot_be_checked_is_no_problem() {
    let (_dir, root) = project();
    write(&root, "docs/client/originals/мой бриф.md", "# Бриф\n");

    for address in [
        "../originals/мой%20бриф.md",
        "../originals/%D0%BC%D0%BE%D0%B9%20%D0%B1%D1%80%D0%B8%D1%84.md#начало",
        "../originals",
        "F-002.md?plain=1",
        "/src/discount.ts",
        "#требования",
        "",
        "https://example.com/missing.md",
        "mailto:cafe@example.com",
        "//example.com/missing.md",
        "../../../../outside.md",
    ] {
        let found = problems_of_link(&root, address);
        assert!(found.is_empty(), "{address}: {found:?}");
    }
}

#[test]
fn a_link_with_a_span_outside_the_text_is_dropped() {
    let (_dir, root) = project();
    let links = [FileLink {
        address: "missing.md".to_string(),
        from: 5,
        to: 100_000,
    }];

    let found = file_problems(&root, CLIENT, None, None, &links).unwrap();

    assert!(found.problems.is_empty(), "{:?}", found.problems);
}

/// The problems of a code file `src/sample.<extension>` holding `text`.
fn problems_of_code(extension: &str, text: &str) -> FileProblems {
    let (_dir, root) = project();
    let path = format!("src/sample.{extension}");
    write(&root, &path, text);
    problems_of(&root, &path)
}

#[test]
fn a_missing_symbol_is_underlined_and_named_in_every_language_that_tells_it() {
    for (extension, text, line, missing) in [
        ("rs", "fn a() {\n    let x = f(200;\n}\n", 2, ")"),
        ("ts", "\nthrow new Error(\"no\";\n", 2, ")"),
        ("js", "f(1;\n", 1, ")"),
        ("jsx", "const a = <b;\n", 1, "/>"),
        ("py", "def a(:\n    return 1\n", 1, ")"),
        ("cs", "class A { int B() { return 1 } }\n", 1, ";"),
        ("java", "class A { int b() { return 1 } }\n", 1, ";"),
        ("go", "package a\nfunc b( int { return 1 }\n", 2, ")"),
        ("css", "a { color: red;\n", 1, "}"),
    ] {
        let found = problems_of_code(extension, text);

        let problem = only(&found);
        assert_eq!(problem.source, ProblemSource::Syntax, "{extension}");
        assert_eq!(problem.severity, Severity::Error, "{extension}");
        assert_eq!(problem.title, format!("Ожидалось «{missing}»"));
        assert_eq!(problem.missing.as_deref(), Some(missing), "{extension}");
        assert_eq!(problem.spots[0].line, line, "{extension}");
        assert!(!underlined(&found, problem).trim().is_empty());
    }
}

#[test]
fn other_syntax_errors_are_underlined_on_one_line_without_a_symbol() {
    for (extension, text, line) in [
        ("tsx", "const a = <b>x;\n", 1),
        ("kt", "fun a(: Int { return 1 }\n", 1),
        ("toml", "b = 1\na = \n", 2),
        ("json", "{\n  \"a\": 1,\n}\n", 2),
        ("svelte", "{#if a}<p>{a</p>\n", 1),
    ] {
        let found = problems_of_code(extension, text);

        let problem = only(&found);
        assert_eq!(problem.title, "Ошибка синтаксиса", "{extension}");
        assert_eq!(problem.severity, Severity::Warning, "{extension}");
        assert_eq!(problem.missing, None, "{extension}");
        assert_eq!(problem.spots[0].line, line, "{extension}");
        let shown = underlined(&found, problem);
        assert!(!shown.trim().is_empty() && !shown.contains('\n'), "{shown}");
    }
}

#[test]
fn valid_code_has_no_syntax_problems() {
    for (extension, text) in [
        ("rs", "fn a() -> impl Fn() { async || {}; || {} }\n"),
        (
            "ts",
            "const a = { b: 1 } satisfies Record<string, number>;\n",
        ),
        ("tsx", "const a = <T,>(b: T) => <b>{b as never}</b>;\n"),
        ("js", "const a = b?.c ?? 1;\n"),
        ("jsx", "const a = <b {...c}/>;\n"),
        ("py", "def a(b: int) -> int:\n    return (c := b)\n"),
        (
            "cs",
            "public record A(int B) { int C => B switch { > 1 => 1, _ => 0 }; }\n",
        ),
        (
            "java",
            "record A(int b) { static String c() { return \"\"\"\n  d\"\"\"; } }\n",
        ),
        ("go", "package a\n\nfunc b[T any](c T) T { return c }\n"),
        ("kt", "data class A(val b: Int = 1)\n"),
        ("css", ".a { &:hover { color: rgb(0 0 0 / 20%); } }\n"),
        ("toml", "[a.\"b\"]\nc = [1, 2]\n"),
        ("json", "{\"a\": [1, null]}\n"),
        (
            "svelte",
            "<script lang=\"ts\">let a: number = 1;</script>\n{#if a}<p>{a}</p>{/if}\n",
        ),
        (
            "vue",
            "<template><p>{{ a }}</p></template>\n<script>\nlet a = 1;\n</script>\n",
        ),
    ] {
        let found = problems_of_code(extension, text);
        assert!(
            found.problems.is_empty(),
            "{extension}: {:?}",
            found.problems
        );
    }
}

#[test]
fn valid_code_the_grammars_do_not_know_has_no_syntax_problems() {
    for (path, text) in [
        (
            "src/a.tsx",
            "const a = <a href=\"x?a=1&b=2\">Tom & Jerry &amp; Co</a>;\n",
        ),
        ("src/a.jsx", "const a = <p>Tom & Jerry</p>;\n"),
        (
            "src/a.css",
            "@media (width >= 640px) { a { color: red; } }\n",
        ),
        (
            "src/b.css",
            "@container card (min-width: 400px) { a { color: red; } }\n",
        ),
        (
            "src/c.css",
            "@font-face { src: url(./files/a-b.woff2) format('woff2'); }\n",
        ),
        ("src/a.ts", "interface A<in out T, out U> { a: T }\n"),
        ("src/a.rs", "unsafe extern \"C\" { safe fn a(); }\n"),
        ("src/a.kt", "fun interface A { fun b(): Int }\n"),
        ("src/a.java", "import module java.base;\nclass A { }\n"),
        (
            "src/b.java",
            "class A { A(int b) { b++; super(b); } A() { int b = 1; // ->\n this(b); } }\n",
        ),
        (
            "src/c.java",
            "class A { int b(Object c) { return switch (c) { case D.E(String f) -> 1; default -> 0; }; } }\n",
        ),
        (
            "src/d.java",
            "class A { boolean b(Object c) { return c instanceof D.E(D.F(D.G(int h)), var i); } }\n",
        ),
        (
            "src/e.java",
            "class A { void b(Object c) { switch (c) { case int[] _, D<?> _: break; default: } } }\n",
        ),
        (
            "src/f.java",
            "class A { int b(Object c) { return switch (c) { case D(E _), F.G(_, _) -> 1; default -> 0; }; } }\n",
        ),
        ("tsconfig.json", "{ \"a\": { \"b\": true, }, }\n"),
        (
            "src/a.vue",
            "<!-- <script>\nf(1;\n</script> -->\n<script setup lang=\"ts\" generic=\"T extends Record<string, number>\">\nlet a: T;\n</script>\n",
        ),
        (
            "src/a.svelte",
            "<svelte:head><script type=\"application/ld+json\">{ \"a\": \"b\", \"c\": 1 }</script></svelte:head>\n",
        ),
    ] {
        let (_dir, root) = project();
        write(&root, path, text);
        let found = problems_of(&root, path);
        assert!(found.problems.is_empty(), "{path}: {:?}", found.problems);
    }
}

#[test]
fn an_error_in_java_code_its_grammar_does_not_know_is_still_told() {
    for (text, line, shown) in [
        (
            "import module java.base;\nclass A { int b() { return 1 } }\n",
            2,
            "1",
        ),
        (
            "class A {\n    A(int b) {\n        b++;\n        super(b;\n    }\n}\n",
            4,
            "super(b",
        ),
        (
            "class A { int b(Object c) { return switch (c) {\n    case D.E(String f) -> g(1;\n    default -> 0;\n}; } }\n",
            2,
            "g(1",
        ),
        (
            "class A { int b(Object c) { return switch (c) {\n    case D(_), E(_) -> g(1;\n    default -> 0;\n}; } }\n",
            2,
            "g(1",
        ),
    ] {
        let found = problems_of_code("java", text);

        let problem = only(&found);
        assert_eq!(problem.spots[0].line, line, "{text}");
        assert_eq!(underlined(&found, problem), shown, "{text}");
    }
}

#[test]
fn two_statements_on_one_line_are_an_error_though_no_symbol_is_named() {
    for (extension, text, line) in [
        ("toml", "a = 1 b = 2\n", 1),
        ("go", "package a\nvar x = 1 var y = 2\n", 2),
    ] {
        let found = problems_of_code(extension, text);
        assert_eq!(only(&found).spots[0].line, line, "{extension}");
    }
}

#[test]
fn code_nested_deeper_than_a_thread_can_recurse_is_checked() {
    let nested = format!("{}1 2{}\n", "[".repeat(20_000), "]".repeat(20_000));

    let checked = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || problems_of_code("json", &nested).problems.len())
        .unwrap()
        .join();

    assert_eq!(checked.unwrap(), 1);
}

#[test]
fn a_line_cut_out_as_a_secret_is_no_error_and_lines_after_it_are_counted_as_shown() {
    let secret = "const API_KEY = \"abcd1234abcd1234abcd1234";
    let key = concat!(
        "const PEM = `-----BEGIN ",
        "PRIVATE KEY-----\nAAAA\nBBBB\n-----END ",
        "PRIVATE KEY-----`;"
    );

    let after_secret = problems_of_code("ts", &format!("{secret}\";\nf(1;\n"));
    let in_secret = problems_of_code("ts", &format!("{secret};\nlet a = 1;\n"));
    let after_key = problems_of_code("ts", &format!("{key}\nf(1;\n"));

    assert_eq!(only(&after_secret).spots[0].line, 2);
    assert_eq!(underlined(&after_secret, only(&after_secret)), "f(1");
    assert!(in_secret.problems.is_empty(), "{:?}", in_secret.problems);
    assert_eq!(only(&after_key).spots[0].line, 2);
    assert_eq!(underlined(&after_key, only(&after_key)), "f(1");
    for found in [after_secret, in_secret, after_key] {
        let told = format!("{found:?}");
        assert!(
            !told.contains("abcd1234") && !told.contains("AAAA"),
            "{told}"
        );
    }
}

#[test]
fn a_very_large_file_is_told_unchecked() {
    let found = problems_of_code("ts", &format!("f(1;\n{}", "// line\n".repeat(5_001)));

    assert!(found.problems.is_empty(), "{:?}", found.problems);
    assert_eq!(found.notes, vec![Note::TooLarge]);
}

#[test]
fn a_vue_file_has_only_its_script_checked_and_says_so() {
    let found = problems_of_code(
        "vue",
        "<template>\n  <form>\n  </form\n</template>\n\n<script setup lang=\"ts\">\nconst busy: boolean = ref(false;\n</script>\n",
    );

    assert_eq!(only(&found).spots[0].line, 7);
    assert_eq!(only(&found).missing.as_deref(), Some(")"));
    assert_eq!(found.notes, vec![Note::ScriptOnly]);
}

#[test]
fn the_script_of_a_svelte_file_is_checked_too() {
    let found = problems_of_code("svelte", "<p>Привет</p>\n<script>\n  f(1;\n</script>\n");

    assert_eq!(underlined(&found, only(&found)), "f(1");
    assert_eq!(only(&found).spots[0].line, 3);
    assert!(found.notes.is_empty(), "{:?}", found.notes);
}

#[test]
fn of_a_repeated_quote_the_one_nearest_to_the_saved_line_is_underlined() {
    let (_dir, root) = project();
    write(&root, CODE, "f(first);\n// Two.\n\n\nf(first);\n");
    save_report(
        &root,
        vec![place("code", CODE_PACKAGE, CODE, 6, "f(first)")],
    );

    let found = problems_of(&root, CODE);

    assert_eq!(only(&found).spots[0].line, 5);
}

#[test]
fn a_quote_on_several_pages_of_a_pdf_is_underlined_on_the_page_the_report_names() {
    const BRIEF: &str = "docs/client/originals/brief.pdf";
    let (_dir, root) = project();
    let brief = root.join(BRIEF);
    std::fs::create_dir_all(brief.parent().unwrap()).unwrap();
    std::fs::write(brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let mut on_second = place("client", CLIENT_PACKAGE, BRIEF, 1, "страница брифа");
    on_second["page"] = json!(2);
    save_report(&root, vec![on_second]);

    let whole = problems_of(&root, BRIEF);
    let second = file_problems(&root, BRIEF, Some(2), None, &[]).unwrap();

    assert_eq!(only(&whole).spots[0].page, Some(2));
    assert_eq!(underlined(&second, only(&second)), "страница брифа");
}

#[test]
fn an_unreadable_report_is_told_and_leaves_the_file_its_text() {
    let (_dir, root) = project();
    save_report(&root, both_sides());
    write(&root, "docs/mismatches/2026-12-12-1200.json", "{");

    let found = problems_of(&root, CODE);

    assert_eq!(found.text, CODE_TEXT);
    assert!(
        matches!(&found.notes[..], [Note::ReportUnreadable { reason }] if reason.contains("2026-12-12-1200.json")),
        "{:?}",
        found.notes
    );
}

/// The problems of the file at `path` as it is typed in the window, not saved.
fn problems_typed(root: &Path, path: &str, text: &str) -> FileProblems {
    let found = file_problems(root, path, None, Some(text), &[]).unwrap();
    assert_eq!(found.text, text);
    found
}

#[test]
fn a_symbol_dropped_or_put_back_in_the_typed_text_is_told_without_a_save() {
    let (_dir, root) = project();
    write(&root, CODE, "f(1);\n");

    let dropped = problems_typed(&root, CODE, "// Two.\nf(1;\n");

    let problem = only(&dropped);
    assert_eq!(problem.missing.as_deref(), Some(")"));
    assert_eq!(underlined(&dropped, problem), "f(1");
    assert_eq!(problem.spots[0].line, 2);
    assert_eq!(std::fs::read_to_string(root.join(CODE)).unwrap(), "f(1);\n");

    write(&root, CODE, "f(1;\n");
    let put_back = problems_typed(&root, CODE, "f(1);\n");
    assert!(put_back.problems.is_empty(), "{:?}", put_back.problems);
}

#[test]
fn a_mismatch_moves_with_the_typed_text_on_its_own_side_and_in_the_spot() {
    let (_dir, root) = project();
    save_report(&root, both_sides());

    let typed = problems_typed(&root, CODE, &format!("// One more line.\n{CODE_TEXT}"));
    let saved = problems_of(&root, CODE);

    assert_eq!(only(&typed).title, "Слои говорят разное");
    assert_eq!(underlined(&typed, only(&typed)), CODE_QUOTE);
    assert_eq!(only(&typed).spots[0].line, 4);
    assert_eq!(only(&typed).sides[0].line, 4);
    assert_eq!(only(&typed).sides[1].line, 5);
    assert_eq!(only(&saved).spots[0].line, 3);
}

#[test]
fn a_place_rewritten_in_the_typed_text_has_changed_since_the_analysis() {
    let (_dir, root) = project();
    save_report(&root, both_sides());

    let found = problems_typed(
        &root,
        CODE,
        "// Discount.\n\nconst REGULAR_DISCOUNT = 0.10;\n",
    );

    assert_eq!(only(&found).title, "Место изменилось после сверки");
    assert!(only(&found).spots.is_empty());
}

#[test]
fn a_dead_link_of_the_typed_text_is_underlined() {
    let (_dir, root) = project();
    let links = [FileLink {
        address: "gone.md".to_string(),
        from: 0,
        to: 14,
    }];

    let found = file_problems(&root, CLIENT, None, Some("[тут](gone.md)\n"), &links).unwrap();

    assert_eq!(only(&found).title, "Ссылка ведёт в никуда");
    assert_eq!(underlined(&found, only(&found)), "[тут](gone.md)");
}

#[test]
fn lines_like_secrets_are_counted_in_the_typed_text_and_never_told_in_a_problem() {
    let (_dir, root) = project();
    save_report(&root, both_sides());
    let secret = "const API_KEY = \"abcd1234abcd1234abcd1234\";";
    let key = concat!(
        "const PEM = `-----BEGIN ",
        "PRIVATE KEY-----\nAAAA\nBBBB\n-----END ",
        "PRIVATE KEY-----`;"
    );
    let text = format!("{secret}\n{key}\n{CODE_QUOTE};\nf(1;\n");

    let found = problems_typed(&root, CODE, &text);

    let told: Vec<(&str, usize, String)> = found
        .problems
        .iter()
        .map(|problem| {
            let line = problem.spots[0].line;
            (problem.title.as_str(), line, underlined(&found, problem))
        })
        .collect();
    assert_eq!(
        told,
        [
            ("Слои говорят разное", 6, CODE_QUOTE.to_string()),
            ("Ожидалось «)»", 7, "f(1".to_string()),
        ]
    );
    assert_eq!(found.problems[0].sides[0].line, 6);
    let problems = format!("{:?}", found.problems);
    assert!(
        !problems.contains("abcd1234") && !problems.contains("AAAA"),
        "{problems}"
    );
}

#[test]
fn a_quote_across_a_line_cut_out_as_a_secret_is_underlined_over_that_line_as_typed() {
    let (_dir, root) = project();
    let cited = "const REGULAR_AFTER_ORDERS = 3;\n[строка вырезана: похожа на секрет]\nconst REGULAR_DISCOUNT = 0.15;";
    save_report(&root, vec![place("code", CODE_PACKAGE, CODE, 1, cited)]);
    let text = "const REGULAR_AFTER_ORDERS = 3;\nconst API_KEY = \"abcd1234abcd1234abcd1234\";\nconst REGULAR_DISCOUNT = 0.15;\n";

    let found = problems_typed(&root, CODE, text);

    assert_eq!(
        underlined(&found, only(&found)),
        "const REGULAR_AFTER_ORDERS = 3;\nconst API_KEY = \"abcd1234abcd1234abcd1234\";\nconst REGULAR_DISCOUNT = 0.15"
    );
}

#[test]
fn a_side_in_a_pdf_is_still_told_by_its_page_while_the_other_side_is_typed() {
    const BRIEF: &str = "docs/client/originals/brief.pdf";
    let (_dir, root) = project();
    let brief = root.join(BRIEF);
    std::fs::create_dir_all(brief.parent().unwrap()).unwrap();
    std::fs::write(brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let mut in_brief = place(
        "client",
        CLIENT_PACKAGE,
        BRIEF,
        3,
        "Отчёт о несоответствиях пишется на русском",
    );
    in_brief["page"] = json!(2);
    save_report(
        &root,
        vec![in_brief, place("code", CODE_PACKAGE, CODE, 3, CODE_QUOTE)],
    );

    let found = problems_typed(&root, CODE, &format!("\n{CODE_TEXT}"));

    let sides: Vec<(&str, Option<u32>, bool)> = only(&found)
        .sides
        .iter()
        .map(|side| (side.path.as_str(), side.page, side.found))
        .collect();
    assert_eq!(sides, [(CODE, None, true), (BRIEF, Some(2), true)]);
}

#[test]
fn a_typed_text_of_a_file_the_window_cannot_open_is_refused() {
    let (_dir, root) = project();

    assert!(file_problems(&root, "../outside.ts", None, Some("f(1;\n"), &[]).is_err());
    assert!(file_problems(&root, "src/gone.ts", None, Some("f(1;\n"), &[]).is_err());
}
