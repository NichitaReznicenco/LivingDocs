# Клиентские PDF в дочернем процессе с лимитом памяти

**Дата:** 2026-11-17 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, запушен

- **Коммиты:** 5 (с 616bec6)
- **Файлы:** 19
- **Строки:** +1494 −50
- **Тесты:** 287 → 298 (cargo test --workspace, первый и последний полный прогон сессии)
- **Враждебных PDF в тестах:** 11 (7 в composer, 4 в pdf_child)
- **Ревью:** 2 (security-auditor, opus)

## Итог

- Клиентский PDF читается в дочернем `livingdocs.exe pdf-pages` внутри Job Object: 512 МБ памяти, ни одного своего процесса, смерть вместе с родителем.
- PDF, который исчерпывает память или стек, теряется с предупреждением в итоге синхронизации; хук и окно продолжают работать.
- Чтение одного PDF ограничено 30 с, все PDF одной сборки пакетов делят 60 с; файлы после срока пропускаются без запуска ребёнка.
- Внутри ребёнка остаётся быстрая предпроверка на `lopdf` 0.47: бюджеты распаковки, циклы форм и `/Parent`, лимит 1000 страниц.
- Ответ ребёнка проверяется: номера страниц растут от 1, текст не пуст, ответ не больше 16 МБ.
- Отложенные пункты двух ревью собраны в тикет `NNN-pdf-reader-followups.md`.

## Гайд

### Запуск

```bash
cargo test -p livingdocs --test pdf_child
cargo test -p livingdocs-core --test composer --test pdf_reading_budget
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Враждебный PDF в docs/client | abort процесса синхронизации, хука или окна | предупреждение «чтение прервано: файл исчерпал память или стек, файл пропущен» |
| Медленные PDF | без ограничения времени | 30 с на файл, 60 с на все PDF сборки; остальные — «не прочитан: время на чтение PDF вышло» |
| Модалка документа с PDF | чтение в процессе окна | чтение в дочернем процессе, свой срок 60 с |

### Ограничения

- Лимит памяти есть только на Windows; на других ОС остаются отдельный процесс и таймаут.
- Отклонённый PDF читается заново на каждой синхронизации: кэша отказов нет.
- Живое окно не проверялось: команда с копией `%APPDATA%` и запуском окна отклонена; связку в `run()` доказывает юнит-тест.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Дочерний процесс `pdf-pages` — PDF читался в процессе синхронизации или окна → тот же exe с командой `pdf-pages` читает PDF из stdin и отвечает JSON
- [новое] Job Object для ребёнка — нет лимитов → память, один процесс, `KILL_ON_JOB_CLOSE`, без диалога ошибки
- [новое] `max_pdf_reading` в `BuildContext` — время чтения PDF не ограничено → 60 с на все PDF одной сборки
- [изменено] Модуль `pdf` публичный — `mod pdf`, типы `pub(crate)` → `Page`, `PdfProblem`, `ChildReader`, `serve_child`, `read_in_child` доступны приложению
- [новое] Зависимости `lopdf` 0.47 и `windows-sys` 0.61 — только `pdf-extract` на `lopdf` 0.42 → 0.47 для предпроверки, `windows-sys` для Job Object

**Код**

- [новое] Предпроверка `inspect` — только лимит файла 20 МБ → бюджеты 64 МБ на загрузку, потоки и отрисовку; циклы; 1000 страниц
- [изменено] `read_pdf` — `fs::metadata`, затем `fs::read` целиком → чтение не дальше 20 МБ и срок сборки
- [новое] Враждебные PDF в тестах — две фикстуры, напечатанные Edge → бомбы собираются в памяти через `lopdf`

### Как это работает

`composer::read_pdf` проверяет размер, читает не больше 20 МБ и передаёт байты в `pdf::read` вместе со сроком сборки. `pdf::read` смотрит глобальную настройку: если приложение вызвало `read_in_child`, байты уходят в `ChildReader`, иначе читаются в процессе, как в тестах ядра.

`ChildReader` запускает свой exe с аргументом `pdf-pages`, назначает его в Job Object и только потом пишет PDF в stdin. Ребёнок до stdin ничего не делает, поэтому лимит действует с первого байта. Запись, чтение ответа и ожидание идут параллельно в `thread::scope`; после выхода или по таймауту Job завершается целиком.

Ребёнок в `serve_child` читает stdin, гоняет `inspect` и `pdf-extract`, пишет `Result<Vec<Page>, PdfProblem>` в JSON и сбрасывает stdout. Любой ненулевой выход, мусор или невозможные номера страниц родитель превращает в `PdfProblem::Exhausted`; `redact` секретов применяется уже к ответу.

`inspect` повторяет обход `pdf-extract` на `lopdf` 0.47 и считает распакованные байты. Сам по себе он не защищает: первое ревью нашло пять путей в интерпретаторе `pdf-extract`, которые он не видит. Он остался быстрым фильтром внутри ребёнка.

#### функция `read_within` — `crates/livingdocs-core/src/pdf_child.rs`

```rust
pub(crate) fn read_within(&self, bytes: &[u8], left: Duration) -> Result<Vec<Page>, PdfProblem>
```

Сердце изоляции. Порядок «запуск → Job → stdin» заменяет `CREATE_SUSPENDED`: стандартный `Child` не отдаёт хэндл главного потока, а ребёнок всё равно ждёт stdin.

Запись в stdin вынесена в поток: первая версия писала 20 МБ до начала отсчёта и висла на ребёнке, который не читает. `job.terminate()` стоит до разбора ответа, иначе внук с унаследованным stdout держит чтение до своего конца.

```rust
let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
thread::scope(|scope| {
    scope.spawn(move || stdin.map(|mut stdin| stdin.write_all(bytes)));
    let answer = scope.spawn(move || read_answer(stdout));
    let status = wait(&mut child, timeout);
    job.terminate();
    let Some(status) = status else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(PdfProblem::TimedOut);
    };
    parse(status, answer.join().ok().and_then(Result::ok))
})
```

#### функция `limit_memory` — `crates/livingdocs-core/src/pdf_child.rs`

```rust
pub fn limit_memory(child: &Child, limit_bytes: usize) -> io::Result<Job>
```

Создаёт Job Object и назначает в него ребёнка. `ProcessMemoryLimit` ограничивает выделенную память, а не рабочий набор, поэтому бомба `bfrange` падает на первом выделении сверх лимита, до подкачки.

`ACTIVE_PROCESS = 1` закрывает и внука, держащего pipe, и обход лимита через свой процесс. Ошибка назначения убивает ребёнка и даёт `Unreadable`.

```rust
limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
    | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
