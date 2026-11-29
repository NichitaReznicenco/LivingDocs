# 049: Claude Code CLI и разрешение на отправку

Status: done
Spec: ../specs/edit-model.md
Blocked by: 048-edit-proposal-view.md
Touches: core/edits, core/consent, core/notebooklm_provider, tauri/commands, ui/ChatPanel, docs/user-guide
Type: AFK
Triage: ready-for-agent

**Откуда:** F-003, REQ-006, NFR-003, NFR-006. После трассера модель правок есть только фейковая. Этот тикет подключает настоящую — Claude Code CLI на подписке человека — и отдельное разрешение на отправку ей, потому что это другая компания, чем Gemini Notebook. Решение — `../adr/0007-edit-model-claude-code-read-only-mirror.md`. Сам `claude` в тестах не запускается: только подменённый запуск процесса.

**Что сделать:**
- **Адаптер `EditModel` поверх `claude`:**
  - запуск `claude -p --safe-mode --restricted --tools Read,Grep,Glob --no-session-persistence --output-format json --json-schema <схема> --model sonnet --effort medium`, рабочая папка — зеркало, задание — на stdin; модель и effort — константы;
  - программа ищется по `PATH`;
  - разбор JSON по схеме; неразборчивый ответ — свой вид ошибки;
  - «не установлен» — процесс не запустился; «вход не выполнен» — по коду выхода и тексту, заготовка под живой образец (тикет живой проверки его снимет).
- **Таймаут и отмена.** Запуск процесса с таймаутом (константа, начально 5 минут) и отменой; оба завершают дерево процессов. Общий запуск для обоих CLI или отдельный — решить в «Плане».
- **Разрешение.** Отдельный ключ в `.livingdocs.json` рядом с разрешением на блокнот, по тем же правилам недоверенного файла. «Предложить правки» при настоящем провайдере проходит его проверку до запуска процесса; разрешение на блокнот не нужно и не достаточно. Фейковая модель — без проверки.
- **Tauri:** команды «отменить прогон», «прочитать и записать разрешение модели правок»; «предложить правки» при настоящем провайдере вызывает адаптер.
- **Окно:**
  - переключатель разрешения модели правок с названием сервиса, рядом с прежним;
  - без разрешения кнопка неактивна и называет, где его дать;
  - подпись под кнопкой: «расходует лимит подписки Claude» (NFR-006);
  - во время прогона — индикатор с прошедшим временем и «Отменить»;
  - подсказки: «Нужен Claude Code: установите и войдите», «Войдите в Claude Code», «Модель вернула неразборчивый ответ — повторите», таймаут.
- **Документация:** разрешение модели правок и требование Claude Code — в руководстве пользователя.

**На демо:** настоящий провайдер без разрешения модели правок → кнопка неактивна с подписью; разрешение дано, `claude` убран из `PATH` → подсказка «Нужен Claude Code». Настоящий прогон — в тикете живой проверки.

## Критерии приёмки

- [x] Флаги, рабочая папка и задание на stdin — как в ADR (подменённый запуск).
- [x] JSON по схеме разбирается в правки; неразборчивый ответ — свой вид ошибки.
- [x] Программа не найдена — «не установлен»; таймаут — свой вид ошибки, дерево процессов завершено.
- [x] Без разрешения модели правок — отказ до запуска процесса, разрешение на блокнот не помогает; фейковая модель работает без разрешения.
- [x] Разрешение пишется и читается по правилам недоверенного файла, прежний ключ не трогается.
- [x] Окно: переключатель, неактивная кнопка с подписью, подпись о лимите, индикатор и «Отменить».

## План

