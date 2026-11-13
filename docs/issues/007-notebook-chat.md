# 007: Чат с блокнотом и цитатами

Status: done
Blocked by: issues/006-notebooklm-provider.md

**Что сделать:** в окне появляется панель чата. Пользователь задаёт вопрос о проекте, блокнот отвечает только по источникам проекта. Каждая цитата в ответе указывает, из какого пакета она взята, и показывает коммит и дату сборки этого пакета, чтобы было видно, насколько свежее знание. Работает на реальном и на фейковом провайдере.

**На демо:** вопрос «почему ядро на Rust?» → ответ со ссылкой на ADR-0001 и его коммит.

## Критерии приёмки

- [x] Вопрос и ответ отображаются в панели, история текущей сессии видна.
- [x] Цитаты сопоставлены с пакетами; у каждой видны коммит и дата пакета.
- [x] Пока ответ не пришёл, видно ожидание; ошибка провайдера показывается в чате.
- [x] Вопрос к несинхронизированному проекту даёт подсказку сначала синхронизировать.
- [x] Сопоставление цитат с пакетами проверено тестом на образце ответа.

## План
- **Base:** `main` @ `562b3ba` (baseline `cargo test --workspace` → exit 0); работа в worktree `D:\LivingDocs-007`, ветка `feat/007-notebook-chat`.
- **Seams:**
  1. `NotebookProvider::ask(notebook, question) -> Answer` — новый метод шва. `Answer { text, references: Vec<Reference { number, source_id, cited_text }> }`. Тестируется на `FakeProvider` и на `NotebookLmProvider` через `CliRunner` с фикстурой.
  2. `chat::ask_project(root, question, provider, store) -> Result<ChatAnswer, SyncError>` (новый `crates/livingdocs-core/src/chat.rs`). Сопоставляет `source_id` → манифест → пакет; на выходе `Citation { number, package, commit, built_at, cited_text }`.
  3. `sync_project` / `sync_packages` (уже есть). Теперь манифест хранит у каждого пакета коммит и дату сборки его загруженного источника.
  4. `AppState::ask` и команда `ask` (`src-tauri`).
  5. `ChatPanel` (UI) через `mockIPC`.
- **Решения:**
  - Коммит и дата берутся из манифеста, а не из `cited_text`: шапка попадает в цитату, только когда цитируют начало источника (вывод 002). Поэтому `Package` получает поля `commit` и `built_at` (строка в формате шапки), а `PackageEntry` — `commit: Option<String>` и `built_at: Option<String>` с `serde(default)`.
  - Отметка пишется при загрузке источника. «Без изменений» сохраняет прежнюю: в блокноте лежит старая шапка, и цитата должна показывать её коммит, а не HEAD.
  - Запись манифеста старого формата (без отметки) считается изменённой. Пакет один раз перезаливается, после этого у всех цитат есть коммит.
  - Реальный вопрос: `ask --prompt-file - -n <nb> --json`, текст вопроса передаётся в stdin. Так вопрос с ведущим `-` не ломает разбор аргументов, и используется уже готовый путь stdin в `ProcessRunner`. Без `--new`, поэтому беседа на сервере продолжается (`--new` удаляет прошлую беседу). «Не найдено» → `NotebookNotFound`.
  - Фейковый вопрос: слова вопроса длиной от 4 символов без учёта регистра. Источники ранжируются по числу совпавших слов, берутся до 3. Цитата — строка источника с наибольшим числом совпадений. Текст ответа: «Фейковый блокнот: ответ найден в «<источник>» [1], …». Нет совпадений → «В источниках проекта нет ответа», ссылок нет.
  - Несинхронизированный проект: в манифесте нет блокнота или пакетов, либо провайдер ответил `NotebookNotFound` (фейковый блокнот после перезапуска). Результат — новый `SyncError::NotSynced` «Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»». В UI он приходит с `kind: not_synced`, провайдер при этом не вызывается.
  - Цитата на источник вне манифеста (например, добавленный пользователем вручную) → `package: None`, в UI «источник вне проекта».
  - Ответ показывается как текст с `white-space: pre-wrap`, маркеры `[n]` остаются. Markdown не рендерим (YAGNI).
  - История — только в состоянии `ChatPanel` текущего запуска. Панель встраивается в `SyncPanel` и получает от него `root`. Блокировки с синхронизацией нет: манифест сохраняется атомарным rename.
  - Префакторинг: `ScriptedRunner` и хелперы фикстур переезжают из `tests/notebooklm_provider.rs` в `tests/common/scripted_cli.rs`, чтобы их видел `tests/chat.rs`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Worktree и ветка; фикстура `10-ask-citations.json` (`stdout_json` образца 10); перенос `ScriptedRunner` в `common` | `tests/fixtures/notebooklm/10-ask-citations.json`, `tests/common/scripted_cli.rs`, `tests/notebooklm_provider.rs` | `test-slot.sh -- cargo test -p livingdocs-core --test notebooklm_provider` → PASS (16) |
