# 020: Журнал, спеки и тикеты читаются из репозитория

Status: in progress
Claimed by: feat/flow-artifacts-from-repo
Spec: —
Blocked by: —
Touches: core/composer, core/code_files, core/document, core/artifact_store, core/sync, tauri/commands, ui/ProjectFiles
Type: AFK
Triage: ready-for-agent

**Откуда:** журнал, спеки и тикеты перенесены из хранилища артефактов вне репозитория в `docs/journal/`, `docs/specs/` и `docs/issues/`, чтобы их видели оба участника. Приложение по-прежнему ищет их в хранилище артефактов, поэтому на машине второго участника этих пакетов в блокноте нет, а на машине автора они собираются из устаревшей копии.

**Что сделать:** знания проекта собираются только из репозитория. Пакеты «журнал разработки» и «спецификации и тикеты» берут файлы из `docs/` проекта. Хранилище артефактов вне репозитория приложение больше не читает и не показывает: в «Файлах проекта» одно дерево. Проект, у которого в `docs/` нет журнала, спеков или тикетов, синхронизируется как раньше — соответствующий пакет пропускается с понятной причиной. Имена пакетов не меняются, но пути файлов внутри них становятся `docs/journal/…`, `docs/specs/…`, `docs/issues/…`, поэтому первая синхронизация после обновления один раз заменяет эти пакеты в блокноте.

Папка `docs/` в корне проекта — документация, а не код: её файлы (`.json` журнала, `.css` шаблона заявок) в пакеты кода не попадают.

Решение записывается в ADR. Термины «Проект» и «Хранилище артефактов» в `CONTEXT.md`, а также `README.md`, `docs/how-it-works.md` и `docs/architecture.md` приводятся в соответствие.

**На демо:** свежий клон репозитория на машине без `~/.claude-workspace` → «Синхронизировать» → в блокноте есть пакеты журнала и «спецификации и тикеты»; в «Файлах проекта» одно дерево, файлы из `docs/issues/` открываются по клику.

## Критерии приёмки

- [ ] Пакеты журнала собираются из `docs/journal/<ГГГГ-ММ-ДД>/*.md`, по одному на месяц, в порядке дат.
- [ ] Пакет «спецификации и тикеты» собирается из `docs/specs/*.md` и `docs/issues/*.md`.
- [ ] Файлы в хранилище артефактов вне репозитория на результат синхронизации не влияют.
- [ ] Нет `docs/journal/`, `docs/specs/` и `docs/issues/` — пакеты пропущены с причиной, синхронизация успешна.
- [ ] Сгенерированные индексы журнала (`docs/journal/index.md`) в пакеты не попадают.
- [ ] «Файлы проекта» показывают одно дерево; документ из `docs/issues/` открывается, сноска на него ведёт к процитированному месту.
- [ ] Файлы из корневой папки `docs/` не попадают в пакеты кода; пакета «Код: docs» нет.
- [ ] Секреты в журнале, спеках и тикетах вырезаются, как раньше.
- [ ] ADR о чтении знаний проекта только из репозитория записан; `CONTEXT.md`, `README.md`, `docs/how-it-works.md`, `docs/architecture.md` не упоминают хранилище вне репозитория как источник.

## План

- **Base:** `main` @ `82789e4`, ветка `feat/flow-artifacts-from-repo`
- **Seams:** ядро — `compose`, `sync_project`, `open_citation`, `project_files`; окно — `ProjectFiles` через vitest и `mockIPC`

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест: `docs/journal/2026-11-08/day.json` и `docs/client/_template/client.css` не дают пакета «Код: docs» | `crates/livingdocs-core/tests/code_packages.rs` | `cargo test -p livingdocs-core --test code_packages` → FAIL: в списке есть «Код: docs» |
| 2 | Обход кода пропускает корневую `docs/` | `crates/livingdocs-core/src/code_files.rs` | → PASS |
| 3 | Тесты: журнал из `docs/journal/<дата>/`, индекс не читается; спеки раньше тикетов из `docs/specs/` и `docs/issues/`; файлы вне репозитория не читаются | `crates/livingdocs-core/tests/composer.rs` | `cargo test -p livingdocs-core --test composer` → FAIL: нет пакета «История разработки 2026-11»; нет готового «Спеки и тикеты»; пакет вне репозитория готов |
| 4 | Журнал, спеки и тикеты читаются из `docs/` репозитория, метка коммита считается по их файлам | `crates/livingdocs-core/src/composer.rs` | → PASS |
| 5 | Тест: сноска на «Спеки и тикеты» открывает `docs/issues/021-flow.md` с пометкой | `crates/livingdocs-core/tests/open_document.rs` | `cargo test -p livingdocs-core --test open_document` → FAIL: открыт `issues/020-tree.md` |
| 6 | Документ пакета всегда читается из корня проекта | `crates/livingdocs-core/src/document.rs` | → PASS |
| 7 | Тест: файл пакета «Спеки и тикеты» стоит в общем дереве, группы «Артефакты (вне репо)» нет | `src/ProjectFiles.test.tsx` | `npx vitest run src/ProjectFiles.test.tsx` → FAIL: группа найдена |
| 8 | Одно дерево файлов | `src/ProjectFiles.tsx` | → PASS; `npx tsc --noEmit` → 0 ошибок |
| 9 | Параметр `artifacts` и модуль `artifact_store` удалены | `composer.rs`, `sync.rs`, `document.rs`, `lib.rs`, `src-tauri/src/commands.rs`, тесты ядра | `cargo check --workspace --tests` → 0 ошибок |
| 10 | ADR, глоссарий и документация | `docs/adr/`, `CONTEXT.md`, `README.md`, `docs/how-it-works.md`, `docs/architecture.md` | `node scripts/renumber.mjs --check` → OK |

**Итоговая проверка:** `cargo test --workspace -j 2` → 0 failures; `npm test` → 0 failures; `npx tsc --noEmit`; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; синхронизация с фейковым провайдером на самом репозитории → есть «История разработки 2026-11» и «Спеки и тикеты», нет «Код: docs».
