# 003: Первая синхронизация сквозь все слои

Status: done
Blocked by: issues/001-rust-toolchain.md

**Что сделать:** трассирующая пуля через все слои. Открывается окно приложения LivingDocs с кнопкой «Синхронизировать». По нажатию компоновщик собирает один пакет — «Глоссарий домена» из `CONTEXT.md` — с шапкой (проект, что внутри, коммит, дата сборки) и передаёт его фейковому провайдеру. UI показывает пакет как синхронизированный. Здесь появляется шов `NotebookProvider`, через который потом пойдут все провайдеры.

**На демо:** окно, кнопка, пакет «Глоссарий домена» со статусом «синхронизирован».

## Критерии приёмки

- [x] Приложение на Tauri 2 с React-интерфейсом запускается и показывает окно.
- [x] Шапка пакета содержит проект, описание содержимого, коммит и дату сборки; это проверено тестом на компоновщик.
- [x] Фейковый провайдер реализует шов `NotebookProvider` и помнит, какие источники в нём лежат.
- [x] Нажатие «Синхронизировать» доводит пакет до фейкового провайдера, и UI отражает результат.
- [x] Если `CONTEXT.md` нет, UI показывает понятное сообщение, а не падает.

## Решения допроса (2026-11-08, `/grill-with-docs`)

- Структура: Cargo workspace — `crates/livingdocs-core` (без Tauri) и тонкий `src-tauri/`; React + TS + Vite в `src/`. Каркас — `create-tauri-app@4.7.5` (сверить версию), шаблон `react-ts`, npm, Tauri CLI через `npx tauri`.
- Проект = репозиторий + хранилище артефактов; имя = имя папки корня. Путь задаётся полем в окне, по умолчанию — `git toplevel` от текущей папки. Несуществующий корень → ошибка, синхронизация не стартует.
- Пакет: имя = идентичность = заголовок источника; хранит список исходных файлов (относительные пути). Тело — `CONTEXT.md` как есть.
- Шапка — front matter: `проект`, `содержимое: глоссарий предметной области (CONTEXT.md)`, `коммит`, `дата сборки` (местное время со смещением, `2026-11-08 03:46 +02:00`).
- Коммит: `git rev-parse --short HEAD`; если файлы пакета грязные — `<sha> + незакоммиченные правки`; нет коммитов — `нет коммитов`; не git/нет git — `вне git`.
- Итог синхронизации: по пакету статус `синхронизирован` | `пропущен (причина)` | `ошибка (причина)`. Нет `CONTEXT.md` → пропущен; не читается / не UTF-8 → ошибка пакета, остальные идут дальше. Ошибка провайдера ломает всю синхронизацию.
- `NotebookProvider: Send + Sync`, синхронный (Tauri вызывает через `spawn_blocking`): `create_notebook(title) -> NotebookId`, `add_source(&NotebookId, title, content) -> SourceId`, `list_sources(&NotebookId) -> Vec<SourceInfo>`. `FakeProvider` — в памяти. Блокнот создаётся лениво при первой синхронизации, заголовок = имя проекта; соответствие «корень → блокнот» в памяти состояния приложения.
- Ошибки: `kind` + готовое русское сообщение из Rust (`thiserror` `Display`), общее для UI и будущего CLI (009).
- Повторная синхронизация до 005 даёт дубли — известный пробел; кнопка неактивна, пока идёт синхронизация.
- E2E нет: окно проверяется вручную через `tauri dev`.
- Глоссарий: добавить «Проект» и «Итог синхронизации» в `CONTEXT.md`. ADR не нужен.
- Git: 📝 docs-коммит в `main` (CONTEXT.md, ADR, .gitignore) после подтверждения → ветка `feat/003-first-sync-tracer`.

