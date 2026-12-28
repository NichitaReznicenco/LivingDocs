mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Reply, Scripted};
use common::{built_at, write};
use livingdocs_core::analysis::{Layer, analyze_project};
use livingdocs_core::chat::ChatAnswer;
use livingdocs_core::discussion::{
    Asked, Attachment, FileDiscussionStore, Remark, RemarkKind, ask_in_discussion, create_chat,
    draft_document, keep_decisions, read_discussion,
};
use livingdocs_core::edits::{EditModel, EditModelError, SuggestedEdit, propose_edits};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::mismatches::{Decision, Mismatch, Verdict, mismatches_of};
use livingdocs_core::report_comparison::{compare_report, compare_report_in_chat};
use livingdocs_core::sync::{SyncError, sync_project};
use livingdocs_core::test_project;
use serde_json::json;

const CLIENT: &str = "Документация заказчика";
const DISCOUNT_10: &str = "Постоянный гость получает скидку 10% на весь заказ";
const CARD: &str = "Оплата картой через терминал у стойки";
const NO_DELIVERY: &str = "У кофейни нет курьеров, гости забирают заказ сами";
/// Looks like a GitHub token to the redaction.
const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
/// `MAX_QUESTION_CHARS`: what one question to the notebook may carry.
const QUESTION_LIMIT: usize = 3_500;

/// The coffee shop, analysed and synced, with one chat; `notebook` answers with prepared replies.
struct Shop {
    dir: tempfile::TempDir,
    root: PathBuf,
    report: String,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    chat: String,
    notebook: Scripted,
}

fn shop(replies: Vec<Reply>) -> Shop {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    test_project::unpack(&root).unwrap();
    let report = analyze_project(
        &root,
        &FakeProvider::with_prepared(&test_project::PREPARED_ANSWERS),
        &FileManifestStore::new(dir.path().join("analysis")),
        built_at(),
        &mut |_| {},
    )
    .unwrap()
    .path;
    let manifests = FileManifestStore::new(dir.path().join("manifests"));
    let notebook = Scripted::new(replies);
    sync_project(&root, &notebook, &manifests, built_at()).unwrap();
    let discussions = FileDiscussionStore::new(dir.path().join("discussions"));
    let chat = create_chat(&root, &discussions, at()).unwrap().id;
    Shop {
        root,
        report,
        manifests,
        discussions,
        chat,
        notebook,
        dir,
    }
}

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-12-23T12:00:00+02:00").unwrap()
}

const PLAIN: Reply = ("Ответ.", vec![]);

impl Shop {
    /// The discount, the card payment, the delivery and the tips, in the report's order.
    fn mismatches(&self) -> Vec<Mismatch> {
        compare_report(&self.root, &self.report)
            .unwrap()
            .mismatches
            .into_iter()
            .map(|compared| compared.mismatch)
            .collect()
    }

    fn ask<'q>(&self, asked: impl Into<Asked<'q>>) -> Result<ChatAnswer, SyncError> {
        ask_in_discussion(
            &self.root,
            asked,
            &self.notebook,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            at(),
        )
    }

    fn decide(&self, mismatch: &Mismatch, verdict: Verdict) {
        self.try_decide(vec![(mismatch, verdict)]).unwrap();
    }

    fn try_decide(&self, decided: Vec<(&Mismatch, Verdict)>) -> Result<(), SyncError> {
        let decisions = decided
            .into_iter()
            .map(|(mismatch, verdict)| Decision {
                mismatch: mismatch.clone(),
                verdict,
            })
            .collect();
        keep_decisions(
            &self.root,
            decisions,
            &self.discussions.chat(&self.chat),
            at(),
        )
    }

    fn remarks(&self) -> Vec<Remark> {
        read_discussion(&self.root, &self.discussions.chat(&self.chat))
            .unwrap()
            .remarks
    }

    fn last_asked(&self) -> String {
        self.notebook.asked().pop().unwrap()
    }

    /// What the notebook is given to draft a document from this chat.
    fn draft_materials(&self) -> String {
        draft_document(
            &self.root,
            "docs/decision.md",
            &self.notebook,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            &mut |_| {},
        )
        .unwrap();
        self.notebook
            .added()
            .into_iter()
            .rfind(|added| added.title == "Материалы обсуждения")
            .unwrap()
            .content
    }

    fn edit_request(&self) -> String {
        let model = Listening::default();
        propose_edits(
            &self.root,
            &model,
            &self.manifests,
            &self.discussions.chat(&self.chat),
        )
        .unwrap();
        model.0.into_inner().unwrap()
    }
}

