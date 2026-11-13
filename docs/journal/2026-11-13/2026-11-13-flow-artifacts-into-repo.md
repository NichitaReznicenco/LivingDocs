# Журнал, спеки и тикеты переезжают в репозиторий

**Дата:** 2026-11-13 · **Проект:** LivingDocs · main · PR #5 chore/flow-setup (чужой) — слит · PR #7 chore/migrate-flow-artifacts — слит · PR #8 feat/flow-artifacts-from-repo — слит

- **Коммиты:** 9 (с 33f88df · без 11 чужих)
- **Файлы:** 96
- **Строки:** +20121 −393
- **Тесты Rust:** 199 / 199 (Tauri 42, ядро 157)
- **Тесты окна:** 78 / 78 (vitest)
- **Новые тесты:** 5 (все сначала падали с ожидаемой причиной)

## Итог

- Тикеты 001–019, spec и 53 файла журнала лежат в `docs/` репозитория с прежними номерами; новые тикеты продолжаются с `021`.
- Приложение собирает журнал, спеки и тикеты только из `docs/`; хранилище `~/.claude-workspace` больше не читается и не показывается.
- Пакет «Код: docs» не создаётся: корневая `docs/` — документация, а не код.
- В «Файлах проекта» одно дерево вместо двух.
- Решение записано в ADR-0004; глоссарий и документация приведены в соответствие.
- Старые папки `issues`, `specs`, `journal`, `agents` убраны в `~/.claude/backups/`; живая синхронизация настоящего блокнота не проверена: истёк вход.

## Гайд

### Запуск

```bash
node scripts/renumber.mjs --check
cargo test --workspace -j 2
npm test
```

### Проверить по шагам

1. Открыть окно приложения и указать папку проекта.
2. В «Файлах проекта» все файлы стоят в одном дереве; журнал и тикеты лежат под `docs/`.
3. Нажать «Синхронизировать»: пакеты «История разработки» и «Спеки и тикеты» один раз заменяются в блокноте.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Источник журнала, спеков и тикетов | папка `~/.claude-workspace/<проект>/` вне репозитория | `docs/journal`, `docs/specs`, `docs/issues` репозитория |
| Пути в пакетах журнала и тикетов | `journal/…`, `issues/…` | `docs/journal/…`, `docs/issues/…` |
| Дерево «Файлы проекта» | два корня: проект и «Артефакты (вне репо)» | один корень |

### Ограничения

- Первая синхронизация после обновления заменяет два пакета в блокноте, потому что изменились пути внутри них.
- Проект с документами процесса вне репозитория получит эти пакеты пропущенными.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] Компоновщик читает все пакеты из одного корня — репозитория — второй корень `artifacts` для журнала, спеков и тикетов → `docs/journal`, `docs/specs`, `docs/issues` из `repo`
- [удалено] Модуль `artifact_store` и параметр `artifacts` — путь хранилища вычислялся из домашней папки и шёл через `compose`, `sync_project`, `project_files`, `open_file`, `open_citation` → второй корень передать нечем
- [изменено] Обход кода пропускает корневую `docs/` — `.json` журнала и `.css` шаблона заявок попадали в пакет «Код: docs» → пакета «Код: docs» нет
- [новое] ADR-0004 «Знания проекта читаются только из репозитория» — процессные документы вне репозитория → процессные документы в `docs/`, под git
- [изменено] Глоссарий: «Проект», «Документы процесса» — «Хранилище артефактов» — второй корень → «Хранилище артефактов» в списке «Избегать»

**Код**

- [изменено] Метка коммита пакетов журнала и тикетов — считалась по пустому списку файлов → по их файлам, как у остальной документации
- [изменено] `ProjectFiles.tsx` строит одно дерево — `buildTrees` делил файлы по списку имён пакетов → `buildTree`, место файла определяет его путь
- [перенесено] Тикеты, spec и журнал из `~/.claude-workspace` в `docs/` — 73 файла вне репозитория → в репозитории; имя пользователя в путях заменено на `~`
- [новое] Тикет `020-flow-artifacts-from-repo` — — → первый тикет по схеме `NNN` → `renumber`; закрыт с таблицей доказательств