limits.BasicLimitInformation.ActiveProcessLimit = 1;
limits.ProcessMemoryLimit = limit_bytes;
```

#### функция `read` — `crates/livingdocs-core/src/pdf.rs`

```
pub(crate) fn read(bytes: &[u8], deadline: Instant) -> Result<Vec<Page>, PdfProblem>
```

Развилка «в ребёнке или в процессе» и общий срок сборки. Ребёнок получает меньшее из своего таймаута и остатка срока; после срока PDF не читается вовсе.

По умолчанию чтение в процессе: так шесть файлов тестов ядра работают без изменений. Приложение включает ребёнка в `run()`.

#### функция `serve_child` — `crates/livingdocs-core/src/pdf.rs`

```
pub fn serve_child(input: &mut impl Read, output: &mut impl Write) -> io::Result<()>
```

Сторона ребёнка. Читает stdin не дальше 20 МБ + 1 байт, вызывает прежнее чтение `pages` и пишет результат в JSON. Явный `flush` в конце не даёт обрезанному ответу выйти с кодом 0.

#### функция `could_be_read` — `crates/livingdocs-core/src/pdf_child.rs`

```rust
fn could_be_read(pages: &[Page]) -> bool
```

Проверка ответа ребёнка. Текст выбирает автор PDF, но номера страниц, на которые опираются сноски и модалка, должны быть такими, какие даёт настоящий разбор.

```rust
let numbers_rise = pages.windows(2).all(|pair| pair[0].number < pair[1].number);
let in_range = pages
    .iter()
    .all(|page| (1..=MAX_PAGES as u32).contains(&page.number) && !page.text.is_empty());
