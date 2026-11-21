# Коммит отчёта помечает незакоммиченные правки

**Дата:** 2026-11-21 · **Проект:** LivingDocs · main · Тикет 034 — done — 2e8ff99 · PR #24, #25 — слиты, main 6964698

- **Коммиты:** 5 (с 5f41acb · без 4 чужих)
- **Файлы:** 14
- **Строки:** +945 −27
- **cargo test --workspace:** 336 / 336 (0 failed, -j 1)
- **npm test:** 114 / 114 (vitest, 4 файла)
- **Новые тесты:** +3 (analysis 49 → 50, ChatPanel 38 → 40)

## Итог

- Если синхронизация анализа отправила в блокнот хоть один файл, отличный от HEAD, Markdown-отчёт пишет `- Коммит: <sha> + незакоммиченные правки`.
- Карточка отчёта в окне показывает «коммит <sha> + незакоммиченные правки» теми же словами, что метка коммита у пакетов.
- Анализ чистого дерева пишет коммит без пометки; JSON такого отчёта не изменился.
- Отчёты, сохранённые до правки, открываются без ошибок и без пометки.
- `livingdocs.exe` для Stop-хука пересобран с `main` 6964698.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
cargo test -p livingdocs-core --test analysis uncommitted
npx vitest run src/ChatPanel.test.tsx -t "commit of a report"
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace -j 1
```

### Проверить по шагам

1. Изменить README или другой файл пакета, не коммитить, нажать «Найти несоответствия».
2. В карточке отчёта и в `docs/mismatches/<минута>.md` коммит помечен «+ незакоммиченные правки».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Строка «Коммит» Markdown-отчёта | sha HEAD при любом рабочем дереве | sha HEAD + «незакоммиченные правки», если файл пакета отличается от HEAD |
| Карточка отчёта в окне | «коммит <sha>» | «коммит <sha> + незакоммиченные правки» при правках |

### Ограничения

- Какие именно файлы изменены, отчёт не перечисляет.
- Коммит всегда берётся по HEAD, а не по манифесту прошлой синхронизации.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `MismatchReport.uncommitted` — только `commit` → `uncommitted: bool`, в JSON только при `true`, по умолчанию `false`
- [изменено] Тип `MismatchReport` в `api.ts` — без признака правок → `uncommitted?: boolean`

**Код**

- [новое] `sync_project_noting_edits` в `sync.rs` — `sync_project` возвращал только `SyncSummary` → крейт-внутренняя синхронизация возвращает ещё признак правок; `sync_project` идёт через неё
- [новое] `git::is_uncommitted`, публичный `UNCOMMITTED_SUFFIX` — суффикс метки знал только `commit_label` → признак правок по метке и общий текст пометки
- [изменено] Строка «Коммит» Markdown — `commit_line` — `commit` или «вне git» → с суффиксом при `uncommitted`
- [изменено] `ReportCard` в `ChatPanel.tsx` — «коммит <sha>» → пометка `UNCOMMITTED_MARK` при `uncommitted`
- [новое] 3 теста и 2 стража — — → Markdown с пометкой, карточка с пометкой и без; чистое дерево и старый JSON — `!uncommitted`

### Как это работает

Шапка отчёта брала `git::head_sha`, а пакеты собираются из рабочего дерева. Метка коммита у пакета уже сравнивает его файлы с HEAD (`git::commit_label`, CRLF и LF не различаются), отчёт этого не знал.

Компоновщик вызывает замыкание `commit_label` для каждой части каждого готового пакета. Синхронизация анализа подменяет его обёрткой, которая запоминает в `Cell<bool>`, была ли хоть одна метка помечена. Так признак получается без второго сравнения файлов и без повторной сборки пакетов.

Признак идёт из `synced` в `MismatchReport`, оттуда — в Markdown (`report_files.rs`) и в JSON для окна. `SyncSummary`, синхронизация по кнопке и фоновая синхронизация хука не менялись.

#### функция `sync_project_noting_edits` — `crates/livingdocs-core/src/sync.rs`

```rust
pub(crate) fn sync_project_noting_edits(root: &Path, provider: &dyn NotebookProvider, store: &FileManifestStore, built_at: DateTime<FixedOffset>) -> Result<(SyncSummary, bool), SyncError>
```

Та же синхронизация, что `sync_project`, но замыкание метки коммита ещё и отмечает пометку. `Fn`-замыкание не может менять захваченный `bool`, поэтому признак лежит в `Cell`.

Метки из манифеста для этого не годятся: `Reconciler::upload` оставляет запись пакета `Unchanged` с меткой прошлой сборки, хотя файлы с тех пор могли закоммитить.

```rust
let uncommitted = Cell::new(false);
let commit_label = |files: &[String]| {
    let label = git::commit_label(root, files);
    if git::is_uncommitted(&label) {
        uncommitted.set(true);
    }
    label
};
```

#### тип `MismatchReport.uncommitted` — `crates/livingdocs-core/src/analysis.rs`

```rust
#[serde(default, skip_serializing_if = "std::ops::Not::not")]
pub uncommitted: bool,
```

`default` читает старые отчёты без поля как «правок нет»; `skip_serializing_if` не пишет поле у чистого отчёта, поэтому его JSON совпадает с прежним.

Страж старого JSON проверен: без `default` `latest_report` падает с `missing field \`uncommitted\``.

