# Сводка о состоянии проекта по кнопке

**Дата:** 2026-11-27 · **Проект:** LivingDocs · docs/journal-project-summary · PR #58 — слит · Тикет 044 — done

- **Коммиты:** 3 (с 791cd10)
- **Файлы:** 17
- **Строки:** +1000 −135
- **Тесты сводки:** 0 → 13 (cargo, discussion_summary)
- **Тесты Tauri:** 81 → 84 (cargo, livingdocs --lib)
- **Тесты ChatPanel:** 64 → 70 (vitest)
- **npm test:** 146 / 146 (vitest, все файлы)

## Итог

- В чате есть кнопка «Сводка»: блокнот отвечает по готовому вопросу четырьмя разделами — «Что просили», «Что сделано», «Что расходится», «Что дальше» — со сносками.
- В вопрос вложен последний отчёт о несоответствиях со вырезанными секретами; если анализа не было или отчёт старше последней синхронизации, вопрос это оговаривает.
- Сводка сохраняется в обсуждении репликой `summary`, видна ходом «Сводка» после перезагрузки окна и попадает в запрос черновика документа.
- Если блокнот отстаёт от HEAD, рядом со сводкой видно, на сколько коммитов, или что он собран по другому коммиту.
- Без согласия на отправку, во время синхронизации и во время анализа кнопка неактивна; слишком большой отчёт даёт отказ до вызова блокнота.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
cargo test -p livingdocs-core --test discussion_summary
```

### Проверить по шагам

1. Открыть папку проекта и нажать «Синхронизировать».
2. Нажать «Сводка» над полем ввода: пока блокнот отвечает, видно «Блокнот составляет сводку…».
3. В ленте появляется ход «Сводка» с ответом, сносками и цитатами; после перезагрузки окна он на месте.
4. Если анализа ещё не было, раздел «Что расходится» советует «Найти несоответствия».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Чат | только свободный вопрос; отчёт о несоответствиях блокнот не видит | кнопка «Сводка» с отчётом в вопросе; свободный вопрос работает как раньше |
| Обсуждение | реплики «вопрос», «ответ», «документ» | добавлена реплика «сводка» без готового вопроса |
| Черновик документа | запрос видит вопросы, ответы и отметки | запрос видит и сводки строкой «Сводка: …» |

### Ограничения

- Синхронизация в ту же минуту, что запуск отчёта, и синхронизация, которая только удаляет пакет, оговорку об устаревшем отчёте не дают.
- Предел размера вопроса — временная константа до живой проверки 046.
- Старая сборка приложения прочтёт обсуждение со сводкой как повреждённое.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Операция `discussion::summarize_project` и `ProjectSummary` — в модуле обсуждения — вопрос, черновик, запись → ещё сводка с отчётом и предупреждениями
- [новое] Вид реплики `RemarkKind::Summary` — question, answer, document → + summary, без реплики-вопроса
- [новое] Команда Tauri `summarize_project` — — → за `require_consent`, без блокировки синхронизации

**Код**

- [рефакторинг] Рендер отчёта в `report_files` — `markdown` только для записи → `saved_markdown` для прочитанного отчёта, общий `markdown_started`
- [новое] `git::commits_since`, `wording::commits`, `package::parse_built_at` — — → отставание в коммитах и разбор даты сборки пакета
- [изменено] Предел `MAX_QUESTION_CHARS` — `MAX_DRAFT_REQUEST_CHARS` только для черновика → один предел для черновика и сводки
- [новое] Кнопка и ход «Сводка» в `ChatPanel` — — → ход `summary`, восстановление из обсуждения, предупреждения над ответом
- [перенесено] Тестовая заглушка `Scripted` — внутри `tests/discussion_draft.rs` → `tests/common/scripted_notebook.rs`, плюс `Scripted::failing`

### Как это работает

Отчёты о несоответствиях в блокнот не попадают, поэтому сводка несёт последний отчёт в самом вопросе. `summarize_project` читает обсуждение (повреждённое останавливает до вопроса), манифест и последний отчёт, собирает вопрос, проверяет его размер, считает предупреждения об отставании и только потом спрашивает блокнот через `chat::ask_project` — тот же путь, что у свободного вопроса, с цитатами и страницами PDF.

Отчёт в вопросе — тот же Markdown, что пишет `report_files` в `docs/mismatches/*.md`, только дата запуска берётся из JSON. Перед вложением текст проходит `secrets::redact` построчно.

Устаревший отчёт определяется по манифесту: самая поздняя дата сборки пакетов против минуты запуска отчёта. Анализ сам синхронизирует проект с `built_at` = `started_at`, а хеш пакета считается без заголовка, поэтому дата сборки сдвигается только при новом содержимом в блокноте.

После ответа обсуждение перечитывается и дополняется репликой `summary` — как у вопроса, чтобы не затереть реплики другого экземпляра приложения. В окне ход «Сводка» считается вопросом к блокноту: блокирует анализ и «Новое обсуждение» на время ожидания и участвует в защите от перечитывания обсуждения.

#### функция `summarize_project` — `crates/livingdocs-core/src/discussion.rs`

```rust
pub fn summarize_project(root: &Path, provider: &dyn NotebookProvider, manifests: &FileManifestStore, discussions: &FileDiscussionStore, at: DateTime<FixedOffset>) -> Result<ProjectSummary, SyncError>
```

Всё, что может отказать без вопроса к блокноту, идёт до `ask_project`: повреждённое обсуждение, нечитаемый отчёт, превышение предела, нечитаемый манифест. Так сбой не тратит квоту.

Реплика пишется только после ответа и поверх перечитанного обсуждения; вопрос с отчётом не сохраняется — в записи остаётся только ответ.

```rust
let latest = report_files::latest_report(root)?;
let question = summary_question(latest.as_ref(), &manifest);
let length = question.chars().count();
if let Some(saved) = latest.filter(|_| length > MAX_QUESTION_CHARS) {
    return Err(SyncError::Refused(format!(/* … */ saved.path)));
}
let warnings = behind_warnings(root, manifests, &manifest)?;
let answer = chat::ask_project(root, &question, provider, manifests)?;
let mut discussion = discussions.load(&key)?;
discussion.remarks.push(Remark {
    kind: RemarkKind::Summary,
    text: answer.answer.clone(),
    citations: answer.citations.clone(),
    at: at.to_rfc3339(),
});
discussions.save(&key, &discussion)?;
```

#### функция `started_before_last_build` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn started_before_last_build(report: &MismatchReport, manifest: &Manifest) -> Option<String>
```

