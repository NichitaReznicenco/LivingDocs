# Лента «Создать», правки по живому просмотру и слияние F-004

**Дата:** 2026-12-09 · **Проект:** LivingDocs · 5089fae · PR #87 — F-004 новый интерфейс — слит edfe8d4 · PR #88 — только .md журналов в git — слит 5089fae · Тикет 064-create-feed — done

- **Коммиты:** 8 (с 1badde5 · без 13 чужих)
- **Файлы:** 47
- **Строки:** +12316 −2186
- **cargo test --workspace:** 672 → 696 (0 упавших, на 5d99a2e)
- **vitest:** 244 → 268 (9 файлов)
- **Ревью:** 3 важных (/code-review high, исправлены до коммита)
- **Находки приёмки:** 1 (чат не перечитывался после удаления сводки)

## Итог

- Правая колонка «Создать» — лента: шесть цветных плашек действий, идущая генерация первой строкой, ниже всё созданное по дням «Сегодня / Раньше».
- Медиа хранится всё: каждый файл назван временем генерации; прежние `video.mp4` и другие остаются в ленте.
- Сводка пишется файлом в `docs/summaries/`, реплика в чате ссылается на него и помечается «файл удалён», когда файла нет.
- Удаление из ленты — по виду и с «Вы точно уверены?»: медиа из данных приложения, отчёт и сводка из проекта, документ не удаляется.
- По живому просмотру заказчика: «Новый чат» сразу с вводом названия, меню «⋯» у чата, архив в настройках проекта, тема только кнопкой, компактное дерево файлов с уголками и точками слоёв.
- F-004 влит в `main` (PR #87), следом PR #88 убрал из git 177 сгенерированных файлов журналов.

### Скриншоты

![Идущая генерация видео — первая строка ленты](../../../../ticket-feed/01-generation-first-row.png)
![«Новый чат» с вводом названия и ряд плашек ленты](../../../../ticket-feed/06-new-chat-name-and-tiles.png)
![Компактное дерево файлов с подсветкой веток к файлам ответа](../../../../ticket-feed/files-light.png)

## Гайд

### Запуск

```bash
npm run tauri dev
npx vite --port 1420
```

### Проверить по шагам

1. В «Создать» нажать «Сводка»: в чате реплика со ссылкой на `docs/summaries/…md`, в ленте карточка.
2. Удалить карточку сводки: подтверждение «Файл будет удалён из проекта», реплика в чате получает «файл удалён».
3. Нажать «Видео» дважды: строка генерации наверху ленты, затем оба видео в ленте.
4. «Новый чат» → ввести название → Enter; «⋯» у чата → «В архив»; архив — профиль → «Проект» → «Архив чатов».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Медиа | последний файл каждого вида | все файлы, время в имени |
| Сводка | только реплика чата | файл в `docs/summaries/` и реплика со ссылкой |
| Кнопки Сводка / Сверка / Документ | над полем ввода чата | плашки в ленте «Создать» |
| Архив чатов | сегмент «Активные / Архив» над списком | раздел в настройках проекта |
| Тема | раздел в настройках | только кнопка в профиле, до нажатия — как в системе |
| Дерево файлов | плашка «код» и «в блокноте» у каждого файла | точка цвета слоя, метка только у файлов не в блокноте |

### Ограничения

- Плеер настоящих видео и подкастов через asset-протокол в окне Tauri автоматикой не проверен.
- Строка генерации пропадает, если переключить чат во время его сводки.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `feed.rs` — медиа и отчёт показывались по отдельности → лента собирается с диска из медиа, отчётов, сводок и документов всех чатов
- [новое] Модуль `summary_files.rs` — сводка жила только в чате → файл `docs/summaries/<минута>.md`, вне allowlist компоновщика
- [изменено] `media.rs` — один файл на вид, перезапись → файл на каждую генерацию, `list`, `delete`
- [изменено] `Remark.file` и `file_deleted` — у реплики не было файла → путь сводки хранится, отметка о пропаже считается при чтении
- [новое] Команды `project_feed`, `delete_feed_item`, `open_created` — — → IPC ленты; asset scope и CSP на все `*.png|m4a|mp4` медиа

**Код**

- [новое] `FeedPanel.tsx`, `ActionTile.tsx` — `MediaPanel.tsx` → лента с плашками, плеер, лайтбокс инфографики из #86
- [изменено] `ChatPanel.tsx` — кнопки действий в чате → портал кнопок в слот ленты, `onRunning`, `onCreated`, ссылка на файл сводки
- [изменено] `ChatList.tsx`, `SettingsPopover.tsx`, `ProjectFiles.tsx` — сегменты архива, раздел темы, крупное дерево → меню «⋯», архив в настройках, компактное дерево с уголками
- [удалено] `MediaPanel.tsx` и его тесты — правая колонка медиа → заменены лентой

### Как это работает

Лента не хранит своего индекса: `project_feed` при каждом показе читает папку медиа проекта, `docs/mismatches/`, `docs/summaries/` и реплики `Document` всех чатов, сортирует по времени. Файл, удалённый мимо приложения, просто не находится — отдельной синхронизации нет.

Удаление принимает только то, что лента показала бы сама: медиа — путь из `MediaStore::list` этого проекта; отчёт и сводка — имя по формату минуты в своей папке и `stays_inside`; документ — отказ. Путь приходит из окна и считается недоверенным.

Кнопки «Сводка · Сверка · Документ» остаются в `ChatPanel`, потому что их прогоны завязаны на открытый чат, и рисуются React-порталом в слот ряда действий `FeedPanel`; три медиа-кнопки — в самой ленте. Без слота панель рисует их на прежнем месте, поэтому старые тесты чата не переписывались.

Связь колонок — через `Shell`: `onCreated` перечитывает ленту, `onDeleted` сводки или отчёта перечитывает открытый чат.

#### функция `project_feed` — `crates/livingdocs-core/src/feed.rs`

```rust
pub fn project_feed(root: &Path, media: &MediaStore, discussions: &FileDiscussionStore) -> Result<Vec<FeedItem>, SyncError>
```

Собирает четыре источника и сортирует новые первыми. Повреждённая запись чатов не роняет ленту: пропадают только документы и чаты сводок, чат сам сообщает о повреждении.

Документ, записанный дважды, — одна карточка с последним временем; документ без файла на диске не показывается.

```rust
let chats = discussions.chat_remarks(&key).unwrap_or_default();
```

#### функция `delete_feed_item` — `crates/livingdocs-core/src/feed.rs`

```rust
pub fn delete_feed_item(root: &Path, media: &MediaStore, kind: FeedKind, path: &str) -> Result<(), SyncError>
```

У отчёта первым удаляется `.json`, по которому его находит сводка, затем `.md`, по которому его показывает лента: сбой посередине оставляет отчёт видимым и удаляемым повторно. Порядок — из ревью.

```rust
FeedKind::Report => {
    held(root, path, report_files::is_report(path))?;
    let json = format!("{}.json", path.trim_end_matches(".md"));
    match fs::remove_file(root.join(&json)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(not_deleted(&json, &error));
        }
        _ => {}
    }
    remove(root, path)
}
```

#### функция `claim_name` — `crates/livingdocs-core/src/summary_files.rs`

```rust
fn claim_name(dir: &Path, base: &str) -> io::Result<String>
```

Имя сводки резервируется созданием пустого `.md` через `create_new`: две сводки одной минуты из двух окон не получат один файл. Текст пишется во временный файл и переименовывается поверх зарезервированного.

```rust
loop {
    let name = free_stem(dir, base, &["md"]);
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(format!("{name}.md")))
    {
        Ok(_) => return Ok(name),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
}
```

#### функция `free_name` — `crates/livingdocs-core/src/media.rs`

```rust
fn free_name(folder: &Path, kind: MediaKind, at: DateTime<FixedOffset>) -> String
```

Имя медиа — `<вид>-<ГГГГ-ММ-ДД-ЧЧММСС>.<ext>` в локальном времени машины, и `list` читает его как локальное же; суффикс `-2` при занятой секунде. Время в имени задаёт порядок ленты детерминированно, без опоры на mtime.

#### компонент `ChatPanel (actionsSlot)` — `src/ChatPanel.tsx`

```tsx
actionsSlot?: HTMLElement | null
```

Кнопки и подсказки действий рендерятся в DOM-элемент ленты, оставаясь в дереве и состоянии `ChatPanel`; подсказки неактивности в слоте визуально скрыты и продублированы в `title`.

```tsx
{actionsSlot ? createPortal(actions, actionsSlot) : actions}
```

### Откуда лента берёт карточки

```mermaid
flowchart LR
  M[MediaStore::list]:::touched --> F[feed::project_feed]:::touched
  R[docs/mismatches/*.md] --> F
  S[docs/summaries/*.md]:::touched --> F
  C[реплики Document всех чатов] --> F
  F --> P[project_feed команда]:::touched --> UI[FeedPanel]:::touched
  CP[ChatPanel] -- портал кнопок --> UI
  classDef touched stroke-width:2px
```

### Ветки и слияния

```mermaid
gitGraph
  commit id: "1badde5 main"
  branch feat/new-interface
  commit id: "062 + 063 (прошлые сессии)"
  commit id: "5361d8d лента"
  commit id: "7a4b3d6 правки окна"
  commit id: "e082c33 дерево"
  commit id: "fbbc759 лайтбокс"
  commit id: "5d99a2e renumber"
  checkout main
  merge feat/new-interface id: "edfe8d4 #87"
  branch chore/journal-md-only
  commit id: "fcc8bd9"
  checkout main
  merge chore/journal-md-only id: "5089fae #88"
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `README.md` | +1 −1 | данные приложения |
| `crates/livingdocs-core/src/discussion.rs` | +474 −77 | `Remark.file`, `file_deleted` при чтении, запись сводки, `chat_remarks`, подпись «Сверка» в вопросе сводки |
| `crates/livingdocs-core/src/edits.rs` | +17 −13 | новые поля реплики |
| `crates/livingdocs-core/src/feed.rs` (новый) | +260 −0 | лента: сбор, удаление по виду, открытие отчёта и сводки |
| `crates/livingdocs-core/src/lib.rs` | +3 −0 | модули `feed`, `summary_files` |
| `crates/livingdocs-core/src/media.rs` | +140 −21 | файл на каждую генерацию, `list`, `delete`, имя по локальному времени |
| `crates/livingdocs-core/src/report_files.rs` | +25 −16 | общие `free_stem`, `minute_order`, `is_report` |
| `crates/livingdocs-core/src/summary_files.rs` (новый) | +81 −0 | файл сводки в `docs/summaries/` с резервированием имени |
| `crates/livingdocs-core/tests/discussion.rs` | +844 −218 | поля реплики |
| `crates/livingdocs-core/tests/discussion_draft.rs` | +24 −6 | поля реплики |
| `crates/livingdocs-core/tests/discussion_summary.rs` | +137 −10 | файл сводки, суффикс, пометка, незаписанный файл |
| `crates/livingdocs-core/tests/edits.rs` | +26 −5 | поля реплики |
| `crates/livingdocs-core/tests/feed.rs` (новый) | +320 −0 | 11 тестов ленты |
| `crates/livingdocs-core/tests/media.rs` | +231 −31 | имена по времени, два видео, прежние файлы, удаление |
| `docs/adr/0006-discussion-document-written-by-notebook.md` | +1 −1 | ссылка на ADR 0010 |
| `docs/adr/0010-several-discussions-per-project.md` (новый) | +19 −0 | номер после renumber |
| `docs/architecture.md` | +6 −3 | модули `media`, `summary_files`, `feed`, безопасность удаления |
| `docs/how-it-works.md` | +5 −5 | имена медиа и лента |
| `docs/issues/062-window-settings-knowledge.md` (новый) | +88 −0 | номер после renumber |
| `docs/issues/063-chats-and-answer-sources.md` (новый) | +82 −0 | номер после renumber |
| `docs/issues/064-create-feed.md` (новый) | +70 −0 | план, комментарии приёмки, done |
| `docs/journal/2026-12-09/2026-12-09-new-interface-grilling.md` (новый) | +136 −0 | ссылки после renumber |
| `docs/specs/new-interface.md` (новый) | +180 −0 | архив и тема по решению заказчика, ссылки |
| `docs/user-guide.md` | +31 −18 | лента, подписи кнопок, меню чата, архив |
| `src-tauri/src/commands.rs` | +1360 −135 | команды ленты, отметка генерации по виду, тесты |
| `src-tauri/src/lib.rs` | +18 −2 | регистрация команд |
| `src-tauri/tauri.conf.json` | +3 −3 | asset scope и CSP на все файлы медиа |
| `src/ActionTile.tsx` (новый) | +59 −0 | цветные плашки действий и иконки |
| `src/App.css` | +1649 −285 | лента, плашки, меню, дерево, рамки фокуса |
| `src/ChatList.test.tsx` (новый) | +271 −0 | новый чат, меню |
| `src/ChatList.tsx` (новый) | +352 −0 | ввод названия нового чата, меню «⋯», без сегментов архива |
| `src/ChatPanel.test.tsx` | +445 −183 | слот, пустой чат, ссылка и «файл удалён» |
| `src/ChatPanel.tsx` | +385 −124 | портал действий, `onRunning`, `onCreated`, ссылка на файл сводки, пустой чат |
| `src/FeedPanel.test.tsx` (новый) | +432 −0 | тесты ленты |
| `src/FeedPanel.tsx` (новый) | +466 −0 | лента, плеер, лайтбокс, удаление с подтверждением |
| `src/MediaPanel.test.tsx` | +0 −642 | удалён |
| `src/MediaPanel.tsx` | +0 −293 | удалён |
| `src/ProjectFiles.test.tsx` | +234 −15 | метки, слои, уголки |
| `src/ProjectFiles.tsx` | +369 −53 | шапка в строку, меню слоёв, дерево с уголками и точками |
| `src/SettingsPopover.test.tsx` (новый) | +294 −0 | архив, отсутствие темы |
| `src/SettingsPopover.tsx` (новый) | +415 −0 | архив чатов в «Проекте», без раздела темы |
| `src/Shell.test.tsx` (новый) | +832 −0 | лента, «файл удалён», карточка отчёта |
| `src/Shell.tsx` (новый) | +736 −0 | лента вместо медиа, слот, перечитывание чата после удаления |
| `src/api.ts` | +170 −26 | типы и функции ленты, поля реплики и сводки |
| `src/dev/browserBackend.ts` (новый) | +521 −0 | лента в памяти, локальное время |
| `src/test-backend.ts` (новый) | +104 −0 | `project_feed` в базовом моке |
| `docs/issues/NNN-create-feed.md` | +0 −0 | до renumber |

### Решения

#### Кнопки чата в ленте — порталом
- **Почему:** прогоны сводки, сверки и документа завязаны на состояние открытого чата; портал переносит только DOM
- **Отвергли:** поднять состояние в `Shell` — переписать ~1400 строк `ChatPanel` и его тесты
- **Риск:** строка генерации пропадает при смене чата во время его сводки

#### «Файл удалён» считается при чтении
- **Почему:** удаление из ленты и удаление в проводнике дают одну пометку, флаг не расходится с диском
- **Отвергли:** записывать флаг в реплику при удалении из ленты — не видит удалений мимо приложения
- **Риск:** —

#### Время — в имени медиа-файла
- **Почему:** лента — `read_dir` без индекса; порядок детерминирован и проверяем тестом
- **Отвергли:** отдельный индекс созданного или mtime — индекс расходится с диском, mtime меняет копирование
- **Риск:** —

#### Имя сводки резервируется `create_new` (ревью)
- **Почему:** две сводки одной минуты из двух окон получали один файл
- **Отвергли:** проверка «имя свободно» и запись отдельно — гонка между ними
- **Риск:** —

#### Слили #87 и #88 сами
- **Почему:** решение Димы после зелёного CI
- **Отвергли:** ждать ревью и слияния Никитой по `CONTRIBUTING.md`
- **Риск:** изменения в `main` без второго ревью

### Ошибки и разборы

#### Чат не узнавал об удалении сводки в ленте
- **Симптом:** TimeoutError: waiting for getByText('файл удалён')
- **Причина:** `FeedPanel` перечитывал только ленту; тесты компонентов проверяли каждую сторону отдельно, связку через `Shell` — нет
- **Исправление:** `onDeleted` → `Shell` увеличивает `rereadChat`; регрессионный тест в `Shell.test.tsx`

#### Смена сигнатуры без поиска всех вызовов
- **Симптом:** this method takes 2 arguments but 1 argument was supplied (×4), затем left: "podcast-2026-12-09-180006.m4a" right: "podcast.m4a"
- **Причина:** `start_generating` и имена медиа поменяны по выборке вокруг одного места, тесты `commands.rs` не прочёсаны
- **Исправление:** `grep` всех вызовов и литералов старых имён, правка одним заходом
- **Урок:** Меняя сигнатуру или формат имени — сначала `grep` всех употреблений во всём workspace, включая тесты другого крейта.

#### Асимметрия часового пояса в имени медиа
- **Симптом:** made 21203.1944454s ago
- **Причина:** имя писалось в смещении `at`, а читалось как `Local`; на UTC-машине CI время сдвинулось бы
- **Исправление:** имя пишется в локальном времени, тестовые времена строятся через `Local`

### Проверка

- cargo test --workspace (5d99a2e): 696 / 0
- npm test (5d99a2e): 268 / 268
- fmt, clippy -D warnings, tsc (5d99a2e): exit 0
- CI #87 (#87): Docs, Rust 17m57s, UI — pass
- CI #88 (#88): Docs, Rust 6m49s, UI — pass
- /code-review high (064): 3 важных исправлено

Дерево `main` после #87 совпало с проверенным `5d99a2e`, повторный прогон не делался. Один тест `ChatPanel` упал под нагрузкой и прошёл трижды подряд в тишине.

### Коммиты

- `ff12f11` 📝 [#new-interface] Record client request F-004 for the new interface — влито из main
- `2919b26` 📝 [#new-interface] Record several discussions per project and the feed — влито из main
- `fb4f918` 📝 [#new-interface] Add client clarifications to F-004 — влито из main
- `8083ddf` 📝 [#new-interface] Add approved brief for the new interface — влито из main
- `623e26c` 📝 [#new-interface] Add spec for the new interface — влито из main
- `34b5ee7` 📝 [#new-interface] Slice the new interface into three tickets — влито из main
- `d1804b9` 📝 [#new-interface] Journal the F-004 grilling, spec and tickets — влито из main
- `4ea77a0` 🔧 [#journal-md-only] Keep only the Markdown of this session's journal — влито из main
- `79e26c8` ✨ [#window-settings-knowledge] Add three-pane window with auto-sync — влито из main
- `15da1b8` 📝 [#window-settings-knowledge] Mark the ticket done — влито из main
- `03baace` ✨ [#chats-and-answer-sources] Add chats and answer sources in the tree — влито из main
- `201e35d` 📝 [#chats-and-answer-sources] Mark the ticket done — влито из main
- `5361d8d` ✨ [#create-feed] Turn the right column into a feed of everything made
- `38a7a0d` 📝 [#create-feed] Mark the ticket done
- `7a4b3d6` 💄 [#new-interface] Rework chat list, archive and actions per review
- `e082c33` 💄 [#new-interface] Compact the files tab: icon toolbar, guides, dots
- `fbbc759` ✨ [#create-feed] Open the feed's infographic in the full-size lightbox
- `5d99a2e` 📝 [#new-interface] Number the F-004 tickets and ADR after main
- `edfe8d4` 🔀 Merge pull request #87 from NichitaReznicenco/feat/new-interface
- `fcc8bd9` 🔧 [#journal-md-only] Keep only the Markdown of session journals in git — влито из main
- `5089fae` 🔀 Merge pull request #88 from NichitaReznicenco/chore/journal-md-only

### Ход сессии

1. **Ядро.** TDD: медиа по времени, файл сводки, модуль `feed`, команды Tauri.
2. **Окно.** `FeedPanel` и портал кнопок чата — субагент `frontend`, проверено диффом и тестами.
3. **Приёмка.** Playwright на демо-бэкенде; найдено и исправлено неперечитывание чата.
4. **Ревью.** `/code-review high --fix`: гонка имени сводки, порядок удаления отчёта, устаревшая карточка отчёта.
5. **Живой просмотр.** Два раунда правок Димы: чаты, архив, тема, плашки, затем компактное дерево файлов.
6. **Слияние.** Rebase на `main` с #86 (конфликт `MediaPanel`, перенос лайтбокса), renumber, полный прогон, PR #87 и #88, чистка веток.

## Дальше

### Открытые вопросы

- **Ревью Никиты постфактум.** PR #87 и #88 слиты без второго участника — сообщить Никите.
- **Медиа в окне Tauri.** Плеер видео и подкаста через asset-протокол и расширенный CSP не проверен вживую.
- **Слитые ветки Никиты на GitHub.** 7 удалённых веток влиты в `main`; удалить с его согласия или включить авто-удаление веток.
- **`KIND_MARKS` в `src/kinds.ts`.** Больше не используется после компактного дерева.

### Закрыто

- **PR документов F-004** (2026-12-09)

### Ссылки

- Spec: `docs/specs/new-interface.md`
- Тикет: `docs/issues/064-create-feed.md`
- ADR: `docs/adr/0010-several-discussions-per-project.md`