### Как это работает

Компоновщик больше не различает происхождение пакета. Тип `Origin` (репозиторий или хранилище) удалён: каждый пакет читается из `ctx.repo`, а метка коммита всегда считается по файлам пакета.

Открытие документа по сноске идёт тем же путём: `document::catalog` собирает каталог через `compose`, `read` читает файл из корня проекта. Список «какие пакеты из хранилища» (`reads_artifacts`) больше не нужен.

Окно знает только пути файлов: дерево строится по `item.files`, а деление на два корня исчезло вместе со списком имён пакетов.

#### функция `filter_entry в code_files` — `crates/livingdocs-core/src/code_files.rs`

```rust
fn code_files(repo: &Path) -> Vec<String>
```

Обход кода пропускает папку `docs` только на первом уровне: `entry.depth() == TOP_LEVEL`. Вложенная `crates/x/docs` остаётся кодом.

Раньше файлы `docs/journal/*.json` проходили по списку расширений и уходили в блокнот как пакет «Код: docs» вторым экземпляром журнала.

```rust
let name = entry.file_name().to_string_lossy();
let documentation = entry.depth() == TOP_LEVEL && name == DOCS_DIR;
!documentation && !SKIPPED_DIRS.contains(&name.as_ref())
```

#### функция `history` — `crates/livingdocs-core/src/composer.rs`

```
fn history(ctx: &BuildContext) -> Vec<PackageOutcome>
```

Журнал собирается из папок `docs/journal/<ГГГГ-ММ-ДД>/`: `journal_days` берёт только каталоги с канонической датой. Файл `docs/journal/index.md` лежит не в такой папке и в пакет попасть не может, отдельной проверки для него нет.

#### компонент `buildTree` — `src/ProjectFiles.tsx`

```
function buildTree(packages: PackageFiles[]): Folder
```

Дерево строится по пути каждого файла пакета. Пакеты со статусом `skipped` и `failed` файлов не дают, поэтому их причины выводятся отдельным списком под деревом.

### Откуда компоновщик берёт пакеты