- **Base:** `feat/claude-code-edit-model` от `main` `29f6b77`, worktree `D:\LivingDocs-049`
- **Seams:**
  - `consent::read_edit_model` / `consent::write_edit_model` (ядро) — рядом с прежними `read` / `write`;
  - `ClaudeCodeEditModel<R: EditRunner>` как `EditModel::propose` — шов процесса `EditRunner::run(args, cwd, stdin)`, в тестах подменённый;
  - `BoundedRunner` (ядро) — настоящий запуск с таймаутом и отменой, проверяется настоящими процессами (`cmd /c ping`, только Windows);
  - `AppState::{propose_edits, edit_model_consent, set_edit_model_consent, cancel_edits}` (Tauri);
  - `SyncPanel` и `ChatPanel` через `mockIPC`.
- **Решения «Плана»:**
  - Запуск с таймаутом и отменой — **общий механизм в ядре** (`bounded_process`, job Windows с `KILL_ON_JOB_CLOSE`, как у `pdf_child`), подключён только к `claude`. `notebooklm` остаётся на прежнем `ProcessRunner`: у его долгих `wait` свои бюджеты в самом CLI, перевод — отдельной задачей.
  - Из окружения `claude` убирается `ANTHROPIC_API_KEY`: прогон идёт только по подписке (NFR-006, примечание spec).
  - Ключ разрешения — `edit_model_upload`; галка «Разрешаю отправлять этот проект в Claude Code (Anthropic)».
  - Один прогон модели правок на приложение: второй — `busy`; `cancel_edits(root)` отменяет прогон этого проекта, без прогона — ничего не делает. Отмена, сделанная человеком, ошибкой в окне не показывается.
  - Подпись «Расходует лимит подписки Claude» — только при настоящем провайдере: фейковая модель лимита не тратит.
  - «Вход не выполнен» — `is_error: true` и `/login` в `result` (заготовка; живой образец — тикет 052). Ответ — поле `structured_output` ([headless](https://code.claude.com/docs/en/headless)); его нет или `subtype` `error_max_structured_output_retries` — неразборчивый ответ.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | ♻️ Префакторинг: модуль job из `pdf_child.rs` → `job.rs` (+ `contain` без лимитов памяти); `useElapsedSeconds` / `formatElapsed` из `MediaPanel.tsx` → `src/elapsed.ts`. Отдельный коммит | `crates/livingdocs-core/src/{job,pdf_child,lib}.rs`, `src/elapsed.ts`, `src/MediaPanel.tsx` | `cargo test -p livingdocs-core --test catalog_pdf_reads --test pdf_reading_budget`, `npx vitest run src/MediaPanel.test.tsx` → PASS до и после |
| 1 | Тесты разрешения: ключ модели правок пишется рядом, прежний не тронут; прочитан отдельно (разрешение на блокнот не даёт его); повтор ключа, ссылка, не bool — ошибка; отзыв записан `false`. Заглушка читает прежний ключ | `crates/livingdocs-core/tests/consent.rs`, `src/consent.rs` | `cargo test -p livingdocs-core --test consent` → FAIL: `assertion failed … left: true, right: false` |
| 2 | `read_edit_model` / `write_edit_model` на общем `read_key` / `write_key` | `src/consent.rs` | то же → PASS |
| 3 | Тесты адаптера, подменённый `EditRunner`: точные аргументы (схема сравнивается как JSON-литерал), рабочая папка — зеркало, задание — stdin; фикстуры: две правки, пустой список, не JSON, нет `structured_output`, `error_max_structured_output_retries` → `Unreadable`; `/login` → `NotSignedIn`; прочий `is_error` → `Failed(текст)`; отказы runner `NotFound` / `TimedOut` / `Cancelled` → `NotInstalled` / `TimedOut` / `Cancelled`. Заглушка `propose` → `Err(Failed)` | `tests/claude_code_edit_model.rs`, `tests/fixtures/claude_code/*.json`, `src/claude_code_edit_model.rs` | `cargo test -p livingdocs-core --test claude_code_edit_model` → FAIL: `called Result::unwrap() on an Err value: Failed(…)` |
| 4 | Адаптер: аргументы, схема, разбор, различение ошибок; константы `sonnet`, `medium`, таймаут 5 мин | `src/claude_code_edit_model.rs` | то же → PASS |
| 5 | Тесты `BoundedRunner` (cfg windows): `cmd /c ping -n 30 127.0.0.1` с таймаутом 1 с → `TimedOut` быстрее 10 с (внук держал бы stdout); отмена из другого потока → `Cancelled` быстрее 10 с; `Z:\nowhere\claude.exe` → `NotFound`; stdin, stdout и рабочая папка доходят (`findstr "^"`, `cmd /c cd`); `ANTHROPIC_API_KEY` до потомка не доходит. Заглушка ждёт без таймаута | `tests/claude_code_edit_model.rs`, `src/bounded_process.rs` | то же → FAIL: `expected TimedOut, got Ok(…)` / время ≈ 29 с |
| 6 | `BoundedRunner`: `cwd`, каналы, `CREATE_NO_WINDOW`, `env_remove`, job `contain`, опрос `try_wait` с дедлайном и флагом отмены, `terminate` всего job, потом join потоков чтения | `src/bounded_process.rs`, `src/lib.rs` | то же → PASS |
| 7 | Тесты `AppState`: настоящий провайдер без разрешения модели правок → `no_consent` с названием галки, даже при разрешении на блокнот; с разрешением и программой `Z:\nowhere\claude.exe` → `edit_model` «Нужен Claude Code: установите и войдите»; разрешения хранятся раздельно (JSON `ConsentState`); второй прогон при идущем → `busy`; `cancel_edits` ставит флаг идущего прогона, без прогона — `Ok`; фейковая модель — без разрешений (прежний тест). Старый тест «refused until Claude Code is connected» удаляется | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib commands` → FAIL: `left: EditModel, right: NoConsent` |
| 8 | `AppState`: поле программы `claude` (по `PATH`, в тестах — подмена), реестр идущего прогона с флагом отмены, проверка разрешения до запуска; команды `cancel_edits`, `get_edit_model_consent`, `set_edit_model_consent`, регистрация; `api.ts` | `src-tauri/src/{commands,lib}.rs`, `src/api.ts` | то же → PASS |
| 9 | Тесты окна: `SyncPanel` — вторая галка только при настоящем провайдере, читает и пишет своё разрешение, без него `ChatPanel` получает `editModelConsentMissing`; `ChatPanel` — без разрешения кнопка неактивна, описание называет галку; подпись о лимите при настоящем провайдере и её нет при фейковом; во время прогона «Модель правок ищет правки… · 0:03» (фейковые таймеры) и «Отменить» → `cancel_edits {root}`; отказ «отменён» после «Отменить» алерта не даёт, кнопка снова активна | `src/SyncPanel.test.tsx`, `src/ChatPanel.test.tsx` | `npx vitest run src/SyncPanel.test.tsx src/ChatPanel.test.tsx` → FAIL: `Unable to find … checkbox «Разрешаю отправлять этот проект в Claude Code (Anthropic)»` / `toBeDisabled` |
| 10 | Окно: `useEditModelConsent`, вторая галка, проп `editModelConsentMissing`, подписи, индикатор с таймером, «Отменить» | `src/SyncPanel.tsx`, `src/ChatPanel.tsx`, `src/App.css` | то же → PASS; `npx tsc --noEmit` → 0 |
| 11 | Руководство: разрешение модели правок, требование Claude Code с входом, лимит подписки, отмена и таймаут; строки подсказок в таблице неполадок | `docs/user-guide.md` | вычитка |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (через очередь) → 0 failures; `npm test` → 0 failures; `npx tsc --noEmit`; демо в живом окне (CDP): настоящий провайдер без разрешения модели правок → кнопка неактивна с подписью; разрешение дано, `claude` убран из `PATH` окна → «Нужен Claude Code: установите и войдите».
