mod common;

use std::path::Path;

use common::scripted_cli::{Call, ScriptedRunner, args, cancelled, exit, ok, with_stderr};
use livingdocs_core::notebooklm_provider::{
    CliOutput, CliRunner, NotebookLmProvider, ProcessRunner,
};
use livingdocs_core::provider::{
    Account, CreationStage, MediaKind, NotebookId, NotebookProvider, ProviderError, SourceId,
    SourceInfo, StartedArtifact,
};

#[test]
fn create_notebook_returns_the_id_the_cli_reports() {
    let runner = ScriptedRunner::replying([ok("02-create")]);
    let provider = NotebookLmProvider::new(&runner);

    let id = provider.create_notebook("LivingDocs");

    assert_eq!(
        id,
        Ok(NotebookId("25a31d2e-134e-4403-a2df-b511450d4ee7".into()))
    );
    assert_eq!(
        runner.calls(),
        vec![Call {
            args: args(&["create", "LivingDocs", "--json"]),
            stdin: None
        }]
    );
}

const NOTEBOOK: &str = "25a31d2e-134e-4403-a2df-b511450d4ee7";

fn notebook() -> NotebookId {
    NotebookId(NOTEBOOK.into())
}

#[test]
fn add_source_sends_the_text_on_stdin_and_waits_until_the_source_is_ready() {
    let runner =
        ScriptedRunner::replying([ok("03-add-text-03-tickets"), ok("04-wait-01-glossary")]);
    let provider = NotebookLmProvider::new(&runner);

    let id = provider.add_source(
        &notebook(),
        "Тикеты",
        "---\nпроект: LivingDocs\n---\n\nтекст",
    );

    let added = "761defb2-c025-4eab-bae7-92cde6d7ec42";
    assert_eq!(id, Ok(SourceId(added.into())));
    assert_eq!(
        runner.calls(),
        vec![
            Call {
                args: args(&[
                    "source",
                    "add",
                    "-",
                    "--type",
                    "text",
                    "--title",
                    "Тикеты",
                    "-n",
                    NOTEBOOK,
                    "--json"
                ]),
                stdin: Some("---\nпроект: LivingDocs\n---\n\nтекст".into()),
            },
            Call {
                args: args(&[
                    "source",
                    "wait",
                    added,
                    "-n",
                    NOTEBOOK,
                    "--timeout",
                    "300",
                    "--json"
                ]),
                stdin: None,
            },
        ]
    );
}

#[test]
fn list_sources_reports_id_and_title_of_every_source() {
    let runner = ScriptedRunner::replying([ok("05-list-before-delete")]);
    let provider = NotebookLmProvider::new(&runner);

    let sources = provider.list_sources(&notebook());

    let source = |id: &str, title: &str| SourceInfo {
        id: SourceId(id.into()),
        title: title.into(),
    };
    assert_eq!(
        sources,
        Ok(vec![
            source("2737cbdc-8fdc-465a-8f01-b5b63585e7a9", "01-glossary.md"),
            source("ecf1f2ab-07be-4162-a939-646210cf0296", "02-adr.md"),
            source("761defb2-c025-4eab-bae7-92cde6d7ec42", "03-tickets.md"),
        ])
    );
    assert_eq!(
        runner.calls()[0].args,
        args(&["source", "list", "-n", NOTEBOOK, "--json"])
    );
}

#[test]
fn delete_source_confirms_without_prompting() {
    let runner = ScriptedRunner::replying([ok("07-delete-source")]);
    let provider = NotebookLmProvider::new(&runner);
    let source = SourceId("761defb2-c025-4eab-bae7-92cde6d7ec42".into());

    assert_eq!(provider.delete_source(&notebook(), &source), Ok(()));
    assert_eq!(
        runner.calls()[0].args,
        args(&[
            "source", "delete", &source.0, "-n", NOTEBOOK, "-y", "--json"
        ])
    );
}

#[test]
fn source_that_never_becomes_ready_fails_naming_the_package() {
    let runner =
        ScriptedRunner::replying([ok("03-add-text-03-tickets"), exit(2, "04-wait-timeout")]);
    let provider = NotebookLmProvider::new(&runner);

    let error = provider
        .add_source(&notebook(), "Тикеты", "текст")
        .unwrap_err()
        .to_string();

    assert!(error.contains("«Тикеты»"), "{error}");
    assert!(error.contains("not ready after 300.0s"), "{error}");
}

