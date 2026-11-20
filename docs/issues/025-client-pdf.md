# 025: PDF документации заказчика

Status: done
Spec: ../specs/mismatch-analysis.md
Blocked by: 024-mismatch-report-tracer.md
Touches: core/composer, core/pdf, core/document, core/analysis, ui/DocumentModal
Type: AFK
Triage: ready-for-agent

**Откуда:** NFR-004 — документы заказчика бывают Markdown и PDF с текстовым слоем. Оригинал брифа в `docs/client/originals/` есть только в PDF, а это исходная точка, с которой сверяются заявки. Точные строки для PDF — файл и страница.

**Что сделать:**
- Пакет «Документация заказчика» включает PDF из `docs/client/`, рядом с которыми в той же папке нет `.md` с тем же именем. PDF-копии заявок и общих требований, у которых есть `.md`, не берутся.
- Текст извлекается в Rust библиотекой без внешних программ. Библиотеку выбирают по брифу: в нём кириллица. Зависимость добавляется отдельным коммитом.
- Текст размечается по страницам: разделитель перед каждой страницей несёт её номер.
- PDF, в котором нет текста ни на одной странице, пропускается, а итог синхронизации предупреждает с именем файла.
- Сноска чата и место в отчёте о несоответствиях на PDF дают «файл, стр. N». Модалка открывает текст этой страницы с отмеченной цитатой.
- DOCX не читается.

**На демо:**
1. Синхронизируем LivingDocs: бриф лежит в «Документации заказчика».
2. Спрашиваем в чате: «Что сказано в брифе в пункте 2.1?».
3. Сноска подписана «2026-11-11-brief.pdf, стр. N» и открывает текст страницы с пометкой.

## Критерии приёмки

- [x] PDF без одноимённого `.md` попадает в пакет с разметкой страниц; PDF с одноимённым `.md` — нет.
- [x] Кириллица брифа извлекается читаемым текстом.
- [x] PDF без текстового слоя пропущен, итог синхронизации предупреждает с именем файла.
- [x] Сноска чата на PDF подписана «файл, стр. N»; модалка открывает текст страницы с пометкой. На живом блокноте — в `027-mismatch-analysis-live-check.md`.
- [x] Место в отчёте о несоответствиях на PDF — «файл, стр. N».
- [x] В фикстурах тестов есть PDF с кириллицей на двух страницах и PDF без текстового слоя.

## План

- **Base:** `feat/mismatch-analysis` @ `8010f69`
- **Библиотека:** `pdf-extract` 0.12.1 (чистый Rust, поверх `lopdf`). Проверено на брифе: кириллица SegoeUI (`CIDFontType2` + 17 `Type3` с `ToUnicode`) читается чисто, `lopdf::extract_text` сам по себе даёт мусор. Зависимость — отдельным коммитом ⬆️.
- **Фикстуры:** `crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.pdf` (две страницы кириллицы, перенос строки внутри фразы на стр. 2) и `no-text-layer.pdf` (только прямоугольник) — напечатаны Edge headless из HTML; HTML-исходники лежат рядом.
- **Seams:** `compose` (пакет «Документация заказчика»), `sync_project` (итог синхронизации), `open_citation` / `open_file`, `ask_project`, `analyze_project`; в окне — `ChatPanel` и `SyncPanel` через `mockIPC`.
- **Форма данных:**
  - Страница PDF в пакете — `=== файл: <путь>, стр. N ===` перед каждой страницей; текст страницы обрезается от пустых строк по краям.
  - `Package.warnings` → `PackageSummary.warnings` (в JSON только непустые): «`<путь>` — нет текстового слоя, файл пропущен». PDF, который не разбирается, тоже пропускается с предупреждением «не читается как PDF», а не роняет весь пакет.
  - `DocumentView.page: Option<u32>` — номер страницы, когда показана одна страница PDF; `open_file` на PDF показывает все страницы с разделителями `=== стр. N ===`.
  - `Citation.page: Option<{path, page}>` — только для сносок на PDF документации заказчика; ищется тем же нечётким поиском, сбой поиска чат не роняет.
  - `Place.page: Option<u32>` (в JSON только для PDF, старые отчёты читаются); строки места — внутри страницы.