```mermaid
flowchart LR
  R["репозиторий"]:::touched --> C["composer"]:::touched
  C --> P["пакеты"]
  D["docs/journal, docs/specs, docs/issues"]:::touched --> R
  X["~/.claude-workspace"] -.->|"больше не читается"| C
  classDef touched stroke-width:2px
```
Пунктир — путь, который удалён.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +5 −5 | термины «Проект» и «Документы процесса» |
| `README.md` | +4 −4 |  |
| `crates/livingdocs-core/src/artifact_store.rs` | +0 −51 | удалён |
| `crates/livingdocs-core/src/code_files.rs` | +12 −4 | обход кода пропускает корневую `docs/` |
| `crates/livingdocs-core/src/composer.rs` | +23 −67 | пакеты журнала, спеков и тикетов читаются из `ctx.repo`; удалены `Origin`, `reads_artifacts`, `existing_artifacts`, поле `artifacts` |
| `crates/livingdocs-core/src/document.rs` | +9 −20 | документ пакета читается из корня проекта; убран параметр `artifacts` |
| `crates/livingdocs-core/src/lib.rs` | +0 −1 |  |
| `crates/livingdocs-core/src/sync.rs` | +0 −4 | `sync_project` и `project_files` без параметра `artifacts` |
| `crates/livingdocs-core/tests/artifact_store.rs` | +0 −46 |  |
| `crates/livingdocs-core/tests/chat.rs` | +1 −1 |  |
| `crates/livingdocs-core/tests/code_packages.rs` | +26 −1 |  |
| `crates/livingdocs-core/tests/composer.rs` | +99 −84 |  |
| `crates/livingdocs-core/tests/media.rs` | +1 −1 |  |
| `crates/livingdocs-core/tests/open_document.rs` | +23 −25 |  |
| `crates/livingdocs-core/tests/project_files.rs` | +5 −5 |  |
| `crates/livingdocs-core/tests/sync.rs` | +23 −24 |  |
| `docs/adr/0004-project-knowledge-only-from-repo.md` (новый) | +21 −0 | решение, отвергнутые варианты и последствия |
| `docs/architecture.md` | +1 −2 |  |
| `docs/how-it-works.md` | +5 −5 |  |
| `docs/issues/001-rust-toolchain.md` (новый) | +23 −0 |  |
| `docs/issues/002-notebook-link-prototype.md` (новый) | +30 −0 |  |
| `docs/issues/003-first-sync-tracer.md` (новый) | +78 −0 |  |
| `docs/issues/004-doc-packages.md` (новый) | +102 −0 |  |
| `docs/issues/005-hash-manifest.md` (новый) | +69 −0 |  |
| `docs/issues/006-notebooklm-provider.md` (новый) | +82 −0 |  |
| `docs/issues/007-notebook-chat.md` (новый) | +74 −0 |  |
| `docs/issues/008-infographic.md` (новый) | +56 −0 |  |
| `docs/issues/009-stop-hook-sync.md` (новый) | +45 −0 |  |
| `docs/issues/010-demo-script.md` (новый) | +25 −0 |  |
| `docs/issues/011-ci.md` (новый) | +36 −0 |  |
| `docs/issues/012-notebook-account.md` (новый) | +23 −0 |  |
| `docs/issues/013-infographic-survives-restart.md` (новый) | +49 −0 |  |
| `docs/issues/014-window-without-silent-failures.md` (новый) | +38 −0 |  |
| `docs/issues/015-podcast-button.md` (новый) | +72 −0 |  |
| `docs/issues/016-release-sync-console.md` (новый) | +19 −0 |  |
| `docs/issues/017-chat-layout.md` (новый) | +53 −0 |  |
| `docs/issues/018-video-media.md` (новый) | +73 −0 |  |
| `docs/issues/019-review-followups-015-017.md` (новый) | +30 −0 |  |
| `docs/issues/020-flow-artifacts-from-repo.md` (новый) | +70 −0 | тикет с планом, критериями приёмки и таблицей доказательств |
| `docs/journal/2026-11-07/001-rust-toolchain.md` (новый) | +39 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-first-sync-tracer.facts.json` (новый) | +462 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-first-sync-tracer.html` (новый) | +740 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-first-sync-tracer.json` (новый) | +590 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-first-sync-tracer.md` (новый) | +317 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-hash-manifest-freshness.facts.json` (новый) | +217 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-hash-manifest-freshness.html` (новый) | +753 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-hash-manifest-freshness.json` (новый) | +212 −0 |  |
| `docs/journal/2026-11-08/2026-11-08-hash-manifest-freshness.md` (новый) | +358 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-ci-github-actions.facts.json` (новый) | +37 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-ci-github-actions.html` (новый) | +533 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-ci-github-actions.json` (новый) | +84 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-ci-github-actions.md` (новый) | +118 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-demo-script-defense-polish.facts.json` (новый) | +87 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-demo-script-defense-polish.html` (новый) | +549 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-demo-script-defense-polish.json` (новый) | +107 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-demo-script-defense-polish.md` (новый) | +149 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-doc-packages.facts.json` (новый) | +284 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-doc-packages.html` (новый) | +692 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-doc-packages.json` (новый) | +440 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-doc-packages.md` (новый) | +283 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-button.facts.json` (новый) | +223 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-button.html` (новый) | +722 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-button.json` (новый) | +221 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-button.md` (новый) | +313 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-survives-restart.facts.json` (новый) | +86 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-survives-restart.html` (новый) | +685 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-survives-restart.json` (новый) | +192 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-infographic-survives-restart.md` (новый) | +250 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebook-chat-citations.facts.json` (новый) | +245 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebook-chat-citations.html` (новый) | +727 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebook-chat-citations.json` (новый) | +523 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebook-chat-citations.md` (новый) | +318 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebooklm-provider.facts.json` (новый) | +215 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebooklm-provider.html` (новый) | +743 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebooklm-provider.json` (новый) | +232 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-notebooklm-provider.md` (новый) | +329 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-stop-hook-sync.facts.json` (новый) | +147 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-stop-hook-sync.html` (новый) | +745 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-stop-hook-sync.json` (новый) | +217 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-stop-hook-sync.md` (новый) | +345 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-window-without-silent-failures.facts.json` (новый) | +50 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-window-without-silent-failures.html` (новый) | +590 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-window-without-silent-failures.json` (новый) | +89 −0 |  |
| `docs/journal/2026-11-09/2026-11-09-window-without-silent-failures.md` (новый) | +144 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-podcast-chat-layout.facts.json` (новый) | +359 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-podcast-chat-layout.html` (новый) | +758 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-podcast-chat-layout.json` (новый) | +214 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-podcast-chat-layout.md` (новый) | +363 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-video-overview.facts.json` (новый) | +187 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-video-overview.html` (новый) | +691 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-video-overview.json` (новый) | +424 −0 |  |
| `docs/journal/2026-11-10/2026-11-10-video-overview.md` (новый) | +243 −0 |  |
| `docs/specs/doc-code-reconciliation.md` (новый) | +156 −0 |  |
| `src-tauri/src/commands.rs` | +4 −16 | убраны `project_artifacts` и передача пути |
| `src/ProjectFiles.test.tsx` | +4 −3 |  |
| `src/ProjectFiles.tsx` | +11 −24 | одно дерево файлов |

### Решения

#### Читать только из репозитория, без запасного пути (ADR-0004)
- **Почему:** Со вторым участником две папки у каждого давали разные блокноты; один источник не требует решать, какое место главнее.
- **Отвергли:** Сначала `docs/`, при пустом — старое хранилище; настраиваемый путь к хранилищу.
- **Риск:** Проект с документами процесса вне репозитория получает пропущенные пакеты.

#### Исключать из пакетов кода всю корневую `docs/`
- **Почему:** Журнал в `.json` и шаблон `.css` не код продукта и дублировали бы журнал в блокноте.
- **Отвергли:** Исключить только `docs/journal`; оставить как есть.
- **Риск:** Код, лежащий в корневой `docs/`, в блокнот не попадёт.

#### Принять разовую перезаливку двух пакетов
- **Почему:** Пути в маркерах `=== файл: … ===` честно показывают расположение файла в репозитории, и сноски ведут на настоящие пути.
- **Отвергли:** Сохранить старые пути в маркерах, чтобы хеш не менялся.
- **Риск:** Первая синхронизация у каждого участника заменит два пакета.

#### Приводить к его формату только открытые тикеты
- **Почему:** Формат читают скиллы только у открытых; пятнадцать закрытых — история.
- **Отвергли:** Переписать все 19 тикетов и spec.
- **Риск:** —

### Проверка

- cargo test --workspace (ветка #8): 42 + 157, 0 упало
- npm test: 78 / 78
- tsc --noEmit: 0 ошибок
- cargo clippy -D warnings: чисто
- renumber --check: номера в порядке
- Синхронизация репозитория в фейковый блокнот: 10 источников: журнал 17 файлов, спеки и тикеты 21, «Код: docs» нет
- Синхронизация с настоящим блокнотом: не выполнена: вход в Gemini Notebook истёк
- Живое окно через CDP: не проверялось; дерево и открытие файла закрыты тестами окна

Ревью `/review` (sonnet): по коду замечаний нет, правки внесены в `f796878` — слово «артефакты» убрано из «Избегать», ссылка на ADR-0003 по имени файла, переменная `repo` → `root`.

### Коммиты

- `143aac9` 📝 [#flow-setup] Add the research behind the project — влито из main
- `fc259e9` 📝 [#client-requests] Add client requests: brief, F-001..F-003, general requirements — влито из main
- `f76d32f` 🔧 [#flow-setup] Configure the engineering skills for this repo — влито из main
- `09b7663` 📝 [#flow-setup] Document how two people share numbering and work — влито из main
- `d9fdbd1` 📝 [#flow-setup] Add the journal of the setup session — влито из main
- `9124ac7` ✨ [#flow-setup] Number tickets and ADRs right before a PR — влито из main
- `9621a92` 🐛 [#secret-redaction] Redact short passwords and secrets in assignments — влито из main
- `9567cd0` 📝 [#flow-setup] Run clippy directly, the test queue refuses it — влито из main
- `f76382a` 📝 [#secret-redaction] Add the session journal for short password redaction — влито из main
- `1daa9ce` 🔀 Merge pull request #5 from NichitaReznicenco/chore/flow-setup — влито из main
- `175da15` 🔀 Merge pull request #6 from NichitaReznicenco/fix/secret-redaction — влито из main
- `3a72227` 📝 [#migrate-flow-artifacts] Move tickets, spec and journal into docs/
- `760be44` 📝 [#migrate-flow-artifacts] Align open tickets with the tracker and add the composer ticket
- `82789e4` 🔀 Merge pull request #7 from NichitaReznicenco/chore/migrate-flow-artifacts
- `de428aa` ✨ [#flow-artifacts-from-repo] Read journal, specs and tickets from docs/
- `111a60c` ♻️ [#flow-artifacts-from-repo] Drop the artifact store
- `54c7518` 📝 [#flow-artifacts-from-repo] Record why the artifact store is gone
- `3574328` 📝 [#flow-artifacts-from-repo] Close the ticket with its acceptance evidence
- `f796878` ♻️ [#flow-artifacts-from-repo] Apply review notes on naming and references
- `dfa66ae` 🔀 Merge pull request #8 from NichitaReznicenco/feat/flow-artifacts-from-repo

### Ход сессии

1. **Анализ.** Разобран чужой PR #5: заявки заказчика, конфиг скиллов в репозитории, `renumber`, формат коммитов.
2. **Допрос.** Решено: всё в `docs/`; формат коммитов — его после слияния PR #5; он заказчик и помощник; три PR по очереди.
3. **PR 2.** Перенос файлов в отдельном worktree; поиск секретов и замена имени пользователя в путях; шапки открытых тикетов; тикет `020`.
4. **План.** В коде найдены два последствия: журнал-`.json` уходит в «Код: docs», пути в пакетах меняются; оба решения приняты.
5. **PR 3.** Тесты RED, затем GREEN по слоям: обход кода, компоновщик, открытие документа, окно; отдельным коммитом удалён `artifact_store`.
6. **Ревью.** Два субагента на sonnet по осям Standards и Spec; из шести замечаний принято три, одно отклонено как относящееся к глобальному правилу.
7. **Завершение.** Слияние PR #8, пересборка `livingdocs.exe`, старые папки в бэкап, лишние worktree и локальные ветки удалены.

## Дальше

### Открытые вопросы

- **Вход в Gemini Notebook.** Синхронизация хука падает с «вход истёк»; без входа блокнот не обновляется и новые пакеты не проверены на настоящем блокноте.
- **Сообщить второму участнику.** Перенос закончен; следующий свободный номер тикета — `021`, ADR — `0005`.
- **Ветки на origin.** Слитые ветки остаются на GitHub: `chore/flow-setup`, `fix/secret-redaction`, `chore/migrate-flow-artifacts`, `feat/flow-artifacts-from-repo`, `feat/013-infographic-survives-restart`.
- **Заявки заказчика как пакет.** Компоновщик не читает `docs/client/`; пример из его `CONTRIBUTING.md` — тикет `client-docs-package`.
- **Связь spec с F-001.** Какие `REQ` закрывает spec `doc-code-reconciliation` — вопрос к заказчику; срезы B, D, E spec остаются отложенными.
- **Номер в заголовке тикета.** `renumber` не переписывает `# NNN:` внутри файла; стоит сказать автору скрипта.
- **Формат коммитов в памяти.** Запись о формате коммитов обновлена: после слияния PR #5 действует его формат.

### Ссылки

- ADR: `docs/adr/0004-project-knowledge-only-from-repo.md`
- Тикет: `docs/issues/020-flow-artifacts-from-repo.md`