| 1 | Каркас: поля `commit`, `built_at` в `Package`, компоновщик пишет `""`. Тест: готовый пакет несёт коммит и дату из шапки, ожидания дописаны в 5 литералов `Package` | `src/package.rs`, `src/composer.rs`, `tests/composer.rs` | `… --test composer` → FAIL: `left: ""`, `right: "<sha>"` |
| 2 | Компоновщик заполняет поля (дата — через общий `BUILT_AT_FORMAT`) | `src/composer.rs`, `src/package.rs` | `… --test composer` → PASS |
| 3 | Каркас: `PackageEntry.commit/built_at` (`Option`, `serde(default)`), сверка пишет `None`. Тесты: (а) добавленный пакет записывает отметку; (б) пересборка с новой датой и тем же телом → «без изменений», отметка прежняя; (в) манифест старого формата (JSON без отметки) → «заменён» | `src/manifest.rs`, `src/reconcile.rs`, `tests/reconcile.rs` | `… --test reconcile` → FAIL: (а, б) `left: None`; (в) `left: Unchanged`, `right: Replaced` |
| 4 | Сверка пишет отметку при `add`; запись без отметки — не «без изменений» | `src/reconcile.rs` | `… --test reconcile` → PASS; `… --test manifest --test sync` → PASS |
| 5 | Каркас: `ask` в трейте, `Answer`/`Reference`, обе реализации → `Failed("не реализовано")`. Тесты фейка: совпадение → ссылка на нужный источник, `[1]` в тексте и строка-цитата; нет совпадений → без ссылок; чужой блокнот → `NotebookNotFound` | `src/provider.rs`, `src/fake_provider.rs`, `src/notebooklm_provider.rs`, `tests/fake_provider.rs` | `… --test fake_provider` → FAIL: `Err(Failed("не реализовано"))` |
| 6 | `FakeProvider::ask` | `src/fake_provider.rs` | `… --test fake_provider` → PASS |
| 7 | Тесты реального: `ask --prompt-file - -n <nb> --json` и вопрос в stdin; фикстура 10 → три ссылки (номера, `source_id`, `cited_text`); `15-list-missing-notebook` → `NotebookNotFound` | `tests/notebooklm_provider.rs` | `… --test notebooklm_provider` → FAIL: `не реализовано` |
| 8 | `NotebookLmProvider::ask` | `src/notebooklm_provider.rs` | PASS |
| 9 | Каркас: `chat::ask_project` → `Ok(ChatAnswer::default())`, вариант `SyncError::NotSynced`. Тесты: (а) **образец**: фикстура 10 через `ScriptedRunner`, манифест с источниками глоссария и ADR → [1] «Глоссарий домена», [2] и [3] «Архитектурные решения», у каждой коммит и дата из манифеста; (б) никогда не синхронизирован → `NotSynced`, вызовов CLI нет; (в) блокнот пропал у провайдера → `NotSynced`; (г) сквозной на фейке: git-репо с `CONTEXT.md` и `docs/adr/0001-rust-core.md`, `sync_project`, «почему ядро на Rust?» → цитата «Архитектурные решения» с коротким sha коммита; (д) источник, добавленный мимо синхронизации → `package: None` | `src/chat.rs`, `src/lib.rs`, `src/sync.rs`, `tests/chat.rs` | `… --test chat` → FAIL: (а, г, д) `left: []`; (б, в) `left: Ok(..)` |
| 10 | `ask_project`: ключ проекта, манифест, вызов провайдера, сопоставление | `src/chat.rs`, `src/sync.rs` | `… --test chat` → PASS |
| 11 | Каркас `AppState::ask` → `CommandError::internal("не реализовано")`. Тесты: после синхронизации на фейке ответ содержит цитату пакета; до синхронизации → `kind: "not_synced"`, в сообщении «Синхронизировать» | `src-tauri/src/commands.rs` | `… cargo test -p livingdocs` → FAIL: `Internal` |
| 12 | `AppState::ask` через `with_provider`, команда `ask`, регистрация, `ErrorKind::NotSynced` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | PASS |
| 13 | Каркас `ChatPanel` (только форма) и `askNotebook` в `api.ts`. Тесты: (а) вопрос → «Блокнот думает…» → ответ и цитата «[1] Архитектурные решения · коммит abc1234 · 2026-11-09 10:00 +02:00» с фрагментом; (б) второй вопрос — первый остаётся в истории; (в) ошибка провайдера — сообщение в чате; (г) `not_synced` — подсказка; (д) `package: null` → «источник вне проекта»; (е) пустой вопрос — кнопка неактивна | `src/ChatPanel.tsx`, `src/ChatPanel.test.tsx`, `src/api.ts` | `npx vitest run src/ChatPanel.test.tsx` → FAIL: `Unable to find … Блокнот думает` |
| 14 | `ChatPanel`, встраивание в `SyncPanel`, стили | `src/ChatPanel.tsx`, `src/SyncPanel.tsx`, `src/App.css` | `npx vitest run` → PASS; `npx tsc --noEmit` → 0 |
| 15 | Ручная проверка в `tauri dev`: на фейке синхронизация, затем «почему ядро на Rust?» → ADR и коммит; вопрос до синхронизации → подсказка. На реальном провайдере (если вход жив) — тот же вопрос по живому блокноту. Живой ответ снимается в образец | — | глазами; при расхождении формата `ask` — правка фикстуры и разбора |

