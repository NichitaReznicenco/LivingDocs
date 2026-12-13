# Сверка как diff в IDE

**Дата:** 2026-12-13 · **Проект:** LivingDocs · Тикет 085 — done · feat/report-diff-view — локально, не закоммичена

- **Коммиты:** 0 (с 1dbd8b8)
- **Файлы:** 19
- **Строки:** +2492 −62
- **Тесты Rust:** 827 / 0 (cargo test --workspace, после правок ревью)
- **Тесты окна:** 418 / 418 (vitest --maxWorkers=2)
- **Находки ревью:** 5 → 0 (/code-review medium, все исправлены по TDD)

## Итог

- Карточка «Сверка» в ленте открывает отчёт во всё окно: находки слева, справа обе стороны пары с номерами строк, подсветкой мест и `mark` на цитате блокнота.
- Контекст ±2 строки, остальное свёрнуто в «⋯ N строк без расхождений — развернуть»; виды «Рядом» и «Одной колонкой» запоминаются.
- ↑ / ↓, `F7` / `Shift+F7` и клик по списку переключают находку; «Находка K из N» следует.
- Место ищется в текущем тексте файла: сдвиг строк помечается, переписанный фрагмент, неотправляемый файл и удалённый файл показаны каждый своей полосой с цитатой блокнота.
- «Обсудить в чате» кладёт находку одной строкой в поле вопроса открытого чата, ничего не отправляя.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run dev
npm run tauri dev
```

### Проверить по шагам

1. В ленте «Создать» нажать карточку «Сверка» — откроется просмотр во всё окно.
2. Переключать находки стрелками в шапке, `F7` / `Shift+F7` или кликом по списку слева.
3. Развернуть свёрнутые строки кнопкой «⋯ N строк без расхождений — развернуть».
4. Выбрать «Рядом» или «Одной колонкой» — выбор сохранится до следующего открытия.
5. Нажать «Обсудить в чате» — просмотр закроется, находка встанет в поле вопроса открытого чата.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Карточка «Сверка» | markdown отчёта в общей модалке документа | просмотр сравнения во всё окно |
| Место, чей файл изменился | — | показ на новых строках с пометкой «строки сдвинулись после сверки (было …)» или полоса «Фрагмент изменён после сверки» |
| Место в файле, который сейчас не уходит в блокнот | — | «Файл в проекте, но сейчас не отправляется в блокнот» и цитата блокнота |
| Сноски блокнота в тексте находки | — | не показываются: у просмотра свои номера мест (1), (2)… |

### Ограничения

- Отчёт по сноске сводки (`open_report_citation`) по-прежнему открывается в модалке документа.
- Поле вопроса однострочное, поэтому находка в чате — одной строкой.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль ядра `report_comparison` — отчёт читался только как markdown → `compare_report` отдаёт отчёт, текст каждого файла мест один раз и текущее положение каждого места
- [новое] Команда Tauri `compare_report` и `compareReport` в `api.ts` — типы `ReportComparison`, `ComparedFile`, `PlaceNow`
- [новое] Компонент `ReportDiffView` — просмотр во всё окно вместо `DocumentModal` для карточки «Сверка»

**Код**

- [изменено] `Catalog`: `find_in_file`, `package_of` — поиск цитаты по всему пакету → поиск в одном файле; пакет файла — по пути, как он отправляется сейчас
- [новое] `report_files::saved_report` — JSON отчёта рядом с `.md`, только имя из `docs/mismatches/`, без ссылок
- [изменено] `Shell` и `ChatPanel`: `prefill` — запрос с `id` по образцу `highlight`, привязан к чату и отпускается при смене чата
- [изменено] `draft_path::plain_relative` — приватная → `pub(crate)` — проверка пути места для `NotSent`
- [новое] Демо-отчёт в `browserBackend.ts` — три находки для приёмки в браузере

### Как это работает

Клик по карточке ленты ставит `comparing` в `FeedPanel`, и тот рисует `ReportDiffView`. Просмотр вызывает IPC `compare_report`; команда в `spawn_blocking` идёт в ядро. Ядро читает JSON отчёта через `saved_report` (путь проверяется заново: он пришёл из окна), собирает `Catalog` так же, как его собрала бы синхронизация, и для каждого места каждой находки ищет `cited_text` в текущем тексте файла.

Результат места — `PlaceNow`: `Found` со строками и UTF-16-смещениями цитаты (окно считает строки в UTF-16), `Changed`, `NotSent` или `Gone`. Файлы мест уходят в окно один раз, места ссылаются на них индексом; у PDF файл — это страница, как её получил блокнот.

Свёртку контекста, номера мест (1), (2)… и удаление сносок блокнота считает окно: формат отчёта не меняется, номера существуют только в просмотре.

«Обсудить в чате» идёт из `ReportDiffView` через `FeedPanel` в `Shell`, который держит запрос `discussed` с `id` и чатом и передаёт его открытому `ChatPanel` как `prefill`.

#### функция `place_now` — `crates/livingdocs-core/src/report_comparison.rs`

```rust
fn place_now(root: &Path, catalog: &Catalog, place: &Place, files: &mut Vec<ComparedFile>) -> PlaceNow
```

Пакет файла берётся по пути через `package_of`, а не из сохранённого места: имя части («Спеки и тикеты (часть 1 из 2)») меняется, когда документация растёт, и файл может уйти в другую часть.

Ошибка чтения файла портит только своё место — раньше `?` ронял всю сверку.

```rust
let Some(package) = catalog.package_of(&place.path) else {
    return absent(root, &place.path);
};
let found = match catalog.find_in_file(package, &place.path, &place.cited_text) {
    Ok(Some(found)) => found,
    Ok(None) => return PlaceNow::Changed,
    Err(_) => return absent(root, &place.path),
};
```

#### функция `absent` — `crates/livingdocs-core/src/report_comparison.rs`

```rust
fn absent(root: &Path, path: &str) -> PlaceNow
```

Отличает файл, который лежит в проекте, но не отправляется (пакет не собран), от удалённого. Путь приходит из JSON отчёта, поэтому он проверяется как обычный относительный, без ссылок по дороге, а сам файл — через `symlink_metadata`, без перехода по ссылке.

```rust
let on_disk = draft_path::plain_relative(path)
    .ok()
    .filter(|relative| stays_inside(root, relative))
    .is_some_and(|relative| {
        fs::symlink_metadata(root.join(relative)).is_ok_and(|metadata| metadata.is_file())
    });
