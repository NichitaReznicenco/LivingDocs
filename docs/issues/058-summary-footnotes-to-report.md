# 058: Сноски сводки ведут в файл отчёта

Status: done
Spec: ../specs/summary-and-discussion.md
Blocked by: 056-summary-through-materials.md
Touches: core/discussion, core/chat, tauri/commands, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** после сводки через материалы блокнот ставит сноски на источник «Материалы обсуждения» (в прототипе 2026-11-28 — 9 из 56). Это не пакет, поэтому такие сноски не ведут ни в какой файл.

**Что сделать:** сноска сводки на материалы ищет цитату в файле последнего отчёта и ведёт в `docs/mismatches/<имя>.md` с точными строками. По её виду понятно, что она ведёт в отчёт о несоответствиях, а не в документацию заказчика, документацию или код. Щелчок открывает файл отчёта с отмеченной цитатой, как у остальных сносок. Цитата, не найденная в отчёте, остаётся сноской без строк.

## Критерии приёмки

- [x] Сноска сводки на материалы ведёт в файл последнего отчёта с точными строками цитаты.
- [x] Вид сноски — отчёт о несоответствиях; окно показывает его отдельно от заказчика, документации и кода.
- [x] Щелчок по такой сноске открывает файл отчёта с отмеченной цитатой.
- [x] Цитата, которой нет в файле отчёта, — сноска без строк, без ошибки.
- [x] Сноски сводки на пакеты работают как раньше.
- [x] Сохранённая сводка после перезагрузки окна показывает те же сноски на отчёт.

## Вне рамок

- Сноски черновика на материалы — отбрасываются в тикете оформления.

## План

- **Base:** `feat/summary-footnotes-to-report` от `main` `73e3cdf`, worktree `D:\LivingDocs-058`.
- **Seams:** `discussion::summarize_project` + `read_discussion` (ядро, заглушка `Scripted`: ссылка на источник по названию «Материалы обсуждения»), новая `report_files::open_report_citation` (ядро, временный проект), `ChatPanel` (vitest, мок команд `summarize_project`, `discussion`, `open_report_citation`).
- **Решения плана:**
  - `Citation` получает поле `report: Option<CitedReport>`, `CitedReport { path, lines: Option<{ from, to }> }`. У сноски на материалы `package`, `kind`, `commit`, `built_at`, `page` — `None`, `report` — файл последнего отчёта и строки цитаты или `None`, если цитаты в файле нет. Поле с `#[serde(default, skip_serializing_if = "Option::is_none")]`: JSON сносок на пакеты и сохранённые обсуждения без него не меняются.
  - Сводка передаёт в `chat::ask_project_with` вместе с источником материалов путь файла отчёта (`SavedReport.path`). Файл читается один раз на ответ; цитата ищется тем же сравнением по буквам и цифрам, что у файлов пакетов (Markdown, адреса ссылок пропускаются). Строки — файла на диске, как их видит человек в редакторе. Файл не читается или цитаты нет — сноска на отчёт без строк, без ошибки.
  - `DocumentView.kind` становится `ViewKind { Client, Docs, Code, Report }` (`From<PackageKind>`), в JSON — те же `"client" | "docs" | "code"` и новое `"report"`.
  - `report_files::open_report_citation(root, path, cited_text)`: путь — только `docs/mismatches/<имя отчёта>.md` (имя — как у `latest_report`: минута и необязательный суффикс), без ссылок по пути, обычный файл (папку с именем отчёта отсекает ошибка чтения); иначе `SyncError::ReportUnreadable` с путём. Цитата найдена — отмечена, нет — файл целиком без отметки. Окно говорит об этом своей фразой «Цитата не найдена в отчёте.» вместо общей «Файл изменился после синхронизации — фрагмент не найден.»: отчёт не приходит из синхронизации (решение после ревью). Текст отчёта показывается как на диске.
  - Tauri: тонкая команда `open_report_citation(root, path, cited_text)`, регистрация в `lib.rs`; без своего теста, как у `open_citation`.
  - Окно: сноска на отчёт — кнопка `footnote--report` «Сноска n: отчёт о несоответствиях», подсказка `путь:с-по — открыть` (без строк — `путь — открыть`); в списке сносок — значок «отчёт о несоответствиях» и подпись `[n] путь:с-по` или `[n] путь — без точных строк`; щелчок вызывает `open_report_citation`. Строка «Сверка» отчёт не считает. Окно просмотра берёт название вида из `SOURCE_NAMES` (`KIND_NAMES` + `report`), свой цвет у значка, сноски и текста.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест ядра: сводка со сноской [2] на материалы и [1] на глоссарий; в проекте `.json` и `.md` отчёта. Сноска [2] — `report: { path: "docs/mismatches/2026-11-08-0346.md", lines: <строки по фикстуре> }`, без пакета; [1] — глоссарий, `report: None`. Новый экземпляр хранилища читает те же сноски. Поле `report` и тип `CitedReport` — сначала заглушкой (`None`), чтобы RED был по поведению | `crates/livingdocs-core/tests/discussion_summary.rs`, `src/chat.rs` (поле) | `cargo test -p livingdocs-core --test discussion_summary report` → FAIL: `report: None` |
