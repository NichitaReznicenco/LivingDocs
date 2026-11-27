# Тикет 043: новый документ по итогам обсуждения

**Дата:** 2026-11-27 · **Проект:** LivingDocs-journal043 · docs/journal-new-document-from-discussion · PR #56 — слит · Тикет 043 — done

- **Коммиты:** 2 (с 25f0b2d)
- **Файлы:** 19
- **Строки:** +1932 −101
- **Тесты черновика:** 0 → 19 (tests/discussion_draft.rs)
- **Тесты Tauri:** 77 → 81 (cargo test -p livingdocs --lib)
- **vitest:** 131 → 140 (npm test)
- **Находки ревью:** 9 из 10 (исправлены до коммита; PDF-двойник — в 045)

## Итог

- Кнопка «Оформить документ»: блокнот одним вопросом пишет новый `.md` по всем репликам обсуждения, окно показывает его целиком до записи.
- Сноски черновика превращаются в раздел «Источники» с точными строками (`путь:с-по`, для PDF — файл и страница); сноски в коде и метки ссылок не трогаются.
- Документ пишется только туда, откуда его заберёт синхронизация: `docs/*.md`, `docs/adr`, `docs/specs`, `docs/issues`, `docs/client/**` без `originals/`.
- «Записать» не затирает файл, появившийся после оформления, и не оставляет половину файла; в обсуждении остаётся отметка «Оформлен документ `путь`».
- Оформление проходит шлюз согласия, запись — нет; новый вид ошибки команд `refused`.
- Привязка сноски к точным строкам вынесена из анализа в общий модуль `citing`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Задать в чате вопрос-другой, чтобы в обсуждении были договорённости.
2. Нажать «Оформить документ», ввести путь нового `.md` (например `docs/decision.md`), нажать «Оформить».
3. Прочитать черновик: текст, раздел «Источники», предупреждения сверху.
4. «Записать» кладёт файл в проект; «Доработать» возвращает в обсуждение и сохраняет путь; «Отказаться» закрывает без изменений.
5. Файл виден изменённым в «Файлах проекта»; коммит и синхронизация — за человеком или автосинхронизацией.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Чат проекта | итог обсуждения оставался текстом в окне | «Оформить документ» превращает его в новый `.md` проекта |
| Ошибки команд | семь видов | добавлен `refused` — отказ пути, записи или предела |
| Лента обсуждения | только вопросы и ответы | ещё отметки оформленных документов |

### Ограничения

- Только новый файл: существующий документ даёт отказ «уже есть» (обновление — 045).
- Предел запроса 100 000 знаков временный; подберёт живая проверка 046.
- Новый `F-001.md` рядом с `F-001.pdf` вытеснит PDF из блокнота без предупреждения (045).
- Фейковый провайдер цитирует строки по совпадению слов: сноска на заголовок пакета остаётся «без точных строк».

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `citing` — сноски и точные строки жили внутри анализа → общий модуль для анализа и черновика
- [новое] Модуль `draft_path` — правила пути черновика, повторяются при записи
- [новое] `discussion::draft_document` и `write_draft` — черновик документа и его запись с отметкой в обсуждении
- [изменено] `RemarkKind` — `question`, `answer` → ещё `document`: путь записанного документа
- [изменено] `SyncError` и `ErrorKind` — `Refused`, `DocumentNotWritten`; в окно — `refused`

**Код**

- [новое] Команды Tauri `draft_document`, `write_draft` — оформление проходит `require_consent`, запись — нет
- [новое] `DraftModal` и форма пути в `ChatPanel` — просмотр, отметка в ленте, обновление «Файлов проекта»
- [рефакторинг] `report_files::place_label` — своё форматирование места → `citing::lines_label`, общий формат с «Источниками»

### Как это работает

Окно вызывает `draft_document`: команда проверяет согласие, ядро проверяет путь (`draft_path::checked_new`), читает обсуждение, собирает запрос из реплик по порядку, прогоняет его через `secrets::redact` и сверяет длину с пределом — всё до вызова блокнота.

Ответ блокнота разбирается в `with_sources`: `prose_marks` находит сноски только в прозе, `without_footnotes` их убирает, а каждая сноска через `citing::cited_lines` и `Catalog` привязывается к строкам файла — та же сверка цитат, что у мест анализа.

Черновик возвращается в окно с `base_hash: null` («файла не было»). `write_draft` проверяет путь заново, читает обсуждение, сверяет хеш с диском и кладёт файл через временный `.<имя>.livingdocs.tmp` и `hard_link`, затем дописывает отметку `document` в обсуждение.

#### функция `draft_document` — `crates/livingdocs-core/src/discussion.rs`