const fn right(layer: Layer) -> Verdict {
    Verdict::Layer { layer }
}

fn own(text: &str) -> Verdict {
    Verdict::Own { text: text.into() }
}

fn assert_contains(text: &str, part: &str) {
    assert!(text.contains(part), "no {part:?} in:\n{text}");
}

const DISCOUNT_DECIDED: &str = "Договорённость: Заказчик просил скидку 10% с шестого заказа, а код даёт \
                                15% уже с четвёртого — верно у заказчика";

/// As the models are told it: the word first.
const CLIENT_IS_RIGHT: &str = "Договорённость: верно у заказчика. Несоответствие: Заказчик просил скидку \
                               10% с шестого заказа, а код даёт 15% уже с четвёртого.";

#[test]
fn a_mismatch_told_at_length_never_costs_the_question_the_word_on_it() {
    let shop = shop(vec![PLAIN]);
    let mut mismatch = shop.mismatches()[0].clone();
    mismatch.text = format!("Скидка {}.", "а".repeat(900));

    shop.decide(&mismatch, right(Layer::Client));
    shop.ask("Какая скидка?").unwrap();

    assert_contains(&shop.last_asked(), "Договорённость: верно у заказчика");
}

#[test]
fn a_decision_is_a_remark_and_reaches_the_next_question_the_draft_and_the_edits() {
    let shop = shop(vec![
        PLAIN,
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let discount = &shop.mismatches()[0];

    shop.decide(discount, right(Layer::Client));

    let remarks = shop.remarks();
    assert_eq!(remarks.len(), 1);
    assert_eq!(remarks[0].kind, RemarkKind::Decision);
    assert_eq!(remarks[0].text, DISCOUNT_DECIDED);
    assert_eq!(remarks[0].decision.as_ref().unwrap().mismatch, *discount);

    shop.ask("Какая скидка?").unwrap();
    let told = [
        shop.last_asked(),
        shop.draft_materials(),
        shop.edit_request(),
    ];
    for told in &told {
        assert_contains(told, CLIENT_IS_RIGHT);
        assert_contains(told, &format!("«{DISCOUNT_10}»"));
    }
    assert!(
        told[0].ends_with("\n\nНовый вопрос: Какая скидка?"),
        "{}",
        told[0]
    );
}

#[test]
fn a_decision_in_words_of_ones_own_is_told_as_worded() {
    let shop = shop(vec![PLAIN]);
    let discount = &shop.mismatches()[0];

    shop.decide(discount, own(" Скидка 12% с пятого заказа. "));
    shop.ask("Какая скидка?").unwrap();

    assert_contains(
        &shop.last_asked(),
        "Договорённость: должно быть так: Скидка 12% с пятого заказа. Несоответствие: ",
    );
}

#[test]
fn a_silent_layer_can_be_right_and_says_the_rest_is_too_much() {
    let shop = shop(vec![]);
    let tips = &shop.mismatches()[3];
    assert_eq!(tips.silent, [Layer::Client]);

    shop.decide(tips, right(Layer::Client));

    assert_contains(
        &shop.remarks()[0].text,
        "— верно у заказчика, где об этом ничего не сказано: остальное лишнее",
    );
}

#[test]
fn the_last_decision_on_a_mismatch_stands_and_the_replaced_one_is_seen_but_told_to_no_model() {
    let shop = shop(vec![
        PLAIN,
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let mismatches = shop.mismatches();
    shop.decide(&mismatches[0], right(Layer::Code));
    shop.decide(&mismatches[1], right(Layer::TechDocs));

    shop.decide(&mismatches[0], right(Layer::Client));

    let replaced: Vec<bool> = shop
        .remarks()
        .iter()
        .map(|remark| remark.replaced)
        .collect();
    assert_eq!(replaced, [true, false, false]);
    shop.ask("Какая скидка?").unwrap();
    let request = shop.edit_request();
    for told in [&shop.last_asked(), &shop.draft_materials(), &request] {
        assert_contains(told, "верно у заказчика");
        assert_contains(told, "верно в технической документации");
        assert!(!told.contains("верно в коде"), "{told}");
    }
    assert!(!request.contains("[1]"), "{request}");
    assert_contains(
        &request,
        "[2] Договорённость: верно в технической документации",
    );
}

/// Two things nobody asked for, told of one list the notebook cites whole.
#[test]
fn a_decision_on_one_of_two_mismatches_on_one_line_is_not_the_other_s() {
    let shop = shop(vec![PLAIN]);
    let list = json!({
        "layer": "tech_docs", "package": "Архитектура", "path": "README.md",
        "line_from": 9, "line_to": 10, "cited_text": "- Медиа\n- Автосинхронизация",
    });
    let item = |number: u32, text: &str| json!({ "number": number, "kind": "unrequested", "text": text, "places": [list] });
    let report = serde_json::from_value(json!({
        "started_at": "2026-12-22T16:22:00+02:00", "commit": null, "pairs": [{
            "left": "client", "right": "tech_docs", "state": "checked",
            "items": [item(1, "Медиа не просили."), item(2, "Автосинхронизацию не просили.")],
        }],
    }))
    .unwrap();
    let [media, auto_sync] = &mismatches_of(&report)[..] else {
        panic!("two mismatches expected");
    };
    let discussion = || read_discussion(&shop.root, &shop.discussions.chat(&shop.chat)).unwrap();

    shop.decide(media, right(Layer::TechDocs));

    assert_eq!(
        discussion().verdict_on(media),
        Some(&right(Layer::TechDocs))
    );
    assert_eq!(discussion().verdict_on(auto_sync), None);

    shop.decide(auto_sync, right(Layer::Client));

    assert_eq!(
        discussion().verdict_on(media),
        Some(&right(Layer::TechDocs))
    );
    assert_eq!(
        discussion().verdict_on(auto_sync),
        Some(&right(Layer::Client))
    );
    assert!(shop.remarks().iter().all(|remark| !remark.replaced));
}

#[test]
fn several_decisions_are_kept_together_or_not_at_all() {
    let shop = shop(vec![]);
    let mismatches = shop.mismatches();

    let refused = shop.try_decide(vec![
        (&mismatches[0], right(Layer::Client)),
        (&mismatches[1], own("  ")),
    ]);
    let not_there = shop.try_decide(vec![(&mismatches[2], right(Layer::TechDocs))]);

    assert!(matches!(refused, Err(SyncError::Refused(_))), "{refused:?}");
    assert!(
        matches!(not_there, Err(SyncError::Refused(_))),
        "{not_there:?}"
    );
    assert_eq!(shop.remarks(), vec![]);

    shop.try_decide(vec![
        (&mismatches[0], right(Layer::Client)),
        (&mismatches[2], right(Layer::Client)),
    ])
    .unwrap();
    assert_eq!(shop.remarks().len(), 2);
}

#[test]
fn a_new_report_shows_the_same_mismatch_already_decided_in_the_chat_it_was_decided_in() {
    let shop = shop(vec![]);
    shop.decide(&shop.mismatches()[0], right(Layer::Client));
    let chat = shop.discussions.chat(&shop.chat);
    let later = analyze_project(
        &shop.root,
        &FakeProvider::with_prepared(&test_project::PREPARED_ANSWERS),
        &FileManifestStore::new(shop.dir.path().join("later")),
        at(),
        &mut |_| {},
    )
    .unwrap()
    .path;
    assert_ne!(later, shop.report);
    let verdicts = |chat| -> Vec<Option<Verdict>> {
        compare_report_in_chat(&shop.root, &later, chat)
            .unwrap()
            .mismatches
            .into_iter()
            .map(|compared| compared.verdict)
            .collect()
    };

    assert_eq!(
        verdicts(&chat),
        [Some(right(Layer::Client)), None, None, None]
    );
    let other = create_chat(&shop.root, &shop.discussions, at()).unwrap().id;
    assert_eq!(
        verdicts(&shop.discussions.chat(&other)),
        [None, None, None, None]
    );
}

#[test]
fn an_answer_on_the_lines_of_a_mismatch_comes_with_it_and_the_word_standing_on_it() {
    let reply = || ("Скидка 10% [1].", vec![(1, CLIENT, DISCOUNT_10)]);
    let shop = shop(vec![reply(), reply()]);
    let discount = &shop.mismatches()[0];

    let answer = shop.ask("Какая скидка у постоянного гостя?").unwrap();

    assert_eq!(answer.mismatches.len(), 1, "{:?}", answer.mismatches);
    assert_eq!(answer.mismatches[0].mismatch, *discount);
    assert_eq!(answer.mismatches[0].verdict, None);
    assert_eq!(shop.notebook.asked().len(), 1, "the notebook is asked once");

    shop.decide(discount, right(Layer::Client));
    let kept = shop.remarks()[1].mismatches.clone();
    assert_eq!(kept[0].verdict, Some(right(Layer::Client)));
    let again = shop.ask("А теперь?").unwrap();
    assert_eq!(again.mismatches[0].verdict, Some(right(Layer::Client)));
}

#[test]
fn an_answer_on_other_lines_or_on_lines_changed_since_comes_without_mismatches() {
    let shop = shop(vec![
        (
            "Гость заказывает у стойки [1].",
            vec![(1, CLIENT, "# Общие требования")],
        ),
        ("Скидка [1].", vec![(1, CLIENT, DISCOUNT_10)]),
    ]);

    let elsewhere = shop.ask("Где заказывают?").unwrap();
    let request = "docs/client/features/F-002-regular-guest-discount.md";
    let text = fs::read_to_string(shop.root.join(request)).unwrap();
    let rewritten = text
        .replace(DISCOUNT_10, "Скидка постоянному гостю отменена")
        .replace("пять заказов", "сто заказов");
    write(&shop.root, request, &rewritten);
    let changed = shop.ask("Какая скидка?").unwrap();

    assert_eq!(elsewhere.mismatches, vec![]);
    assert_eq!(changed.mismatches, vec![]);
}

#[test]
fn a_report_that_cannot_be_read_costs_the_answer_only_its_mismatches() {
    let shop = shop(vec![("Скидка 10% [1].", vec![(1, CLIENT, DISCOUNT_10)])]);
    write(&shop.root, &shop.report.replace(".md", ".json"), "{ обрыв");

    let answer = shop.ask("Какая скидка?").unwrap();

    assert_eq!(answer.sources.len(), 1);
    assert_eq!(answer.mismatches, vec![]);
    assert_eq!(shop.remarks().len(), 2);
}

fn step(text: &str) -> Attachment {
    Attachment::Step {
        title: Some("Согласовать скидку".into()),
        text: text.into(),
    }
}

#[test]
fn what_is_attached_goes_with_the_question_and_stays_with_it_for_the_models() {
    let shop = shop(vec![
        PLAIN,
        PLAIN,
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let attached = vec![
        Attachment::Mismatch {
            mismatch: shop.mismatches()[0].clone(),
        },
        step("Слои говорят разное."),
    ];

    shop.ask(Asked {
        question: "Как поступить?",
        attached: attached.clone(),
    })
    .unwrap();

    let asked = shop.last_asked();
    assert!(
        asked.starts_with(
            "К новому вопросу прикреплено:\n\nСлои говорят разное: Заказчик просил скидку 10%"
        ),
        "{asked}"
    );
    assert_contains(&asked, &format!("«{DISCOUNT_10}»"));
    assert_contains(
        &asked,
        "Шаг сводки: Согласовать скидку. Слои говорят разное.",
    );
    assert!(asked.ends_with("Новый вопрос: Как поступить?"), "{asked}");
    let question = &shop.remarks()[0];
    assert_eq!(question.text, "Как поступить?");
    assert_eq!(question.attached, attached);

    shop.ask("А потом?").unwrap();
    assert_contains(
        &shop.last_asked(),
        "Слои говорят разное: Заказчик просил скидку",
    );
    assert_contains(&shop.draft_materials(), "Шаг сводки: Согласовать скидку");
    assert_contains(&shop.edit_request(), "Шаг сводки: Согласовать скидку");
}

#[test]
fn a_steps_code_and_lists_reach_the_notebook_as_they_were_written() {
    let shop = shop(vec![PLAIN]);

    shop.ask(Asked {
        question: "С чего начать?",
        attached: vec![
            step("```\nnpm test\n```"),
            step("Причины:\n- медиа;\n- хук."),
            step("- Одна причина."),
            Attachment::Step {
                title: None,
                text: "- Сверка.\n- Сборка.".into(),
            },
        ],
    })
    .unwrap();

    assert_contains(
        &shop.last_asked(),
        "Шаг сводки: Согласовать скидку.\n\n```\nnpm test\n```\n\n\
         Шаг сводки: Согласовать скидку.\n\nПричины:\n- медиа;\n- хук.\n\n\
         Шаг сводки: Согласовать скидку.\n\n- Одна причина.\n\n\
         Шаг сводки:\n\n- Сверка.\n- Сборка.\n\n",
    );
}

#[test]
fn a_question_too_long_only_with_what_is_attached_is_refused_before_anything_is_asked_or_kept() {
    let shop = shop(vec![PLAIN]);
    let question = "я".repeat(QUESTION_LIMIT - 100);

    let error = shop
        .ask(Asked {
            question: &question,
            attached: vec![step(&"ю".repeat(200))],
        })
        .unwrap_err();

    let SyncError::Refused(reason) = &error else {
        panic!("{error:?}");
    };
    assert_contains(reason, "Вопрос вместе с прикреплённым слишком длинный");
    assert_contains(reason, "из 3500");
    assert_eq!(shop.notebook.asked(), Vec::<String>::new());
    assert_eq!(shop.remarks(), vec![]);
    shop.ask(question.as_str()).unwrap();
}

/// The seniority: the question, what is attached, the decisions, the pairs.
#[test]
fn what_does_not_fit_drops_from_the_pairs_first_then_from_the_oldest_decisions() {
    let shop = shop(vec![PLAIN, PLAIN, PLAIN, PLAIN]);
    let mismatches = shop.mismatches();
    shop.ask("пара реплик").unwrap();
    shop.decide(&mismatches[0], own(&format!("старое {}", "а".repeat(900))));
    shop.decide(&mismatches[1], own(&format!("новое {}", "б".repeat(900))));
    let asked_with = |length: usize| {
        shop.ask(Asked {
            question: &"я".repeat(length),
            attached: vec![step("Прикреплённый шаг.")],
        })
        .unwrap();
        let asked = shop.last_asked();
        assert!(asked.chars().count() <= QUESTION_LIMIT);
        assert_contains(&asked, "Прикреплённый шаг");
        ["пара реплик", "старое", "новое"].map(|part| asked.contains(part))
    };

    assert_eq!(asked_with(100), [true, true, true]);
    assert_eq!(asked_with(1_900), [false, true, true]);
    assert_eq!(asked_with(2_500), [false, false, true]);
}

#[test]
fn secrets_are_cut_out_of_decisions_and_of_what_is_attached() {
    let shop = shop(vec![
        PLAIN,
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let mut mismatch = shop.mismatches()[0].clone();
    mismatch.places[0].cited_text = format!("const KEY = \"{TOKEN}\";");
    shop.decide(&mismatch, right(Layer::Client));

    shop.ask(Asked {
        question: "Что с ключом?",
        attached: vec![Attachment::Mismatch { mismatch }, step(TOKEN)],
    })
    .unwrap();

    for told in [
        shop.last_asked(),
        shop.draft_materials(),
        shop.edit_request(),
    ] {
        assert!(!told.contains(TOKEN), "{told}");
        assert_contains(&told, CLIENT_IS_RIGHT);
        assert_contains(&told, "[строка вырезана: похожа на секрет]");
    }
}

#[test]
fn a_chat_kept_by_an_earlier_version_reads_as_before() {
    let shop = shop(vec![]);
    let file = fs::read_dir(shop.dir.path().join("discussions"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(
        &file,
        r#"{"next_id":1,"chats":[{"id":"1","title":null,"created_at":"2026-12-09T10:00:00+02:00",
            "archived":false,"remarks":[
            {"kind":"summary","text":"Всё сделано [1].","citations":[],"at":"2026-12-09T10:41:00+02:00",
             "file":"docs/summaries/2026-12-09-1041.md"},
            {"kind":"question","text":"Что дальше?","citations":[],"at":"2026-12-09T10:42:00+02:00"},
            {"kind":"answer","text":"Скидка.","citations":[],"at":"2026-12-09T10:42:05+02:00"}]}]}"#,
    )
    .unwrap();

    let remarks = shop.remarks();

    assert_eq!(remarks.len(), 3);
    assert_eq!(remarks[0].kind, RemarkKind::Summary);
    assert!(remarks[0].file_deleted);
    assert_eq!(remarks[1].attached, vec![]);
    assert_eq!(remarks[2].mismatches, vec![]);
}

/// An edit model that proposes nothing and keeps what it was asked.
#[derive(Default)]
struct Listening(Mutex<String>);

impl EditModel for Listening {
    fn propose(
        &self,
        _mirror: &std::path::Path,
        request: &str,
    ) -> Result<Vec<SuggestedEdit>, EditModelError> {
        *self.0.lock().unwrap() = request.to_string();
        Ok(Vec::new())
    }
}

#[test]
fn card_and_delivery_are_mismatches_of_their_own_under_an_answer_on_both() {
    let shop = shop(vec![(
        "Карта [1], доставки нет [2].",
        vec![(1, CLIENT, CARD), (2, CLIENT, NO_DELIVERY)],
    )]);

    let answer = shop.ask("Что с оплатой и доставкой?").unwrap();

    let mismatches = shop.mismatches();
    let under: Vec<&Mismatch> = answer
        .mismatches
        .iter()
        .map(|decided| &decided.mismatch)
        .collect();
    assert_eq!(under, [&mismatches[1], &mismatches[2]]);
}

#[test]
fn a_layer_whose_place_was_not_found_can_be_right_and_is_not_told_as_silent() {
    let shop = shop(vec![PLAIN]);
    let mut tips = shop.mismatches()[3].clone();
    tips.unplaced = std::mem::take(&mut tips.silent);

    shop.decide(&tips, right(Layer::Client));
    shop.ask("Нужны ли чаевые?").unwrap();

    let asked = shop.last_asked();
    assert_contains(
        &asked,
        "- документация заказчика: точное место цитаты не найдено",
    );
    assert!(!asked.contains("ничего не сказано"), "{asked}");
}