- **Подписи:** сноска чата — «`<имя файла>`, стр. N» (как на демо); место в карточке отчёта и в `.md` отчёта — «`<путь>`, стр. N» (как `путь:с-по`); заголовок модалки — «`<путь>`, стр. N».

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Зависимость `pdf-extract` в workspace и core, коммит ⬆️; release-профиль `panic = "unwind"`, чтобы `catch_unwind` ловил панику разбора и в сборке | `Cargo.toml`, `crates/livingdocs-core/Cargo.toml`, `Cargo.lock` | `cargo check --workspace --tests` → PASS |
| 2 | Фикстуры PDF и их HTML-исходники | `crates/livingdocs-core/tests/fixtures/pdf/*` | извлечение пробой: 2 страницы кириллицы / 0 символов |
| 3 | Тесты компоновщика: PDF без двойника размечен по страницам с читаемой кириллицей; PDF без текста и битый PDF пропущены с предупреждением; папка только с PDF без текста — пакет пропущен с его именем | `tests/composer.rs` | `cargo test -p livingdocs-core --test composer` → FAIL: в `document_files` нет `.pdf` / нет поля `warnings` (после заглушки поля — FAIL по значению) |
| 4 | `pdf.rs` (страницы, пустой слой, разбор под `catch_unwind`), `Body::{Text, Pages}` в компоновщике, `Package.warnings`; литералы `Package` в тестах получают `warnings: vec![]` | `src/pdf.rs`, `src/composer.rs`, `src/package.rs`, `src/lib.rs`, `tests/composer.rs`, `tests/reconcile.rs` | `--test composer` → PASS |
| 5 | Тест: итог синхронизации предупреждает о PDF без текста с именем файла | `tests/sync.rs` | `--test sync <имя>` → FAIL: `warnings` пуст |
| 6 | `PackageSummary.warnings`, перенос из `Reconciler::apply` | `src/sync.rs`, `src/reconcile.rs` | `--test sync` → PASS |
| 7 | Тесты: цитата PDF открывает страницу 2 с `marked`; PDF без двойника открывается по пути со страницами; PDF с двойником по-прежнему не открывается | `tests/open_document.rs` | `--test open_document` → FAIL: `NotInNotebook` |
| 8 | `Catalog` читает `Body`, `Found.page`, `DocumentView.page` | `src/document.rs` | `--test open_document` → PASS |
| 9 | Тесты: сноска чата на PDF несёт `{path, page: 2}`, на `.md` — `None` | `tests/chat.rs` | `--test chat` → FAIL: поля нет / `None` |
| 10 | `Citation.page` через `Catalog` (лениво, только при сносках на документацию заказчика) | `src/chat.rs` | `--test chat` → PASS |
| 11 | Тест: сноска пункта на PDF даёт `Place.page = 2`, `.md` отчёта — «`путь`, стр. 2» | `tests/analysis.rs` | `--test analysis` → FAIL |
| 12 | `Place.page`, ключ дедупликации со страницей, рендер `.md` | `src/analysis.rs`, `src/report_files.rs` | `--test analysis` → PASS |
| 13 | Tauri: JSON-форма сноски с `page`, карточки отчёта без `page` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib` → PASS |
| 14 | Тесты окна: подпись сноски «brief.pdf, стр. 2» и модалка «путь, стр. 2» с `<mark>`; место отчёта «путь, стр. 2»; предупреждение в итоге синхронизации | `src/ChatPanel.test.tsx`, `src/SyncPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx src/SyncPanel.test.tsx` → FAIL по тексту |
| 15 | Типы IPC, подписи, заголовок модалки, предупреждения | `src/api.ts`, `src/ChatPanel.tsx`, `src/DocumentModal.tsx`, `src/SyncPanel.tsx` | те же vitest → PASS, `npx tsc --noEmit` → 0 |
| 16 | Доки: PDF в составе пакета, предупреждение | `docs/how-it-works.md`, `docs/architecture.md`, doc-коммент `composer.rs` | — |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` (очередь) → 0 failures; `npm test` → 0 failures; ручная проверка: `project_files`/синхронизация фейком на LivingDocs — бриф в «Документации заказчика», PDF-двойники заявок нет.

## Итог

- Коммиты: `9999395` ⬆️ зависимость и `panic = "unwind"`, `25de7e9` ✨ реализация, `cf2ae09` ♻️ `Page` структурой.
- Проверка: `cargo test --workspace` 281/0, `npm test` 102/102, `tsc`, fmt и clippy `-D warnings` чисты; на самом LivingDocs бриф лежит в «Документации заказчика» как `…brief.pdf, стр. 1`, PDF-двойники заявок не берутся.
- Ревью `/review 8010f69` (Standards + Spec): лимит 20 МБ на PDF до чтения, summary к `panic = "unwind"` в `Cargo.toml`, тест на DOCX.
- **Открыто:** порог 20 МБ ограничивает входной файл, а не распакованные потоки; от PDF-бомбы, OOM и переполнения стека парсера процесс не защищён. Полное решение — разбор в отдельном процессе с лимитами памяти и времени — отдельной задачей.