`built_at` в манифесте хранится до минуты, `started_at` отчёта — в полном RFC 3339, поэтому начало отчёта обрезается до минуты. Иначе собственная синхронизация анализа, запущенного в 03:46:30, давала бы сборку 03:46:00 и ложную оговорку.

Синхронизация позже в ту же минуту и синхронизация, которая только удаляет пакет, не распознаются — это записано в тикете как ограничение.

```rust
let started = DateTime::parse_from_rfc3339(&report.started_at).ok()?;
let started_minute = started.with_second(0)?.with_nanosecond(0)?;
let newest_build = manifest
    .packages
    .values()
    .filter_map(|entry| entry.built_at.as_deref().and_then(parse_built_at))
    .max()?;
(newest_build > started_minute).then(|| started.format("%Y-%m-%d %H:%M %:z").to_string())
```

#### функция `behind_warnings` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn behind_warnings(root: &Path, manifests: &FileManifestStore, manifest: &Manifest) -> Result<Vec<String>, SyncError>
```

`git rev-list --count <last_sync>..HEAD` считает коммиты HEAD, которых нет у синхронизированного. После `checkout` более старого коммита это 0, хотя `notebook_freshness` говорит «устарел», — тогда предупреждение без числа: «собран не по текущему коммиту».

```rust
let lag = manifest
    .last_sync
    .as_ref()
    .and_then(|last| last.commit.as_deref())
    .and_then(|commit| git::commits_since(root, commit))
    .filter(|&lag| lag > 0);
```

#### тест `discussion_summary` — `crates/livingdocs-core/tests/discussion_summary.rs`

```
13 тестов на шве summarize_project с заглушкой Scripted
```

Отчёт задаётся JSON-литералом в `docs/mismatches/` фикстуры, ожидания — литералы: разделы, строка `` `docs/adr/0001-core.md:3-3` ``, оговорка с датой и поясом, отсутствие токена. Отставание проверяется в настоящем git-репозитории: два пустых коммита после синхронизации и `checkout HEAD~1`.

### Путь сводки

```mermaid
sequenceDiagram
  participant W as ChatPanel
  participant C as commands::summarize_project
  participant D as discussion
  participant R as report_files
  participant N as блокнот
  W->>C: summarize_project(root)
  C->>C: require_consent
  C->>D: summarize_project
  D->>R: latest_report
  R-->>D: отчёт или ничего
  D->>D: вопрос, redact, предел, отставание
  D->>N: ask_project(вопрос)
  N-->>D: ответ со сносками
  D->>D: реплика summary в обсуждение
  D-->>W: ProjectSummary { answer, warnings }