#### функция `commit_line` — `crates/livingdocs-core/src/report_files.rs`

```rust
fn commit_line(report: &MismatchReport) -> String
```

Вне git пометки нет: там `commit` — `None`, а `commit_label` даёт «вне git» без суффикса.

```rust
match &report.commit {
    None => OUTSIDE_GIT.to_string(),
    Some(sha) if report.uncommitted => format!("{sha}{UNCOMMITTED_SUFFIX}"),
    Some(sha) => sha.clone(),
}
```

#### компонент `ReportCard` — `src/ChatPanel.tsx`

```tsx
function ReportCard({ saved, onOpen }: { saved: SavedReport; onOpen: OpenSource })
```

Окно получает только флаг, слова пометки хранит само в `UNCOMMITTED_MARK` — теми же, что суффикс метки в Rust.

```tsx
const edits = report.uncommitted ? UNCOMMITTED_MARK : "";
const commit = report.commit === null ? "вне git" : `коммит ${report.commit.slice(0, SHORT_SHA_CHARS)}${edits}`;
```

### Путь признака правок

```mermaid
flowchart LR
  compose["compose: commit_label на каждую часть"] --> noting["sync_project_noting_edits"]:::touched
  git["git::commit_label / is_uncommitted"]:::touched --> noting
  noting --> synced["analysis::synced"]:::touched
  synced --> report["MismatchReport.uncommitted"]:::touched
  report --> md["report_files: commit_line"]:::touched
  report --> json["JSON → api.ts"]:::touched
  json --> card["ChatPanel: ReportCard"]:::touched
  noting --> plain["sync_project: кнопка и хук"]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +30 −8 | поле `uncommitted`, структура `Synced` вместо кортежа |
| `crates/livingdocs-core/src/git.rs` | +6 −1 | `is_uncommitted`, публичный `UNCOMMITTED_SUFFIX` |
| `crates/livingdocs-core/src/report_files.rs` | +11 −5 | `commit_line` с пометкой |
| `crates/livingdocs-core/src/sync.rs` | +22 −2 | `sync_project_noting_edits`; `sync_project` через неё |
| `crates/livingdocs-core/tests/analysis.rs` | +25 −0 | тест пометки в Markdown, стражи чистого дерева и старого JSON |
| `docs/how-it-works.md` | +1 −1 | фраза о пометке коммита в шаге «Запись отчёта» |
| `docs/issues/034-report-commit-uncommitted-edits.md` | +23 −6 | план, захват и закрытие тикета |
| `src/ChatPanel.test.tsx` | +17 −0 | карточка с пометкой и без |
| `src/ChatPanel.tsx` | +4 −1 | пометка в карточке отчёта |
| `src/api.ts` | +10 −3 | `uncommitted?: boolean` в `MismatchReport` |
| `docs/mismatches/2026-11-21-0117.json` (новый) | +275 −0 | не из этой сессии: живой отчёт прошлого прогона, не коммитится |
| `docs/mismatches/2026-11-21-0117.md` (новый) | +114 −0 | не из этой сессии: живой отчёт прошлого прогона, не коммитится |
| `docs/mismatches/2026-11-21-1106.json` (новый) | +291 −0 | не из этой сессии: отчёт-пример тикета 034, не коммитится |
| `docs/mismatches/2026-11-21-1106.md` (новый) | +116 −0 | не из этой сессии: отчёт-пример тикета 034, не коммитится |

### Решения

#### Признак правок — из меток этой синхронизации
- **Почему:** Метка `commit_label` уже решает, совпадают ли файлы пакета с HEAD; обёртка замыкания получает ответ без второго сравнения.
- **Отвергли:** Метки из манифеста (у `Unchanged` метка прошлой сборки); повторная сборка через `project_files` (второе чтение PDF, до 60 с); поле в `SyncSummary` (меняет IPC и записи фоновой синхронизации).
- **Риск:** —

#### `is_uncommitted` по суффиксу метки
- **Почему:** Правило и текст пометки остаются в одном модуле `git.rs`.
- **Отвергли:** Отдельная функция сравнения файлов с HEAD — второй `git cat-file` на каждый файл каждого пакета.
- **Риск:** Признак связан со строкой метки; оба конца — в одном файле.

#### Поле в JSON только при `true`
- **Почему:** Чистые отчёты пишутся как раньше, старые читаются без миграции.
- **Отвергли:** Писать `uncommitted: false` всегда.
- **Риск:** —

#### Слова пометки во фронте — своя константа
- **Почему:** Окну приходит флаг, текст подписи — его дело.
- **Отвергли:** Передавать готовую строку через IPC ради одной константы.
- **Риск:** —

### Ошибки и разборы

#### Первый RED-прогон остановлен
- **Симптом:** Background command … was stopped because the system is running low on memory
- **Причина:** Сборка с нуля в новом worktree на 6 ГБ RAM с параллельными rustc.
- **Исправление:** Перезапуск с `cargo test -j 1`.
- **Урок:** В новом worktree первый прогон — сразу с `-j 1`.

#### `/code-review` проверил не тот дифф
- **Симптом:** В диффе только документация: тикет `docs/issues/037-badge-link-in-quote.md` …
- **Причина:** Ревью без цели берёт дифф каталога сессии `D:\LivingDocs`, а правки лежали в worktree `D:\LivingDocs-034`.
- **Исправление:** `/code-review low D:\LivingDocs-034`.
- **Урок:** При работе в worktree передавать ревью путь к нему.

### Проверка

- cargo test -p livingdocs-core --test analysis: 50 / 50
- vitest ChatPanel.test.tsx: 40 / 40
- npx tsc --noEmit: 0 ошибок
- cargo fmt --all -- --check: чисто
- cargo clippy --workspace --all-targets -D warnings: 0 предупреждений
- cargo test --workspace -j 1: 336 / 336
- npm test: 114 / 114
- /code-review low: 0 находок

Код в слиянии 6964698 совпадает с проверенным 578bb54; сверху пришли только документы.

### Коммиты

- `a779c8e` 📝 [#quote-across-markdown-links] Journal the quote across markdown links session — влито из main
- `c2ed8d9` 📝 [#triage-badge-link] Triage the badge link left out of quote search — влито из main
- `502ed15` 🔀 Merge pull request #22 from NichitaReznicenco/docs/journal-quote-across-markdown-links — влито из main
- `e21ee68` 📝 [#report-commit-uncommitted-edits] Claim the report commit uncommitted edits ticket
- `78ef3a7` 🔀 Merge pull request #23 from NichitaReznicenco/docs/triage-badge-link — влито из main
- `691d93c` 🔀 Merge pull request #24 from NichitaReznicenco/fix/report-commit-uncommitted-edits
- `2e8ff99` 🐛 [#report-commit-uncommitted-edits] Mark the report commit when the sync sent uncommitted edits
- `578bb54` 📝 [#report-commit-uncommitted-edits] Close the report commit uncommitted edits ticket
- `6964698` 🔀 Merge pull request #25 from NichitaReznicenco/fix/report-commit-uncommitted-edits

### Ход сессии

1. **План.** Worktree `D:\LivingDocs-034` от `main` 5f41acb, «План» в тикете, захват `e21ee68` запушен.
2. **RED ядра.** Тест пометки в Markdown упал: `- Коммит: <sha>` без пометки.
3. **GREEN ядра.** `sync_project_noting_edits`, поле отчёта, `commit_line`; `analysis` 50/50, страж старого JSON проверен откатом `default`.
4. **Окно.** RED карточки, затем тип в `api.ts` и пометка в `ReportCard`; ChatPanel 40/40, `tsc` чисто.
5. **Проверка.** fmt, clippy, `cargo test --workspace -j 1` 336/336, `npm test` 114/114; `/code-review low` без находок.
6. **Завершение.** Коммиты `2e8ff99` и `578bb54`, push, PR #25 слит; `livingdocs.exe` пересобран, worktree и слитые ветки удалены.

## Дальше

### Открытые вопросы

- **Тикеты 035–037.** Висящие номера сносок в `.md`, места по слоям пары, ссылка-значок в цитате — в `todo`.

### Ссылки

- Тикет: `docs/issues/034-report-commit-uncommitted-edits.md`
- Spec: `docs/specs/mismatch-analysis.md`
