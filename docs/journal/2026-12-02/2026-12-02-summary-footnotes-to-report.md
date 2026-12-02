# Сноски сводки ведут в файл отчёта

**Дата:** 2026-12-02 · **Проект:** LivingDocs-058 · Тикет 058 — done · feat/summary-footnotes-to-report — до коммита

- **Коммиты:** 0 (с 73e3cdf)
- **Файлы:** 18
- **Строки:** +665 −79
- **cargo test --workspace:** 579 → 586 (-j 1, через очередь)
- **npm test:** 183 → 186 (vitest)
- **clippy:** 0 предупреждений (-D warnings)

## Итог

- Сноска сводки на «Материалы обсуждения» ведёт в файл последнего отчёта `docs/mismatches/<имя>.md` с точными строками цитаты.
- У такой сноски свой вид «отчёт о несоответствиях»: цвет, значок и подпись `путь:с-по` в списке сносок.
- Щелчок открывает отчёт с отмеченной цитатой; цитаты нет — отчёт целиком со словами «Цитата не найдена в отчёте».
- Цитата, которой нет в файле, и удалённый `.md` отчёта дают сноску «без точных строк», сводка не падает.
- Сохранённая сводка после перезагрузки окна показывает те же сноски на отчёт; сноски на пакеты не изменились.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
cargo test -p livingdocs-core --test discussion_summary --test open_document
npx vitest run src/ChatPanel.test.tsx
```

### Проверить по шагам

1. Нажать «Найти несоответствия», затем «Сводка».
2. В разделе «Что расходится» сноски на отчёт — бирюзовые, в списке сносок у них значок «отчёт о несоответствиях» и `путь:с-по`.
3. Щелчок по такой сноске открывает отчёт с отмеченной цитатой.
4. После перезагрузки окна сохранённая сводка показывает те же сноски.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Сноска сводки на материалы | «источник вне проекта», не открывается | файл отчёта и строки цитаты, открывается |
| Цитата не найдена в отчёте | — | «без точных строк»; окно открывает отчёт целиком со словами «Цитата не найдена в отчёте» |

### Ограничения

- Строки ищутся в `.md` отчёта на диске, а блокнот цитирует материалы с вырезанными секретами: цитата через вырезанную строку остаётся без строк.
- Совпадение цитат живого блокнота с файлом отчёта проверяет тикет 059.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Поле `Citation.report` (`CitedReport { path, lines }`) — сноска на материалы — без пакета → файл отчёта и строки; в JSON только у сносок на отчёт
- [новое] `report_files::open_report_citation` и команда Tauri — открытие `.md` отчёта с отметкой цитаты
- [изменено] `DocumentView.kind` → `ViewKind` — `PackageKind` → вид пакета или `report`

**Код**

- [изменено] `chat::ask_project_with` — `Option<SourceId>` материалов → `Option<ReportMaterials>`: источник и путь отчёта
- [рефакторинг] `document::locate` — принимал `&Piece` → текст и признак Markdown; общий счёт строк `line_span`
- [новое] Окно: вид `report` у сноски и в просмотре — `SOURCE_NAMES`, `openReportCitation`, `openView`, цвет `--report`

### Как это работает

Сводка передаёт в `chat::ask_project_with` источник материалов вместе с путём последнего отчёта. Ссылки ответа на этот источник превращаются в сноски с `report`: файл отчёта читается один раз на ответ, цитата ищется тем же сравнением по буквам и цифрам, что в Markdown пакетов. Результат сохраняется в реплике обсуждения, поэтому после перезагрузки поиск не повторяется.

Окно открывает такую сноску новой командой `open_report_citation`. Путь приходит из окна, поэтому ядро пускает только имя, под которым анализ сохраняет отчёт, без ссылок по пути. Сноски на пакеты идут прежним путём через `open_citation`.

#### функция `cite_report` — `crates/livingdocs-core/src/chat.rs`

```rust
fn cite_report(report: &ReportMaterials, text: Option<&str>, reference: &Reference) -> Citation
```

Сноска на материалы получает путь отчёта всегда, а строки — только если текст файла прочитан и держит цитату. Непрочитанный файл (`None`) не останавливает сводку: ответ блокнота уже получен.

```rust
let lines = text
    .and_then(|text| document::markdown_lines(text, &reference.cited_text))
    .map(|(from, to)| CitedLineSpan { from, to });