| 2 | Тест ядра: цитаты нет в файле отчёта (и файла `.md` нет) → `report: { path, lines: None }`, сводка без ошибки | `tests/discussion_summary.rs` | → FAIL: `report: None` |
| 3 | Тест ядра: JSON сноски на отчёт — `"report": { "path": …, "lines": { "from": …, "to": … } }`; у сноски на пакет ключа `report` нет; сноска из JSON без `report` читается | `tests/discussion_summary.rs` | → FAIL на первом утверждении |
| 4 | Реализация: `CitedReport`, `chat::ask_project_with` с путём отчёта, поиск цитаты в Markdown (`document.rs`: общий поиск и счёт строк) | `src/chat.rs`, `src/discussion.rs`, `src/document.rs`, `src/report_files.rs` | `cargo test -p livingdocs-core --test discussion_summary` → PASS |
| 5 | Тесты ядра: `open_report_citation` — цитата отмечена, `kind` — `Report`; цитаты нет → файл целиком без отметки; отказ для `CONTEXT.md`, `docs/mismatches/notes.md`, `docs/mismatches/../CONTEXT.md`, `docs/mismatches/2026-11-08-0346.json`; папка отчётов — ссылка → отказ. Функция — сначала заглушкой | `tests/open_document.rs`, `src/report_files.rs` | `cargo test -p livingdocs-core --test open_document report` → FAIL |
| 6 | Реализация: `ViewKind`, `open_report_citation`; утверждения `view.kind` в `open_document.rs` — на `ViewKind` | `src/document.rs`, `src/report_files.rs`, `tests/open_document.rs` | `cargo test -p livingdocs-core --test open_document` → PASS |
| 7 | Tauri: команда `open_report_citation` и регистрация | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | `cargo clippy -p livingdocs --all-targets -- -D warnings` → без ошибок |
| 8 | Окно, тесты: сводка со сноской на отчёт — кнопка «Сноска 2: отчёт о несоответствиях» с подсказкой, подпись в списке, значок; щелчок вызывает `open_report_citation` и показывает отчёт с отметкой и значком `kind-badge--report`; сноска без строк — подпись «без точных строк» и тоже открывает; сохранённая сводка после загрузки обсуждения показывает ту же сноску | `src/ChatPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx` → FAIL: нет кнопки «Сноска 2: отчёт о несоответствиях» |
| 9 | Окно, реализация: типы и `openReportCitation`, `SOURCE_NAMES`, сноска и подпись отчёта, `DocumentModal`, стили | `src/api.ts`, `src/kinds.ts`, `src/ChatPanel.tsx`, `src/DocumentModal.tsx`, `src/App.css` | `npx vitest run src/ChatPanel.test.tsx` → PASS |
| 10 | Документация: руководство — сноски сводки на отчёт; архитектура — сноски на материалы у сводки, команда `open_report_citation` | `docs/user-guide.md`, `docs/architecture.md` | чтение диффа |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (через очередь) → 0 failures; `npx tsc --noEmit`; `npm test` → 0 failures.
