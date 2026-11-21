# Документация заказчика и описание проекта в блокноте

**Дата:** 2026-11-16 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, ветка запушена · NNN-client-docs-package — done

- **Коммиты:** 3 (с 3a62251)
- **Файлы:** 29
- **Строки:** +936 −143
- **Тесты Rust:** 226 → 242 (cargo test --workspace)
- **Тесты окна:** 89 / 89 (npm test)
- **Коммиты:** 3 (✨ ♻️ 📝)

## Итог

- Блокнот получает два новых пакета: «Документация заказчика» из `docs/client/**/*.md` и «Описание проекта» из `docs/*.md`.
- У пакета появился третий вид — «документация заказчика», наравне с документацией и кодом.
- Вид приходит из ядра в итог синхронизации, «Файлы проекта», цитаты и модалку документа; окно больше не угадывает его по префиксу «Код: ».
- Сноска на документацию заказчика — свой цвет и подпись; строка «Сверка» показывается при двух и более видах.
- PDF, стили и шаблоны заявок в пакет не попадают; без `docs/client/` пакет пропускается с причиной «нет docs/client».
- Живое окно на `D:\LivingDocs` показало метки «заказчик» в дереве и открыло `docs/client/project.md` с меткой «документация заказчика».

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
cargo test -p livingdocs-core --test composer
npx vitest run src/ChatPanel.test.tsx
```

### Проверить по шагам

1. Открыть папку проекта: в «Файлах проекта» у `docs/client/…` стоит метка «заказчик», у `docs/*.md` — «док».
2. Кликнуть по файлу заказчика: модалка показывает его с меткой «документация заказчика».
3. Синхронизировать и спросить блокнот о требованиях заказчика: сноска на его документы — оранжевая, с подписью «документация заказчика».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Каталог пакетов | до пяти пакетов документации и пакеты кода | плюс «Описание проекта» и «Документация заказчика», перед кодом |
| Строка «Сверка» | только при паре «документация ↔ код» | при любых двух и более видах |
| Итог синхронизации | имя пакета и причина | метка вида перед именем |

### Ограничения

- PDF заказчика не читаются — отдельный тикет `NNN-client-pdf.md`.
- Без разрешения в `.livingdocs.json` настоящий провайдер пакеты не получает.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] `PackageKind { Docs, Client, Code }` в `package.rs` — `DocumentKind` в `document.rs` и угадывание по префиксу в окне → один вид, вычисляется ядром по имени пакета
- [изменено] Поле `kind` в `PackageSummary`, `PackageFiles`, `Citation`, `DocumentView` — вид знала только модалка → вид идёт в окно по IPC во всех четырёх ответах

**Код**

- [новое] Пакеты `description` и `client` в `composer.rs` — `docs/*.md` и рекурсивный обход `docs/client` без ссылок и скрытых папок
- [изменено] Строка «Сверка» в `ChatPanel.tsx` — жёсткая пара docs ↔ code → `COMPARED_KINDS` и порог «два вида»
- [новое] `src/kinds.ts` — `KIND_NAMES` в `DocumentModal.tsx`, `KIND_MARKS` в `ProjectFiles.tsx` → обе таблицы в одном модуле
- [рефакторинг] `PackageSummary::new`, `PackageFiles::new`, общий `write` в `tests/common`
- [удалено] Лимит глубины `MAX_CLIENT_DEPTH` — файлы глубже восьмого уровня молча терялись → обход без лимита

### Как это работает

Компоновщик собирает каталог по порядку: обзор, глоссарий, ADR, история, спеки и тикеты, затем «Описание проекта» и «Документация заказчика», затем код. Оба новых пакета размечаются строкой `=== файл: … ===`, делятся на части и проходят вырезание секретов тем же путём `read_and_assemble`, что и остальные.

Вид пакета ядро выводит из имени в `PackageKind::of`, а не хранит в `Package`: итог синхронизации называет и удалённые пакеты, от которых в манифесте остался только ключ. Части «Документация заказчика (часть i из n)» узнаются по общему с компоновщиком префиксу `PART_SUFFIX_START`.

Окно читает `kind` из ответа ядра и красит сноски, цитаты, метки дерева и итога через `KIND_NAMES` и `KIND_MARKS` из `src/kinds.ts`. Запись фоновой синхронизации, сделанная до обновления, читается: `kind` у `PackageSummary` идёт с `#[serde(default)]` и до следующей синхронизации показывает «документация».

#### тип `PackageKind` — `crates/livingdocs-core/src/package.rs`

```rust
pub enum PackageKind { Docs, Client, Code }
```

Вид вычисляется только по имени, поэтому он есть и у пакета, который существует лишь как ключ манифеста — например, у удалённого.

Части клиентского пакета узнаются по префиксу `PART_SUFFIX_START`; компоновщик строит имя части из той же константы, так что формат имени и распознавание не разъедутся.

```rust
pub fn of(package: &str) -> Self {
    if package.starts_with(CODE_PACKAGE_PREFIX) {
        Self::Code
    } else if package == CLIENT_PACKAGE_NAME
        || package
            .strip_prefix(CLIENT_PACKAGE_NAME)
            .is_some_and(|rest| rest.starts_with(PART_SUFFIX_START))
    {
        Self::Client
    } else {
        Self::Docs
    }
}
```

#### функция `client` — `crates/livingdocs-core/src/composer.rs`

```rust
fn client(ctx: &BuildContext) -> Vec<PackageOutcome>
```

Три причины пропуска в порядке проверки: `docs/client` — ссылка, папки нет, в папке нет `.md`. Файлы сортируются по полному пути, поэтому порядок в пакете не зависит от порядка обхода.

```rust
if !stays_inside(ctx.repo, CLIENT_DIR) {
    return vec![skipped(CLIENT_PACKAGE_NAME, &linked_reason(CLIENT_DIR))];
}
if !ctx.repo.join(CLIENT_DIR).is_dir() {
    return vec![skipped(CLIENT_PACKAGE_NAME, "нет docs/client")];
}
let mut files = markdown_tree(ctx.repo, CLIENT_DIR);
if files.is_empty() {
    return vec![skipped(CLIENT_PACKAGE_NAME, "нет .md в docs/client")];
}
files.sort();
```

#### функция `markdown_tree` — `crates/livingdocs-core/src/composer.rs`

```rust
fn markdown_tree(root: &Path, dir: &str) -> Vec<String>
```

Рекурсия по `entry_names`, который берёт тип записи без перехода по ссылке: папка-ссылка не считается папкой, поэтому обход не выходит из корня и не зацикливается. Лимит глубины поэтому не нужен — его сняли после ревью.

```rust
let mut files = markdown_files(root, dir);
for folder in entry_names(root, dir, fs::FileType::is_dir) {
    if !folder.starts_with('.') {
        files.extend(markdown_tree(root, &format!("{dir}/{folder}")));
    }
}
files
```

#### функция `comparisonLine` — `src/ChatPanel.tsx`

```ts
function comparisonLine(citations: Citation[]): string | null
```

Номера сносок каждого вида дедуплицируются и сортируются; источник вне проекта (`kind: null`) не входит ни в одну сторону. Строка появляется, только когда сторон хотя бы две.

```ts
const sides = COMPARED_KINDS.map((kind) => [kind, numbers(kind)] as const).filter(([, cited]) => cited !== "");
if (sides.length < 2) return null;
return `Сверка: ${sides.map(([kind, cited]) => `${KIND_NAMES[kind]} ${cited}`).join(" ↔ ")}`;
```

### Затронутые модули

```mermaid
flowchart LR
  composer[composer]:::touched --> package[package: PackageKind]:::touched
  package --> sync[sync / reconcile]:::touched
  package --> chat[chat]:::touched
  package --> document[document]:::touched
  sync --> ipc[commands.rs / api.ts]:::touched
  chat --> ipc
  document --> ipc
  ipc --> kinds[kinds.ts]:::touched
  kinds --> ui[ChatPanel / ProjectFiles / SyncPanel / DocumentModal]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +2 −2 | вид у «Пакета» и «Сноски» |
| `README.md` | +2 −2 | новые пакеты и виды сносок |
| `crates/livingdocs-core/src/chat.rs` | +4 −1 | `kind` у цитаты |
| `crates/livingdocs-core/src/composer.rs` | +53 −6 | пакеты «Описание проекта» и «Документация заказчика», рекурсивный `markdown_tree` |
| `crates/livingdocs-core/src/document.rs` | +5 −20 | `DocumentKind` заменён на `PackageKind` |
| `crates/livingdocs-core/src/package.rs` | +37 −0 | `PackageKind`, константы имён `CODE_PACKAGE_PREFIX`, `CLIENT_PACKAGE_NAME`, `PART_SUFFIX_START` |
| `crates/livingdocs-core/src/reconcile.rs` | +2 −2 | итог строится через `PackageSummary::new` |
| `crates/livingdocs-core/src/sync.rs` | +40 −16 | `kind` в `PackageSummary` (с `serde(default)`) и `PackageFiles`, конструкторы `new` |
| `crates/livingdocs-core/tests/chat.rs` | +80 −0 | вид цитаты пакета заказчика и его части |
| `crates/livingdocs-core/tests/common/mod.rs` | +7 −0 | общий хелпер `write` |
| `crates/livingdocs-core/tests/composer.rs` | +207 −1 | состав, разметка, пропуски, секреты, части, глубина и ссылка `docs/client` |
| `crates/livingdocs-core/tests/open_document.rs` | +56 −13 | документ заказчика с отмеченным NFR-003, PDF не открывается |
| `crates/livingdocs-core/tests/project_files.rs` | +49 −1 | вид и файлы новых пакетов в списке |
| `crates/livingdocs-core/tests/sync.rs` | +123 −1 | вид в итоге, пропуск без `docs/client`, удалённый пакет, чтение записи без `kind` |
| `docs/architecture.md` | +5 −5 | `PackageKind` в `package`, метки в `ProjectFiles` и `ChatPanel` |
| `docs/how-it-works.md` | +7 −3 | таблица пакетов, вид пакета, «Сверка» |
| `docs/issues/NNN-client-docs-package.md` | +43 −9 | «План», `Status: done`, критерии отмечены |
| `docs/user-guide.md` | +4 −4 | метки вида и сноски трёх видов |
| `src-tauri/src/commands.rs` | +6 −5 | ожидания JSON с `kind` в тестах команд |
| `src/App.css` | +20 −0 | цвет `--client` для меток, сносок и цитат |
| `src/ChatPanel.test.tsx` | +102 −2 | сноска третьего вида, «Сверка» на три, два и один вид, модалка заказчика |
| `src/ChatPanel.tsx` | +13 −17 | вид из `citation.kind`, «Сверка» по `COMPARED_KINDS` |
| `src/DocumentModal.tsx` | +1 −5 | подпись вида из `kinds.ts` |
| `src/ProjectFiles.test.tsx` | +12 −4 | метка «заказчик» в дереве |
| `src/ProjectFiles.tsx` | +5 −6 | метка вида из `item.kind` |
| `src/SyncPanel.test.tsx` | +29 −13 | метка вида у пропущенного пакета |
| `src/SyncPanel.tsx` | +3 −1 | метка вида в итоге синхронизации |
| `src/api.ts` | +8 −4 | тип `PackageKind` и поле `kind` в четырёх типах IPC |
| `src/kinds.ts` (новый) | +11 −0 | таблицы `KIND_NAMES` и `KIND_MARKS` |

### Решения

#### Вид пакета — по имени, в ядре
- **Почему:** итог синхронизации называет удалённые пакеты, от которых остался только ключ манифеста; вид нужен и им
- **Отвергли:** поле `kind` в `Package` и `PackagePlan` — у удалённого пакета его неоткуда взять; угадывание в окне по префиксу — три копии правила
- **Риск (закрыт):** смена формата имени части ломает распознавание — закрыто общей константой `PART_SUFFIX_START` и тестом на часть

#### `serde(default)` у `kind` в `PackageSummary`
- **Почему:** запись фоновой синхронизации читается обратно; старая запись без `kind` не должна пропасть
- **Отвергли:** обязательное поле — окно потеряло бы последний итог хука до следующей синхронизации
- **Риск:** до следующей синхронизации пакеты старой записи показаны как «документация»

#### «Сверка» при двух и более видах
- **Почему:** анализ сверяет три слоя попарно; ответ «заказчик ↔ код» без документации — тоже сверка
- **Отвергли:** строка только при всех трёх видах — пропала бы самая частая пара
- **Риск:** —

#### Обход `docs/client` без лимита глубины
- **Почему:** тикет требует все `.md` со вложенными папками; ссылки не проходятся, цикла нет
- **Отвергли:** `MAX_CLIENT_DEPTH = 8` — документ глубже молча пропадал
- **Риск:** —

### Ошибки и разборы

#### Python-heredoc съел `\n` в тесте
- **Симптом:** строковый литерал `"# Руководство` разорван переводом строки в `tests/composer.rs`
- **Причина:** правка через `python - <<'EOF'` с `\n` внутри заменяемого текста прошла через Bash
- **Исправление:** литерал восстановлен инструментом Edit
- **Урок:** текст с обратными слэшами — только через Edit или Write

#### CDP-скрипт не нашёл поле папки
- **Симптом:** TypeError: Illegal invocation
- **Причина:** селектор `#root` попал в корневой `div` React, а не в `input`
- **Исправление:** селектор `#project-root`

#### Лимит глубины найден ревью
- **Симптом:** expected ready "Документация заказчика", got Skipped { … reason: "нет .md в docs/client" }
- **Причина:** `MAX_CLIENT_DEPTH = 8` добавлен без требования
- **Исправление:** тест на десятый уровень, лимит снят

### Проверка

- cargo test --workspace (после ♻️): 242 / 242
- npm test (после ♻️): 89 / 89
- npm run test:scripts: 18 / 18
- cargo clippy -D warnings: чисто
- cargo fmt --check: чисто
- tsc --noEmit: 0 ошибок
- /review (sonnet): Standards: 4 запаха → ♻️; Spec: 1 расхождение → исправлено
- Живое окно (CDP): метки дерева и модалка заказчика
- Демо 2–3 на Gemini Notebook: не проверено
- CI на b0626e4: не проверен

Baseline на 3a62251: cargo test --workspace 226 / 226. RED наблюдался на шагах компоновщика, вида в ядре и окна; на Tauri-слое отдельного RED не было — менялись только ожидания JSON.

### Коммиты

- `f142648` ✨ [#client-docs-package] Send client docs and project description to the notebook
- `f1bb720` ♻️ [#client-docs-package] Gather kind labels and test helpers in one place
- `b0626e4` 📝 [#client-docs-package] Mark the client docs ticket done

### Ход сессии

1. **План.** «План» в тикете: швы `compose`, `sync_project`/`project_files`, `ask_project`, `open_citation`/`open_file`, компоненты окна; 7 решений согласованы.
2. **Компоновщик.** RED 8 тестов → пакеты `description` и `client` → 25 / 25.
3. **Вид в ядре.** каркас `PackageKind` → RED 9 тестов `left: Docs, right: Client` → распознавание клиентского пакета и частей.
4. **Окно.** RED 6 тестов `Unable to find …` → `kind` из IPC, третий цвет, «Сверка» на N видов.
5. **Ревью.** `/review` на sonnet: лимит глубины снят по RED-тесту, остальные находки проверены по коду.
6. **Коммиты.** ✨ `f142648`, ♻️ `f1bb720`, 📝 `b0626e4`, ветка запушена.
7. **Живое окно.** `tauri dev` + CDP: метки «заказчик» и «док» в дереве, модалка `docs/client/project.md`; процессы остановлены, `settings.json` совпал с бэкапом.

## Дальше

### Открытые вопросы

- **Пересобрать `livingdocs.exe`.** Stop-хук синхронизирует старым каталогом пакетов, без новых пакетов и вида.
- **Демо 2–3 на Gemini Notebook.** Вопрос «Что заказчик требует о конфиденциальности?» и сноска на `docs/client/project.md` — нужны вход и разрешение на отправку.
- **Статус CI.** Прогон GitHub Actions на `b0626e4` не проверен.
- **Следующий тикет.** `NNN-client-pdf.md` — чтение PDF заказчика.

### Закрыто

- **Заявки заказчика как пакет** (2026-11-13)
- **Компоновщик и `docs/`** (2026-11-11)

### Ссылки

- Тикет: `docs/issues/NNN-client-docs-package.md`
- Spec: `docs/specs/mismatch-analysis.md`
