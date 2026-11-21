# PDF заказчика в блокноте: страницы, предупреждения, «файл, стр. N»

**Дата:** 2026-11-17 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, запушен b21f8bb · NNN-client-pdf — done

- **Коммиты:** 4 (с 8010f69)
- **Файлы:** 35
- **Строки:** +1192 −104
- **cargo test --workspace:** 273 → 281 (baseline на 8010f69 и после ♻️)
- **npm test:** 99 → 102 (vitest, 4 файла)
- **Тесты ядра composer:** 25 → 29
- **Тесты ядра open_document:** 8 → 10
- **Зависимостей в Cargo.lock:** +31 (pdf-extract и его дерево)

## Итог

- Пакет «Документация заказчика» берёт PDF из `docs/client/`, рядом с которыми нет одноимённого `.md`; текст идёт постранично под маркером `=== файл: <путь>, стр. N ===`. Бриф `2026-11-11-brief.pdf` впервые попадает в блокнот, PDF-копии заявок — нет.
- PDF без текстового слоя, битый PDF и файл больше 20 МБ в пакет не попадают; итог синхронизации называет файл: «…/scan.pdf — нет текстового слоя, файл пропущен». Предупреждение приходит при каждой синхронизации, не только при первой.
- Сноска чата на PDF подписана «2026-11-11-brief.pdf, стр. 2»; модалка открывает текст этой страницы с отмеченной цитатой и заголовком «путь, стр. 2».
- Место в отчёте о несоответствиях на PDF — «docs/client/originals/2026-11-11-brief.pdf, стр. 2» в карточке и в `.md`; старые `.json` отчётов читаются без миграции.
- Текст PDF извлекает `pdf-extract` в чистом Rust; паника разбора ловится и становится предупреждением, для чего release-профиль переведён на `panic = "unwind"`.
- В фикстурах тестов — PDF с кириллицей на двух страницах и PDF без текста, напечатанные Edge из HTML, лежащих рядом.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test composer client_pdf
npm run tauri dev
```

### Проверить по шагам

1. Положить PDF в `docs/client/` или вложенную папку. Если рядом лежит `.md` с тем же именем, PDF считается копией и не читается.
2. Синхронизировать. PDF без текста, битый или больше 20 МБ не уходит в блокнот — итог синхронизации называет файл и причину.
3. Спросить в чате о содержимом брифа. Сноска подписана «имя файла, стр. N»; клик открывает текст страницы с отмеченной цитатой.
4. Запустить «Найти несоответствия». Место пункта на PDF — «путь, стр. N», клик открывает ту же страницу.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Пакет «Документация заказчика» | только `.md`; PDF не читаются | `.md` и PDF без одноимённого `.md`, постранично |
| Итог синхронизации | пакет без изменений не упоминается | строка «предупреждение: <файл> — <причина>, файл пропущен» у любого статуса |
| Пустой `docs/client` | пропущен: нет .md в docs/client | пропущен: нет .md и .pdf в docs/client; одни PDF без текста — причина с их именами |
| Сноска чата на PDF | подписана именем пакета | «2026-11-11-brief.pdf, стр. 2» |
| Модалка документа | PDF не открывается | страница с цитатой и заголовком «путь, стр. N»; по пути из «Файлов проекта» — все страницы под `=== стр. N ===` |
| Место в отчёте | `путь:с-по` | для PDF — «путь, стр. N»; строки считаются внутри страницы и в подписи не показываются |

### Ограничения

- DOCX не читается.
- Порог 20 МБ ограничивает файл на диске, а не распакованные потоки PDF: от PDF-бомбы, OOM и переполнения стека парсера процесс не защищён.
- PDF разбирается заново на каждую сноску и каждое место: кэша страниц внутри `Catalog` нет.
- Двойник ищется только как `.md` в нижнем регистре: `F-001.MD` рядом с `F-001.pdf` двойником не считается — как и в самом пакете `.MD` не берётся.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `pdf.rs` — PDF в ядре не читались → `pages(bytes)` → страницы с текстом; `PdfProblem` {NoText, Unreadable, TooLarge}; `MAX_PDF_BYTES` 20 МБ
- [изменено] `Package.warnings` → `PackageSummary.warnings` — пакет либо готов, либо пропущен → готовый пакет несёт список пропущенных файлов; в JSON только непустой
- [изменено] `DocumentView.page`, `Citation.page: Option<CitedPage>`, `Place.page` — место — только `путь:с-по` → страница у модалки, сноски и места; у `Place` — `skip_serializing_if`, старые отчёты читаются
- [изменено] Release-профиль `panic = "unwind"` — `abort` из шаблона Tauri → паника парсера ловится `catch_unwind`; summary в `Cargo.toml`

**Код**

- [изменено] Компоновщик: `Body::{Text, Pages}`, `client_tree`, `has_markdown_twin`, `read_pdf` — `markdown_tree` брал только `.md` → обход берёт `.md` и PDF без двойника; страница — своя секция под маркером с номером
- [изменено] `Catalog::find` ищет постранично — файл читался целиком → `read` отдаёт `Vec<Piece>`: весь текстовый файл или по странице PDF; `Found.page`
- [изменено] `chat::with_pdf_pages` — сноска не знала страницы → каталог собирается только при сносках на документацию заказчика; сбой поиска не роняет ответ
- [изменено] Окно: `citedSource`, `placeLabel`, `viewTitle`, `attentionNotes` — подписи по пакету и строкам → «файл, стр. N» в сноске, «путь, стр. N» в месте и заголовке модалки; предупреждения в итоге синхронизации
- [новое] Фикстуры `tests/fixtures/pdf/` — — → `cyrillic-two-pages.pdf`, `no-text-layer.pdf` и их HTML-исходники; `pdf_fixture(name)` в `tests/common`
- [рефакторинг] `Page { number, text }`, `Piece { page, text }` — кортежи `(u32, String)` и `(Option<u32>, String)` в трёх модулях → именованные структуры; поведение без изменений

### Как это работает

Чтение PDF живёт в одном месте — `composer::read_pdf`: проверка пути на ссылки, порог размера по `fs::metadata` до чтения байтов, разбор через `pdf::pages` и `redact` каждой страницы. Компоновщик получает `Body::Pages`, и `sections` раскладывает их в секции под маркером `=== файл: <путь>, стр. N ===` — тем же механизмом деления на части, что и у текстовых файлов. Пустые страницы выпадают, но номера остальных сохраняются.

Каталог файлов (`document::Catalog`) читает тот же `read_pdf`, поэтому поиск цитаты идёт по тексту страницы — ровно по тому тексту, который ушёл в блокнот. `Found.page` расходится дальше тремя путями: в `DocumentView.page` для модалки, в `Place.page` для отчёта и в `Citation.page` для сноски чата. Чат при этом собирает каталог лениво: только когда среди сносок есть документация заказчика, единственный пакет с PDF.

Предупреждения о пропущенных PDF кладутся в первую часть пакета и переносятся `Reconciler::apply` в `PackageSummary` при любом статусе, включая `unchanged`. Так заказчик видит пропуск при каждой синхронизации, а не только в той, где пакет изменился. Если в `docs/client` остались одни PDF без текста, пакет пропускается, и причина — склеенные предупреждения.

Разбор недоверенных байт из чужого репозитория защищён двумя слоями: `catch_unwind` вокруг парсера и порог 20 МБ до чтения. `catch_unwind` работает только при `panic = "unwind"`, поэтому release-профиль переключён с `abort`. OOM и переполнение стека ничем не ловятся — это ограничение записано в тикет.

#### функция `pages` — `crates/livingdocs-core/src/pdf.rs`

```rust
pub(crate) fn pages(bytes: &[u8]) -> Result<Vec<Page>, PdfProblem>
```

Единственная точка контакта с `pdf-extract`. Два `map_err` подряд: первый — паника парсера под `catch_unwind`, второй — его обычная ошибка; обе становятся `Unreadable`. `AssertUnwindSafe` нужен, потому что замыкание держит `&[u8]`, а компилятор не может доказать безопасность разматывания.

Нумерация идёт с единицы по всем страницам, а фильтр пустых — после: страница 2 остаётся «стр. 2», даже если страница 1 была пустой.

```rust
let extracted = catch_unwind(AssertUnwindSafe(|| {
    pdf_extract::extract_text_from_mem_by_pages(bytes)
}))
.map_err(|_| PdfProblem::Unreadable)?
.map_err(|_| PdfProblem::Unreadable)?;
let pages: Vec<Page> = (1..)
    .zip(extracted)
    .map(|(number, text)| Page {
        number,
        text: text.trim().to_string(),
    })
    .filter(|page| !page.text.is_empty())
    .collect();
