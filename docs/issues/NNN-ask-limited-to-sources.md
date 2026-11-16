# NNN: Вопрос блокноту можно ограничить источниками

Status: done
Spec: ../specs/mismatch-analysis.md
Blocked by: —
Touches: core/provider, core/notebooklm_provider, core/fake_provider, core/chat
Type: AFK
Triage: ready-for-agent

**Откуда:** префакторинг под анализ несоответствий. Каждый из трёх вопросов анализа должен видеть только источники своей пары слоёв, чтобы пункт не ссылался на посторонний слой. CLI `notebooklm ask` это умеет (`-s <id>`, можно повторять), а шов провайдера — нет.

**Что сделать:**
- Вопрос блокноту получает необязательный список источников.
- CLI-адаптер передаёт `-s` на каждый источник.
- Фейковый провайдер цитирует только разрешённые источники.
- Пустой список означает весь блокнот, как сейчас: чат не меняется ни в поведении, ни в аргументах CLI.

**На демо:** нет: тикет внутренний. Доказательство — тесты CLI-адаптера и фейкового провайдера.

## Критерии приёмки

- [x] Вопрос с источниками передаёт CLI `-s <id>` на каждый источник.
- [x] Вопрос без источников передаёт CLI прежние аргументы.
- [x] Фейковый провайдер не цитирует источники вне списка.
- [x] Тесты чата проходят без изменения ожиданий.

## План
- **Base:** `feat/mismatch-analysis` @ `965fed5`
- **Seams:** трейт `NotebookProvider::ask` через две его реализации — `NotebookLmProvider` поверх `ScriptedRunner` (аргументы CLI) и `FakeProvider` (сноски ответа); чат — существующий `ask_project`, его тесты не меняются.
- **Решения:** сигнатура — `ask(&self, notebook, question, sources: &[SourceId])`, пустой срез — весь блокнот. `-s <id>` идут после `-n <notebook>` и перед `--json`, в порядке списка. Фейковый провайдер источник из списка, которого нет в блокноте, молча пропускает: если под список не подошёл ни один источник, ответ — «нет ответа», без сносок. Флаг `--new` не используется (решение о разговоре — на тикете анализа).

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Расширить сигнатуру без смены поведения: параметр `sources` есть, обе реализации его игнорируют, чат и существующие тесты передают `&[]` | `crates/livingdocs-core/src/{provider,notebooklm_provider,fake_provider,chat}.rs`, `crates/livingdocs-core/tests/{fake_provider,notebooklm_provider,sync,reconcile,media}.rs` | `cargo check --workspace --tests` → без ошибок; `cargo test -p livingdocs-core --test fake_provider`, `--test notebooklm_provider`, `--test chat` → PASS с прежними ожиданиями |
| 2 | Тест: вопрос с двумя источниками передаёт CLI `-s <id>` на каждый | `crates/livingdocs-core/tests/notebooklm_provider.rs` | `cargo test -p livingdocs-core --test notebooklm_provider ask_limited_to_sources_passes_each_as_an_option` → FAIL: `assert_eq` по `runner.calls()`, в аргументах нет `-s` |
| 3 | Тесты: фейковый провайдер с ограничением цитирует только источник из списка, хотя другой подходит лучше; список без подходящих источников даёт «нет ответа» | `crates/livingdocs-core/tests/fake_provider.rs` | `cargo test -p livingdocs-core --test fake_provider ask_limited` → FAIL: в сносках есть источник вне списка |
| 4 | CLI-адаптер добавляет `-s <id>` на каждый источник | `crates/livingdocs-core/src/notebooklm_provider.rs` | тест шага 2 → PASS; `ask_sends_the_question_on_stdin_and_reads_every_reference` → PASS с прежними аргументами |
| 5 | Фейковый провайдер отбирает источники по списку до поиска строк | `crates/livingdocs-core/src/fake_provider.rs` | тесты шага 3 → PASS |
| 6 | Обновить сигнатуру шва в документации | `docs/architecture.md` | сверка с `provider.rs` |

**Итоговая проверка:** ticket-гейт — `cargo test -p livingdocs-core --test fake_provider`, `--test notebooklm_provider`, `--test chat`; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; затем integration — `cargo test --workspace` → 0 failures (меняется трейт, который реализуют тестовые обёртки по всему рабочему пространству). Фронтенд не затронут, `npm test` не нужен. Живая проверка `-s` на настоящем блокноте — в тикете `NNN-mismatch-analysis-live-check`.
