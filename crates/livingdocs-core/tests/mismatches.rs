mod common;

use std::path::{Path, PathBuf};

use common::{built_at, write};
use livingdocs_core::analysis::{Layer, MismatchKind, MismatchReport, analyze_project};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::mismatches::{Mismatch, mismatches_of};
use livingdocs_core::report_comparison::{PlaceNow, compare_report};
use livingdocs_core::test_project;
use serde_json::{Value, json};

/// The coffee shop with its analysis made: eight items over three pairs of layers.
fn coffee_shop() -> (tempfile::TempDir, PathBuf, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    test_project::unpack(&root).unwrap();
    let saved = analyze_project(
        &root,
        &FakeProvider::with_prepared(&test_project::PREPARED_ANSWERS),
        &FileManifestStore::new(dir.path().join("manifests")),
        built_at(),
        &mut |_| {},
    )
    .unwrap();
    (dir, root, saved.path)
}

fn gathered(root: &Path, path: &str) -> Vec<Mismatch> {
    compare_report(root, path)
        .unwrap()
        .mismatches
        .into_iter()
        .map(|compared| compared.mismatch)
        .collect()
}

fn quotes(mismatch: &Mismatch, layer: Layer) -> Vec<&str> {
    mismatch
        .places
        .iter()
        .filter(|place| place.layer == layer)
        .map(|place| place.cited_text.as_str())
        .collect()
}