if pages.is_empty() {
    return Err(PdfProblem::NoText);
}
```

#### функция `client_tree` — `crates/livingdocs-core/src/composer.rs`

```rust
fn client_tree(root: &Path, dir: &str) -> Vec<String>
```

Заменил `markdown_tree`. Правило двойника проверяется среди имён одной папки: `F-001.pdf` берётся, только если в той же папке нет `F-001.md`. `is_pdf` нечувствителен к регистру расширения, а срез stem в `has_markdown_twin` безопасен: `.pdf` и `.PDF` — четыре ASCII-байта.

Ссылки не входят, как и раньше: `entry_names` проверяет `stays_inside`, поэтому обход не может уйти за корень репозитория.

```rust
let names = entry_names(root, dir, fs::FileType::is_file);
let mut files: Vec<String> = names
    .iter()
    .filter(|name| !name.starts_with('.'))
    .filter(|name| {
        name.ends_with(MARKDOWN_EXTENSION) || (is_pdf(name) && !has_markdown_twin(&names, name))
    })
    .map(|name| format!("{dir}/{name}"))
    .collect();
```

#### функция `client` — `crates/livingdocs-core/src/composer.rs`

```rust
fn client(ctx: &BuildContext) -> Vec<PackageOutcome>
```

Текстовый файл, который не читается, по-прежнему валит весь пакет (`Failed`) — как у остальных пакетов. PDF, который не читается, пакет не валит: он уходит в `warnings`. Разница намеренная: `.md` заказчик пишет сам и ошибка в нём — его сигнал, а PDF часто приходит снаружи, и один скан не должен лишать блокнот всех заявок.

Предупреждения вешаются на первую часть пакета — у разделённого на части пакета они не дублируются.

```rust
match read_pdf(ctx.repo, &path) {
    Ok(pages) => documents.push(Document {
        path,
        body: Body::Pages(pages),
    }),
    Err(problem) => warnings.push(format!("{path} — {problem}, файл пропущен")),
}
// …
if documents.is_empty() {
    let reason = if warnings.is_empty() {
        "нет .md и .pdf в docs/client".to_string()
    } else {
        warnings.join("; ")
    };
    return vec![skipped(CLIENT_PACKAGE_NAME, &reason)];
}
```

#### функция `Catalog::find` — `crates/livingdocs-core/src/document.rs`

```rust
pub(crate) fn find(&self, package: &str, cited_text: &str) -> Result<Option<Found>, SyncError>
```

Внутренний цикл по `Piece` — у текстового файла он один (`page: None`), у PDF — по странице. `Found.file_text` для PDF — текст одной страницы, поэтому `Found::lines()` даёт строки внутри страницы, а не по файлу; в подписи места они не показываются.

Нечёткий поиск `locate` не менялся: он сравнивает только буквы и цифры, поэтому перенос строки внутри фразы на странице 2 фикстуры не мешает найти цитату «Отчёт о несоответствиях пишется на русском».

```rust
for file in self.files_of(package) {
    for piece in self.read(file)? {
        if let Some((start, end)) = locate(&piece.text, cited_text) {
            return Ok(Some(Found {
                path: file.path.clone(),
                page: piece.page,
                file_text: piece.text,
                start,
                end,
            }));
        }
    }
}
```

#### функция `with_pdf_pages` — `crates/livingdocs-core/src/chat.rs`

```rust
fn with_pdf_pages(root: &Path, mut citations: Vec<Citation>) -> Vec<Citation>
```

Каталог — это полный `compose` проекта, дорогой вызов; раньше чат его не делал. Поэтому он собирается только при сносках вида `Client`, а любой сбой (`Catalog::load`, `find`) оставляет сноску без страницы, но ответ — с сносками. Цитата из `.md` заказчика тоже проходит через `find`, но `found.page` у неё `None`, и `?` внутри `and_then` даёт `None`.

```rust
let of_client = |citation: &Citation| citation.kind == Some(PackageKind::Client);
if !citations.iter().any(of_client) {
    return citations;
}
let Ok(catalog) = Catalog::load(root) else {
    return citations;
};
for citation in citations.iter_mut().filter(|citation| of_client(citation)) {
    let Some(package) = citation.package.as_deref() else {
        continue;
    };
    let found = catalog.find(package, &citation.cited_text).ok().flatten();
    citation.page = found.and_then(|found| {
        Some(CitedPage {
            page: found.page?,
            path: found.path,
        })
    });
}
```

#### функция `attentionNotes` — `src/SyncPanel.tsx`

```ts
function attentionNotes(report: PackageSummary): string[]
```

Список «на что обратить внимание» раньше фильтровался по статусам `removed | skipped | failed`. Теперь критерий — непустой список заметок: причина статуса плюс предупреждение на каждый пропущенный файл. Пакет `unchanged` с предупреждением попадает в список, пакет `unchanged` без — нет.

```ts
function attentionNotes(report: PackageSummary): string[] {
  const reason = NEEDS_ATTENTION.has(report.status) ? [statusText(report)] : [];
  return [...reason, ...(report.warnings ?? []).map((warning) => `предупреждение: ${warning}`)];
}
```

### Путь PDF от файла до подписи

```mermaid
flowchart LR
  fs[docs/client/**/*.pdf]:::touched --> rp[composer::read_pdf]:::touched
  rp --> pdf[pdf::pages]:::touched
  pdf --> body[Body::Pages]:::touched
  body --> sec[sections: маркер со стр. N]:::touched
  sec --> nb[(Блокнот)]
  rp --> cat[document::Catalog::find]:::touched
  cat --> dv[DocumentView.page]:::touched
  cat --> pl[analysis::Place.page]:::touched
  cat --> ci[chat::Citation.page]:::touched
  dv --> modal[DocumentModal]:::touched
  pl --> card[ReportCard · report_files .md]:::touched
  ci --> fn[Footnote · citedSource]:::touched
  classDef touched stroke-width:2px
