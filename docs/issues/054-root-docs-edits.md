# 054: Правки в README.md и CONTEXT.md

Status: done
Spec: ../specs/edit-model.md
Blocked by: 053-code-edits.md
Touches: core/edits, docs/user-guide
Type: AFK
Triage: ready-for-agent

**Откуда:** на живой проверке 052 модель не предложила договорённость о `CONTEXT.md`, хотя файл был в зеркале. Причина найдена в 053: изменяемые файлы документации берутся по правилам черновика (`docs/*.md`, `docs/adr`, `docs/specs`, `docs/issues`, `docs/client`), а корневые `README.md` и `CONTEXT.md` компоновщик кладёт в отдельные пакеты «Обзор проекта» и «Глоссарий домена» — в список «можно менять» они не попадали.

**Что сделать:**
- Правкам можно менять все `.md` пакетов документации заказчика и технической документации — в том числе `README.md` и `CONTEXT.md`, — как и файлы пакетов кода: изменяемые определяются пакетами, а не правилами черновика.
- Журнал разработки (пакет истории, без слоя), оригиналы заказчика, PDF, скрытые пути и ссылки по-прежнему закрыты с причиной.
- «Оформить документ» не меняется: в корневые `.md` черновик не пишется.
- Руководство пользователя и `CONTEXT.md` — куда правкам можно.

## Критерии приёмки

- [x] Задание модели перечисляет `README.md` и `CONTEXT.md` среди изменяемых.
- [x] Правка в `CONTEXT.md` годна со слоем «техническая документация» и записывается.
- [x] Правка в запись журнала отброшена с причиной — при прогоне и при записи.
- [x] Правила черновика не изменились.

## План

- **Base:** `feat/root-docs-edits` от `main` `e586ab5`, worktree `D:\LivingDocs-054`. Дерево `e586ab5` совпадает с проверенным в 053 (`cargo test --workspace` 558/558, `npm test` 179/179) — отдельный baseline не нужен.
- **Seams:** `edits::propose_edits` и `edits::write_accepted` с заглушкой `EditModel` в тесте.

**Решение.** `Reach::of`: изменяемые — файлы пакетов, у которых есть слой (`Layer::of(name).is_some()`: заказчик, техническая документация, код), кроме PDF, каждый через `draft_path::check_edit`. `draftable_in` в модуле правок больше не нужен. Видел, но менять нельзя, теперь только журнал — причина `NOT_EDITABLE` переписывается: «журнал разработки правкам не меняется — только документация заказчика, техническая документация и код».

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | В `project()` тестов — `README.md` и запись журнала `docs/journal/2026-11-28/2026-11-28-note.md`; задание перечисляет `- CONTEXT.md` и `- README.md` и не перечисляет запись журнала | `crates/livingdocs-core/tests/edits.rs` (`the_request_numbers_…`) | `cargo test -p livingdocs-core --test edits the_request_numbers` → FAIL: `no "- CONTEXT.md" after byte …` |
| 2 | Правка в `CONTEXT.md` годна со слоем `Layer::TechDocs`, записывается, файл — литерал | `tests/edits.rs` (новый `an_edit_of_the_glossary_is_fit_and_written`) | `… --test edits an_edit_of_the_glossary` → FAIL: `Refused { reason: "правкам можно менять только .md …" }` |
| 3 | Отказы: строка `CONTEXT.md` заменяется записью журнала с причиной «журнал разработки»; то же в тесте подделанных правок при записи | `tests/edits.rs` (`edits_outside_…`, `a_forged_fit_edit_…`) | `… --test edits edits_outside a_forged` → FAIL: у записи журнала причина «…и файлы кода» |
| 4 | `Reach::of` по слою пакета, новая формулировка `NOT_EDITABLE` | `crates/livingdocs-core/src/edits.rs` | шаги 1–3 → PASS; `cargo test -p livingdocs-core` → PASS (правила черновика в тестах обсуждения не изменились) |
| 5 | Руководство («Куда правкам можно»), `CONTEXT.md` («Модель правок»), `Status: done` | `docs/user-guide.md`, `CONTEXT.md`, этот тикет | чтение диффа |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (очередь) → 0 failures. Окно и `src-tauri` не меняются — `npm test` не нужен.