```

### Затронутые модули

```mermaid
flowchart LR
  ChatPanel:::touched --> api:::touched --> commands:::touched
  commands --> discussion:::touched
  discussion --> chat
  discussion --> report_files:::touched
  discussion --> git:::touched
  discussion --> wording:::touched
  discussion --> package:::touched
  discussion --> secrets
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/discussion.rs` | +140 −5 | `summarize_project`, `ProjectSummary`, `RemarkKind::Summary`, вопрос сводки, оговорки, предупреждения, общий предел `MAX_QUESTION_CHARS`, строка «Сводка: …» в запросе черновика |
| `crates/livingdocs-core/src/git.rs` | +11 −0 | `commits_since` через `rev-list --count`, sha проверяется на hex |
| `crates/livingdocs-core/src/package.rs` | +5 −0 | `parse_built_at` — обратный разбор даты сборки |
| `crates/livingdocs-core/src/report_files.rs` | +16 −1 | `saved_markdown` для прочитанного отчёта, общий `markdown_started` |
| `crates/livingdocs-core/src/wording.rs` | +11 −0 | `commits` — склонение «коммит/коммита/коммитов» |
| `crates/livingdocs-core/tests/common/mod.rs` | +1 −0 | модуль `scripted_notebook` |
| `crates/livingdocs-core/tests/common/scripted_notebook.rs` (новый) | +101 −0 | заглушка `Scripted` из тестов черновика, плюс `Scripted::failing` |
| `crates/livingdocs-core/tests/discussion_draft.rs` | +1 −88 | берёт `Scripted` из `common` |
| `crates/livingdocs-core/tests/discussion_summary.rs` (новый) | +405 −0 | 13 тестов сводки |
| `docs/architecture.md` | +2 −2 | сводка и пропущенные команды 043 в модуле обсуждения и списке команд |
| `docs/issues/044-project-summary.md` | +41 −9 | «План», решения на тикете и по ревью, критерии отмечены, `Status: done` |
| `docs/user-guide.md` | +2 −0 | абзац о сводке |
| `src-tauri/src/commands.rs` | +71 −1 | команда `summarize_project` за `require_consent`, 3 теста |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды |
| `src/ChatPanel.test.tsx` | +104 −0 | 6 тестов сводки |
| `src/ChatPanel.tsx` | +78 −27 | кнопка «Сводка», ход `summary`, `asksNotebook`, предупреждения над ответом, блокировка во время синхронизации и анализа |
| `src/api.ts` | +10 −2 | `ProjectSummary`, `summarizeProject`, вид реплики `summary` |

### Решения

#### Устаревший отчёт — по дате сборки пакетов
- **Почему:** Дата сборки сдвигается только при новом содержимом в блокноте; собственная синхронизация анализа ставит её равной минуте запуска.
- **Отвергли:** Сравнение коммита отчёта с коммитом последней синхронизации: коммит только в журнал давал бы ложную оговорку, а синхронизация незакоммиченных правок не давала бы никакой.
- **Риск:** Синхронизация в ту же минуту и удаление пакета не распознаются.

#### В обсуждении — только ответ сводки
- **Почему:** Готовый вопрос с отчётом большой и служебный; черновику документа нужна суть, а не инструкция блокноту.
- **Отвергли:** Пара реплик «вопрос + ответ», как у свободного вопроса.
- **Риск:** —

#### Отчёт в вопросе — тем же рендером, что `.md` на диске
- **Почему:** Блокнот видит отчёт так же, как человек; источник — JSON, который читает и окно.
- **Отвергли:** Читать `docs/mismatches/*.md` с диска: его могли поправить руками или удалить.
- **Риск:** —

#### Нечитаемый отчёт останавливает сводку
- **Почему:** Так же ведёт себя карточка «Последний отчёт»: повреждённый файл называется, а не подменяется более старым.
- **Отвергли:** Взять предыдущий отчёт или сказать «анализа не было».
- **Риск:** —

#### Большой отчёт — отказ, а не обрезка
- **Почему:** Один предел `MAX_QUESTION_CHARS` для черновика и сводки; отказ называет файл отчёта.
- **Отвергли:** Обрезать отчёт до предела — пункт мог бы оборваться посередине без пометки.
- **Риск:** Предел — догадка до 046.

#### Число коммитов — только при отставании
- **Почему:** `rev-list` даёт 0 после `checkout` назад, а «отстаёт на 0 коммитов» — неправда.
- **Отвергли:** Всегда показывать число из `rev-list`.
- **Риск:** —

### Ошибки и разборы

#### Полный прогон убит нехваткой памяти
- **Симптом:** Background command … was stopped because the system is running low on memory; во втором случае rustc: exit code 0xc0000142, STATUS_DLL_INIT_FAILED
- **Причина:** rust-analyzer сессии перезапускается после правок `.rs` и вырос до 1,9 ГБ; во второй раз рядом шёл `npm test`.
- **Исправление:** Гасить rust-analyzer перед каждой тяжёлой сборкой, vitest рядом с cargo не запускать; после этого полный прогон — 137 с.
- **Урок:** На 6 ГБ RAM тяжёлые прогоны — строго по одному; правило дописано в память.

#### Найдено ревью: «отстаёт на 0 коммитов»
- **Симптом:** Блокнот отстаёт от проекта на 0 коммитов: сводка не знает о последних изменениях
- **Причина:** Фикстуры двигали историю только вперёд; `rev-list A..B` после `checkout` назад даёт 0.
- **Исправление:** `Some(0)` → предупреждение без числа; регрессионный тест с `checkout HEAD~1`.
- **Урок:** Для git-расстояний проверять и движение назад.

#### CDP-скрипт демо вернул пустой результат
- **Симптом:** {}
- **Причина:** Многоминутное ожидание синхронизации внутри одного `Runtime.evaluate` с `awaitPromise` обрывается.
- **Исправление:** Короткий снимок состояния `state.js` и цикл опроса в Node снаружи страницы.

#### Push отклонён автоматическим режимом
- **Симптом:** Permission for this action was denied by the Claude Code auto mode classifier
- **Причина:** Классификатор не пропустил `git push` без явного разрешения в этой реплике.
- **Исправление:** Пользователь разрешил push отдельным сообщением.

### Проверка

- cargo test --workspace -j 1 (после ревью): 0 failed, 137 с
- npm test (после ревью): 146 / 146
- cargo clippy -D warnings (после ревью): exit 0
- cargo fmt --check, tsc --noEmit (после ревью): exit 0
- /code-review medium (Opus 5.5): 7 находок: 4 исправлены, 3 записаны в тикет
- Живое демо (фейковый провайдер, D:\LivingDocs): ход «Сводка» со сносками, после перезагрузки на месте

Дерево `main` после merge PR #58 совпадает с деревом ветки, поэтому прогон на ветке покрывает результат merge.

### Коммиты

- `015744f` ✨ [#project-summary] Summarize the project state from the chat
- `843c798` 📝 [#project-summary] Mark ticket 044 done after the live demo
- `c135542` 🔀 Merge pull request #58 from NichitaReznicenco/feat/project-summary

### Ход сессии

1. **План.** Решения на тикете: устаревший отчёт по дате сборки, нечитаемый отчёт — ошибка, отставание через `rev-list`, реплика только с ответом.
2. **Ядро.** RED → GREEN вопроса сводки, затем реплики и отставания; запись реплики подтверждена мутацией — без `save` падают 3 теста.
3. **Tauri и окно.** Команда за согласием, кнопка, ход «Сводка», восстановление из обсуждения.
4. **Ревью.** `/code-review medium`: 7 находок, исправлены «на 0 коммитов», предел размера, блокировка во время синхронизации и анализа, пояс в дате.
5. **Проверка.** Два полных прогона убиты нехваткой памяти, третий зелёный; clippy чистый.
6. **Демо.** `tauri dev` + CDP на `D:\LivingDocs`: сводка со сносками, после перезагрузки на месте; данные приложения возвращены из бэкапа.
7. **Завершение.** PR #58 слит, `livingdocs.exe` пересобирается для хука Stop, worktree и ветка удалены.

## Дальше

### Открытые вопросы

- **Тикет 045.** Обновление существующего документа по итогам обсуждения: дифф, предупреждение о PDF-двойнике.
- **Тикет 046.** Живая проверка сводки и обсуждения: формулировки вопроса сводки на настоящем блокноте и предел `MAX_QUESTION_CHARS`.
- **Предел запроса.** `MAX_QUESTION_CHARS = 100_000` — теперь общий для черновика и сводки, заглушка до 046.

### Закрыто

- **Тикеты 044 и 045** (2026-11-27)

### Ссылки

- Тикет: `docs/issues/044-project-summary.md`
- Spec: `docs/specs/summary-and-discussion.md`
- Руководство: `docs/user-guide.md`