!pages.is_empty() && numbers_rise && in_range
```

#### функция `weigh_loaded` — `crates/livingdocs-core/src/pdf.rs`

```rust
fn weigh_loaded(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)>
```

Фильтр загрузки `lopdf`: суммирует память всех загруженных объектов, включая объекты из объектных потоков, через `thread_local`. Без `rayon` загрузка однопоточна, поэтому счётчик корректен.

Объект нельзя забирать из `&mut`: для объектов из файла `lopdf` оставляет себе сам `object`, а возвращённую копию берёт только для объектных потоков.

```rust
let total = LOADED_BYTES.get().saturating_add(held_bytes(object));
LOADED_BYTES.set(total);
(total <= MAX_INFLATED_BYTES).then(|| (id, object.clone()))
```

#### функция `inspect` — `crates/livingdocs-core/src/pdf.rs`

```
fn inspect(bytes: &[u8]) -> Result<(), PdfProblem>
```

Предпроверка до `pdf-extract`: загрузка с бюджетом, не больше 1000 страниц, отказ при нуле видимых страниц, распаковка каждого потока по разу, обход `Do` до глубины 16 с бюджетом отрисовки и минимумом 1 КБ за отрисовку, цепочка `/Parent` до 64.

Отказ при нуле страниц — fail closed: страницы, которых не видит 0.47, `pdf-extract` на 0.42 прочитал бы без проверки.

#### функция `read_pdfs_in_child` — `src-tauri/src/lib.rs`

```rust
fn read_pdfs_in_child()
```

Вызывается для окна и для `sync`. Пустой путь при ошибке `current_exe` не запустится, и каждый PDF будет отклонён, а не прочитан в процессе. Юнит-тест рядом проверяет связку: тестовый бинарь не говорит на протоколе, поэтому бриф возвращается отказом.

```rust
let exe = std::env::current_exe().unwrap_or_default();
livingdocs_core::pdf::read_in_child(livingdocs_core::pdf::ChildReader::new(exe));
```

### Чтение одного клиентского PDF

```mermaid
sequenceDiagram
  participant C as composer::read_pdf
  participant R as pdf::read
  participant P as ChildReader
  participant K as livingdocs.exe pdf-pages
  C->>R: байты ≤ 20 МБ, срок сборки
  R->>P: read_within(байты, остаток срока)
  P->>K: запуск
  P->>K: Job Object: память, 1 процесс
  P->>K: stdin: PDF
  K->>K: inspect + pdf-extract
  K-->>P: JSON страниц или проблема
  P->>P: terminate Job, проверка ответа
  P-->>C: страницы или PdfProblem
  C->>C: redact, пакет или предупреждение
```

### Затронутые модули

```mermaid
flowchart LR
  lib[src-tauri lib::run]:::touched --> cli[cli::parse]:::touched
  lib --> child[pdf_child::ChildReader]:::touched
  composer[composer::read_pdf]:::touched --> pdf[pdf::read]:::touched
  document[document::Catalog]:::touched --> composer
  sync[sync::sync_project]:::touched --> composer
  pdf --> child
  child --> exe[livingdocs.exe pdf-pages]
  exe --> serve[pdf::serve_child]:::touched
  serve --> inspect[pdf::inspect]:::touched
  serve --> extract[pdf-extract]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +216 −26 | `lopdf` 0.47 со своими крейтами шифрования, `windows-sys` у ядра, `lopdf` у приложения в dev |
| `Cargo.toml` | +3 −0 | `lopdf` 0.47 без default features в зависимостях воркспейса |
| `crates/livingdocs-core/Cargo.toml` | +9 −0 | `lopdf`; `windows-sys` 0.61 с фичами Job Object только для Windows |
| `crates/livingdocs-core/src/composer.rs` | +24 −6 | `DEFAULT_MAX_PDF_READING`, поле `max_pdf_reading`, срок на клиентский пакет, ограниченное чтение файла |
| `crates/livingdocs-core/src/document.rs` | +8 −4 | свой срок на PDF при открытии документа, поле `max_pdf_reading` в каталоге |
| `crates/livingdocs-core/src/lib.rs` | +2 −1 | `pub mod pdf`, `mod pdf_child` |
| `crates/livingdocs-core/src/pdf.rs` | +325 −4 | предпроверка `inspect`, публичные `Page` и `PdfProblem` с serde, `read` со сроком, `serve_child`, `read_in_child`, новые проблемы `Inflates`, `TooManyPages`, `Looped`, `Exhausted`, `TimedOut`, `OutOfTime` |
| `crates/livingdocs-core/src/pdf_child.rs` (новый) | +232 −0 | `ChildReader`: запуск, Job Object, потоки stdin и stdout, таймаут, проверка ответа |
| `crates/livingdocs-core/src/sync.rs` | +5 −1 | поле `max_pdf_reading` в двух сборках пакетов |
| `crates/livingdocs-core/tests/common/hostile_pdf.rs` (новый) | +198 −0 | сборщики бомб: flate, самоссылающаяся форма, цикл `/Parent`, веер форм, пустые отрисовки, упакованные строки, 1001 страница |
| `crates/livingdocs-core/tests/common/mod.rs` | +1 −0 | модуль `hostile_pdf` |
| `crates/livingdocs-core/tests/composer.rs` | +91 −2 | семь тестов враждебных PDF, поле `max_pdf_reading` |
| `crates/livingdocs-core/tests/pdf_reading_budget.rs` (новый) | +61 −0 | общий срок сборки на зависающем `.bat`-ребёнке |
| `docs/issues/NNN-mismatch-analysis-live-check.md` | +19 −0 | раздел «План» живой проверки, не закоммичен |
| `docs/issues/NNN-pdf-reader-followups.md` (новый) | +24 −0 | тикет на отложенное: кэш отказов, страницы в каталоге, WER, песочница, лимит вне Windows |
| `src-tauri/Cargo.toml` | +1 −0 | `lopdf` в dev-dependencies |
| `src-tauri/src/cli.rs` | +17 −3 | `Launch::PdfPages` для одного аргумента `pdf-pages` |
| `src-tauri/src/lib.rs` | +80 −3 | ветка `pdf-pages`, `read_pdfs_in_child` для окна и `sync`, ленивый `generate_context!`, юнит-тест связки |
| `src-tauri/tests/pdf_child.rs` (новый) | +178 −0 | семь тестов на настоящем exe и на `.bat`-заменителях |

