# Кэш отказов PDF и однократное чтение PDF в окне

**Дата:** 2026-11-17 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, запушен f22e6ff · NNN-pdf-reader-followups — done — 8826aa6

- **Коммиты:** 4 (с a8a7e1c)
- **Файлы:** 13
- **Строки:** +554 −68
- **Тесты:** 298 → 305 (cargo test --workspace)
- **Находки ревью:** 10 → 2 исправлены (/code-review medium)
- **Release-сборка:** 746 с (проверка WER)

## Итог

- PDF, отклонённый по своей вине, запоминается в `pdf-refusals.json` и не запускает дочерний процесс, пока не изменится содержимое, версия приложения или лимиты читателя.
- PDF, не дочитанный из-за общего бюджета сборки, получает «не прочитан: время на чтение PDF вышло» и читается на следующей синхронизации.
- Окно открывает цитату и PDF без повторного чтения: каталог хранит страницы, прочитанные при сборке.
- Release-сборка: нехватка памяти и переполнение стека в ребёнке не оставляют отчётов WER и событий в журнале.
- Тикет `NNN-pdf-reader-followups` прошёл триаж: песочница и лимит памяти вне Windows записаны как «не делаем».

## Гайд

### Запуск

```bash
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs --test pdf_child
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test pdf_reading_budget --test catalog_pdf_reads
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Синхронизация, PDF-бомба | ребёнок до 512 МБ или 30 с на каждой синхронизации | один раз; дальше пропуск с той же причиной без ребёнка |
| Предупреждение о PDF, оборванном бюджетом | «читается слишком долго» | «не прочитан: время на чтение PDF вышло» |
| Открытие цитаты из PDF | PDF читается при загрузке каталога и ещё раз на каждую цитату | только при загрузке каталога |

### Ограничения

- Удачные чтения не кэшируются: каждое действие окна собирает пакеты и читает PDF заново.
- `Exhausted` из-за нехватки памяти всей машины запоминается как вина файла.
- Хук `Stop` получит кэш после пересборки `livingdocs.exe`.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `pdf_refusals` — отказы не запоминались → словарь «ключ → `PdfProblem`» в данных приложения, атомарная запись
- [изменено] `ChildReader::with_refusals` — читатель без состояния → проверяет кэш до запуска ребёнка и пополняет после отказа по вине файла
- [изменено] `PdfProblem::OutOfTime` — только PDF, до которого не дошла очередь → также PDF, чей таймаут урезан остатком бюджета

**Код**

- [новое] `compose_with_pdf_pages` — — → сборка пакетов плюс страницы прочитанных PDF по пути
- [изменено] `Catalog` — `read()` перечитывал PDF через `read_pdf` → берёт страницы из сборки
- [изменено] `read_pdfs_in_child(data_dir)` — без параметров → папка данных — параметр; тест передаёт временную
- [новое] Тесты на ребёнке-счётчике — — → `.bat` дописывает строку в `runs.txt` на каждый запуск

### Как это работает

Отказы запоминаются внутри `ChildReader`, а не в `BuildContext`: точки сборки контекста в коде и тестах не менялись, тесты без кэша работают как прежде. Окно и `sync` подключают кэш в `read_pdfs_in_child` из `dirs::data_dir()/<identifier>`.

`PdfProblem` делится на вину файла (`NoText`, `Inflates`, `TooManyPages`, `Looped`, `Exhausted`, `TimedOut`) и вину обстановки (`Unreadable`, `TooLarge`, `OutOfTime`). Чтобы `TimedOut` всегда значил полный таймаут, таймаут, урезанный бюджетом, возвращается как `OutOfTime`.

Ключ кэша — SHA-256 от подписи читателя (версия крейта, лимит памяти, таймаут) и содержимого. Хэш считается потоково, без копии PDF. Файл больше 1 МБ или испорченный читается как пустой.

Каталог окна вызывает `compose_with_pdf_pages`: `client()` кладёт копии прочитанных страниц в словарь. Обычная синхронизация идёт через `compose` без словаря и ничего не копирует.

#### функция `ChildReader::read_within` — `crates/livingdocs-core/src/pdf_child.rs`

```rust
pub(crate) fn read_within(&self, bytes: &[u8], left: Duration) -> Result<Vec<Page>, PdfProblem>
```

Без кэша — прямое чтение в ребёнке. С кэшем ключ считается до запуска; известный отказ возвращается без ребёнка. После чтения запоминается только отказ, для которого `is_the_files_fault()` истинно.

```rust
let Some(refusals) = &self.refusals else {
    return self.read_in_child(bytes, left);
};
let key = key_of(&self.signature(), bytes);
if let Some(problem) = refusals.known(&key) {
    return Err(problem);
}
let read = self.read_in_child(bytes, left);
if let Err(problem) = read
    && problem.is_the_files_fault()
{
    refusals.remember(&key, problem);
}
read
```

#### функция `ChildReader::signature` — `crates/livingdocs-core/src/pdf_child.rs`

```rust
fn signature(&self) -> String
```

Добавлена по ревью: отказ, полученный старой версией или при более строгих лимитах, не мешает перечитать файл. Регрессионный тест `refusal_by_a_reader_with_other_limits_is_tried_again` без неё падал с `left: 1, right: 2`.

```rust
format!(
    "{}:{}:{}",
    env!("CARGO_PKG_VERSION"),
    self.memory_limit_bytes,
    self.timeout.as_millis()
)
```

#### функция `PdfProblem::is_the_files_fault` — `crates/livingdocs-core/src/pdf.rs`

```rust
pub(crate) fn is_the_files_fault(self) -> bool
```

`Unreadable` не кэшируется: его же возвращает ребёнок, который не запустился, а битый файл и так отклоняется быстро.

```rust
match self {
    Self::NoText
    | Self::Inflates
    | Self::TooManyPages
    | Self::Looped
    | Self::Exhausted
    | Self::TimedOut => true,
    Self::Unreadable | Self::TooLarge | Self::OutOfTime => false,
}
```

#### модуль `Refusals` — `crates/livingdocs-core/src/pdf_refusals.rs`

```
pub(crate) struct Refusals { file: PathBuf }
```

`known` и `remember` каждый раз читают файл, ограничивая чтение 1 МБ. Запись через `write_json_atomically`; ошибка записи игнорируется — кэш, а не источник истины. Гонка окна и хука теряет запись, но не портит файл.

#### функция `compose_with_pdf_pages` — `crates/livingdocs-core/src/composer.rs`

```
pub(crate) fn compose_with_pdf_pages(ctx: &BuildContext) -> (Vec<PackageOutcome>, BTreeMap<String, Vec<Page>>)
```

`compose` и `compose_with_pdf_pages` вызывают общий `compose_into`; словарь передаётся только в `client()`, единственное место, где читаются PDF. Поле в `Package` отвергнуто: литералы `Package` в тестах `composer` и `reconcile` пришлось бы менять.

#### тест `counting_reader` — `src-tauri/tests/pdf_child.rs`

```rust
fn counting_reader(folder: &Path, then: &str, timeout: Duration) -> ChildReader
```

Ребёнок — `.bat`, который дописывает строку в `runs.txt` и затем падает, зависает или отвечает страницей. Число строк — число запусков; так проверяется, что кэш действительно не запускает ребёнка. Тесты, задающие глобальный `CHILD_READER`, живут каждый в своём бинарнике.

```rust
let script = format!("@echo run>>\"%~dp0runs.txt\"\r\n{then}");
batch_reader(folder, &script, timeout)
```

### Чтение PDF с кэшем отказов

```mermaid
sequenceDiagram
  participant C as composer::read_pdf
  participant R as ChildReader
  participant F as pdf-refusals.json
  participant K as pdf-pages (ребёнок)
  C->>R: read_within(bytes, left)
  R->>F: known(key)
  alt отказ известен
    F-->>R: PdfProblem
    R-->>C: Err(problem)
  else неизвестен
    R->>K: stdin = PDF (Job: память, таймаут)
    K-->>R: страницы или сбой
    opt вина файла
      R->>F: remember(key, problem)
    end
    R-->>C: результат
  end