**Итоговая проверка:** `bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace` → 0 failures; `cargo clippy --workspace --all-targets -- -D warnings` → чисто; `rustfmt --check` на изменённых файлах; `npx tsc --noEmit`, `npx vitest run` → 0 failures; ручная проверка шага 15.

## Итог реализации

- Коммиты в `feat/007-notebook-chat`: `d3c9b93` (чат и цитаты), `a1484cf` (рефакторинг после ревью), `70af34d` (наблюдения живой проверки).
- Поправки при реализации:
  - у фейкового провайдера лимит «до 3 источников» сначала был пропущен, его нашло ревью Spec;
  - `--prompt-file -` проверен на живом CLI: аргументы приняты, вопрос прочитан из stdin;
  - успешный живой ответ не снят, потому что вход в Google истёк на сервере (`AUTH_ERROR`).
- Сверх плана, по итогам `/verify`:
  - подпись «папка · провайдер» у каждого вопроса;
  - мини-рендер Markdown блокнота (`**жирный**`, `` `код` ``, `#`);
  - итог синхронизации виден только для своей папки.
- Ревью `/review` (sonnet): Standards — 8 находок, Spec — 6. Исправлены лимит «до 3», `isCommandError` и комментарий про `.rev()`.
- Открытые вопросы:
  - **Источник вне пакета:** у источника, добавленного в блокнот вручную, нет пакета; по глоссарию «Источник всегда соответствует одному пакету». Нужен термин в `CONTEXT.md`; в UI сейчас «источник вне проекта».
  - **Чужой аккаунт или блокнот:** даёт подсказку «сначала синхронизируйте», это тот же корень, что «Не тот Google-аккаунт».
  - **Гонка смены провайдера:** клик «Синхронизировать» до завершения `save_settings` уходит к прежнему провайдеру.