#[test]
fn source_gone_while_waiting_fails_naming_the_package_not_the_notebook() {
    let runner = ScriptedRunner::replying([
        ok("03-add-text-03-tickets"),
        exit(1, "16-delete-missing-source"),
    ]);
    let provider = NotebookLmProvider::new(&runner);

    let error = provider
        .add_source(&notebook(), "Тикеты", "текст")
        .unwrap_err();

    assert!(
        matches!(&error, ProviderError::Failed(message) if message.contains("«Тикеты»")),
        "{error:?}"
    );
}

fn listing_fails_with(reply: CliOutput) -> ProviderError {
    let runner = ScriptedRunner::replying([reply]);
    NotebookLmProvider::new(&runner)
        .list_sources(&notebook())
        .unwrap_err()
}

#[test]
fn missing_login_asks_to_log_in_through_the_browser() {
    let error = listing_fails_with(exit(1, "00-auth-required"));

    assert_eq!(error, ProviderError::AuthRequired);
    assert!(
        error
            .to_string()
            .contains("notebooklm login --browser chrome")
    );
}

#[test]
fn expired_login_asks_to_log_in_again() {
    assert_eq!(
        listing_fails_with(exit(1, "14-auth-expired")),
        ProviderError::AuthRequired
    );
}

#[test]
fn any_auth_code_asks_to_log_in() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(1),
        stdout: r#"{"error": true, "code": "AUTH_EXPIRED", "message": "Session expired"}"#.into(),
        stderr: String::new(),
    });

    assert_eq!(error, ProviderError::AuthRequired);
}

/// Live sample: a missing notebook is a generic `NOTEBOOKLM_ERROR`, not `NOT_FOUND`.
#[test]
fn listing_a_missing_notebook_reports_it_not_found() {
    assert_eq!(
        listing_fails_with(exit(1, "15-list-missing-notebook")),
        ProviderError::NotebookNotFound(notebook())
    );
}

/// A false "lost notebook" would reset the manifest and create a second real notebook.
#[test]
fn other_server_errors_do_not_count_as_a_lost_notebook() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(1),
        stdout:
            r#"{"error": true, "code": "NOTEBOOKLM_ERROR", "message": "Error: RPC LIST failed"}"#
                .into(),
        stderr: String::new(),
    });

    assert_eq!(
        error,
        ProviderError::Failed("Error: RPC LIST failed".into())
    );
}

const PERMISSION_DENIED: &str = "30-list-permission-denied";

/// Live sample: a notebook of another Google account is refused, not reported missing.
#[test]
fn listing_a_notebook_of_another_account_reports_access_denied() {
    assert_eq!(
        listing_fails_with(exit(1, PERMISSION_DENIED)),
        ProviderError::NotebookAccessDenied(notebook())
    );
}

#[test]
fn adding_a_source_to_a_denied_notebook_reports_access_denied() {
    let runner = ScriptedRunner::replying([exit(1, PERMISSION_DENIED)]);

    assert_eq!(
        NotebookLmProvider::new(&runner).add_source(&notebook(), "Тикеты", "текст"),
        Err(ProviderError::NotebookAccessDenied(notebook()))
    );
}

#[test]
fn asking_a_denied_notebook_reports_access_denied() {
    let runner = ScriptedRunner::replying([exit(1, PERMISSION_DENIED)]);

    assert_eq!(
        NotebookLmProvider::new(&runner).ask(&notebook(), "Почему ядро на Rust?", &[]),
        Err(ProviderError::NotebookAccessDenied(notebook()))
    );
}

#[test]
fn infographic_of_a_denied_notebook_reports_access_denied() {
    let (result, _) = infographic_with([exit(1, PERMISSION_DENIED)]);

    assert_eq!(result, Err(ProviderError::NotebookAccessDenied(notebook())));
}