```

#### функция `saved_report` — `crates/livingdocs-core/src/report_files.rs`

```
pub(crate) fn saved_report(root: &Path, path: &str) -> Result<MismatchReport, SyncError>
```

Принимает только имя, под которым сохраняется отчёт, и читает `.json` рядом с `.md` без ссылок: путь приходит из окна. BOM в начале JSON пропускается.

#### компонент `ReportDiffView` — `src/ReportDiffView.tsx`

```
export function ReportDiffView({ root, path, when, onClose, onDiscuss, onFailed, verdict }: { root: string; path: string; when: string; onClose: () => void; onDiscuss: (text: string) => void; onFailed: () => void; verdict?: ReportVerdict; })
```

Отчёт, который не прочитался, сообщается через `onFailed`; просмотр ждёт `verdict` — ленту, перечитанную после отказа, — чтобы отличить удалённый файл («Файл не найден») от другой ошибки. Тот же приём, что у панели сводки.

`F7` / `Shift+F7` и `Escape` слушаются на `document`, но молчат, пока открыт другой `aria-modal` диалог.

#### функция `withoutFootnotes` — `src/ReportDiffView.tsx`

```ts
function withoutFootnotes(text: string): string
```

Убирает метки сносок блокнота `[2]`, `[2, 5]`, `[5-7]` вместе с пробелом перед ними; текст ссылки Markdown `[1](…)` меткой не считается. Применяется в пояснении находки и в тексте для чата, файл отчёта не меняется.

```ts
const FOOTNOTE_MARK = /\s*\[\d+(?:\s*[,–-]\s*\d+)*\](?!\()/g;
```

#### хук `эффект discussed на chats.id` — `src/Shell.tsx`

```ts
useEffect(() => { … }, [chats.id])
```

`ChatPanel` пересоздаётся при смене чата (`key` с `chats.id`), а его эффект `prefill` срабатывает при монтировании. Поэтому запрос отпускается, как только открыт другой чат, а запрос без чата (чат ещё открывается) достаётся первому открывшемуся.

```ts
setDiscussed((current) => {
  if (current === null || current.chat === chats.id) return current;
  return current.chat === null ? { ...current, chat: chats.id } : null;
});
```

### Открытие сверки

```mermaid
sequenceDiagram
  participant F as FeedPanel
  participant V as ReportDiffView
  participant T as compare_report (Tauri)
  participant C as report_comparison
  F->>V: comparing = карточка «Сверка»
  V->>T: compareReport(root, path)
  T->>C: compare_report(root, path)
  C->>C: saved_report → Catalog::load
  loop каждое место находки
    C->>C: place_now → Found / Changed / NotSent / Gone
  end
  C-->>V: отчёт, files, places_now
  V->>F: onDiscuss(text) → Shell → ChatPanel.prefill
```

### Затронутые модули

```mermaid
flowchart LR
  RF[report_files]:::touched --> RC[report_comparison]:::touched
  DOC[document::Catalog]:::touched --> RC
  DP[draft_path]:::touched --> RC
  RC --> CMD[src-tauri commands]:::touched
  CMD --> API[api.ts]:::touched
  API --> RDV[ReportDiffView]:::touched
  RDV --> FP[FeedPanel]:::touched
  FP --> SH[Shell]:::touched
  SH --> CP[ChatPanel]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/document.rs` | +42 −7 | `Catalog::find_in_file` и `package_of`; поиск части цитаты в одном файле |
| `crates/livingdocs-core/src/draft_path.rs` | +1 −1 | `plain_relative` стала `pub(crate)` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `report_comparison` |
| `crates/livingdocs-core/src/report_comparison.rs` (новый) | +143 −0 | `compare_report`, `PlaceNow` с `NotSent`, поиск места по пути файла |
| `crates/livingdocs-core/src/report_files.rs` | +19 −0 | `saved_report`: JSON отчёта по проверенному пути |
| `crates/livingdocs-core/tests/report_comparison.rs` (новый) | +382 −0 | 7 тестов: строки и `mark`, сдвиг, отказ пути, `changed`/`gone`, `not_sent`, другая часть пакета, PDF по страницам |
| `docs/issues/085-report-diff-view.md` | +140 −23 | бриф, план, критерии, итоги ревью и гейты |
| `src-tauri/src/commands.rs` | +13 −0 | команда `compare_report` |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `compare_report` |
| `src/App.css` | +290 −0 | стили просмотра по `--client` / `--docs` / `--code` для обеих тем |
| `src/ChatPanel.tsx` | +13 −0 | приём `prefill` по образцу `highlight` |
| `src/FeedPanel.test.tsx` | +40 −5 | открытие сверки и «Файл не найден» |
| `src/FeedPanel.tsx` | +31 −24 | карточка «Сверка» открывает `ReportDiffView`, вердикт ленты после отказа |
| `src/ReportDiffView.test.tsx` (новый) | +494 −0 | 7 тестов просмотра |
| `src/ReportDiffView.tsx` (новый) | +615 −0 | просмотр сверки: список, стороны, свёртка, виды, навигация, сноски убраны |
| `src/Shell.test.tsx` | +120 −1 | С4, возврат в чат, обсуждение до открытия чата |
| `src/Shell.tsx` | +16 −1 | `discussed` → `prefill`, привязка к чату |
| `src/api.ts` | +36 −0 | типы сравнения и `compareReport` |
| `src/dev/browserBackend.ts` | +95 −0 | демо-сравнение для приёмки в браузере |

### Решения

#### Цвета сторон — цвета слоёв, а не красный и зелёный (Р1)
- **Почему:** Стороны — разные документы, а не версии одного; цвета слоёв уже значат то же в сносках, чипах и бейджах обеих тем.
- **Отвергли:** Красный и зелёный, как в git: читались бы как «удалено / добавлено».
- **Риск:** —

#### Место ищется в текущем тексте, а не по сохранённым строкам (Р3)
- **Почему:** Файл мог измениться после сверки; поиск каталога тот же, что при анализе, так что сдвиг виден с прежними строками.
- **Отвергли:** Показ по сохранённым номерам строк с пометкой — показал бы чужие строки.
- **Риск:** —

#### `NotSent` отдельно от `Gone`
- **Почему:** Файл, пакет которого сейчас не собран, лежит в проекте; «Файл больше не в проекте» вводило бы в заблуждение.
- **Отвергли:** Сменить только надпись для `Gone` — смешало бы удалённый файл и неотправляемый.
- **Риск:** —

#### Пакет места — по пути файла
- **Почему:** Имя части пакета зависит от размера документации и меняется; путь файла — нет.
- **Отвергли:** Сохранённое имя пакета из отчёта: место становилось `gone` после переезда файла в другую часть.
- **Риск:** —

#### Сноски блокнота убираются, а не заменяются номерами просмотра (Р2)
- **Почему:** Так решено в брифе; номера мест видны в заголовках блоков и в списке.
- **Отвергли:** Замена `[5]` на `(1)` по `footnotes` места — сноски вне мест (журнал) остались бы без пары.
- **Риск:** —

### Ошибки и разборы

#### Сноски в пояснении пропущены при приёмке
- **Симптом:** «Заказчик просит отчёт на русском [1], а спека пишет его на английском [2].»
- **Причина:** Демо-данные `browserBackend.ts` содержали метки, но при приёмке на скриншотах они не сверялись с Р2-Б.
- **Исправление:** `withoutFootnotes` в просмотре и в тексте для чата; нашёл `/code-review`.
- **Урок:** Приёмку сверять построчно с решениями брифа, а не только с критериями.

#### Фоновый полный прогон Rust закрыт системой
- **Симптом:** Background command … was stopped because the system is running low on memory
- **Причина:** LSP rust-analyzer поднялся после первой правки `.rs` и занял 1,8 ГБ; фоновые задачи простаивающей сессии закрываются при нехватке памяти даже при 3 ГБ свободных.
- **Исправление:** Остановлен rust-analyzer; прогон на переднем плане частями: `--no-run`, `-p livingdocs-core`, остальной workspace.
- **Урок:** Полный `cargo test --workspace` на этой машине — на переднем плане частями до 10 минут.

#### `tauri dev` пересобирался от правок ядра
- **Симптом:** окно LivingDocs закрылось, `cargo` и `rustc` с 09:26
- **Причина:** Окно для проверки входа было запущено `tauri dev` из того же checkout и следит за крейтами.
- **Исправление:** Дерево `tauri dev` остановлено с согласия владельца.
- **Урок:** Перед правками Rust останавливать `tauri dev` того же checkout.

#### `npx prettier` переформатировал файлы просмотра
- **Симптом:** `ReportDiffView.tsx` и `.test.tsx` перенесены по ширине 80
- **Причина:** В проекте нет prettier; `npx` скачал его и применил настройки по умолчанию.
- **Исправление:** Не исправлено: файлы новые, остались в ширине 80.
- **Урок:** TypeScript править руками, без prettier.

### Проверка

- cargo test --workspace -j 1 (640 ядро + 187 остальное): 827 / 0
- cargo test --test report_comparison (2 новых RED → GREEN): 7 / 7
- cargo clippy --workspace --all-targets -D warnings: чисто
- cargo fmt --all -- --check: чисто
- npx tsc --noEmit: 0 ошибок
- npm test (vitest --maxWorkers=2): 418 / 418
- /code-review medium (Opus): 5 находок → исправлены

Полный Rust прогнан на переднем плане частями: фоновые прогоны дважды закрыты системой при нехватке памяти.

### Ход сессии

1. **Реализация.** Ядро, команда Tauri, `ReportDiffView`, связь с лентой и чатом по плану тикета; приёмка в браузере (прошлая сессия).
2. **Ревью.** `/code-review medium` на Opus: 5 находок, каждая сверена с кодом и подтверждена.
3. **Чат.** RED-тесты возврата в чат и обсуждения до открытия чата; эффект `discussed` на `chats.id`.
4. **Сноски.** RED-тест на `[1]`, `[2, 5]`, `[3-4]`; `withoutFootnotes`.
5. **Ядро.** RED-тесты `NotSent` и переезда файла в другую часть пакета; `package_of`, `absent`, ошибка чтения — только своё место.
6. **Гейты.** Остановлены `tauri dev` и rust-analyzer; полный прогон частями на переднем плане.

## Дальше

### Открытые вопросы

- **Ошибка чтения места без теста.** Гонку «файл пропал между каталогом и чтением» не воспроизвести без шва; поведение закрыто кодом, не тестом.

### Ссылки

- Тикет: `docs/issues/085-report-diff-view.md`
- Spec: `docs/specs/new-interface.md`