```

#### функция `report_markdown` — `crates/livingdocs-core/src/report_files.rs`

```rust
pub(crate) fn report_markdown(root: &Path, path: &str) -> Result<String, SyncError>
```

Общая проверка для сносок и для окна: имя разбирается тем же `report_order`, что у `latest_report`, поэтому `..`, `\`, `.json` и чужие имена не проходят. `stays_inside` отсекает ссылку в любой части пути, папку с именем отчёта — ошибка чтения.

```rust
let is_report = path
    .strip_prefix(REPORTS_DIR)
    .and_then(|rest| rest.strip_prefix('/'))
    .and_then(|name| name.strip_suffix(".md"))
    .and_then(report_order)
    .is_some();
```

#### тип `Citation.report` — `crates/livingdocs-core/src/chat.rs`

```
#[serde(default, skip_serializing_if = "Option::is_none")]
pub report: Option<CitedReport>,
```

`default` читает обсуждения, сохранённые до тикета; `skip_serializing_if` оставляет JSON сносок на пакеты прежним. В TypeScript поле поэтому необязательное (`report?:`), а не `| null`.

#### компонент `openCited` — `src/ChatPanel.tsx`

```ts
function openCited(citation: Citation)
```

Сноска на отчёт открывается `openReportCitation`, на пакет — `openCitation`. Обе идут через `openView`, который отбрасывает ответ на устаревшее открытие по счётчику `lastOpen`.

```ts
const { report, package: pkg, cited_text: cited } = citation;
if (report) void openView(report.path, cited, () => openReportCitation(project, report.path, cited));
else if (pkg !== null) openSource(pkg, cited);
```

### Сноска на отчёт: от сводки до просмотра

```mermaid
sequenceDiagram
  participant W as ChatPanel
  participant D as discussion
  participant C as chat
  participant R as report_files
  participant N as Блокнот
  W->>D: summarize_project
  D->>C: ask_project_with(ReportMaterials)
  C->>N: ask(пакеты + материалы)
  N-->>C: ответ, ссылки на материалы
  C->>R: report_markdown(path)
  R-->>C: текст .md
  C-->>D: Citation.report {path, lines}
  D-->>W: сводка, реплика сохранена
  W->>R: open_report_citation(path, cited)
  R-->>W: DocumentView kind=report
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/chat.rs` | +72 −9 | `CitedReport`, `CitedLineSpan`, `ReportMaterials`; `ask_project_with` привязывает сноски на материалы к файлу отчёта |
| `crates/livingdocs-core/src/discussion.rs` | +17 −13 | сводка передаёт источник материалов вместе с путём отчёта |
| `crates/livingdocs-core/src/document.rs` | +64 −12 | `ViewKind`; `locate` по тексту, `line_span`, `markdown_lines`, `markdown_view` |
| `crates/livingdocs-core/src/report_files.rs` | +47 −1 | `open_report_citation` и проверенное чтение `report_markdown` |
| `crates/livingdocs-core/tests/discussion.rs` | +1 −0 | поле `report` в готовой сноске |
| `crates/livingdocs-core/tests/discussion_summary.rs` | +110 −0 | сноска на отчёт со строками, без строк, JSON и чтение заново |
| `crates/livingdocs-core/tests/open_document.rs` | +105 −12 | открытие отчёта, отчёт без цитаты, отказы пути, ссылка на папку отчётов; `ViewKind` в утверждениях |
| `docs/architecture.md` | +5 −5 | `chat`, `report_files`, `document`, команда и `ChatPanel` |
| `docs/issues/058-summary-footnotes-to-report.md` | +34 −7 | «План», решение по фразе после ревью, `Status: done` |
| `docs/user-guide.md` | +1 −1 | сноски сводки на отчёт |
| `src-tauri/src/commands.rs` | +16 −0 | команда `open_report_citation` |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды |
| `src/App.css` | +22 −1 | цвет `--report` для значка, сноски и строки списка |
| `src/ChatPanel.test.tsx` | +90 −0 | три теста сносок на отчёт |
| `src/ChatPanel.tsx` | +51 −12 | вид и подпись сноски на отчёт, открытие через `openView` |
| `src/DocumentModal.tsx` | +7 −3 | название вида из `SOURCE_NAMES`, фраза «Цитата не найдена в отчёте» |
| `src/api.ts` | +18 −2 | `CitedReport`, `Citation.report`, `SourceKind`, `openReportCitation` |
| `src/kinds.ts` | +4 −1 | `SOURCE_NAMES` |

### Решения

#### Строки отчёта — при сводке, в самой сноске
- **Почему:** Обсуждение хранит сноски в JSON: после перезагрузки окна те же строки без повторного поиска.
- **Отвергли:** Искать цитату в отчёте при щелчке, как у пакетов: подпись в списке осталась бы без строк.
- **Риск:** Отчёт, отредактированный после сводки, показывает старые строки; щелчок всё равно ищет цитату заново.

#### Отдельное поле `report`, а не новый вид пакета
- **Почему:** Отчёт — не пакет: у него нет коммита и сборки, и он не должен попадать в строку «Сверка».
- **Отвергли:** `kind: "report"` в `PackageKind`: протёк бы в дерево файлов и сравнение сторон.
- **Риск:** —

#### Отдельная команда с проверкой имени отчёта
- **Почему:** `docs/mismatches/` не входит в каталог пакетов, а путь приходит из окна.
- **Отвергли:** Расширить `open_citation`: смешало бы каталог пакетов и файлы отчётов.
- **Риск:** —

#### Своя фраза «Цитата не найдена в отчёте» (после ревью)
- **Почему:** Общая «Файл изменился после синхронизации» для отчёта неверна: он не приходит из синхронизации.
- **Отвергли:** Общая фраза, как в первом «Плане».
- **Риск:** —

### Ошибки и разборы

#### Финальный прогон снят из-за памяти
- **Симптом:** error: linking with `link.exe` failed: exit code: 0xc0000142
- **Причина:** rust-analyzer держал около 1,9 ГБ, свободно было 2,4 ГБ.
- **Исправление:** Остановить rust-analyzer деревом по PID и запустить прогон заново.
- **Урок:** `cargo clippy` очередь отклоняет (exit 64): его запускать без обёртки, отдельно от `cargo test`.

### Проверка

- cargo fmt --check: без замечаний
- cargo clippy -D warnings: 0 предупреждений
- cargo test --workspace -j 1: 586 / 586
- npx tsc --noEmit: без ошибок
- npm test: 186 / 186
- /review (sonnet): Standards: 0 нарушений, 6 смеллов; Spec: 0 расхождений по поведению

Смеллы ревью №3, 4, 6 (имена `markdown_lines`/`markdown_view`, лишний `kind`, порядок импортов) — отдельным коммитом ♻️ после основного.

### Ход сессии

1. **План.** «План» в тикете: поле `report` у сноски, `ViewKind`, команда `open_report_citation`; baseline 579 зелёный.
2. **Ядро.** RED по `report: None`, затем привязка сносок к файлу отчёта через общий поиск Markdown.
3. **Открытие.** RED на заглушке, затем `open_report_citation` с проверкой имени и ссылок; `ViewKind` вместо `PackageKind`.
4. **Окно.** RED по отсутствию кнопки «Сноска 2: отчёт о несоответствиях», затем вид, подпись, открытие и стили.
5. **Проверки.** Первый полный прогон снят из-за памяти; после остановки rust-analyzer — 586 / 586.
6. **Ревью.** `/review` двух осей: багов нет; фраза окна записана в «План», рефакторинг — отдельным коммитом.

## Дальше

### Открытые вопросы

- **Живая проверка сносок на отчёт.** Тикет 059: совпадают ли цитаты живого блокнота с `.md` отчёта, открываются ли их строки.
- **Рефакторинг по ревью 058.** Отдельный коммит ♻️: `report_view` без параметра `kind`, имя `markdown_lines`, порядок импортов в `ChatPanel.tsx`.

### Закрыто

- **Сноски сводки на материалы** (2026-12-02)

### Ссылки

- Тикет: `docs/issues/058-summary-footnotes-to-report.md`
- Spec: `docs/specs/summary-and-discussion.md`