/// Sources stay out of scope: only a notebook call turns the refusal into its own error.
#[test]
fn deleting_a_source_of_a_denied_notebook_stays_a_plain_failure() {
    let runner = ScriptedRunner::replying([exit(1, PERMISSION_DENIED)]);
    let source = SourceId("00000000".into());

    let result = NotebookLmProvider::new(&runner).delete_source(&notebook(), &source);

    assert!(
        matches!(&result, Err(ProviderError::Failed(message)) if message.contains("permission denied")),
        "{result:?}"
    );
}

#[test]
fn deleting_a_missing_source_reports_it_not_found() {
    let runner = ScriptedRunner::replying([exit(1, "16-delete-missing-source")]);
    let source = SourceId("00000000".into());

    assert_eq!(
        NotebookLmProvider::new(&runner).delete_source(&notebook(), &source),
        Err(ProviderError::SourceNotFound {
            notebook: notebook(),
            source_id: source.clone()
        })
    );
}

#[test]
fn network_failure_suggests_checking_the_connection() {
    let error = listing_fails_with(exit(1, "17-network-error"));

    assert_eq!(
        error,
        ProviderError::Network(
            "Network error: Connection failed: [Errno 11001] getaddrinfo failed".into()
        )
    );
    assert!(error.to_string().contains("Проверьте подключение"));
}

#[test]
fn crash_without_json_reports_the_start_of_stderr() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(2),
        stdout: String::new(),
        stderr: "Traceback (most recent call last):\n  ImportError: no module".into(),
    });

    let ProviderError::Failed(message) = error else {
        panic!("expected Failed, got {error:?}");
    };
    assert!(
        message.contains("Traceback (most recent call last)"),
        "{message}"
    );
}

#[test]
fn missing_cli_explains_how_to_install_it() {
    let runner = ProcessRunner::new(r"Z:\nowhere\notebooklm-missing.exe");

    let error = runner.run(&["--version"], None).unwrap_err();

    assert_eq!(
        error,
        ProviderError::NotInstalled {
            program: r"Z:\nowhere\notebooklm-missing.exe".into()
        }
    );
    assert!(error.to_string().contains("notebooklm-py[browser]==0.8.7"));
}

#[test]
fn path_that_cannot_be_run_points_to_the_settings() {
    let folder = env!("CARGO_MANIFEST_DIR");

    let error = ProcessRunner::new(folder)
        .run(&["--version"], None)
        .unwrap_err()
        .to_string();

    assert!(error.contains("настройках"), "{error}");
}

/// Real processes, as for Claude Code: `cmd` starts `ping`, which holds the pipe for about 29 s
/// unless the whole tree is ended.
#[cfg(windows)]
mod cancelled_process {
    use std::thread;
    use std::time::{Duration, Instant};

    use livingdocs_core::bounded_process::Cancel;
    use livingdocs_core::notebooklm_provider::{CliRunner, ProcessRunner};
    use livingdocs_core::provider::ProviderError;

    const PING_FOR_29_S: [&str; 5] = ["/c", "ping", "-n", "30", "127.0.0.1"];
    const PROMPTLY: Duration = Duration::from_secs(10);

    #[test]
    fn a_cancelled_call_of_the_cli_ends_its_whole_tree_and_says_so() {
        let cancel = Cancel::new();
        let runner = ProcessRunner::new("cmd").with_cancel(cancel.clone());
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            cancel.cancel();
        });
        let started = Instant::now();

        let stopped = runner.run(&PING_FOR_29_S, None);

        canceller.join().unwrap();
        assert_eq!(stopped, Err(ProviderError::Cancelled { started: None }));
        assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    }

    #[test]
    fn a_call_cancelled_before_it_starts_starts_nothing() {
        let cancel = Cancel::new();
        cancel.cancel();
        let runner = ProcessRunner::new("cmd").with_cancel(cancel);
        let started = Instant::now();

        let stopped = runner.run(&PING_FOR_29_S, None);

        assert_eq!(stopped, Err(ProviderError::Cancelled { started: None }));
        assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    }
}

const GLOSSARY_SOURCE: &str = "2737cbdc-8fdc-465a-8f01-b5b63585e7a9";
const DECISIONS_SOURCE: &str = "ecf1f2ab-07be-4162-a939-646210cf0296";

