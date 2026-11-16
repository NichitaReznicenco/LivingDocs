# Анализ несоответствий по кнопке: отчёт в чате

**Дата:** 2026-11-16 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, запушено до 1a16f0b · NNN-mismatch-report-tracer — done

- **Коммиты:** 5 (с 7f1da4b)
- **Файлы:** 19
- **Строки:** +1766 −139
- **cargo test:** 242 → 258 (workspace)
- **npm test:** 89 → 95 (vitest)
- **Критерии:** 10 / 10 (тикет)

## Итог

- Кнопка «Найти несоответствия» с подписью «3 вопроса блокноту» заменила готовый вопрос «Где документация расходится с кодом?».
- Анализ синхронизирует проект и задаёт блокноту три вопроса по парам слоёв, каждый только с источниками своей пары; журнал в анализе не участвует.
- Ответ режется на пункты с видом, слоями и местами `путь:с-по`; клик по месту открывает файл с отмеченной цитатой.
- Пара без одного из слоёв не спрашивается и отмечена «не проверена: нет …».
- Анализ держит блокировку синхронизации всё время: окно получает «Синхронизация или анализ уже идут», хук ждёт.
- Диапазон сносок из ответа блокнота ограничен последней сноской — и в ядре, и в чате окна.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
cargo test -p livingdocs-core --test analysis
```

### Проверить по шагам

1. Нажать «Найти несоответствия» над полем ввода чата.
2. Пока идёт анализ, в чате «Идёт анализ…», кнопки неактивны.
3. Появляется карточка: дата, коммит и три пары слоёв с пунктами или пометкой «несоответствий нет» / «не проверена».
4. Клик по месту `путь:с-по` открывает файл с отмеченным фрагментом.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Чат | готовый вопрос «Где документация расходится с кодом?» — ответ сплошным текстом | кнопка анализа и карточка отчёта по пунктам |
| Синхронизация из окна во время анализа | — | отказ «Синхронизация или анализ уже идут — дождитесь итога» |
| Сноска `[1-4000000000]` в ответе | окно и анализ зависают | диапазон обрезан последней сноской ответа |

### Ограничения

- Отчёт живёт только в окне: файлы в `docs/mismatches/` — следующий тикет.
- Номера строк считаются по тексту после вырезания секретов; свёрнутый блок приватного ключа сдвигает строки ниже себя.
- Текст ответа до первого пункта списка и его сноски в отчёт не попадают.
- После анализа окно не перечитывает файлы проекта и свежесть блокнота.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `analysis`: `analyze_project`, слои, пары, отчёт — сверка — один готовый вопрос чата → синхронизация, вопрос на пару слоёв, нарезка ответа
- [рефакторинг] `document::Catalog` и `Found` — каталог и поиск цитаты внутри `open_citation` → каталог собирается один раз, поиск общий для модалки и анализа
- [перенесено] `HISTORY_NAME` в `package` — приватная константа `composer` → общая: по ней журнал исключается из слоёв

**Код**

- [новое] Команда Tauri `analyze` — — → блокировка `sync.lock` на всё время, затем разрешение, затем ядро
- [изменено] Текст отказа «занято» — «Синхронизация уже идёт в фоне» → «Синхронизация или анализ уже идут»
- [новое] Карточка отчёта в `ChatPanel` — — → `ReportCard`, `PairView`, места-кнопки через `open_citation`
- [изменено] Сноски чата `footnoteNumbers` — диапазон без границы → обрезан последней цитатой ответа

### Как это работает

`analyze_project` вызывает `sync_project`, читает манифест и собирает `Catalog` один раз. Для каждой из трёх пар `Pair::sources` берёт из манифеста источники пакетов обоих слоёв; слой пакета — `Layer::of` по имени: «Документация заказчика» → заказчик, «Код: …» → код, «История разработки …» → никакой, остальное → техническая документация. Пустая сторона даёт `NotChecked { missing }` без вопроса.

Ответ режется по строкам: пункт k+1 начинается с `k+1.` или `k+1)`, допускается жирный номер и номер без текста в строке. Вид — по началу пункта, сравнение только по буквам, поэтому разметка и двоеточие не мешают. Сноски пункта `[n]`, `[n, m]`, `[n-m]` ведут к `Reference`, источник — к пакету по манифесту, цитата ищется в файлах пакета тем же нечётким `locate`, что у модалки; `Found::lines` переводит байтовый диапазон в строки.

В Tauri `AppState::analyze` берёт `lock_sync(Refuse)` и держит guard до конца функции, затем проверяет разрешение тем же `require_consent`, что и синхронизация. Окно получает `busy` сразу, хук в режиме `Wait` ждёт.

#### функция `analyze_project` — `crates/livingdocs-core/src/analysis.rs`

```rust
pub fn analyze_project(root: &Path, provider: &dyn NotebookProvider, store: &FileManifestStore, started_at: DateTime<FixedOffset>) -> Result<MismatchReport, SyncError>
```

Синхронизация идёт первой, поэтому места указывают на файлы в их текущем виде. Ошибка провайдера на любом вопросе прерывает весь анализ: частичного отчёта нет.

```rust
    sync_project(root, provider, store, started_at)?;
    let manifest = store.load(&project_key(root)?)?;
    let notebook = synced_notebook(&manifest)?;
    let catalog = Catalog::load(root)?;
    let mut pairs = Vec::with_capacity(PAIRS.len());
    for pair in &PAIRS {
        let state = match pair.sources(&manifest) {
            Err(missing) => PairState::NotChecked { missing },
            Ok(sources) => {
                let answer = provider
                    .ask(notebook, &pair.question(), &sources)
                    .map_err(lost_notebook_is_not_synced)?;
                report_on(answer, &manifest, &catalog)
            }
        };
```

#### функция `numbered` — `crates/livingdocs-core/src/analysis.rs`

```rust
fn numbered(line: &str, number: u32) -> Option<&str>
```

Ищется только следующий по порядку номер, поэтому вложенный список, пронумерованный заново, остаётся внутри пункта. Жирный `**1.**` и голый `1.` добавлены после ревью: без них ответ Gemini молча превращался в один пункт.

```rust
fn numbered(line: &str, number: u32) -> Option<&str> {
    let rest = line.trim_start().trim_start_matches(EMPHASIS);
    let rest = rest.strip_prefix(&number.to_string())?;
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    let rest = rest.trim_start_matches(EMPHASIS);
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
}
```

#### функция `footnote_range` — `crates/livingdocs-core/src/analysis.rs`

```rust
fn footnote_range(part: &str, last: u32) -> Option<RangeInclusive<u32>>
```

`last` — наибольший номер `Reference` в ответе. Диапазон из текста блокнота не может уйти дальше сносок, которые блокнот вернул.

```rust
    let mut bounds = part.split(['–', '-']).map(|n| n.trim().parse::<u32>());
    let from = bounds.next()?.ok().filter(|&from| from <= last)?;
    let to = match bounds.next() {
        Some(Ok(to)) if to >= from => to.min(last),
        _ => from,
    };
    Some(from..=to)
```

#### функция `Found::lines` — `crates/livingdocs-core/src/document.rs`

```rust
pub(crate) fn lines(&self) -> (usize, usize)
```

Конец фрагмента — граница буквы или цифры, поэтому перевод строки на нём не стоит, и подсчёт по `[..end]` даёт последнюю строку фрагмента.

```rust
        let line_at = |at: usize| self.file_text[..at].matches('\n').count() + 1;
        (line_at(self.start), line_at(self.end))
```

#### функция `AppState::analyze` — `src-tauri/src/commands.rs`

```rust
fn analyze(&self, root: &Path) -> Result<MismatchReport, CommandError>
```

Блокировка берётся до разрешения и до провайдера: блокнот не меняется между вопросами. Guard `_lock` живёт до конца функции.

```rust
        let _lock = self.lock_sync(LockWait::Refuse)?;
        let started_at = chrono::Local::now().fixed_offset();
        self.with_provider(|provider, manifests, choice| {
            self.require_consent(root, choice)?;
            analysis::analyze_project(root, provider, manifests, started_at)
                .map_err(CommandError::from)
        })
```

#### тест `footnote_range_reaching_far_past_the_references_does_not_stall_the_analysis` — `crates/livingdocs-core/tests/analysis.rs`

```
fn footnote_range_reaching_far_past_the_references_does_not_stall_the_analysis()
```

Зависание ловится не assert'ом, а `recv_timeout`: анализ идёт в отдельном потоке. До исправления тест падал через 10 с с «the analysis stalled on a footnote range from the answer».

### Поток анализа

```mermaid
sequenceDiagram
  participant W as ChatPanel
  participant T as AppState::analyze
  participant C as analyze_project
  participant N as NotebookProvider
  W->>T: analyze(root)
  T->>T: lock_sync(Refuse), require_consent
  T->>C: analyze_project
  C->>N: sync_project
  loop три пары слоёв
    C->>N: ask(вопрос, источники пары)
    N-->>C: Answer со сносками
    C->>C: пункты, вид, места через Catalog
  end
  C-->>W: MismatchReport → карточка
```

### Затронутые модули

```mermaid
flowchart LR
  UI[ChatPanel]:::touched --> CMD[commands.rs]:::touched
  SP[SyncPanel]:::touched --> UI
  CMD --> AN[analysis]:::touched
  AN --> SY[sync]
  AN --> DOC[document::Catalog]:::touched
  AN --> PKG[package]:::touched
  DOC --> CMP[composer]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` (новый) | +418 −0 | `analyze_project`, `Layer`, `MismatchKind`, пары и тексты вопросов, нарезка ответа, места |
| `crates/livingdocs-core/src/composer.rs` | +2 −3 | импорт `HISTORY_NAME` из `package` |
| `crates/livingdocs-core/src/document.rs` | +104 −59 | `Catalog` и `Found` с `lines()`; `open_file` и `open_citation` через них |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `analysis` |
| `crates/livingdocs-core/src/package.rs` | +3 −0 | `HISTORY_NAME` стал общим |
| `crates/livingdocs-core/tests/analysis.rs` (новый) | +555 −0 | 13 тестов через заглушку поверх `FakeProvider`: порядок вопросов, источники пар, нарезка, места, сбой, зависание |
| `docs/architecture.md` | +5 −3 | модули `analysis`, `document`; команда `analyze`; блокировка и `no_consent` |
| `docs/how-it-works.md` | +9 −0 | раздел «Анализ несоответствий» |
| `docs/issues/NNN-mismatch-report-tracer.md` | +53 −11 | «План», критерии отмечены, `Status: done`, «Итог» |
| `docs/user-guide.md` | +4 −0 | кнопка анализа и карточка |
| `src-tauri/src/commands.rs` | +127 −4 | `AppState::analyze`, команда `analyze`, общий текст «занято», 3 теста |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `analyze` |
| `src/App.css` | +111 −0 | стили карточки отчёта и подписи к кнопке |
| `src/ChatPanel.test.tsx` | +142 −9 | тесты анализа и диапазона сносок; тест готового вопроса удалён |
| `src/ChatPanel.tsx` | +161 −48 | кнопка анализа, ход «Идёт анализ…», `ReportCard`, `openSource`, граница диапазона сносок |
| `src/SyncPanel.test.tsx` | +13 −0 | кнопка анализа неактивна без разрешения и во время синхронизации |
| `src/SyncPanel.tsx` | +1 −1 | передаёт в чат `syncing` и `consentMissing` |
| `src/api.ts` | +32 −0 | типы отчёта и `analyzeProject` |
| `src/kinds.ts` | +24 −1 | названия слоёв и видов несоответствий |

### Решения

#### Без прошлого разговора — формулировкой вопроса
- **Почему:** `ask` CLI продолжает разговор; просьба «не опирайся на предыдущие вопросы» не трогает сервер.
- **Отвергли:** флаг `--new`: удаляет разговор на сервере, spec запрещает без решения человека.
- **Риск:** блокнот может проигнорировать просьбу — проверит живой прогон.

#### Метки вида — формулировки глоссария
- **Почему:** выбор пользователя: одни слова в вопросе, в отчёте и в `CONTEXT.md`.
- **Отвергли:** короткие метки «Говорят разное», «Нет реализации».
- **Риск:** «Документация и код говорят разное» звучит неточно для пары заказчик ↔ техническая документация.

#### Места через `open_citation`, без новой команды
- **Почему:** у места есть пакет и цитата, модалка уже открывает их с отметкой и тем же поиском.
- **Отвергли:** команда «открыть файл на строках с-по».
- **Риск:** —

#### Номер пункта ищется по порядку
- **Почему:** вложенный список, пронумерованный заново, не рвёт пункт.
- **Отвергли:** любая строка, начинающаяся с номера.
- **Риск:** —

#### Граница диапазона сносок — последняя сноска ответа
- **Почему:** номера приходят из недоверенного текста; сносок за последней всё равно нет.
- **Отвергли:** фиксированный предел числа сносок.
- **Риск:** —

### Ошибки и разборы

#### Обратные слэши через Python-heredoc
- **Симптом:** error: character constant must be escaped: `\n`
- **Причина:** правки через `python - <<EOF` в Bash превращали `\n` в настоящий перевод строки в Rust и TS.
- **Исправление:** исправлено через Edit.
- **Урок:** текст с обратными слэшами — только через Write и Edit.

#### Жирный номер пункта не резался
- **Симптом:** left: [Some(Unimplemented)] right: [Some(Unimplemented), Some(Unrequested), Some(Contradiction)]
- **Причина:** `numbered` требовал цифру в начале строки и пробел после точки.
- **Исправление:** допуск `*` и `_` вокруг номера и пустого текста после него.
- **Урок:** форма ответа LLM шире тестовых заготовок — ревью по spec это поймало.

#### Неограниченный диапазон сносок
- **Симптом:** the analysis stalled on a footnote range from the answer: Timeout
- **Причина:** `[1-4000000000]` из ответа перебирался целиком, в окне — массив на 4 млрд элементов.
- **Исправление:** диапазон обрезан последней сноской ответа в ядре и в окне.
- **Урок:** числа из ответа блокнота, управляющие циклом или памятью, ограничивать известным.

### Проверка

- cargo test --workspace (5e536a7): 258 / 258
- npm test (45ceab2): 95 / 95
- cargo clippy -D warnings: чисто
- cargo fmt --check, tsc --noEmit: чисто
- Живое окно (CDP, фейк): карточка, место 58-58 → mark на строке 58
- /review Standards + Spec (7f1da4b): 1 баг исправлен, ♻️ отдельным коммитом
- Security-ревью коммита (73cb0f4): диапазон сносок — исправлен
- CI PR #11: не проверен

Живой анализ на Gemini Notebook не запускался — тикет NNN-mismatch-analysis-live-check.

### Коммиты

- `73cb0f4` ✨ [#mismatch-report-tracer] Find mismatches by a button and show the report in the chat
- `ee8ac88` ♻️ [#mismatch-report-tracer] Let a found citation count its own lines
- `5e536a7` 🐛 [#mismatch-report-tracer] Cut footnote ranges at the answer's last reference
- `45ceab2` 🐛 [#mismatch-report-tracer] Cut chat footnote ranges at the last citation
- `1a16f0b` 📝 [#mismatch-report-tracer] Mark the mismatch report tracer ticket done

### Ход сессии

1. **План.** План и швы в тикете; метки вида — по глоссарию, текст «занято» — общий.
2. **Ядро.** Префакторинг `Catalog`, RED→GREEN `analyze_project`: вопросы по парам, затем нарезка и места.
3. **Tauri.** `AppState::analyze` с блокировкой и разрешением, 3 теста.
4. **Окно.** Кнопка, ход анализа, карточка; проводка `syncing` и `consentMissing` из `SyncPanel`.
5. **Проверка.** Полные прогоны и демо в живом окне через CDP на фейковом провайдере.
6. **Ревью.** /review на sonnet: исправлена нарезка `**1.**`, ♻️ по Standards.
7. **Безопасность.** Находка автоматического ревью: диапазон сносок ограничен в ядре и в окне, два 🐛 по TDD.
8. **Итог.** Тикет done, ветка запушена в PR #11.

## Дальше

### Открытые вопросы

- **Пара при сбое пакета.** Пакет слоя, не собравшийся при синхронизации, даёт паре «не проверена: нет …», хотя документы есть — нужен свой вид состояния.
- **Окно после анализа.** Список файлов и свежесть блокнота не перечитываются: остаются «не в блокноте» и «Блокнот устарел».
- **Преамбула ответа.** Текст до первого пункта и его сноски в отчёт не попадают.
- **Тексты вопросов на Gemini.** Формулировки, метки вида и «не опирайся на прошлый разговор» не проверены на настоящем блокноте.
- **Статус CI.** Прогон GitHub Actions на `1a16f0b` не проверен.
- **Следующий тикет.** `NNN-mismatch-report-files-and-progress.md` — файлы отчёта в `docs/mismatches/` и шаги анализа.

### Ссылки

- Тикет: `docs/issues/NNN-mismatch-report-tracer.md`
- Spec: `docs/specs/mismatch-analysis.md`
- ADR: `docs/adr/NNNN-mismatch-report-from-citations.md`