## План
- **Base:** `main` @ docs-коммит шага 0.
- **Seams:** `compose_glossary(&ProjectInfo, &Path root) -> PackageOutcome`; трейт `NotebookProvider` + `FakeProvider`; `sync_project(root, &dyn NotebookProvider, &mut NotebookRegistry, built_at) -> Result<SyncSummary, SyncError>`; `git::{commit_label, toplevel}`; Tauri-команды `default_project_root`, `sync`; компонент `SyncPanel` (mockIPC).

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Термины в `CONTEXT.md`, `.gitignore`; 📝 коммит в `main` после «да»; ветка | `CONTEXT.md`, `.gitignore` | `git log --oneline` → 1 коммит |
| 1 | Каркас Tauri в scratchpad → перенос; workspace; пустой core | `Cargo.toml`, `src-tauri/**`, `src/**`, `package.json` | `cargo check --workspace` → ok |
| 2 | RED: тест шапки (литерал) и тела | `crates/livingdocs-core/src/composer.rs` | `test-slot.sh -- cargo test -p livingdocs-core` → FAIL assertion |
| 3 | GREEN: `Package`, `ProjectInfo`, `render` | `package.rs`, `composer.rs` | → PASS |
| 4 | RED: компоновщик по корню — нет файла → пропущен; не UTF-8 → ошибка | `tests/composer.rs` | → FAIL |
| 5 | GREEN | `composer.rs` | → PASS |
| 6 | RED→GREEN: `FakeProvider` (create/add/list, уникальные id) | `provider.rs`, `fake_provider.rs` | FAIL → PASS |
| 7 | RED→GREEN: `git::commit_label` на временном репо (чистый, грязный файл, без коммитов, не git) | `git.rs`, `tests/git.rs` | FAIL → PASS |
| 8 | RED→GREEN: `sync_project` — синхронизирован; пропущен; нет корня → ошибка; блокнот создаётся один раз на корень | `sync.rs`, `tests/sync.rs` | FAIL → PASS |
| 9 | Tauri-команды, состояние, сериализация итога/ошибки | `src-tauri/src/*` | `cargo clippy --workspace -- -D warnings` → 0 |
| 10 | RED→GREEN: `SyncPanel` — синхронизирован; пропущен с причиной; ошибка; кнопка disabled во время запроса | `src/SyncPanel.tsx`, `src/SyncPanel.test.tsx` | `npx vitest run` FAIL → PASS |

**Итоговая проверка:** `test-slot.sh -- cargo test --workspace` → 0 failures; `npx vitest run` → 0 failures; clippy чисто; `npm run tauri dev` вручную: `D:\LivingDocs` → «Глоссарий домена — синхронизирован», пустая папка → «пропущен: нет CONTEXT.md», опечатка в пути → ошибка без падения.


## Комментарии

**2026-11-08, реализация и ревью.**

- Отклонение от «Плана»: вместо `compose_glossary(&ProjectInfo, &Path)` сделан `compose(&BuildContext) -> Vec<PackageOutcome>`. Коммит передаётся замыканием `commit_label`: оно получает файлы пакета, и благодаря этому шапка проверяется тестом на литерал, без git. Типа `ProjectInfo` нет, имя проекта лежит в `BuildContext`.
- По ревью `/review` (оси Standards и Spec, opus) и автоматическому ревью безопасности:
  - `PackageReport` переименован в `PackageSummary`: «отчёт» стоит в «Избегать» у «Итога синхронизации».
  - Документы проекта теперь называются `document_files`/`read_document`: «source» в глоссарии — это источник в блокноте.
  - `CommandError.kind` стал serde-enum.
  - `NotebookNotFound` теперь несёт `NotebookId`.
  - Фейк сам отдаёт id блокнотов через `notebooks()`.
  - Для корня диска имя проекта берётся в том виде, как ввёл пользователь.
  - Задан строгий CSP, послабления для Vite вынесены в `devCsp`.
- **Безопасность:** `git status` в выбранной папке исполнял `core.fsmonitor` и clean-фильтры из `.git/config` чужого репозитория. Оба случая подтверждены падающими тестами. Теперь «грязность» определяется так: `git cat-file blob HEAD:./<файл>` сравнивается с рабочим файлом в Rust, CRLF и LF считаются одинаковыми. Индекс не обновляется, фильтры и хуки не запускаются, вдобавок `GIT_NO_LAZY_FETCH=1`.
- Сознательно не сделано:
  - `PackageOutcome` и `PackageStatus` не объединены. Это разные слои, и в 005 у статуса появятся «без изменений», «заменён» и «удалён».
  - Восстановление после poison осталось в двух крейтах: это однострочная идиома.
  - `.catch` подстановки пути глотает ошибку намеренно: подстановка best-effort.
- Известные пробелы:
  - Повторная синхронизация дублирует источник; закрывает 005.
  - Путь по умолчанию — `git toplevel` от cwd, поэтому в собранном приложении он чаще всего пуст, и путь вводится руками.
  - Для symlink или junction имя проекта берётся по цели.
  - Боевой `csp` проверен только конфигурацией, `tauri build` не запускался.

**2026-11-08, закрыт.** Коммит `f27ae44` на ветке `feat/003-first-sync-tracer` (base `2660a50`). Rust 28/28, UI 6/6, clippy и tsc чистые; окно проверено пользователем.