#[test]
fn ask_sends_the_question_on_stdin_and_reads_every_reference() {
    let runner = ScriptedRunner::replying([ok("10-ask-citations")]);
    let provider = NotebookLmProvider::new(&runner);
    let question = "Что такое манифест и почему ядро написано на Rust? Сошлись на источники.";

    let answer = provider.ask(&notebook(), question, &[]).unwrap();

    assert_eq!(
        runner.calls(),
        vec![Call {
            args: args(&["ask", "--prompt-file", "-", "-n", NOTEBOOK, "--json"]),
            stdin: Some(question.into()),
        }]
    );
    assert!(
        answer
            .text
            .starts_with("**Манифест** — это запись о последней синхронизации"),
        "{}",
        answer.text
    );
    let cited: Vec<(u32, &str)> = answer
        .references
        .iter()
        .map(|r| (r.number, r.source_id.0.as_str()))
        .collect();
    assert_eq!(
        cited,
        vec![
            (1, GLOSSARY_SOURCE),
            (2, DECISIONS_SOURCE),
            (3, DECISIONS_SOURCE)
        ]
    );
    assert!(
        answer.references[1]
            .cited_text
            .starts_with("Рассмотренные варианты: всё на Python"),
        "{}",
        answer.references[1].cited_text
    );
}

/// notebooklm-py leaves `cited_text` null for a fragment without text blocks, such as a table:
/// the answer stands, the reference keeps its source with no quote.
#[test]
fn a_reference_without_cited_text_keeps_the_answer_and_an_empty_quote() {
    let runner = ScriptedRunner::replying([ok("31-ask-reference-without-text")]);
    let provider = NotebookLmProvider::new(&runner);

    let answer = provider
        .ask(&notebook(), "Перепиши раздел «Ограничения».", &[])
        .unwrap();

    assert!(
        answer.text.starts_with("### Права человека"),
        "{}",
        answer.text
    );
    let cited: Vec<(u32, &str, &str)> = answer
        .references
        .iter()
        .map(|r| (r.number, r.source_id.0.as_str(), r.cited_text.as_str()))
        .collect();
    assert_eq!(
        cited,
        vec![
            (
                1,
                GLOSSARY_SOURCE,
                "Ни один файл не меняется без подтверждения пользователя."
            ),
            (2, DECISIONS_SOURCE, ""),
        ]
    );
}

/// Since 0.8.7 a used-up chat quota comes with the code of the media limit.
#[test]
fn a_question_over_the_quota_is_told_without_a_word_of_generation() {
    let runner = ScriptedRunner::replying([exit(1, "41-ask-rate-limited")]);
    let provider = NotebookLmProvider::new(&runner);

    let error = provider
        .ask(&notebook(), "Что такое манифест?", &[])
        .unwrap_err();

    assert_eq!(error, ProviderError::RateLimited);
    assert_eq!(
        error.to_string(),
        "лимит Gemini Notebook исчерпан. Попробуйте снова через несколько часов"
    );
}

/// Since 0.8.7 the reply counts the markers it left without a source.
#[test]
fn an_answer_with_unresolved_citations_is_read_as_it_is() {
    let runner = ScriptedRunner::replying([ok("42-ask-unresolved-citations")]);
    let provider = NotebookLmProvider::new(&runner);

    let answer = provider
        .ask(&notebook(), "Что такое манифест?", &[])
        .unwrap();

    assert_eq!(answer.text, "Манифест хранит хеши пакетов [cite: 3].");
    assert!(answer.references.is_empty());
}

#[test]
fn ask_limited_to_sources_passes_each_as_an_option() {
    let runner = ScriptedRunner::replying([ok("10-ask-citations")]);
    let provider = NotebookLmProvider::new(&runner);
    let question = "Чем глоссарий расходится с решениями?";
    let sources = [
        SourceId(GLOSSARY_SOURCE.into()),
        SourceId(DECISIONS_SOURCE.into()),
    ];

    provider.ask(&notebook(), question, &sources).unwrap();

    assert_eq!(
        runner.calls(),
        vec![Call {
            args: args(&[
                "ask",
                "--prompt-file",
                "-",
                "-n",
                NOTEBOOK,
                "-s",
                GLOSSARY_SOURCE,
                "-s",
                DECISIONS_SOURCE,
                "--json"
            ]),
            stdin: Some(question.into()),
        }]
    );
}

