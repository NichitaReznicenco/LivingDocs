# Карточка ленты по макету: имя файла, кольцо этапов, переименование

**Дата:** 2026-12-14 · **Проект:** LivingDocs-083 · feat/feed-card-by-mockup · Тикет 083 — done · Тикет 089 — создан, needs-triage · Ветка feat/feed-card-by-mockup — не закоммичена

- **Коммиты:** 0 (с 6b54f5c)
- **Файлы:** 28
- **Строки:** +1807 −155
- **Rust-тесты:** 926 passed (cargo test --workspace -j 1)
- **Тесты окна:** 490 → 502 (vitest, 17 файлов)
- **Находки ревью:** 6 → 0 (/code-review high)

## Итог

- У карточки медиа под видом — имя файла, полное — в подсказке; у всех видов `aria-label` «Открыть: <вид> <имя>».
- Карточка «создаётся…» и значок на свёрнутой ленте обведены кольцом из трёх дуг — `progressbar` с этапом; линия из отрезков 068 убрана.
- «Переименовать» в меню карточки: окно с полем без расширения, строкой «Файл переименуется: …» и причиной отказа; файл переименовывается на диске для любого вида.
- Лента и `latest_report` узнают переименованное: медиа по расширению, сводку по «Составлена:», сверку по паре `.md` + `.json`.
- Чаты обоих провайдеров, вкладка документа, плеер подкаста и открытые сводка, сравнение, медиа следуют за новым путём.
- Отмена создания вынесена в тикет 089 с фактами из кода: у вызовов блокнота нет `Cancel`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npx vite --port 1431 --strictPort
npm run tauri dev
```

### Проверить по шагам

1. Нажать «Видео» в ленте «Создать»: вверху «Сегодня» карточка с кольцом из трёх дуг; текущая дуга пульсирует, подпись «шаг N из 3 · <этап>».
2. Свернуть ленту: значок видео на полосе обведён тем же кольцом.
3. Правый клик по карточке → «Переименовать»: в поле имя без расширения, ниже — какой файл переименуется.
4. Ввести имя другого файла той же папки → «В <папка> уже есть «<имя>» — выберите другое», окно остаётся открытым.
5. Ввести новое имя и Enter → карточка показывает новое имя, открытая вкладка документа или плеер подкаста переходят на новый файл.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Карточка медиа | только вид и время | вид, имя файла, время |
| Карточка «создаётся…» | линия из трёх отрезков | кольцо из трёх дуг вокруг иконки, `progressbar` |
| Свёрнутая лента | обводка `box-shadow` у создаваемого вида | кольцо этапов на значке |
| Меню карточки | «Показать в папке», «Удалить» | плюс «Переименовать» |
| Документ с несохранённой правкой | — | окно переименования просит сначала сохранить, кнопка выключена |

### Ограничения

- Плеер подкаста после переименования начинает файл заново: он привязан к пути.
- Сверка, названная по минуте, без своего `.json` не переименовывается: без него переименованную не узнать.
- Любой `.md` прямо в `docs/summaries` теперь считается сводкой.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] `feed::rename_feed_item` и команда Tauri `rename_feed_item` — переименования нет → файл переименовывается в своей папке с прежним расширением, у сверки — пара, чаты всех провайдеров перепривязываются
- [изменено] Как лента узнаёт сводки, сверки и медиа — только по шаблону имени → шаблон, иначе расширение (медиа), «Составлена:» (сводка), `started_at` пары (сверка)
- [изменено] `is_report` / `is_summary` — проверка строки по шаблону минуты → одно имя прямо в своей папке; у сверки не по минуте — существующие `.md` и `.json`
- [новое] `ProviderChoice::ALL` — провайдеры не перечислялись → список рядом с проверкой `match` на новый вариант

**Код**

- [новое] `discussion::rebind_file` — — → перепривязка `file`, пути документа и `report.path` под общим локом `CHANGES`
- [изменено] `latest_report` — порядок по минуте имени → по минуте имени или минуте `started_at` переименованной
- [новое] `StageRing`, `RenameDialog` — — → SVG-кольцо этапов и окно переименования
- [изменено] `FeedRailActions` — `creating: ActionKind[]` → `creating: Creating[]` — со стадией для кольца
- [изменено] Shell, `usePodcast` — только реакция на удаление → `onRenamed`: вкладка, плеер, чат; `unsavedDocuments` в ленту

### Как это работает

Название карточки — имя файла; отдельного хранилища названий нет. Поэтому переименование меняет сам файл, а лента перестаёт полагаться только на шаблон имени: время переименованного берётся из того, что у файла остаётся, — расширение и `mtime` у медиа, строка «Составлена:» у сводки, `started_at` в `.json` у сверки.

`rename_feed_item` проверяет путь по самой ленте (как удаление 084), затем имя, затем занятость в папке без учёта регистра. Файлы перемещаются по одному с откатом; после этого перепривязываются чаты каждого провайдера, и если хоть один не записан — перепривязанные возвращаются, файлы тоже.

Окно ничего не проверяет само: правила имени живут в ядре, окно показывает текст отказа в `role="alert"` диалога. После успеха `FeedPanel` переводит открытые сводку, сравнение и медиа на новый путь и сообщает Shell через `onRenamed`.

#### функция `rename_feed_item` — `crates/livingdocs-core/src/feed.rs`

```rust
pub fn rename_feed_item(root: &Path, media: &MediaStore, discussions: &FileDiscussionStore, every_chats: &[&FileDiscussionStore], kind: FeedKind, path: &str, name: &str) -> Result<String, SyncError>
```

`discussions` — чаты, по которым читается лента (документы берутся из реплик), `every_chats` — записи всех провайдеров: файлы проекта у них общие, и ссылка на сводку у неактивного провайдера иначе стала бы «файл удалён».

Порядок — диск, потом чаты. Сбой перепривязки откатывает уже перепривязанные записи и возвращает файлы, так что диск и чаты не расходятся.

```rust
for (done, chats) in every_chats.iter().enumerate() {
    if let Err(error) = chats.rebind_file(&key, path, &new_path) {
        for chats in &every_chats[..done] {
            let _ = chats.rebind_file(&key, &new_path, path);
        }
        let back: Vec<(String, String)> = moves
            .iter()
            .rev()
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect();
        let _ = move_all(folder, &back);
        return Err(error.into());
    }
}
```

#### функция `keep_made_at` — `crates/livingdocs-core/src/feed.rs`

```rust
fn keep_made_at(file: &Path, at: &str)
```

Медиа с шаблонным именем лента ставит на момент запроса из имени, а `mtime` — момент скачивания: у подкаста до 30 минут позже. После переименования время читается из `mtime`, поэтому перед переименованием файлу ставится время, которое показывала лента.

```rust
let Ok(at) = DateTime::parse_from_rfc3339(at) else {
    return;
};
if let Ok(opened) = fs::File::options().write(true).open(file) {
    let _ = opened.set_modified(at.into());
}
```

#### функция `started_at_of` — `crates/livingdocs-core/src/report_files.rs`

```rust
fn started_at_of(dir: &Path, stem: &str) -> Option<DateTime<FixedOffset>>
```

Время переименованной сверки — из её `.json`, обрезанное до минуты: имя по минуте тоже знает только минуту, и без обрезки переименованная сверка обгоняла более новую той же минуты в `latest_report`. Ссылку не читает: файл проверяется по собственной записи (`plain_file`).

```rust
let json = dir.join(format!("{stem}.json"));
if !plain_file(&json) {
    return None;
}
let text = fs::read_to_string(json).ok()?;
let started: Started = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
DateTime::parse_from_rfc3339(&started.started_at)
    .ok()?
    .with_second(0)?
    .with_nanosecond(0)