### Решения

#### Дочерний процесс вместо достройки статической проверки
- **Почему:** Ревью нашло пять Critical в интерпретаторе `pdf-extract`: рекурсивные парсеры CMap и Type1, раскрытие `bfrange`, раздувание контента и состояния `q`, сборка шрифта на каждое имя, раздувание вывода ToUnicode. Отдельный процесс закрывает их все и ещё не найденные.
- **Отвергли:** Повторить в `inspect` проверки шрифтов и операторов: каждый новый путь интерпретатора требует новой проверки, обновление `pdf-extract` ломает соответствие.
- **Риск:** На не-Windows лимита памяти нет.

#### Ребёнок — тот же exe со скрытой командой
- **Почему:** Хук и окно уже запускают `livingdocs.exe`; бандл не меняется, тесты берут exe через `CARGO_BIN_EXE_livingdocs`.
- **Отвергли:** Отдельный бинарь-читатель рядом с приложением: его пришлось бы класть в бандл Tauri и искать при запуске.
- **Риск:** —

#### Старт по stdin вместо `CREATE_SUSPENDED`
- **Почему:** Ребёнок ничего не делает до stdin, а родитель пишет только после назначения в Job.
- **Отвергли:** `CREATE_SUSPENDED` и `ResumeThread`: стандартный `Child` не отдаёт хэндл главного потока.
- **Риск:** —

#### Глобальная настройка способа чтения, по умолчанию в процессе
- **Почему:** Шесть файлов тестов ядра читают PDF и остаются без изменений.
- **Отвергли:** Протащить читателя через `BuildContext` и сигнатуры синхронизации: десятки тестов меняются ради одной точки входа.
- **Риск:** Новая точка входа без `read_pdfs_in_child` читает без изоляции; связку окна и `sync` проверяет юнит-тест.

#### Общий срок на сборку в `BuildContext`
- **Почему:** Хук ждёт блокировку без предела; таймаут на файл без общего срока растягивает каждый ход на K×30 с.
- **Отвергли:** Только таймаут на файл; кэш отказов по хэшу отложен в тикет.
- **Риск:** Отклонённые PDF читаются заново на каждой синхронизации.

#### Бомбы собираются в тестах, а не лежат фикстурами
- **Почему:** В репозитории нет файлов-бомб; размер атаки задаётся параметром, RED-прогоны без лимита не кладут машину с 6 ГБ.
- **Отвергли:** PDF-фикстуры в `tests/fixtures/pdf`, как бриф.
- **Риск:** —

### Ошибки и разборы

#### Фильтр загрузки обнулял документ
- **Симптом:** thread 'client_pdf_whose_form_draws_itself_is_left_out' has overflowed its stack; проба: PROBE loaded 6 objects, pages {}
- **Причина:** `weigh_loaded` забирал объект через `mem::replace` на `Null`; для объектов из файла `lopdf` оставляет себе сам изменённый объект, поэтому `inspect` видел пустой документ и пропускал всё.
- **Исправление:** Возвращать копию объекта; отказ, если предпроверка не видит ни одной страницы.
- **Урок:** Проверка, которая ничего не видит, пропускает всё: пустой результат обхода должен давать отказ. Первая гипотеза про разбор `/X Do` без перевода строки была ложной и снята пробным тестом.

