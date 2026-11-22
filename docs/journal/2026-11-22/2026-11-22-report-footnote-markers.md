# Номера сносок у мест отчёта о несоответствиях

**Дата:** 2026-11-22 · **Проект:** LivingDocs-035 · Тикет 035 — done — 68dcac5, 4ee9692 · feat/report-footnote-markers — запушена, PR не открыт

- **Коммиты:** 3 (с 6964698)
- **Файлы:** 9
- **Строки:** +321 −53
- **cargo test --workspace:** 338 / 338 (0 failed, -j 1)
- **npm test:** 116 / 116 (vitest, 4 файла)
- **Новые тесты:** +4 (analysis 50 → 52, ChatPanel 40 → 42)

## Итог

- Решение мейнтейнера по HITL-тикету 035: номер у места, текст пункта остаётся как есть; ADR `0005-mismatch-report-from-citations.md` не меняется.
- Каждое место пункта хранит номера сносок, которые к нему привели; сноски на одни и те же строки дают одно место со всеми номерами — `[1, 3]`.
- Markdown-отчёт начинает строку места с номеров — `[1] путь:с-по — слой`, окно подписывает кнопку места `[1] путь:с-по` или `[1] файл, стр. N`.
- Отчёты, сохранённые до правки, открываются и показывают места без номеров.
- Два места на одной странице PDF больше не делят ключ React в карточке отчёта.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test analysis -j 1
npx vitest run src/ChatPanel.test.tsx
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace -j 1
```

### Проверить по шагам

1. Нажать «Найти несоответствия»: у каждого места в карточке отчёта впереди номера его сносок из текста пункта.
2. Открыть `docs/mismatches/<минута>.md` без приложения: строки «Точные строки» начинаются с тех же номеров.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Markdown-отчёт, «Точные строки» | - `путь:с-по` — слой | - [n, …] `путь:с-по` — слой |
| Карточка отчёта, кнопка места | путь:с-по | [n, …] путь:с-по; у старого отчёта — без номеров |
| Сноски на одни и те же строки | второе место отбрасывалось молча | одно место со всеми номерами |

### Ограничения

- Сноска, которая местом не стала (источник вне проекта, файл изменился), расшифровки не получает.
- Номера сквозные по ответу пары, а не по пункту; перенумерации нет.
- Склеенное место открывает цитату первой своей сноски.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `Place.footnotes: Vec<u32>` — место без номера сноски → номера сносок пункта в порядке появления, `serde(default)` для старых отчётов
- [изменено] Тип `Place` в `api.ts` — без номеров → `footnotes: number[]`, обязательное: IPC отдаёт поле всегда

**Код**

- [изменено] Склейка мест в `places()` — повторное место отбрасывалось → номер новой сноски дописывается к найденному месту
- [новое] `footnote_marks` в `report_files.rs` — — → префикс `[2, 5] ` у строки места; пустой список — без префикса
- [изменено] Кнопка места в `ChatPanel.tsx` — подпись и ключ — `placeLabel` → подпись с `footnoteMarks`, ключ из пути, страницы и строк
- [рефакторинг] `place()` ставит номер сам — возвращал пустой `footnotes`, который `places()` тут же перезаписывал → `footnotes: vec![reference.number]`
- [новое] 4 теста и обновлённые ожидания — — → склейка `[1, 3]` с Markdown, старый JSON, `[2, 5]` и старое место в окне, два места на странице PDF; 24 ожидания мест получили номера

### Как это работает

Номера сносок известны только при сборе мест: `places()` идёт по номерам из текста пункта и для каждой ссылки ищет файл и строки. Номер теперь сохраняется в `Place`, а место, уже найденное по `(path, page, line_from, line_to)`, получает номер ещё одной сноски вместо того, чтобы потеряться.

Из `Place` номера идут в Markdown (`report_files.rs`) и в JSON для окна; окно форматирует их само, как и подпись места. Старый JSON без поля читается через `serde(default)`, поэтому в IPC поле есть всегда, и в TS оно обязательное.

Ключ кнопки места в карточке повторяет ключ склейки ядра: разные места по построению не совпадают. Подпись для ключа не годится — у PDF в ней нет строк.

#### функция `places` — `crates/livingdocs-core/src/analysis.rs`

```rust
fn places(text: &str, references: &[Reference], manifest: &Manifest, catalog: &Catalog) -> Vec<Place>
```

У одного номера может быть несколько ссылок, поэтому номер дописывается, только если его у места ещё нет.

Порядок номеров у места — порядок их появления в тексте пункта, так как внешний цикл идёт по `footnotes(text, last)`.

```rust
match places.iter_mut().find(|p| at(p) == at(&place)) {
    Some(known) if known.footnotes.contains(&number) => {}
    Some(known) => known.footnotes.push(number),
    None => places.push(place),
}
```

#### тип `Place.footnotes` — `crates/livingdocs-core/src/analysis.rs`

```rust
#[serde(default)]
pub footnotes: Vec<u32>,
```

Страж старого отчёта проверен: без `default` `latest_report` падает с `missing field \`footnotes\``.