```
Один `read_pdf` для пакета и для поиска цитат: блокнот и каталог видят одинаковый текст страниц.

### Предупреждение о пропущенном PDF

```mermaid
sequenceDiagram
  participant C as composer::client
  participant R as Reconciler::apply
  participant S as SyncSummary
  participant W as SyncPanel
  C->>C: read_pdf(scan.pdf) → Err(NoText)
  C->>R: Ready(Package { warnings: ["…scan.pdf — нет текстового слоя…"] })
  R->>R: upload → Unchanged
  R->>S: PackageSummary { status: Unchanged, warnings }
  S->>W: JSON с полем warnings
  W->>W: attentionNotes → строка в списке
```
Статус пакета и предупреждение независимы: предупреждение приходит и при `unchanged`.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +290 −1 | дерево `pdf-extract`: lopdf 0.42, ttf-parser, cff-parser, postscript, aes и др. |
| `Cargo.toml` | +3 −1 | `pdf-extract = "0.12.1"` в workspace; release-профиль `panic = "unwind"` с summary |
| `crates/livingdocs-core/Cargo.toml` | +1 −0 | `pdf-extract.workspace = true` |
| `crates/livingdocs-core/src/analysis.rs` | +7 −4 | `Place.page`; ключ дедупликации мест со страницей |
| `crates/livingdocs-core/src/chat.rs` | +44 −6 | `CitedPage`, `Citation.page`, `with_pdf_pages` |
| `crates/livingdocs-core/src/composer.rs` | +146 −37 | `client_tree`, `has_markdown_twin`, `is_pdf`, `read_pdf`, `read_text`; `Body::{Text, Pages}`; `sections` → `fitted`; предупреждения в `client()` |
| `crates/livingdocs-core/src/document.rs` | +52 −15 | `Piece`, `Found.page`, `DocumentView.page`; `read` постранично; `unmarked` рендерит PDF под `=== стр. N ===` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | `mod pdf` (приватный) |
| `crates/livingdocs-core/src/package.rs` | +2 −0 | `Package.warnings` |
| `crates/livingdocs-core/src/pdf.rs` (новый) | +54 −0 | `Page`, `PdfProblem`, `MAX_PDF_BYTES`, `pages()` под `catch_unwind` |
| `crates/livingdocs-core/src/reconcile.rs` | +6 −1 | `apply` переносит `warnings` готового пакета в сводку |
| `crates/livingdocs-core/src/report_files.rs` | +11 −9 | `place_label`: «путь, стр. N» для PDF в `.md` |
| `crates/livingdocs-core/src/sync.rs` | +4 −0 | `PackageSummary.warnings` с `skip_serializing_if` |
| `crates/livingdocs-core/tests/analysis.rs` | +61 −1 | `Place.page = 2`, «путь, стр. 2» в `.md`, `page` в JSON только у PDF |
| `crates/livingdocs-core/tests/chat.rs` | +58 −2 | сноска на PDF несёт `{path, page: 2}`, на `.md` — `None` |
| `crates/livingdocs-core/tests/common/mod.rs` | +8 −0 | `pdf_fixture(name)` |
| `crates/livingdocs-core/tests/composer.rs` | +110 −2 | PDF без двойника постранично, двойник и DOCX не берутся; без текста, битый и 20 МБ+1 — предупреждения; одни PDF без текста — пакет пропущен с именем; `warnings: vec![]` в литералах |
| `crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.html` (новый) | +4 −0 | исходник для печати Edge |
| `crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.pdf` (новый) | +0 −0 | две страницы кириллицы, перенос строки внутри фразы на стр. 2 |
| `crates/livingdocs-core/tests/fixtures/pdf/no-text-layer.html` (новый) | +3 −0 | исходник для печати Edge |
| `crates/livingdocs-core/tests/fixtures/pdf/no-text-layer.pdf` (новый) | +0 −0 | один прямоугольник, текста нет |
| `crates/livingdocs-core/tests/open_document.rs` | +60 −1 | цитата PDF открывает стр. 2 с пометкой; PDF по пути — постранично |
| `crates/livingdocs-core/tests/reconcile.rs` | +1 −0 | `warnings: vec![]` в литерале `Package` |
| `crates/livingdocs-core/tests/sync.rs` | +45 −1 | предупреждение в сводке на каждой синхронизации и в JSON |
| `docs/architecture.md` | +4 −3 | строки `pdf`, `composer`, `chat`, `document` в таблице модулей |
| `docs/how-it-works.md` | +4 −2 | абзац о чтении PDF: маркер, предупреждения, подписи, 20 МБ |
| `docs/issues/NNN-client-pdf.md` | +49 −7 | «План» с 16 шагами, `done`, критерии, «Итог» с открытым вопросом |
| `src-tauri/src/commands.rs` | +2 −1 | JSON-форма сноски с `page: null` |
| `src/ChatPanel.test.tsx` | +99 −2 | сноска «brief.pdf, стр. 2» и модалка «путь, стр. 2» с `<mark>`; место отчёта на PDF; `page: null` в фикстурах |
| `src/ChatPanel.tsx` | +11 −2 | `citedSource` для подписи и title сноски; `placeLabel` со страницей |
| `src/DocumentModal.tsx` | +6 −1 | `viewTitle`: «путь, стр. N» |
| `src/ProjectFiles.test.tsx` | +1 −1 | `page: null` в моке `DocumentView` |
| `src/SyncPanel.test.tsx` | +23 −0 | предупреждение у пакета `unchanged` |
| `src/SyncPanel.tsx` | +8 −2 | `attentionNotes`: предупреждения в списке итога |
| `src/api.ts` | +14 −2 | `CitedPage`, `Citation.page`, `DocumentView.page`, `Place.page?`, `PackageSummary.warnings?` |

### Решения

#### `pdf-extract` вместо `lopdf` или `pdf_oxide`
- **Почему:** Проверено пробой на брифе до написания кода: `pdf-extract` 0.12.1 читает кириллицу SegoeUI (`CIDFontType2` и 17 `Type3` с `ToUnicode`) чистым текстом, `lopdf::extract_text` сам по себе даёт коды глифов. Чистый Rust, без внешних программ — как требует тикет.
- **Отвергли:** `lopdf` напрямую — мусор на брифе; `pdf_oxide` — не пробовался, нет истории на crates.io.
- **Риск (закрыт):** +31 транзитивная зависимость; `pdf-extract` местами паникует вместо ошибки.

#### Release-профиль `panic = "unwind"`
- **Почему:** С `abort` из шаблона Tauri `catch_unwind` не работает: битый PDF заказчика ронял бы окно и фоновую синхронизацию из хука. Решение согласовано до кода.
- **Отвергли:** Оставить `abort` и ловить панику только в dev — в проде поведение другое, чем в тестах.
- **Риск:** Все паники приложения теперь разматывают стек; бинарник чуть больше.

#### Порог 20 МБ на входной файл, без изоляции разбора
- **Почему:** Находка ревью: `catch_unwind` не ловит OOM и переполнение стека. Порог по `fs::metadata` до чтения — дешёвая защита от очевидного; бриф — 150 КБ.
- **Отвергли:** Разбор в отдельном процессе с лимитами памяти и времени или свой декодер потоков с капом на распакованный объём — за рамками тикета.
- **Риск:** Сжатые потоки могут раздуться много больше 20 МБ; PDF-бомба всё ещё роняет процесс.

#### Подписи: сноска — имя файла, место — путь
- **Почему:** Сноска чата повторяет сценарий демо из тикета («2026-11-11-brief.pdf, стр. N»); место в отчёте стоит рядом с `путь:с-по` и держит тот же стиль, чтобы `.md` отчёта читался однородно.
- **Отвергли:** Везде имя файла (в отчёте не в стиле `путь:с-по`) или везде путь (длинная сноска, не как на демо).
- **Риск:** —

#### Страница у сноски ищется лениво
- **Почему:** Каталог — полный `compose` проекта; чат раньше его не собирал. Собирать на каждый ответ дорого, а страница нужна только у документации заказчика — единственного пакета с PDF.
- **Отвергли:** Хранить страницу в манифесте — манифест не знает цитат; собирать каталог всегда — цена на каждом вопросе.
- **Риск:** Каждая сноска на PDF разбирает его заново; при многих сносках на один бриф разбор повторяется.

#### `Place.page` только для PDF в JSON, `Citation.page` — всегда
- **Почему:** Отчёты лежат на диске: `skip_serializing_if` плюс `serde(default)` читают отчёты, записанные до тикета, без миграции. Ответ чата живёт только в окне — там `null` честнее, чем отсутствие поля.
- **Отвергли:** Единая форма для обоих — либо миграция старых отчётов, либо `undefined` в типе сноски без причины.
- **Риск:** —

### Ошибки и разборы

#### Bash съел обратные слэши в python-скрипте правок
- **Симптом:** AssertionError: fn sections(document: &Document, …) — assert s.count(old)==1
- **Причина:** Heredoc через Bash-тул превратил `\n` в тексте для поиска в настоящие переводы строк; шаблон не совпал. Файл не записан — сработал assert.
- **Исправление:** Те же правки через Edit, по одной.
- **Урок:** Текст с `\` — только Edit/Write, как и сказано в CLAUDE.md; скрипт массовой замены оправдан лишь для шаблонов без спецсимволов.

#### Дубль свойства `page` в тесте прошёл vitest
- **Симптом:** src/ChatPanel.test.tsx(379,9): error TS1117: An object literal cannot have multiple properties with the same name.
- **Причина:** Скрипт, добавлявший `page: null` в моки `open_citation`, тронул и новый тест, где уже стояло `page: 2`. Vitest транспилирует esbuild без проверки типов, 102 теста прошли.
- **Исправление:** Убрать лишнюю строку.
- **Урок:** `tsc --noEmit` в ticket-гейте — единственная проверка типов тестовых файлов; гонять после каждой массовой правки тестов.

#### clippy `result_large_err` на `read_text`
- **Симптом:** error: the `Err`-variant returned from this function is very large … Result<Document, PackageOutcome>
- **Причина:** Функция возвращала целый `PackageOutcome` (≥168 байт) ради строки с причиной.
- **Исправление:** `read_text` возвращает `Result<Document, String>`; `failed(name, reason)` собирают вызывающие.

### Проверка

- cargo test --workspace (baseline 8010f69): 273 passed
- cargo test --workspace (25de7e9): 281 passed
- cargo test composer/open_document/chat/analysis (после ♻️ cf2ae09): 73 / 73
- npm test: 102 / 102
- cargo fmt --check: чисто
- cargo clippy -D warnings: чисто
- tsc --noEmit: чисто
- /review 8010f69 Standards + Spec (sonnet): 0 жёстких нарушений; 2 Important исправлены (лимит 20 МБ, summary к unwind), 1 Minor закрыт тестом DOCX
- Компоновка LivingDocs (проба): бриф в пакете как `…brief.pdf, стр. 1`; PDF-двойники заявок и `project.pdf` не взяты; `open_citation` открывает стр. 1 с пометкой
- Настоящий блокнот: не проверялось — тикет `NNN-mismatch-analysis-live-check`

Тест согласия в SyncPanel упал один раз параллельно с `cargo test --workspace`; перепрогон в тишине — зелёный.

### Коммиты

- `9999395` ⬆️ [#client-pdf] Add pdf-extract for reading client PDFs
- `25de7e9` ✨ [#client-pdf] Read client PDFs page by page into the notebook
- `cf2ae09` ♻️ [#client-pdf] Name a PDF page as a struct instead of a tuple
- `b21f8bb` 📝 [#client-pdf] Mark the client PDF ticket done

### Ход сессии

1. **Выбор библиотеки.** Проба на брифе: `pdf-extract` читает кириллицу чисто, `lopdf` — коды глифов. Фикстуры напечатаны headless Edge из HTML.
2. **План.** «План» в тикете на 16 шагов; согласованы `panic = "unwind"`, подписи (сноска — имя файла, место — путь) и seams. Baseline 273 зелёный.
3. **⬆️.** Зависимость и профиль паники отдельным коммитом `9999395`.
4. **TDD ядро.** Компоновщик → сводка синхронизации → `open_citation`/`open_file` → чат → анализ: каждый шаг RED по значению (поле-заглушка добавлено до теста), затем GREEN.
5. **TDD окно.** Три теста RED по тексту подписей и предупреждения; GREEN через `citedSource`, `placeLabel`, `viewTitle`, `attentionNotes`.
6. **Ревью.** `/review 8010f69` на sonnet: лимит 20 МБ до чтения, summary к `unwind`, тест DOCX; `Page` структурой — отложен в ♻️.
7. **Коммиты.** `25de7e9` ✨, `cf2ae09` ♻️, `b21f8bb` 📝; запушено в `origin/feat/mismatch-analysis`.

## Дальше

### Открытые вопросы

- **Распакованный объём PDF.** Порог 20 МБ ограничивает файл, а не потоки после распаковки; OOM и переполнение стека парсера роняют процесс. Решение — разбор в отдельном процессе с лимитами памяти и времени или кап на распакованные байты.
- **Кэш страниц PDF в `Catalog`.** Каждая сноска и каждое место разбирают PDF заново; при многих сносках на бриф разбор повторяется. Замеров нет.
- **Следующий тикет.** `NNN-mismatch-analysis-live-check.md` — оба блокера `done`; нужен вход в Gemini Notebook и разрешение на отправку, тратит квоту.
- **Статус CI.** Прогон GitHub Actions на `b21f8bb` не проверен.
- **Пересобрать `livingdocs.exe`.** Stop-хук работает сборкой без PDF и предупреждений; после слияния ветки в `main` — пересборка.

### Закрыто

- **Следующий тикет** (2026-11-16)

### Ссылки

- Тикет: `docs/issues/NNN-client-pdf.md`
- Spec: `docs/specs/mismatch-analysis.md`
- Чтение PDF: `docs/how-it-works.md`
- Фикстуры: `crates/livingdocs-core/tests/fixtures/pdf/`