#[test]
fn the_eight_items_of_the_coffee_shop_are_four_mismatches_each_with_all_its_layers() {
    let (_dir, root, path) = coffee_shop();

    let mismatches = gathered(&root, &path);

    let told: Vec<(Option<MismatchKind>, &str, &[Layer])> = mismatches
        .iter()
        .map(|mismatch| {
            (
                mismatch.kind,
                mismatch.text.as_str(),
                mismatch.silent.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (
                Some(MismatchKind::Contradiction),
                "Заказчик просил скидку 10% с шестого заказа, а код даёт 15% уже с четвёртого.",
                &[][..],
            ),
            (
                Some(MismatchKind::Unimplemented),
                "Оплаты картой через терминал в коде нет: оплата принимается только наличными.",
                &[][..],
            ),
            (
                Some(MismatchKind::OutOfScope),
                "Заказчик вынес доставку за рамки, а в коде есть доставка с платой за километры.",
                &[][..],
            ),
            (
                Some(MismatchKind::Unrequested),
                "Модуля чаевых нет среди модулей архитектуры, а в коде он есть.",
                &[Layer::Client][..],
            ),
        ]
    );
    let discount = &mismatches[0];
    assert_eq!(
        quotes(discount, Layer::Client),
        [
            "Постоянный гость получает скидку 10% на весь заказ",
            "Постоянный гость — тот, у кого уже было пять заказов; скидка действует с шестого заказа",
        ]
    );
    assert_eq!(
        quotes(discount, Layer::TechDocs),
        ["Постоянный гость получает скидку 5% на весь заказ."]
    );
    assert_eq!(
        quotes(discount, Layer::Code),
        [
            "const REGULAR_AFTER_ORDERS = 3;",
            "const REGULAR_DISCOUNT = 0.15;"
        ]
    );
}

#[test]
fn every_place_of_a_mismatch_tells_where_it_stands_now() {
    let (_dir, root, path) = coffee_shop();
    write(
        &root,
        "docs/architecture.md",
        "# Архитектура\n\nСкидок больше нет.\n",
    );

    let compared = compare_report(&root, &path).unwrap();

    let discount = &compared.mismatches[0];
    assert_eq!(discount.places_now.len(), discount.mismatch.places.len());
    for (place, now) in discount.mismatch.places.iter().zip(&discount.places_now) {
        match place.layer {
            Layer::TechDocs => assert_eq!(*now, PlaceNow::Changed),
            _ => assert!(matches!(now, PlaceNow::Found { .. }), "{place:?}: {now:?}"),
        }
    }
}

fn place(layer: &str, path: &str, line: usize, cited: &str) -> Value {
    json!({ "layer": layer, "package": "П", "path": path, "line_from": line, "line_to": line, "cited_text": cited })
}

fn page(path: &str, page: u32, cited: &str) -> Value {
    let mut place = place("client", path, 1, cited);
    place["page"] = json!(page);
    place
}

fn item(number: u32, kind: Option<&str>, text: &str, places: Vec<Value>) -> Value {
    json!({ "number": number, "kind": kind, "text": text, "places": places })
}

/// A report as an earlier version saved it, read from its JSON.
fn report(pairs: Value) -> MismatchReport {
    serde_json::from_value(json!({
        "started_at": "2026-11-08T03:46:00+02:00", "commit": null, "pairs": pairs
    }))
    .unwrap()
}

fn client_and_code(items: Vec<Value>) -> MismatchReport {
    report(json!([{ "left": "client", "right": "code", "state": "checked", "items": items }]))
}

/// A report of the three pairs of layers, in the order they are asked, with the items of each.
fn three_pairs(
    client_docs: Vec<Value>,
    client_code: Vec<Value>,
    docs_code: Vec<Value>,
) -> MismatchReport {
    report(json!([
        { "left": "client", "right": "tech_docs", "state": "checked", "items": client_docs },
        { "left": "client", "right": "code", "state": "checked", "items": client_code },
        { "left": "tech_docs", "right": "code", "state": "checked", "items": docs_code },
    ]))
}

fn contradiction(number: u32, text: &str, places: Vec<Value>) -> Value {
    item(number, Some("contradiction"), text, places)
}

/// The list of the README that the notebook cites whole for each of its points.
const FEATURES: &str = "- Инфографика, подкаст и видео\n- Автосинхронизация по хуку Stop";
const MEDIA: &str = "Генерацию медиа заказчик не просил.";
const AUTO_SYNC: &str = "Автосинхронизацию заказчик не просил.";

fn unrequested(number: u32, text: &str) -> Value {
    let list = place("tech_docs", "README.md", 9, FEATURES);
    item(number, Some("unrequested"), text, vec![list])
}

/// As the notebook told the real project of two features nobody asked for.
fn two_of_one_list() -> MismatchReport {
    three_pairs(
        vec![unrequested(1, MEDIA), unrequested(2, AUTO_SYNC)],
        vec![],
        vec![],
    )
}

fn texts(report: &MismatchReport) -> Vec<String> {
    mismatches_of(report)
        .into_iter()
        .map(|mismatch| mismatch.text)
        .collect()
}

#[test]
fn two_items_of_one_pair_on_one_fragment_are_two_mismatches() {
    assert_eq!(texts(&two_of_one_list()), [MEDIA, AUTO_SYNC]);
}

#[test]
fn items_of_one_pair_stay_apart_even_when_other_pairs_link_them() {
    let first = place("tech_docs", "a.md", 1, "один");
    let second = place("tech_docs", "a.md", 2, "два");
    let code = place("code", "b.rs", 3, "три");
    let report = three_pairs(
        vec![
            contradiction(1, "Первый.", vec![first.clone()]),
            contradiction(2, "Второй.", vec![second.clone()]),
        ],
        vec![contradiction(3, "Код о первом.", vec![code.clone(), first])],
        vec![contradiction(4, "Код о втором.", vec![code, second])],
    );

    assert_eq!(texts(&report), ["Код о первом.", "Код о втором."]);
}

#[test]
fn an_item_goes_to_the_one_of_a_pair_it_has_the_most_lines_in_common_with() {
    let ten = place("client", "f.md", 1, "скидка 10%");
    let sixth = place("client", "f.md", 2, "с шестого заказа");
    let report = three_pairs(
        vec![contradiction(
            1,
            "В архитектуре иначе.",
            vec![ten.clone(), sixth.clone()],
        )],
        vec![
            contradiction(2, "Размер скидки.", vec![ten.clone()]),
            contradiction(
                3,
                "Когда начинается скидка.",
                vec![sixth, ten, place("code", "d.ts", 3, "AFTER = 3")],
            ),
        ],
        vec![],
    );

    assert_eq!(
        texts(&report),
        ["Когда начинается скидка.", "Размер скидки."]
    );
}

#[test]
fn an_item_as_close_to_two_of_a_pair_hides_neither_and_is_shown_apart() {
    let list = place("tech_docs", "README.md", 9, FEATURES);
    let report = three_pairs(
        vec![unrequested(1, MEDIA), unrequested(2, AUTO_SYNC)],
        vec![],
        vec![item(
            3,
            Some("unrequested"),
            "Хук есть и в коде.",
            vec![list, place("code", "hook.rs", 1, "fn on_stop()")],
        )],
    );

    assert_eq!(texts(&report), [MEDIA, AUTO_SYNC, "Хук есть и в коде."]);
}

#[test]
fn items_joined_only_through_a_third_one_are_one_mismatch_in_the_place_of_the_first() {
    let docs = place("tech_docs", "a.md", 1, "один");
    let code = place("code", "b.rs", 2, "два");
    let report = three_pairs(
        vec![contradiction(1, "Первый.", vec![docs.clone()])],
        vec![
            item(
                2,
                Some("unrequested"),
                "Другой.",
                vec![place("code", "z.rs", 9, "иное")],
            ),
            contradiction(3, "Второй.", vec![code.clone()]),
        ],
        vec![contradiction(4, "Связка.", vec![docs, code])],
    );

    let mismatches = mismatches_of(&report);

    assert_eq!(texts(&report), ["Связка.", "Другой."]);
    assert_eq!(mismatches[0].places.len(), 2, "{mismatches:?}");
}

#[test]
fn the_first_of_items_with_as_many_lines_words_the_mismatch() {
    let shared = place("client", "a.md", 1, "один");
    let report = three_pairs(
        vec![contradiction(
            1,
            "**Слои говорят разное:** первый [1].",
            vec![shared.clone()],
        )],
        vec![contradiction(2, "Второй.", vec![shared])],
        vec![],
    );

    assert_eq!(texts(&report), ["Первый."]);
}

/// As the notebook words the items of real reports: the kind in quotes, bold or not.
#[test]
fn the_kind_goes_with_the_quotes_around_it_and_the_quotes_of_the_gist_stay() {
    for (told, gist) in [
        (
            "«Слои говорят разное» — в решении одно, в коде другое.",
            "В решении одно, в коде другое.",
        ),
        (
            "**«Слои говорят разное»** — в решении одно.",
            "В решении одно.",
        ),
        (
            "**«Слои говорят разное»:** в решении одно.",
            "В решении одно.",
        ),
        (
            "\"Слои говорят разное\": \"Оплата\" забыта.",
            "\"Оплата\" забыта.",
        ),
        (
            "«Слои говорят разное» — «Оплата» картой забыта.",
            "«Оплата» картой забыта.",
        ),
        (
            "Слои говорят разное: «Оплата» картой забыта.",
            "«Оплата» картой забыта.",
        ),
        (
            "Слои говорят разное: \"Оплата\" забыта.",
            "\"Оплата\" забыта.",
        ),
    ] {
        let report = client_and_code(vec![item(1, Some("contradiction"), told, vec![])]);

        assert_eq!(texts(&report), [gist], "{told}");
    }
}

#[test]
fn different_kinds_on_one_line_and_unknown_kinds_stay_apart() {
    let shared = || vec![place("client", "a.md", 1, "один")];
    let report = client_and_code(vec![
        item(1, Some("contradiction"), "Разное.", shared()),
        item(2, Some("unimplemented"), "Нет в коде.", shared()),
        item(3, None, "Странность.", shared()),
        item(4, None, "Ещё странность.", shared()),
    ]);

    assert_eq!(
        texts(&report),
        ["Разное.", "Нет в коде.", "Странность.", "Ещё странность."]
    );
}

#[test]
fn the_same_words_are_one_line_only_in_one_file_and_on_one_page_of_a_pdf() {
    let on = |number, places| vec![contradiction(number, "Язык.", vec![places])];
    let apart = three_pairs(
        on(1, page("brief.pdf", 1, "на русском")),
        on(2, page("brief.pdf", 2, "на русском")),
        on(3, page("other.pdf", 1, "на русском")),
    );
    let together = three_pairs(
        on(1, page("brief.pdf", 2, "на русском")),
        on(2, page("brief.pdf", 2, "на русском")),
        vec![],
    );

    assert_eq!(mismatches_of(&apart).len(), 3);
    assert_eq!(mismatches_of(&together).len(), 1);
}

#[test]
fn a_mismatch_without_exact_lines_names_no_silent_layer() {
    let report = client_and_code(vec![item(1, Some("contradiction"), "Где-то.", vec![])]);

    assert_eq!(mismatches_of(&report)[0].silent, []);
}

#[test]
fn a_mismatch_is_the_same_in_a_later_report_by_its_kind_and_a_line_of_it() {
    let first = client_and_code(vec![item(
        1,
        Some("contradiction"),
        "Скидка.",
        vec![
            place("client", "a.md", 1, "10%"),
            place("code", "b.rs", 2, "0.15"),
        ],
    )]);
    let later = client_and_code(vec![
        item(
            1,
            Some("contradiction"),
            "Скидка иначе.",
            vec![place("client", "a.md", 7, "10%")],
        ),
        item(
            2,
            Some("unimplemented"),
            "Нет скидки.",
            vec![place("client", "a.md", 7, "10%")],
        ),
    ]);

    let decided = &mismatches_of(&first)[0];
    let found = mismatches_of(&later);

    assert!(decided.is_same(&found[0]));
    assert!(!decided.is_same(&found[1]));
}

#[test]
fn a_line_two_mismatches_stand_on_makes_neither_the_other_in_its_report_or_a_later_one() {
    let first = mismatches_of(&two_of_one_list());
    let only_one_is_left = mismatches_of(&three_pairs(
        vec![unrequested(1, "Хук Stop никто не заказывал.")],
        vec![],
        vec![],
    ));

    assert!(!first[0].is_same(&first[1]));
    assert!(!first[0].is_same(&only_one_is_left[0]));
    assert!(!only_one_is_left[0].is_same(&first[0]));
}

#[test]
fn mismatches_of_one_line_are_found_again_by_their_words_or_by_a_line_of_their_own() {
    let own = || place("code", "media.rs", 1, "fn generate()");
    let with_own = |text: &str| {
        let mut told = unrequested(1, text);
        told["places"].as_array_mut().unwrap().push(own());
        told
    };
    let first = mismatches_of(&three_pairs(
        vec![with_own(MEDIA), unrequested(2, AUTO_SYNC)],
        vec![],
        vec![],
    ));
    let later = mismatches_of(&three_pairs(
        vec![
            unrequested(1, AUTO_SYNC),
            with_own("Медиа никто не просил."),
        ],
        vec![],
        vec![],
    ));

    let same: Vec<Vec<bool>> = first
        .iter()
        .map(|decided| later.iter().map(|found| decided.is_same(found)).collect())
        .collect();
    assert_eq!(same, [[false, true], [true, false]]);
}

#[test]
fn one_quote_led_to_different_files_joins_its_items_and_keeps_both_files() {
    let cited = "=== файл: src/discount.ts ===const DISCOUNT = 0.15;=== файл: src/menu.ts ===const MENU = [];";
    let report = three_pairs(
        vec![],
        vec![contradiction(
            1,
            "Скидка.",
            vec![place("code", "src/discount.ts", 1, cited)],
        )],
        vec![contradiction(
            1,
            "Скидка.",
            vec![place("code", "src/menu.ts", 1, cited)],
        )],
    );

    let mismatches = mismatches_of(&report);

    assert_eq!(mismatches.len(), 1);
    let paths: Vec<_> = mismatches[0]
        .places
        .iter()
        .map(|p| p.path.as_str())
        .collect();
    assert_eq!(paths, ["src/discount.ts", "src/menu.ts"]);
}

#[test]
fn a_layer_beside_a_quoted_one_without_a_place_is_silent() {
    let mut lost = contradiction(1, "Скидка.", vec![]);
    lost["unplaced"] = json!(["client"]);

    let mismatch = &mismatches_of(&client_and_code(vec![lost]))[0];

    assert_eq!(mismatch.unplaced, [Layer::Client]);
    assert_eq!(mismatch.silent, [Layer::Code]);
}