`skip_serializing_if` не нужен: у нового места всегда есть хоть один номер.

#### функция `footnote_marks` — `crates/livingdocs-core/src/report_files.rs`

```rust
fn footnote_marks(place: &Place) -> String
```

Формат тот же, что у маркеров блокнота в тексте пункта: `[5, 6, 9]`.

```rust
if place.footnotes.is_empty() {
    return String::new();
}
let numbers: Vec<String> = place.footnotes.iter().map(u32::to_string).collect();
format!("[{}] ", numbers.join(", "))
```

#### компонент `PairView` — `src/ChatPanel.tsx`

```tsx
function PairView({ pair, onOpen }: { pair: PairReport; onOpen: OpenSource })
```

Кнопка места: ключ из пути, страницы и строк, текст — номера сносок и подпись места.

```tsx
key={`${place.path}|${place.page ?? ""}|${place.line_from}-${place.line_to}`}
…
{footnoteMarks(place)}
{placeLabel(place)}
```

### Путь номера сноски

```mermaid
flowchart LR
  answer["ответ блокнота: [n] и ссылки"] --> places["analysis: places / place"]:::touched
  places --> place["Place.footnotes"]:::touched
  place --> md["report_files: footnote_marks"]:::touched
  place --> json["JSON → api.ts"]:::touched
  json --> card["ChatPanel: footnoteMarks, key"]:::touched
  old["старый JSON"] --> latest["latest_report: serde default → []"]
  latest --> json
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +11 −6 | поле `footnotes`, номер в `place()`, дописывание номера при склейке |
| `crates/livingdocs-core/src/report_files.rs` | +17 −2 | `footnote_marks` перед строкой места |
| `crates/livingdocs-core/tests/analysis.rs` | +142 −30 | хелпер `place(…, &[n])`, тесты склейки и старого JSON, Markdown с номерами |
| `docs/issues/035-report-footnote-markers.md` | +39 −5 | решение мейнтейнера, бриф, план, итог ревью, закрытие |
| `docs/specs/mismatch-analysis.md` | +2 −2 | места помнят номера сносок; вид в окне и Markdown |
| `src-tauri/src/commands.rs` | +4 −2 | IPC-снимок отчёта с `footnotes` |
| `src/ChatPanel.test.tsx` | +97 −5 | подписи с номерами, `[2, 5]`, старое место, два места на странице PDF |
| `src/ChatPanel.tsx` | +7 −1 | `footnoteMarks` в подписи, ключ кнопки места |
| `src/api.ts` | +2 −0 | `footnotes: number[]` в `Place` |

### Решения

#### Номер у места, текст пункта как есть (тикет 035)
- **Почему:** Не меняет ADR-0005 и даёт окну и `.md` одну связку «маркер — место».
- **Отвергли:** Вырезать маркеры из текста пункта; оставить как есть (`wontfix`).
- **Риск:** —

#### Список номеров у места
- **Почему:** Места склеиваются по файлу, странице и строкам, поэтому за одним местом может стоять несколько сносок.
- **Отвергли:** Один номер у места — вторая сноска на те же строки снова терялась бы.
- **Риск:** —

#### Ключ кнопки из пути, страницы и строк
- **Почему:** Повторяет ключ склейки ядра, разные места не совпадают.
- **Отвергли:** Индекс в списке; подпись места (у PDF без строк).
- **Риск:** —

#### Форматирование номеров на каждой стороне
- **Почему:** Так же устроена пара `place_label`/`placeLabel`; через IPC идут данные, а не подписи.
- **Отвергли:** Готовая подпись места из ядра.
- **Риск:** Формат `[a, b] ` в Rust и TS может разойтись.

### Ошибки и разборы

#### Сборка `--lib` остановлена, хвосты держали слот
- **Симптом:** Background command "Run Tauri lib tests before snapshot update" was stopped because the system is running low on memory
- **Причина:** Первая сборка Tauri в новом worktree на 6 ГБ RAM; после остановки `rustup` и `cargo` остались живы и держали слот очереди.
- **Исправление:** `taskkill /T /F` по PID из `test-slot.sh --status`, повторный запуск по просьбе пользователя.
- **Урок:** После остановки фонового прогона смотреть `--status`: дочерний `cargo` переживает оболочку.

#### `init` журнала поставил вчерашнюю дату
- **Симптом:** факты: …\2026-11-21\2026-11-21-report-footnote-markers.facts.json
- **Причина:** Дата по умолчанию — `toISOString()`, то есть UTC; после полуночи по +02:00 это ещё прошлый день.
- **Исправление:** Повтор с `--date 2026-11-22`.
- **Урок:** После полуночи передавать `--date` явно.

### Проверка

- cargo test -p livingdocs-core --test analysis (после ♻️): 52 / 52
- cargo test --workspace -j 1: 338 / 338
- npm test: 116 / 116
- npx tsc --noEmit: 0 ошибок
- cargo fmt --all -- --check: чисто
- cargo clippy --workspace --all-targets -D warnings: 0 предупреждений
- cargo clippy -p livingdocs-core (после ♻️): 0 предупреждений
- /code-review medium: 8 находок: 3 исправлены, 1 ♻️, 4 отклонены
- node scripts/renumber.mjs --check: номера в порядке

Полный `cargo test --workspace` и clippy всей рабочей области — до ♻️ `4ee9692`; рефакторинг проверен `--test analysis` и clippy ядра. `npm test` 116/116 — после правок по ревью.

### Коммиты

- `68dcac5` ✨ [#report-footnote-markers] Show footnote numbers on mismatch report places
- `4ee9692` ♻️ [#report-footnote-markers] Set a place's footnote where the place is built
- `1f38e93` 📝 [#report-footnote-markers] Close the report footnote markers ticket

### Ход сессии

1. **Решение.** HITL-тикет 035: вариант 1 — номер у места; решение и бриф записаны в тикет.
2. **План.** Worktree `D:\LivingDocs-035` от `main` 6964698, «План» на 10 шагов; baseline: `analysis` 50/50, ChatPanel 40/40.
3. **Ядро.** RED: 19 тестов с `footnotes: []`; GREEN склейки; страж старого JSON (`missing field`) → `serde(default)`; Markdown с номерами.
4. **Окно.** RED по имени кнопки `[1] …`, затем тип в `api.ts` и `footnoteMarks`; IPC-снимок `commands.rs` упал и обновлён.
5. **Проверка.** `cargo test --workspace` 338/338 после остановки по памяти и повтора; `npm test`, `tsc`, fmt, clippy.
6. **Ревью.** `/code-review medium`: обязательное `footnotes` в TS, ключ React на странице PDF (RED по `same key`), план сверен; ♻️ номер в `place()`.
7. **Завершение.** Коммиты `68dcac5`, `4ee9692`, `1f38e93`, push ветки; `livingdocs.exe` в `D:\LivingDocs` уже свежий.

## Дальше

### Открытые вопросы

- **PR ветки `feat/report-footnote-markers`.** Ветка запушена, PR не открыт; после слияния — пересборка `livingdocs.exe` в `D:\LivingDocs` и удаление worktree `D:\LivingDocs-035`.
- **Тикеты 036–037.** Места по слоям пары (правит ту же `places()` — начинать после слияния 035), ссылка-значок в цитате — в `todo`.

### Ссылки

- Тикет: `docs/issues/035-report-footnote-markers.md`
- Spec: `docs/specs/mismatch-analysis.md`
- ADR: `docs/adr/0005-mismatch-report-from-citations.md`