```
pub fn draft_document(root: &Path, path: &str, provider: &dyn NotebookProvider, manifests: &FileManifestStore, discussions: &FileDiscussionStore) -> Result<DocumentDraft, SyncError>
```

Порядок задуман так, чтобы ни один отказ не стоил вопроса блокноту: путь, чтение обсуждения, сборка запроса и предел идут до `provider.ask`. Старые ответы теряют сноски — блокнот увидел бы номера без ссылок.

Предупреждение об устаревшем блокноте берётся из `notebook_freshness`: `Stale` — после синхронизации есть новые коммиты.

#### функция `with_sources` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn with_sources(root: &Path, answer: &Answer, manifest: &Manifest) -> Result<String, SyncError>
```

`Catalog` компонуется только если сноски есть: сборка читает все пакеты и PDF через дочерний процесс. Раздел «Источники» появляется, только если хоть одна сноска нашла ссылку — иначе остался бы пустой заголовок (находка ревью).

```rust
let numbers = citing::prose_footnotes(&answer.text, last);
let text = citing::without_footnotes(&answer.text);
if numbers.is_empty() {
    return Ok(text);
}
let catalog = Catalog::load(root)?;
let sources: Vec<String> = numbers
    .into_iter()
    .filter_map(|number| source_line(number, &answer.references, manifest, &catalog))
    .collect();
if sources.is_empty() {
    return Ok(text);
}
```

#### функция `prose_marks` — `crates/livingdocs-core/src/citing.rs`

```rust
fn prose_marks(text: &str) -> Vec<Mark<'_>>
```

Идёт по строкам, пропускает блоки ```/~~~ и inline-код (пары обратных кавычек), а метку считает сноской, только если перед `[` нет `]` (ссылка `[text][2]`) и после нет `:` (определение `[2]: url`). Без этого `items[0]` в коде терял индекс.

Анализ по-прежнему пользуется простым `footnotes`: тикет требовал не менять его поведение.

```rust
let code = inline_code(line);
for found in FOOTNOTE_MARKS.captures_iter(line) {
    let whole = found.get(0).expect("a match has its whole");
    let bracket = whole.start() + whole.as_str().find('[').unwrap_or(0);
    let in_code = code.iter().any(|span| span.contains(&bracket));
    let link_label = line[..bracket].ends_with(']');
    let definition = line[whole.end()..].starts_with(':');
    if in_code || link_label || definition {
        continue;
    }
```

#### функция `plain_name` — `crates/livingdocs-core/src/draft_path.rs`

```rust
fn plain_name(part: &str) -> bool
```

Каждая часть пути должна значить для Windows то же, что напечатано, и не прятаться от компоновщика: `originals.` Windows читает как `originals`, `x:y.md` — как поток NTFS, `.drafts` компоновщик пропускает. Сравнение с `docs/client/originals` идёт без учёта регистра, разрешённые папки — точно.

```rust
let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
!part.starts_with('.')
    && !part.ends_with(['.', ' '])
    && !part.contains(|ch: char| RESERVED_CHARS.contains(&ch) || ch.is_control())
    && !DEVICE_NAMES.contains(&stem.trim_end())
```

#### функция `write_document` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn write_document(target: &Path, bytes: &[u8], new: bool) -> io::Result<()>
```

Новый файл встаёт на место через `hard_link`, который отказывает с `AlreadyExists`, а не заменяет файл, появившийся между проверкой хеша и записью; `rename` заменил бы его молча. Без жёстких ссылок (FAT) — откат на `rename`.

Временное имя начинается с точки: компоновщик его пропускает, и оно не совпадёт с пользовательским `decision.md.tmp`, который прежний `write_new` удалил бы.

```rust
let temp = dir.join(format!(".{name}.livingdocs.tmp"));
write_new(&temp, bytes)?;
let placed = if new {
    match fs::hard_link(&temp, target) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => fs::rename(&temp, target),
        linked => linked.and_then(|()| fs::remove_file(&temp)),
    }
} else {
    fs::rename(&temp, target)
};
```

#### функция `AppState::draft_document` — `src-tauri/src/commands.rs`

```rust
fn draft_document(&self, root: &Path, path: &str) -> Result<DocumentDraft, CommandError>
```

Шлюз согласия стоит внутри `with_provider` с тем же выбором провайдера, что и вызов, поэтому настоящий провайдер без согласия получает `no_consent` раньше, чем ищется программа CLI. Блокировку синхронизации команда не берёт, как и вопрос в чате.

```rust
self.with_provider(|provider, manifests, choice| {
    self.require_consent(root, choice)?;
    let discussions = self.discussions_for(choice);
    discussion::draft_document(root, path, provider, manifests, &discussions)
        .map_err(CommandError::from)
})
```

#### компонент `DraftModal` — `src/DraftModal.tsx`

```
export function DraftModal({ shown, onWrite, onRework, onDiscard }: { shown: ShownDraft; onWrite: () => void; onRework: () => void; onDiscard: () => void; })
```

Показывает черновик целиком, предупреждения и отказ записи; пока идёт запись, кнопки неактивны. Состояние черновика сбрасывается только при смене папки, а не при перечитывании обсуждения — иначе ответ на вопрос закрыл бы открытый просмотр.

### Затронутые модули

```mermaid
flowchart LR
  UI[ChatPanel + DraftModal]:::touched --> API[api.ts]:::touched
  API --> CMD[commands.rs]:::touched
  CMD --> DISC[discussion]:::touched
  DISC --> PATH[draft_path]:::touched
  DISC --> CIT[citing]:::touched
  CIT --> DOC[document::Catalog]
  ANA[analysis]:::touched --> CIT
  REP[report_files]:::touched --> CIT
  DISC --> PROV[NotebookProvider]
  classDef touched stroke-width:2px