```

#### функция `rebind_file` — `crates/livingdocs-core/src/discussion.rs`

```
pub(crate) fn rebind_file(&self, project_key: &Path, from: &str, to: &str) -> Result<(), DiscussionError>
```

Берёт тот же процессный лок `CHANGES`, что и остальные изменения чатов: все чаты проекта лежат в одном JSON. Пишет запись, только если что-то поменялось, — проект без чатов не получает пустой файл.

#### компонент `StageRing` — `src/StageRing.tsx`

```tsx
export function StageRing({ stage, size }: { stage: CreationStage; size: number })
```

Три дуги по 120° с зазором 16°, от верха по часовой. Пройденные — `is-done`, текущая — `is-current` с пульсацией `opacity` (без неё при `prefers-reduced-motion`). Одна и та же разметка на карточке (40px) и на рельсе (36px).

```tsx
{STAGES.map((one, index) => {
  const from = pointAt(center, radius, index * span + GAP_DEGREES / 2);
  const to = pointAt(center, radius, (index + 1) * span - GAP_DEGREES / 2);
  const state = index < current ? " is-done" : index === current ? " is-current" : "";
  return <path key={one} className={`stage-arc${state}`} d={`M ${from} A ${radius} ${radius} 0 0 1 ${to}`} />;
})}
```

#### компонент `RenameDialog` — `src/RenameDialog.tsx`

```
export function RenameDialog({ kindName, path, unsaved, busy, failure, onRename, onEdit, onCancel })
```

Строка «Файл переименуется» собирается из папки и расширения исходного пути с его же разделителями, так что для медиа видна полная папка данных приложения. `unsaved` выключает кнопку и Enter: вкладка документа привязана к пути и потеряла бы правку.

### Затронутые модули

```mermaid
flowchart LR
  FeedPanel:::touched --> RenameDialog:::touched
  FeedPanel --> CreatingCard:::touched --> StageRing:::touched
  FeedRail:::touched --> StageRing
  Shell:::touched --> FeedPanel
  Shell --> usePodcast:::touched
  FeedPanel --> commands[commands::rename_feed_item]:::touched
  commands --> feed[feed::rename_feed_item]:::touched
  feed --> discussion[discussion::rebind_file]:::touched
  feed --> report_files:::touched
  feed --> summary_files:::touched
  feed --> media:::touched
  classDef touched stroke-width:2px