```
key = SHA-256(версия:память:таймаут, 0, содержимое)

### Затронутые модули

```mermaid
flowchart LR
  lib[src-tauri lib.rs]:::touched --> child[pdf_child]:::touched
  child --> refusals[pdf_refusals]:::touched
  child --> pdf[pdf]:::touched
  composer[composer]:::touched --> pdf
  document[document Catalog]:::touched --> composer
  chat[chat] --> document
  analysis[analysis] --> document
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/composer.rs` | +31 −6 | `compose_with_pdf_pages`, `compose_into`, словарь страниц в `client()` |
| `crates/livingdocs-core/src/document.rs` | +17 −12 | `Catalog` хранит страницы PDF из сборки |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `pdf_refusals` |
| `crates/livingdocs-core/src/pdf.rs` | +18 −1 | `is_the_files_fault`, doc-комментарий `OutOfTime` |
| `crates/livingdocs-core/src/pdf_child.rs` | +49 −4 | `with_refusals`, `signature`, проверка кэша в `read_within`, урезанный таймаут → `OutOfTime` |
| `crates/livingdocs-core/src/pdf_refusals.rs` (новый) | +64 −0 | кэш отказов: `Refusals`, `key_of` с подписью читателя |
| `crates/livingdocs-core/tests/catalog_pdf_reads.rs` (новый) | +52 −0 | открытие цитаты и PDF читает PDF один раз |
| `crates/livingdocs-core/tests/pdf_reading_budget.rs` | +49 −24 | оборванный бюджетом PDF — `OutOfTime` и читается на следующей сборке |
| `docs/architecture.md` | +4 −1 | модули `pdf_child`, `pdf_refusals`; `pdf-refusals.json` в данных на диске |
| `docs/issues/NNN-mismatch-analysis-live-check.md` | +19 −0 | «План» живой проверки анализа закоммичен |
| `docs/issues/NNN-pdf-reader-followups.md` | +104 −9 | триаж, задание агенту, «План», итог проверки WER, закрытие |
| `src-tauri/src/lib.rs` | +30 −11 | `read_pdfs_in_child(data_dir)`, `app_data_dir`, тест кладёт кэш во временную папку |
| `src-tauri/tests/pdf_child.rs` | +116 −0 | 6 тестов кэша на ребёнке-счётчике |

### Решения

#### Урезанный бюджетом таймаут — `OutOfTime`
- **Почему:** `TimedOut` всегда значит полный таймаут, и кэш не нуждается в отдельном флаге
- **Отвергли:** кэшировать любой `TimedOut` — здоровый PDF в конце бюджета выпадал бы навсегда
- **Риск:** —

#### Кэш внутри `ChildReader`
- **Почему:** без изменения `BuildContext` и его точек сборки; тесты без кэша не меняются
- **Отвергли:** поле в `BuildContext`
- **Риск:** —

#### Ключ — содержимое плюс подпись читателя (/code-review)
- **Почему:** отказ устаревает со сменой версии или лимитов
- **Отвергли:** только хэш содержимого; срок жизни записи — отклонён на триаже
- **Риск:** `Exhausted` от нехватки памяти машины запоминается как вина файла

#### `Unreadable` не кэшируется
- **Почему:** неотличим от неудачного запуска ребёнка; битый файл отклоняется быстро
- **Отвергли:** новый вариант `PdfProblem` для сбоя запуска
- **Риск:** —

#### Страницы для каталога из сборки
- **Почему:** один разбор PDF на загрузку каталога
- **Отвергли:** поле в `Package`; ленивая память в `Catalog` — два чтения вместо одного
- **Риск:** —

#### WER не подавляется
- **Почему:** release-прогон сбоев не оставил отчётов и событий
- **Отвергли:** `WerAddExcludedApplication` для всего exe — скрыл бы падения окна
- **Риск:** —

### Проверка

- cargo test --workspace (8826aa6): 305 / 305
- cargo clippy -D warnings: 0 предупреждений
- cargo fmt --check: чисто
- cargo test --release pdf_child pdf_that_: 3 / 3, WER — 0 отчётов
- /code-review medium: 10 находок: 2 исправлены, 8 отклонены с причиной

Baseline до работы — 298 / 298 на f540e4d. Статус CI на f22e6ff не проверен.

### Коммиты

- `75ab758` 📝 [#pdf-reader-followups] Triage the PDF reader follow-ups ticket
- `f540e4d` 📝 [#mismatch-analysis-live-check] Plan the live check of the mismatch analysis
- `8826aa6` ✨ [#pdf-reader-followups] Remember refused client PDFs and read each PDF once
- `f22e6ff` 📝 [#pdf-reader-followups] Close the PDF reader follow-ups ticket

### Ход сессии

1. **Обзор.** Пять открытых тикетов; `NNN-pdf-reader-followups` выбран для триажа.
2. **Триаж.** Пункты сверены с кодом; найдено, что кэш «время вышло» выкинул бы здоровый PDF. Решения: только вина файла, песочница и не-Windows — «не делаем».
3. **План.** 11 шагов TDD, seams — `ChildReader`, `compose`, `open_citation`/`open_file`, `read_pdfs_in_child`.
4. **Кэш.** RED `left: 2, right: 1` → `pdf_refusals` и проверка в `read_within` → 12/12.
5. **Бюджет и каталог.** RED по тексту предупреждения и по числу запусков → `OutOfTime` для урезанного таймаута, страницы в `Catalog`.
6. **WER.** Release-сборка 746 с, оба сбоя отдельно — следов нет.
7. **Ревью.** `/code-review medium`: ключ дополнен подписью читателя (регрессионный тест), исправлен doc-комментарий `OutOfTime`.
8. **Завершение.** Коммиты `8826aa6`, `f22e6ff`, пуш в PR #11.

## Дальше

### Открытые вопросы

- **Кэш удачных чтений PDF.** Каждое действие окна заново собирает пакеты и читает все PDF; кэш страниц по содержимому хранил бы текст заказчика в `%APPDATA%` — нужен отдельный тикет с решением о приватности.
- **Пересобрать `livingdocs.exe`.** Хук `Stop` получит кэш отказов после пересборки; по порядку — после слияния ветки в `main`.
- **Статус CI.** Прогон GitHub Actions на `f22e6ff` не проверен.
- **Следующий тикет.** `NNN-mismatch-analysis-live-check.md` — «План» закоммичен, нужен вход в Gemini Notebook и квота.

### Закрыто

- **Кэш страниц PDF в `Catalog`** (2026-11-17)
- **Отложенное по чтению PDF** (2026-11-17)

### Ссылки

- Тикет: `docs/issues/NNN-pdf-reader-followups.md`
- Архитектура: `docs/architecture.md`
- Spec: `docs/specs/mismatch-analysis.md`