```

### Оформление и запись

```mermaid
sequenceDiagram
  participant W as Окно
  participant C as commands
  participant D as discussion
  participant N as Блокнот
  W->>C: draft_document(root, path)
  C->>C: require_consent
  C->>D: draft_document
  D->>D: путь, реплики, redact, предел
  D->>N: ask(запрос)
  N-->>D: текст со сносками
  D->>D: «Источники» по Catalog
  D-->>W: DocumentDraft (base_hash null)
  W->>C: write_draft(root, draft)
  C->>D: путь заново, обсуждение, хеш
  D->>D: .tmp + hard_link, отметка document
  D-->>W: ok
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +9 −51 | сноски и места через `citing` |
| `crates/livingdocs-core/src/citing.rs` (новый) | +189 −0 | сноски, сноски прозы, привязка к строкам, подпись места |
| `crates/livingdocs-core/src/discussion.rs` | +217 −4 | черновик, «Источники», запись, отметка `document` |
| `crates/livingdocs-core/src/draft_path.rs` (новый) | +115 −0 | правила пути черновика и имён частей |
| `crates/livingdocs-core/src/lib.rs` | +2 −0 | модули `citing`, `draft_path` |
| `crates/livingdocs-core/src/report_files.rs` | +2 −5 | подпись места через `citing::lines_label` |
| `crates/livingdocs-core/src/sync.rs` | +5 −0 | `SyncError::Refused`, `DocumentNotWritten` |
| `crates/livingdocs-core/tests/discussion_draft.rs` (новый) | +664 −0 | 19 тестов: пути, запрос, «Источники», запись, регрессии ревью |
| `docs/issues/043-new-document-from-discussion.md` | +42 −12 | «План», решения, критерии, `Status: done` |
| `docs/specs/summary-and-discussion.md` | +1 −1 | правило путей: только пакуемые |
| `docs/user-guide.md` | +4 −0 | раздел об оформлении документа |
| `src-tauri/src/commands.rs` | +149 −1 | команды и `ErrorKind::Refused`, 4 теста |
| `src-tauri/src/lib.rs` | +2 −0 | регистрация команд |
| `src/App.css` | +83 −0 | форма, отметка, просмотр |
| `src/ChatPanel.test.tsx` | +160 −1 | 9 тестов оформления |
| `src/ChatPanel.tsx` | +182 −22 | кнопка, форма пути, отметка в ленте, блокировка «Нового обсуждения» |
| `src/DraftModal.tsx` (новый) | +76 −0 | просмотр черновика |
| `src/SyncPanel.tsx` | +8 −1 | перечитывание «Файлов проекта» после записи |
| `src/api.ts` | +22 −3 | `DocumentDraft`, `draftDocument`, `writeDraft`, вид `refused` |

### Решения

#### Только пути, которые попадают в пакеты
- **Почему:** `docs/notes/…` компоновщик не пакует: файл не увидели бы ни блокнот, ни «Файлы проекта», и демо тикета не прошло бы.
- **Отвергли:** любой `docs/**/*.md`, как в тикете; он же с предупреждением
- **Риск:** —

#### Отметка ставится при «Записать»
- **Почему:** после «Отказаться» обсуждение не должно помнить документ, которого нет.
- **Отвергли:** отметка при оформлении
- **Риск:** —

#### Один новый вид ошибки `refused`
- **Почему:** окно отличает отказ (оставить просмотр открытым) от сбоя; сообщение без префикса «Внутренняя ошибка».
- **Отвергли:** существующий `internal`
- **Риск:** —

#### `hard_link` для нового файла
- **Почему:** закрывает окно между проверкой хеша и записью: файл, появившийся в эту секунду, не затирается.
- **Отвергли:** `rename` после проверки хеша
- **Риск:** на ФС без жёстких ссылок — откат на `rename` с прежним окном