```

### Переименование и откат

```mermaid
sequenceDiagram
  participant W as Окно
  participant C as commands
  participant F as feed
  participant D as Диск
  participant H as Чаты провайдеров
  W->>C: rename_feed_item(kind, path, name)
  C->>F: every_chats = все провайдеры
  F->>F: путь в ленте? имя? занято?
  F->>D: переместить файлы (у сверки — .json, .md)
  F->>H: rebind_file для каждого
  alt запись не удалась
    F->>H: вернуть перепривязанные
    F->>D: вернуть файлы
    F-->>W: отказ с причиной
  else
    F-->>W: новый путь
  end
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/discussion.rs` | +39 −0 | `rebind_file` |
| `crates/livingdocs-core/src/feed.rs` | +174 −19 | `rename_feed_item`, проверка имени и занятости, откат; `saved_in` по виду; `report_json` вместо `trim_end_matches` |
| `crates/livingdocs-core/src/media.rs` | +14 −4 | медиа по расширению, если имя не по шаблону |
| `crates/livingdocs-core/src/report_files.rs` | +81 −20 | `is_report(root, path)`, `report_started`, `started_at_of` до минуты, `saved_stem`, `plain_file`, `latest_report` по времени |
| `crates/livingdocs-core/src/summary_files.rs` | +31 −9 | `is_summary` по одному имени в папке, `asked_at` |
| `crates/livingdocs-core/tests/analysis.rs` | +74 −0 | `latest_report` с переименованной сверкой и точностью минуты |
| `crates/livingdocs-core/tests/feed.rs` | +461 −0 | переименование всех видов, ошибки имени, провайдеры, `.md.md`, документ без расширения, распознавание переименованного |
| `crates/livingdocs-core/tests/media.rs` | +40 −0 | медиа с именем не по шаблону в списке |
| `docs/architecture.md` | +2 −2 | лента узнаёт переименованное, `rename_feed_item` |
| `docs/issues/083-feed-card-by-mockup.md` | +63 −32 | решения, «План», критерии, «Итоги» |
| `docs/issues/089-creation-cancel.md` (новый) | +38 −0 | новый тикет: отмена создания |
| `src-tauri/src/commands.rs` | +75 −0 | команда `rename_feed_item`, хранилища чатов всех провайдеров, тест |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды |
| `src-tauri/src/settings.rs` | +9 −0 | `ProviderChoice::ALL` с проверкой `match` |
| `src/App.css` | +66 −16 | кольцо, рельс, окно переименования; отрезки убраны |
| `src/CreatingCard.tsx` | +10 −12 | кольцо вместо отрезков |
| `src/FeedCardMenu.tsx` | +7 −2 | пункт «Переименовать» |
| `src/FeedPanel.test.tsx` | +194 −11 | имя медиа, кольцо, переименование, открытая сводка |
| `src/FeedPanel.tsx` | +71 −7 | имя у медиа, диалог, `onRenamed`, `unsavedDocuments`, открытое следует за новым путём |
| `src/FeedRail.test.tsx` (новый) | +33 −0 | кольцо только у создаваемого вида |
| `src/FeedRail.tsx` | +26 −19 | `Creating[]` и кольцо на значке |
| `src/RenameDialog.tsx` (новый) | +111 −0 | окно переименования |
| `src/Shell.test.tsx` | +87 −0 | вкладка, чат, плеер, несохранённая правка |
| `src/Shell.tsx` | +22 −2 | `documents.rename`, `onRenamed`, `unsavedDocuments`, `Creating[]` на рельс |
| `src/StageRing.tsx` (новый) | +43 −0 | SVG-кольцо этапов |
| `src/api.ts` | +8 −0 | `renameFeedItem` |
| `src/dev/browserBackend.ts` | +24 −0 | фейковый `rename_feed_item` |
| `src/usePodcast.ts` | +3 −0 | `rename` |

### Решения

#### Переименовывается файл на диске, название — имя файла
- **Почему:** владелец: «переименовывается и в медиа, и сохранённый файл»; одно место правды, лента без индекса
- **Отвергли:** файл названий рядом с медиа — файл на диске не меняется, но тогда название и файл расходятся
- **Риск:** лента узнаёт переименованное по запасным признакам; любой `.md` в `docs/summaries` — сводка

#### Отмена — отдельный тикет 089
- **Почему:** у `ProcessRunner` нет `Cancel`, отмене нужен новый seam провайдера и живая проба с расходом лимита
- **Отвергли:** все три среза в 083, как собрано 12.12
- **Риск:** —

#### Правила имени — только в ядре
- **Почему:** одно место проверки; окно показывает текст отказа
- **Отвергли:** дублировать проверку в окне для мгновенной ошибки
- **Риск:** —

#### Документ с несохранённой правкой не переименовывается
- **Почему:** вкладка документа привязана к пути, смена пути стёрла бы правку
- **Отвергли:** переносить состояние правки на новый путь
- **Риск:** —

#### Время переименованной сверки — до минуты
- **Почему:** имя по минуте знает только минуту; иначе переименованная обгоняла новую той же минуты
- **Отвергли:** читать `started_at` у всех сверок — меняет ошибку битого последнего отчёта
- **Риск:** —

### Ошибки и разборы

#### Время медиа съезжало после переименования
- **Симптом:** left: "2026-12-14T23:37:46.306099400+02:00" right: "2026-12-08T18:30:00+02:00"
- **Причина:** шаблонное имя хранит момент запроса, `mtime` — момент записи файла
- **Исправление:** `keep_made_at` ставит `mtime` равным времени из ленты до переименования

#### Один `.json` принимался за сверку
- **Симптом:** report_comparison: a_path_that_names_no_saved_report_is_refused… FAILED
- **Причина:** `is_report` для имени не по минуте проверял только `.json`
- **Исправление:** сверка не по минуте — существующая пара `.md` + `.json`
- **Урок:** полный прогон ловит соседние модули, которых нет в Touches

#### Полный cargo test не собирался
- **Симптом:** error: failed to remove file `D:/LivingDocs/target\debug\livingdocs.exe`
- **Причина:** Stop-хук в конце каждого хода запускает `livingdocs.exe sync` из общего `target`
- **Исправление:** сборка `--no-run` в том же ходе, прогон тестов — в фоне
- **Урок:** записано в память `hook-sync-locks-shared-exe`

### Проверка

- cargo fmt --check: чисто
- cargo clippy -D warnings: exit 0
- cargo test --workspace -j 1: 926 passed, 0 failed
- tsc --noEmit: exit 0
- vitest (--maxWorkers=2): 502 / 502
- Приёмка в браузере: этапы, рельс, раскладка, окно с ошибкой; светлая и тёмная
- /code-review high: 6 important → исправлены

Приёмка в браузере — до исправлений по ревью; исправления проверены тестами.

### Ход сессии

1. **Разбор.** Два допущения тикета не сошлись с кодом: сводка тоже читается по имени, `Cancel` есть только у Claude Code.
2. **Решения.** Отмена — в 089; переименование — файл на диске для любого вида.
3. **Ядро.** TDD: распознавание переименованного, `latest_report`, `rename_feed_item`, перепривязка чатов.
4. **Окно.** Имя медиа, `StageRing` на карточке и рельсе, `RenameDialog`, Shell следует за путём.
5. **Гейты.** Полный прогон нашёл регрессию `is_report`; гонка со Stop-хуком обойдена сборкой `--no-run`.
6. **Ревью.** `/code-review high`: 6 находок, 6 регрессионных тестов, все зелёные.

## Дальше

### Открытые вопросы

- **Тикет 089 — отмена создания.** `needs-triage`: живая проба `artifact delete` на подкасте, `Cancel` в seam провайдера.
- **Тест Tauri на перепривязку обоих провайдеров.** проводка `ProviderChoice::ALL` в команде покрыта только тестом ядра.
- **Коммит, PR и слияние 083.** работа в worktree `D:\LivingDocs-083` не закоммичена; после слияния — обновить main и пересобрать `livingdocs.exe`.

### Ссылки

- Тикет: `docs/issues/083-feed-card-by-mockup.md`
- Тикет: `docs/issues/089-creation-cancel.md`
- Spec: `docs/specs/new-interface.md`