#[test]
fn asking_a_missing_notebook_reports_it_not_found() {
    let runner = ScriptedRunner::replying([exit(1, "15-list-missing-notebook")]);

    assert_eq!(
        NotebookLmProvider::new(&runner).ask(&notebook(), "Почему ядро на Rust?", &[]),
        Err(ProviderError::NotebookNotFound(notebook()))
    );
}

const INFOGRAPHIC_TASK: &str = "5f33105b-e0ef-4aa4-bd2d-9a8b8c40e5a9";

fn infographic_with(
    replies: impl IntoIterator<Item = CliOutput>,
) -> (Result<(), ProviderError>, Vec<Call>) {
    let runner = ScriptedRunner::replying(replies);
    let provider = NotebookLmProvider::new(&runner);
    let media = provider.media().expect("the real provider generates media");
    let result = media.generate(
        MediaKind::Infographic,
        &notebook(),
        Path::new(r"C:\media\infographic.png.part"),
        &mut |_| {},
    );
    (result, runner.calls())
}

#[test]
fn infographic_starts_the_generation_waits_for_it_and_downloads_the_image() {
    let (result, calls) = infographic_with([
        ok("18-generate-infographic-started"),
        ok("19-artifact-wait-completed"),
        ok("13-download-infographic"),
    ]);

    assert_eq!(result, Ok(()));
    let called: Vec<Vec<String>> = calls.into_iter().map(|call| call.args).collect();
    assert_eq!(
        called,
        vec![
            args(&[
                "generate",
                "infographic",
                "Ключевые понятия, архитектура и решения проекта",
                "--language",
                "ru",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
            args(&[
                "artifact",
                "wait",
                INFOGRAPHIC_TASK,
                "-n",
                NOTEBOOK,
                "--timeout",
                "900",
                "--json"
            ]),
            args(&[
                "download",
                "infographic",
                r"C:\media\infographic.png.part",
                "-a",
                INFOGRAPHIC_TASK,
                "--force",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
        ]
    );
}

#[test]
fn infographic_over_the_generation_limit_says_so_without_waiting() {
    let (result, calls) = infographic_with([exit(1, "21-generate-rate-limited")]);

    let error = result.unwrap_err();
    assert_eq!(error, ProviderError::RateLimited);
    assert!(
        error.to_string().contains("лимит Gemini Notebook исчерпан"),
        "{error}"
    );
    assert_eq!(calls.len(), 1);
}

#[test]
fn infographic_that_fails_on_the_server_is_not_downloaded() {
    let (result, calls) = infographic_with([
        ok("18-generate-infographic-started"),
        exit(1, "20-artifact-wait-failed"),
    ]);

    let error = result.unwrap_err().to_string();
    assert!(error.contains("инфографика не сгенерирована"), "{error}");
    assert!(error.contains("Generation failed on the server"), "{error}");
    assert_eq!(calls.len(), 2);
}

#[test]
fn infographic_without_login_asks_to_log_in() {
    let (result, _) = infographic_with([exit(1, "14-auth-expired")]);

    assert_eq!(result, Err(ProviderError::AuthRequired));
}

#[test]
fn infographic_not_ready_in_time_says_how_long_it_waited() {
    let (result, calls) = infographic_with([
        ok("18-generate-infographic-started"),
        exit(1, "24-artifact-wait-timeout"),
    ]);

    let error = result.unwrap_err();
    assert_eq!(
        error,
        ProviderError::MediaTimedOut {
            kind: MediaKind::Infographic,
            minutes: 15
        }
    );
    assert_eq!(
        error.to_string(),
        "Gemini Notebook не успел сгенерировать инфографику за 15 минут. Попробуйте позже"
    );
    assert_eq!(calls.len(), 2, "nothing is downloaded");
}

#[test]
fn infographic_of_a_missing_notebook_reports_it_not_found() {
    let (result, _) = infographic_with([exit(1, "15-list-missing-notebook")]);

    assert_eq!(result, Err(ProviderError::NotebookNotFound(notebook())));
}

const PODCAST_TASK: &str = "09fd235d-30be-4765-8ee8-430f83c3f89f";

fn podcast_with(
    replies: impl IntoIterator<Item = CliOutput>,
) -> (Result<(), ProviderError>, Vec<Call>) {
    let runner = ScriptedRunner::replying(replies);
    let provider = NotebookLmProvider::new(&runner);
    let media = provider.media().expect("the real provider generates media");
    let result = media.generate(
        MediaKind::Podcast,
        &notebook(),
        Path::new(r"C:\media\podcast.m4a.part"),
        &mut |_| {},
    );
    (result, runner.calls())
}

#[test]
fn podcast_is_a_russian_audio_overview_awaited_up_to_45_minutes_then_downloaded() {
    let (result, calls) = podcast_with([
        ok("22-generate-audio-started"),
        ok("19-artifact-wait-completed"),
        ok("23-download-audio"),
    ]);

    assert_eq!(result, Ok(()));
    let called: Vec<Vec<String>> = calls.into_iter().map(|call| call.args).collect();
    assert_eq!(
        called,
        vec![
            args(&[
                "generate",
                "audio",
                "Расскажи о проекте слушателю, который видит его впервые: какую задачу он решает, \
                 как он устроен, какие решения в нём приняты и почему",
                "--format",
                "deep-dive",
                "--length",
                "default",
                "--language",
                "ru",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
            args(&[
                "artifact",
                "wait",
                PODCAST_TASK,
                "-n",
                NOTEBOOK,
                "--timeout",
                "2700",
                "--json"
            ]),
            args(&[
                "download",
                "audio",
                r"C:\media\podcast.m4a.part",
                "-a",
                PODCAST_TASK,
                "--force",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
        ]
    );
}

fn podcast_answering(
    replies: impl IntoIterator<Item = Result<CliOutput, ProviderError>>,
) -> Result<(), ProviderError> {
    let runner = ScriptedRunner::answering(replies);
    let provider = NotebookLmProvider::new(&runner);
    provider.media().expect("media").generate(
        MediaKind::Podcast,
        &notebook(),
        Path::new(r"C:\media\podcast.m4a.part"),
        &mut |_| {},
    )
}

#[test]
fn generation_cancelled_while_it_is_sent_has_begun_nothing_known() {
    let result = podcast_answering([cancelled()]);

    assert_eq!(result, Err(ProviderError::Cancelled { started: None }));
}

#[test]
fn generation_cancelled_while_the_notebook_generates_names_the_artifact_begun() {
    let result = podcast_answering([Ok(ok("22-generate-audio-started")), cancelled()]);

    assert_eq!(
        result,
        Err(ProviderError::Cancelled {
            started: Some(StartedArtifact {
                id: PODCAST_TASK.to_string(),
                ready: false
            })
        })
    );
}

#[test]
fn generation_cancelled_while_it_is_saved_names_the_artifact_ready() {
    let result = podcast_answering([
        Ok(ok("22-generate-audio-started")),
        Ok(ok("19-artifact-wait-completed")),
        cancelled(),
    ]);

    assert_eq!(
        result,
        Err(ProviderError::Cancelled {
            started: Some(StartedArtifact {
                id: PODCAST_TASK.to_string(),
                ready: true
            })
        })
    );
}

#[test]
fn discard_deletes_the_artifact_begun_without_asking() {
    let runner = ScriptedRunner::replying([ok("40-artifact-delete")]);
    let provider = NotebookLmProvider::new(&runner);

    let result = provider
        .media()
        .expect("media")
        .discard(&notebook(), PODCAST_TASK);

    assert_eq!(result, Ok(()));
    let called: Vec<Vec<String>> = runner.calls().into_iter().map(|call| call.args).collect();
    assert_eq!(
        called,
        vec![args(&[
            "artifact",
            "delete",
            PODCAST_TASK,
            "-n",
            NOTEBOOK,
            "-y",
            "--json"
        ])]
    );
}

#[test]
fn discard_that_the_cli_refuses_is_an_error() {
    let runner = ScriptedRunner::replying([exit(1, "17-network-error")]);
    let provider = NotebookLmProvider::new(&runner);

    let result = provider
        .media()
        .expect("media")
        .discard(&notebook(), PODCAST_TASK);

    assert!(result.is_err(), "{result:?}");
}

#[test]
fn podcast_over_the_generation_limit_says_so_without_waiting() {
    let (result, calls) = podcast_with([exit(1, "21-generate-rate-limited")]);

    assert_eq!(result, Err(ProviderError::RateLimited));
    assert_eq!(calls.len(), 1);
}

#[test]
fn podcast_that_fails_on_the_server_is_not_downloaded() {
    let (result, calls) = podcast_with([
        ok("22-generate-audio-started"),
        exit(1, "20-artifact-wait-failed"),
    ]);

    let error = result.unwrap_err().to_string();
    assert!(error.contains("подкаст не сгенерирован"), "{error}");
    assert!(error.contains("Generation failed on the server"), "{error}");
    assert_eq!(calls.len(), 2);
}

#[test]
fn podcast_not_ready_in_time_says_how_long_it_waited() {
    let (result, calls) = podcast_with([
        ok("22-generate-audio-started"),
        exit(1, "24-artifact-wait-timeout"),
    ]);

    let error = result.unwrap_err();
    assert_eq!(
        error,
        ProviderError::MediaTimedOut {
            kind: MediaKind::Podcast,
            minutes: 45
        }
    );
    assert_eq!(
        error.to_string(),
        "Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже"
    );
    assert_eq!(calls.len(), 2, "nothing is downloaded");
}

const VIDEO_TASK: &str = "b2056150-c9e0-453d-aff4-04a073b1fd3d";

/// What notebooklm-py 0.8.6 logged while `artifact wait` retried a 502 and still succeeded.
const RETRIED_502: &str = "09:46:59 WARNING [notebooklm.middleware.tracing] [req=61260074] rpc failed: \
                           RPC LIST_ARTIFACTS (TransportServerError)\n\
                           09:46:59 WARNING [notebooklm._core] [req=61260074] RPC LIST_ARTIFACTS \
                           server/network error (HTTP 502); backing off 1.1s then retrying (1/3)\n";

fn video_with(
    replies: impl IntoIterator<Item = CliOutput>,
) -> (Result<(), ProviderError>, Vec<Call>) {
    let runner = ScriptedRunner::replying(replies);
    let provider = NotebookLmProvider::new(&runner);
    let media = provider.media().expect("the real provider generates media");
    let result = media.generate(
        MediaKind::Video,
        &notebook(),
        Path::new(r"C:\media\video.mp4.part"),
        &mut |_| {},
    );
    (result, runner.calls())
}

#[test]
fn video_is_a_russian_whiteboard_brief_awaited_up_to_30_minutes_then_downloaded() {
    let (result, calls) = video_with([
        ok("25-generate-video-started"),
        ok("26-artifact-wait-video-completed"),
        ok("27-download-video"),
    ]);

    assert_eq!(result, Ok(()));
    let called: Vec<Vec<String>> = calls.into_iter().map(|call| call.args).collect();
    assert_eq!(
        called,
        vec![
            args(&[
                "generate",
                "video",
                "Покажи проект зрителю, который видит его впервые: какую задачу он решает, \
                 как он устроен — модули и путь данных от документации до блокнота — \
                 и какие решения в нём приняты и почему",
                "--format",
                "brief",
                "--style",
                "whiteboard",
                "--language",
                "ru",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
            args(&[
                "artifact",
                "wait",
                VIDEO_TASK,
                "-n",
                NOTEBOOK,
                "--timeout",
                "1800",
                "--json"
            ]),
            args(&[
                "download",
                "video",
                r"C:\media\video.mp4.part",
                "-a",
                VIDEO_TASK,
                "--force",
                "-n",
                NOTEBOOK,
                "--json"
            ]),
        ]
    );
}

#[test]
fn video_wait_that_retried_server_errors_on_stderr_still_succeeds() {
    let (result, calls) = video_with([
        ok("25-generate-video-started"),
        with_stderr(ok("26-artifact-wait-video-completed"), RETRIED_502),
        ok("27-download-video"),
    ]);

    assert_eq!(result, Ok(()));
    assert_eq!(calls.len(), 3, "the video is downloaded");
}

/// Each stage the video told, with how many CLI calls had been made when it did.
fn video_stages(
    replies: impl IntoIterator<Item = CliOutput>,
) -> (Result<(), ProviderError>, Vec<(CreationStage, usize)>) {
    let runner = ScriptedRunner::replying(replies);
    let provider = NotebookLmProvider::new(&runner);
    let media = provider.media().expect("the real provider generates media");
    let mut stages = Vec::new();
    let result = media.generate(
        MediaKind::Video,
        &notebook(),
        Path::new(r"C:\media\video.mp4.part"),
        &mut |stage| stages.push((stage, runner.calls().len())),
    );
    (result, stages)
}

#[test]
fn video_tells_each_stage_before_its_cli_call() {
    let (result, stages) = video_stages([
        ok("25-generate-video-started"),
        ok("26-artifact-wait-video-completed"),
        ok("27-download-video"),
    ]);

    assert_eq!(result, Ok(()));
    assert_eq!(
        stages,
        vec![
            (CreationStage::Sending, 0),
            (CreationStage::Generating, 1),
            (CreationStage::Saving, 2),
        ]
    );
}

#[test]
fn video_that_fails_while_generating_tells_no_saving_stage() {
    let (result, stages) = video_stages([
        ok("25-generate-video-started"),
        exit(1, "20-artifact-wait-failed"),
    ]);

    assert!(result.is_err());
    assert_eq!(
        stages,
        vec![(CreationStage::Sending, 0), (CreationStage::Generating, 1)]
    );
}

#[test]
fn video_over_the_generation_limit_says_so_without_waiting() {
    let (result, calls) = video_with([exit(1, "21-generate-rate-limited")]);

    assert_eq!(result, Err(ProviderError::RateLimited));
    assert_eq!(calls.len(), 1);
}

#[test]
fn video_that_fails_on_the_server_is_not_downloaded() {
    let (result, calls) = video_with([
        ok("25-generate-video-started"),
        exit(1, "20-artifact-wait-failed"),
    ]);

    let error = result.unwrap_err().to_string();
    assert!(error.contains("видео не сгенерировано"), "{error}");
    assert!(error.contains("Generation failed on the server"), "{error}");
    assert_eq!(calls.len(), 2);
}

#[test]
fn video_not_ready_in_time_says_how_long_it_waited() {
    let (result, calls) = video_with([
        ok("25-generate-video-started"),
        exit(1, "24-artifact-wait-timeout"),
    ]);

    let error = result.unwrap_err();
    assert_eq!(
        error,
        ProviderError::MediaTimedOut {
            kind: MediaKind::Video,
            minutes: 30
        }
    );
    assert_eq!(
        error.to_string(),
        "Gemini Notebook не успел сгенерировать видео за 30 минут. Попробуйте позже"
    );
    assert_eq!(calls.len(), 2, "nothing is downloaded");
}

fn account_after(reply: CliOutput) -> Account {
    let runner = ScriptedRunner::replying([reply]);
    NotebookLmProvider::new(&runner).account()
}

#[test]
fn account_is_the_email_auth_check_reports_without_going_online() {
    let runner = ScriptedRunner::replying([ok("28-auth-check")]);

    let account = NotebookLmProvider::new(&runner).account();

    assert_eq!(account, Account::Known("owner@example.com".into()));
    assert_eq!(
        runner.calls(),
        vec![Call {
            args: args(&["auth", "check", "--json"]),
            stdin: None
        }]
    );
}

#[test]
fn login_without_an_account_leaves_the_account_unknown() {
    assert_eq!(
        account_after(ok("29-auth-check-no-account")),
        Account::Unknown
    );
}

#[test]
fn failed_auth_check_leaves_the_account_unknown() {
    assert_eq!(account_after(exit(1, "00-auth-required")), Account::Unknown);
}

#[test]
fn unreadable_auth_check_leaves_the_account_unknown() {
    let crash = CliOutput {
        exit_code: Some(2),
        stdout: String::new(),
        stderr: "Traceback (most recent call last)".into(),
    };

    assert_eq!(account_after(crash), Account::Unknown);
}

struct MissingCli;

impl CliRunner for MissingCli {
    fn run(&self, _: &[&str], _: Option<&str>) -> Result<CliOutput, ProviderError> {
        Err(ProviderError::NotInstalled {
            program: "notebooklm".into(),
        })
    }
}

#[test]
fn account_of_a_missing_cli_is_unknown() {
    assert_eq!(
        NotebookLmProvider::new(MissingCli).account(),
        Account::Unknown
    );
}