#### Анализ остаётся на прежнем `footnotes`
- **Почему:** тикет требовал тесты анализа без правок ожиданий; пропуск кода нужен только тексту документа.
- **Отвергли:** общий `prose_footnotes` для анализа и черновика
- **Риск:** —

#### Предел 100 000 знаков
- **Почему:** вопрос уходит в CLI через stdin, ограничений argv нет; число — заглушка до живого блокнота.
- **Отвергли:** 50 000 знаков
- **Риск:** реальный предел блокнота неизвестен до 046

### Ошибки и разборы

#### Python испортил экранирование в Rust
- **Симптом:** no "только текстом документа в Markdown" in the request — в тексте запроса серии пробелов
- **Причина:** замены через `python - <<'EOF'` обработали `\n`, `\t` и перенос `\` в строках Python до записи файла
- **Исправление:** правки Rust — только Edit или `cat >> <<'EOF'`
- **Урок:** в память: no-python-for-rust-edits

#### Фоновые прогоны сняты из-за памяти
- **Симптом:** process didn't exit successfully: … livingdocs-cli.rs … (exit code: 0xc0000142, STATUS_DLL_INIT_FAILED)
- **Причина:** rust-analyzer этой сессии поднимался заново до 0,9–1,8 ГБ, линковка тестового бинарника Tauri не помещалась в 6 ГБ
- **Исправление:** гасить rust-analyzer этой сессии (проверив родителя) перед каждым тяжёлым прогоном; перезапуск по слову пользователя
- **Урок:** rust-analyzer возвращается после каждого открытия `.rs`

#### Ожидание точных строк от фейкового провайдера
- **Симптом:** "- [1] Глоссарий домена — без точных строк" вместо "`CONTEXT.md:3-3`"
- **Причина:** длинный запрос оформления сильнее совпадает с заголовком пакета, чем со строкой файла
- **Исправление:** тест Tauri проверяет форму JSON; точные строки доказаны в ядре заготовленными цитатами

#### clippy на `chunks_exact`
- **Симптом:** error: using `chunks_exact` with a constant chunk size
- **Причина:** новая проверка `chunks_exact_to_as_chunks`
- **Исправление:** `as_chunks::<2>()`

### Проверка

- cargo test --workspace -j 1 (после фиксов ревью): все наборы 0 failed
- npm test: 140 / 140
- cargo clippy -D warnings: exit 0
- cargo fmt --check, tsc --noEmit: exit 0
- renumber --check: номера в порядке
- /code-review high: 10 находок, 9 исправлены
- Демо в живом окне (CDP, фейковый провайдер): 5 шагов + перезагрузка

Демо: черновик `docs/decision.md` с тремя привязанными сносками (строки сверены с файлами), запись, отметка в ленте, «изменён» в «Файлах проекта», отказы `docs/client/originals/x.md` и `src/x.md`.

### Коммиты

- `ace6de1` ✨ [#new-document-from-discussion] Draft a new document from the discussion
- `86bfc63` 🔀 Merge pull request #56 from NichitaReznicenco/feat/new-document-from-discussion

### Ход сессии

1. **План.** «План» в тикете; решения: пути из пакетов, отметка при записи, `refused`, предел 100 000.
2. **Префакторинг.** сноски и точные строки — в `citing`; тесты анализа 54/54 без правок.
3. **Ядро.** TDD по шагам 2–9: путь, запрос, «Источники», запись с отметкой.
4. **Tauri и окно.** команды с шлюзом согласия, `DraftModal`, форма пути, отметка в ленте.
5. **Ревью.** `/code-review high`: регистр и точки в путях, гонка записи, сноски в коде, пустые «Источники» и др.
6. **Демо.** `tauri dev` в worktree, CDP; поправлена вёрстка кнопок просмотра.
7. **Завершение.** коммит `ace6de1`, PR #56 слит, worktree и ветка убраны, exe хука пересобирается.

## Дальше

### Открытые вопросы

- **PDF-двойник при новом документе.** Новый `F-001.md` рядом с `F-001.pdf` вытесняет PDF из блокнота без предупреждения — в 045 вместе с предупреждением о двойнике.
- **Тикеты 044 и 045.** 044 (сводка) разблокирован 042; 045 (обновление существующего документа) разблокирован этим тикетом.
- **Предел запроса.** `MAX_DRAFT_REQUEST_CHARS = 100_000` — заглушка до живой проверки 046.

### Ссылки

- Тикет: `docs/issues/043-new-document-from-discussion.md`
- Spec: `docs/specs/summary-and-discussion.md`
- ADR: `docs/adr/0006-discussion-document-written-by-notebook.md`