#### Builder `lopdf` не сжимает объектные потоки
- **Симптом:** docs/client/originals/packed.pdf — больше 20 МБ, файл пропущен
- **Причина:** `SaveOptions::builder()` ставит уровень сжатия 0, в отличие от `ObjectStreamConfig` по умолчанию.
- **Исправление:** `.compression_level(9)` в сборщике теста.

#### Таймаут не покрывал запись в stdin
- **Симптом:** left: Err(Exhausted) right: Err(TimedOut); finished in 19.41s
- **Причина:** 20 МБ писались в stdin до начала отсчёта; ребёнок, который не читает, блокировал родителя.
- **Исправление:** Запись и чтение в потоках `thread::scope`, по таймауту завершается весь Job.
- **Урок:** Таймаут на процесс должен начинаться до первого блокирующего вызова к нему.

#### Прогноз RED на скелете
- **Симптом:** test pdf_that_overflows_the_stack_kills_only_the_child ... ok
- **Причина:** Изоляцию от переполнения стека даёт сам отдельный процесс, лимит для этого не нужен.
- **Исправление:** Код выхода `0xC00000FD` подтверждён пробой; доказательство без изоляции — прежний тест composer, ронявший процесс.

### Проверка

- cargo test --workspace (dea03f3 + aef7926): 298 / 298
- cargo clippy --workspace --all-targets -D warnings: чисто
- cargo fmt --all -- --check: чисто
- node scripts/renumber.mjs --check (ветка до PR): тикеты и ADR `NNN` без номера
- GitHub Actions (aef7926): не проверен

Регрессионные тесты, написанные после кода, доказаны выключением своей защиты: без неё каждый падал с ожидаемым сообщением.

### Коммиты

- `59c5d6b` ⬆️ [#pdf-limits] Add lopdf 0.47 to bound client PDFs
- `2719984` 🐛 [#pdf-limits] Refuse client PDFs that would exhaust memory or the stack
- `08a6405` ⬆️ [#pdf-limits] Add windows-sys to cap the PDF reader's memory
- `dea03f3` 🐛 [#pdf-limits] Read client PDFs in a child process with a memory limit
- `aef7926` 📝 [#pdf-limits] Add the ticket for what the PDF reader reviews left open

### Ход сессии

1. **Живая проверка.** План для `NNN-mismatch-analysis-live-check.md` записан в тикет; вход в Gemini Notebook истёк, тикет отложен.
2. **Предпроверка.** Бюджеты распаковки, циклы, страницы на `lopdf` 0.47; четыре RED, два из них — `STATUS_STACK_OVERFLOW` всего бинаря тестов.
3. **Сбой фильтра.** Проверка видела пустой документ; исправлен контракт `FilterFunc`, добавлен отказ при нуле страниц, ещё два теста доказаны выключением защиты.
4. **Первое ревью.** `security-auditor` на opus: пять Critical в интерпретаторе `pdf-extract`. Предпроверка закоммичена как фильтр, выбран дочерний процесс.
5. **Ребёнок.** Команда `pdf-pages`, протокол JSON, Job Object, тесты на настоящем exe; бомбы `bfrange` и вложенности убивают только ребёнка.
6. **Зависание stdin.** Тест с `.bat`, который не читает stdin, показал 19 с блокировки; запись и чтение вынесены в потоки.
7. **Второе ревью.** Critical нет; общий срок сборки, завершение Job после выхода, один процесс, проверка ответа, ограниченное чтение, `flush`. Остальное — в тикет.
8. **Завершение.** Пять коммитов `59c5d6b..aef7926`, push в draft PR #11.

## Дальше

### Открытые вопросы

- **Отложенное по чтению PDF.** `NNN-pdf-reader-followups.md`: кэш отказов по SHA-256, страницы в `Catalog`, отчёты WER при нехватке памяти, restricted token, лимит памяти вне Windows.
- **Живое окно.** Чтение PDF через ребёнка в окне не проверено вживую; нужна копия `%APPDATA%\dev.livingdocs.desktop` и запуск окна с CDP.
- **Статус CI.** Прогон GitHub Actions на `aef7926` не проверен.
- **Следующий тикет.** `NNN-mismatch-analysis-live-check.md` ждёт входа в Gemini Notebook; «План» в тикете не закоммичен.

### Закрыто

- **Распакованный объём PDF** (2026-11-17)

### Ссылки

- Тикет: `docs/issues/NNN-pdf-reader-followups.md`
- Тикет: `docs/issues/NNN-mismatch-analysis-live-check.md`
- Spec: `docs/specs/mismatch-analysis.md`
