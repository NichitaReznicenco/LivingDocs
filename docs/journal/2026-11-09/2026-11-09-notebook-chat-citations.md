# Чат с блокнотом и цитатами (тикет 007)

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · issues/007-notebook-chat.md — done · main @ 70af34d — запушен в origin · feat/007-notebook-chat — ветка оставлена, worktree удалён

- **Коммиты:** 3 (с 562b3ba)
- **Файлы:** 28
- **Строки:** +1512 −83
- **Rust-тесты:** 107 → 124 (cargo test --workspace)
- **UI-тесты:** 15 → 25 (vitest)
- **Находки ревью:** 8 + 6 (Standards + Spec, 1 Important)
- **Живая проверка:** PASS (/verify через CDP; реальный ответ не снят — вход истёк)

## Итог

- В окне появилась панель «Вопрос блокноту»: история вопросов текущего запуска, «Блокнот думает…» во время ответа, ошибки провайдера прямо в чате.
- Каждая цитата называет пакет, коммит и дату сборки источника, который прочитал блокнот: `[1] Архитектурные решения · коммит 562b3ba · 2026-11-09 10:37 +02:00`.
- Вопрос к несинхронизированному проекту или к блокноту, которого провайдер больше не знает, даёт подсказку «сначала нажмите «Синхронизировать»» без вызова CLI.
- Манифест хранит у каждого пакета коммит и дату загруженного источника; старые записи без отметки один раз перезаливаются.
- Вопрос подписан папкой и провайдером, Markdown блокнота (`**жирный**`, `` `код` ``, `#`) отрисован, итог синхронизации виден только для своей папки.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
notebooklm login --browser chrome
```

### Проверить по шагам

1. Выбрать папку проекта и нажать «Синхронизировать».
2. В блоке «Вопрос блокноту» ввести вопрос, например «Почему ядро на Rust?», и нажать «Спросить».
3. Под ответом смотреть цитаты: пакет, коммит и дату сборки источника; фрагмент источника — ниже, до трёх строк.
4. Сменить папку или провайдер: прежние вопросы остаются в истории со своей подписью.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Цитата | — | пакет · коммит · дата сборки из манифеста; источник без пакета — «источник вне проекта» |
| Пакет «без изменений» | в манифесте только хеш и id источника | плюс коммит и дата сборки загруженного источника; запись без них перезаливается один раз |
| Итог синхронизации | оставался после смены папки | виден только пока введена синхронизированная папка |

### Ограничения

- История чата живёт до закрытия окна.
- Реальный блокнот продолжает одну беседу на сервере (без `--new`).
- Фейковый провайдер ищет слова вопроса от 4 букв и цитирует не больше трёх источников.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] Шов `NotebookProvider::ask` — создание, добавление, список и удаление источников → плюс вопрос: `Answer { text, references }`, `Reference { number, source_id, cited_text }`
- [новое] Модуль `chat` в ядре — — → `ask_project` сопоставляет цитаты с пакетами через манифест
- [изменено] Формат манифеста — `content_hash`, `source_id` → плюс `commit`, `built_at` (Option, старые файлы читаются)
- [новое] `SyncError::NotSynced` и `ErrorKind::NotSynced` — — → подсказка синхронизировать, в UI `kind: not_synced`

**Код**

- [новое] Команда Tauri `ask` и `ChatPanel` — — → чат внутри `SyncPanel`, история, ожидание, ошибки
- [изменено] `Package` — имя, файлы, текст, хеш → плюс `commit` и `built_at` из шапки
- [перенесено] `ScriptedRunner` и хелперы фикстур — внутри `tests/notebooklm_provider.rs` → `tests/common/scripted_cli.rs`, общие с `tests/chat.rs`
- [рефакторинг] `isCommandError` в `api.ts` — приведение типа в `ChatPanel` → общий предикат рядом с `errorMessage`

### Как это работает

Окно вызывает команду `ask(root, question)`. `AppState::ask` берёт текущий провайдер через `with_provider` и вызывает `chat::ask_project`. Тот загружает манифест проекта по каноническому ключу папки, проверяет, что в нём есть блокнот и пакеты, и спрашивает провайдера.

Провайдер возвращает текст с маркерами `[n]` и ссылки `source_id`. `ask_project` находит в манифесте пакет с этим `source_id` и берёт его коммит и дату. Шапка пакета попадает в `cited_text` только при цитате из начала источника, поэтому манифест — единственный надёжный путь от цитаты к коммиту.

Отметка сборки пишется в манифест в момент загрузки источника. Пакет «без изменений» не перезаливается, в блокноте лежит прежняя шапка, поэтому и отметка остаётся прежней: цитата показывает коммит прочитанного источника, а не HEAD.

Реальный провайдер передаёт вопрос через stdin (`ask --prompt-file - -n <nb> --json`); фейковый ранжирует источники по числу совпавших слов вопроса. «Блокнот не найден» от любого провайдера превращается в `NotSynced`: фейковый провайдер теряет блокноты при перезапуске, а его манифест на диске остаётся.

#### функция `ask_project` — `crates/livingdocs-core/src/chat.rs`

```rust
pub fn ask_project(root: &Path, question: &str, provider: &dyn NotebookProvider, store: &FileManifestStore) -> Result<ChatAnswer, SyncError>
```

Проверяет манифест до вызова провайдера: нет блокнота или пакетов — `NotSynced`, CLI не запускается. `NotebookNotFound` от провайдера тоже становится `NotSynced`.

Каждая ссылка ищется в `manifest.packages` по `source_id`; не найдена — `package`, `commit` и `built_at` равны `None`.

```rust
    let manifest = store.load(&project_key(root)?)?;
    let notebook = match &manifest.notebook {
        Some(notebook) if !manifest.packages.is_empty() => notebook,
        _ => return Err(SyncError::NotSynced),
    };
    let answer = provider
        .ask(notebook, question)
        .map_err(|error| match error {
            ProviderError::NotebookNotFound(_) => SyncError::NotSynced,
            other => other.into(),
        })?;
```

#### функция `Reconciler::upload` — `crates/livingdocs-core/src/reconcile.rs`

```rust
fn upload(&mut self, package: &Package) -> Result<PackageStatus, SyncError>
```

«Без изменений» теперь требует не только совпадения хеша, но и наличия отметки сборки. Запись из манифеста старого формата считается изменённой и перезаливается один раз, после этого у её цитат есть коммит.

```rust
        if let Some(entry) = &previous
            && entry.content_hash == package.content_hash
            && entry.commit.is_some()
            && entry.built_at.is_some()
        {
            return Ok(PackageStatus::Unchanged {
                source_id: entry.source_id.clone(),
            });
        }
```

#### функция `NotebookLmProvider::ask` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn ask(&self, notebook: &NotebookId, question: &str) -> Result<Answer, ProviderError>
```

Вопрос идёт в stdin через `--prompt-file -`: вопрос с ведущим `-` не принимается за опцию, путь stdin в `ProcessRunner` уже был. Живой CLI принял вызов и вернул `AUTH_ERROR` из-за истёкшего входа.

```rust
        let asked: Asked = self.call(
            &["ask", "--prompt-file", "-", "-n", &notebook.0, "--json"],
            Some(question),
            Some(ProviderError::NotebookNotFound(notebook.clone())),
        )?;
```

#### функция `FakeProvider::ask` — `crates/livingdocs-core/src/fake_provider.rs`

```rust
fn ask(&self, notebook: &NotebookId, question: &str) -> Result<Answer, ProviderError>
```

Слова вопроса от 4 символов без учёта регистра; для каждого источника — строка с наибольшим числом совпадений (`best_line`), источники по убыванию совпадений, не больше трёх (`MAX_CITED_SOURCES`).

`best_line` обходит строки в обратном порядке: `max_by_key` оставляет последний из равных максимумов, а нужна первая строка.

#### компонент `NotebookText` — `src/ChatPanel.tsx`

```tsx
function NotebookText({ text }: { text: string })
```

Подмножество Markdown блокнота: `**жирный**`, `` `код` ``, заголовки `#` как обычные строки. `split` с захватывающей группой кладёт разметку на нечётные индексы; результат — только React-элементы, без `innerHTML`.

```tsx
const INLINE_MARKUP = /(\*\*[^*\n]+\*\*|`[^`\n]+`)/;
const HEADING_MARK = /^#{1,6}\s+/gm;

function NotebookText({ text }: { text: string }) {
  const parts = text.replace(HEADING_MARK, "").split(INLINE_MARKUP);
```

#### компонент `ChatPanel` — `src/ChatPanel.tsx`

```tsx
export function ChatPanel({ root, provider }: { root: string; provider: Settings["provider"] | null })
```

Каждый вопрос — `Turn` в состоянии: ожидание, ответ или ошибка. Подпись «папка · провайдер» (`askedOf`) фиксируется при отправке, поэтому смена провайдера не переподписывает старые вопросы. `not_synced` показывается как подсказка (`role=status`), остальные ошибки — как `role=alert`.

### Путь вопроса

```mermaid
sequenceDiagram
  participant UI as ChatPanel
  participant T as AppState::ask
  participant C as chat::ask_project
  participant M as Манифест
  participant P as NotebookProvider
  UI->>T: ask(root, question)
  T->>C: with_provider
  C->>M: load(project_key)
  alt нет блокнота или пакетов
    C-->>UI: NotSynced
  else
    C->>P: ask(notebook, question)
    P-->>C: Answer(text, references)
    C->>M: source_id → пакет, commit, built_at
    C-->>UI: ChatAnswer(answer, citations)
  end
```

### Затронутые модули

```mermaid
flowchart LR
  ChatPanel:::touched --> api[api.ts]:::touched --> commands[src-tauri commands]:::touched
  SyncPanel:::touched --> ChatPanel
  commands --> chat[chat.rs]:::touched
  chat --> manifest[manifest.rs]:::touched
  chat --> provider[provider.rs]:::touched
  provider --> fake[fake_provider.rs]:::touched
  provider --> real[notebooklm_provider.rs]:::touched
  sync[sync.rs] --> reconcile[reconcile.rs]:::touched --> manifest
  composer[composer.rs]:::touched --> package[package.rs]:::touched --> reconcile
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/chat.rs` (новый) | +68 −0 | `ask_project`, `ChatAnswer`, `Citation`: вопрос и сопоставление цитат с пакетами через манифест |
| `crates/livingdocs-core/src/composer.rs` | +3 −1 | заполняет `commit` и `built_at` пакета |
| `crates/livingdocs-core/src/fake_provider.rs` | +76 −1 | `ask` по совпадению слов, до трёх источников; `question_words`, `best_line` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `chat` |
| `crates/livingdocs-core/src/manifest.rs` | +4 −0 | `PackageEntry.commit` и `built_at` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +39 −1 | `ask` через `ask --prompt-file - -n <nb> --json`, разбор `references` |
| `crates/livingdocs-core/src/package.rs` | +9 −1 | поля `commit`, `built_at`; `format_built_at` общий для шапки и поля |
| `crates/livingdocs-core/src/provider.rs` | +18 −0 | метод `ask` в трейте, типы `Answer` и `Reference` |
| `crates/livingdocs-core/src/reconcile.rs` | +5 −0 | отметка сборки при загрузке; запись без отметки не «без изменений» |
| `crates/livingdocs-core/src/sync.rs` | +3 −1 | `SyncError::NotSynced`, `project_key` стал `pub(crate)` |
| `crates/livingdocs-core/tests/chat.rs` (новый) | +268 −0 | образец ответа 10, несинхронизированный проект, пропавший блокнот, сквозной сценарий на фейке, источник вне манифеста |
| `crates/livingdocs-core/tests/common/mod.rs` | +2 −0 | подключает `scripted_cli` |
| `crates/livingdocs-core/tests/common/scripted_cli.rs` (новый) | +71 −0 | `ScriptedRunner` и хелперы фикстур, вынесены из тестов провайдера |
| `crates/livingdocs-core/tests/composer.rs` | +10 −0 | ожидаемые `commit` и `built_at` в литералах пакетов |
| `crates/livingdocs-core/tests/fake_provider.rs` | +120 −1 | тесты `ask`: цитата, ранжирование, нет совпадений, чужой блокнот, лимит три |
| `crates/livingdocs-core/tests/fixtures/notebooklm/10-ask-citations.json` (новый) | +75 −0 | живой ответ `ask --json` из прототипа 002 |
| `crates/livingdocs-core/tests/manifest.rs` | +2 −0 | литерал манифеста с отметкой |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +59 −68 | тесты `ask`: аргументы и stdin, разбор ссылок, пропавший блокнот; хелперы из `common` |
| `crates/livingdocs-core/tests/reconcile.rs` | +114 −1 | отметка при добавлении, сохранение на «без изменений», перезаливка старого формата |
| `crates/livingdocs-core/tests/sync.rs` | +5 −1 | `ask` у тестового провайдера |
| `src-tauri/src/commands.rs` | +64 −0 | `AppState::ask`, команда `ask`, `ErrorKind::NotSynced`, тесты |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды `ask` |
| `src/App.css` | +87 −0 | стили чата, цитат, подписи и `code` |
| `src/ChatPanel.test.tsx` (новый) | +177 −0 | ожидание и цитата, история, ошибка, подсказка, источник вне проекта, подпись, Markdown, пустой вопрос |
| `src/ChatPanel.tsx` (новый) | +152 −0 | панель чата, `NotebookText`, подпись `askedOf` |
| `src/SyncPanel.test.tsx` | +30 −0 | подпись при смене провайдера, скрытие чужого итога |
| `src/SyncPanel.tsx` | +25 −6 | встраивает `ChatPanel`, знает провайдера, итог только для своей папки |
| `src/api.ts` | +24 −1 | `Citation`, `ChatAnswer`, `askNotebook`, `isCommandError`, вид `not_synced` |

### Решения

#### Коммит и дата цитаты — из манифеста
- **Почему:** Шапка пакета попадает в `cited_text` только при цитате из начала источника (вывод прототипа 002).
- **Отвергли:** Разбирать коммит из `cited_text`.
- **Риск (закрыт):** Манифест старого формата без отметки — закрыт одноразовой перезаливкой.

#### «Без изменений» сохраняет прежнюю отметку
- **Почему:** В блокноте остаётся старая шапка; цитата должна называть коммит прочитанного источника.
- **Отвергли:** Обновлять отметку до HEAD при каждой синхронизации.
- **Риск:** —

#### Вопрос через stdin (`--prompt-file -`)
- **Почему:** Вопрос с ведущим `-` не ломает разбор аргументов; используется готовый путь stdin `ProcessRunner`.
- **Отвергли:** Позиционный аргумент `ask <q>` или `ask -- <q>`.
- **Риск:** Успешный живой ответ через stdin не снят — вход истёк.

#### `NotebookNotFound` → «сначала синхронизируйте»
- **Почему:** Фейковый провайдер теряет блокнот при перезапуске, а его манифест на диске остаётся.
- **Отвергли:** Показывать «блокнот fake-notebook-1 не найден».
- **Риск:** Чужой Google-аккаунт тоже даст эту подсказку.

#### Мини-рендер Markdown вместо библиотеки
- **Почему:** Блокнот пишет в основном `**жирный**` и `` `код` ``; React-элементы без `innerHTML` исключают внедрение разметки.
- **Отвергли:** `react-markdown` (новая зависимость) и сырой текст из «Плана».
- **Риск:** —

### Проверка

- cargo test --workspace (merged main @ 70af34d): 124 / 124
- vitest (merged main): 25 / 25
- tsc --noEmit (merged main): exit 0
- cargo clippy -D warnings (d3c9b93): exit 0
- rustfmt (на main остаются расхождения 005): без новых расхождений
- /review (sonnet) (1 Important исправлен): Standards 8, Spec 6
- /verify (фейк и ошибочный путь реального; успешный реальный ответ не снят): PASS

Живой вызов `ask --prompt-file -` дошёл до сервера и получил `AUTH_ERROR`: локальный `auth check` сообщал «ok», серверная сессия истекла.

### Коммиты

- `d3c9b93` Add notebook chat with citations tied to package builds
- `a1484cf` Tidy notebook chat after review
- `70af34d` Label chat turns, render notebook Markdown, hide stale sync summary

### Ход сессии

1. **План.** Тикет 007 выбран из трёх готовых; «План» дописан в тикет и согласован; worktree `D:\LivingDocs-007`.
2. **TDD ядра.** Отметка сборки в `Package` и манифесте, `ask` в шве, фейковый и реальный провайдеры, `chat::ask_project` — шаги 0–10, каждый RED → GREEN.
3. **Tauri и UI.** Команда `ask`, `ChatPanel`; падение UI-теста под нагрузкой оказалось экранированием в JSX-атрибуте (`root="D:\\…"`).
4. **Ревью.** `/review` на sonnet: лимит «до 3» источников в фейке был пропущен — исправлен по TDD.
5. **Проверка.** `/verify` через remote debugging WebView2 и CDP; найдены смешение истории, сырой Markdown, итог чужой папки.
6. **Наблюдения.** Подпись вопроса, мини-рендер, скрытие итога — отдельный коммит; при проверке клик опередил сохранение провайдера, синхронизация ушла в реальный и упала на входе.
7. **Завершение.** Три коммита fast-forward в `main`, тесты на merged main, push, worktree удалён.

## Дальше

### Открытые вопросы

- **Успешный реальный ответ.** После `notebooklm login --browser chrome` задать вопрос в окне с провайдером «Gemini Notebook» и снять живой образец `ask --prompt-file -`.
- **Источник вне пакета.** Источник, добавленный в блокнот вручную, не соответствует пакету, а по глоссарию «Источник всегда соответствует одному пакету»; в UI сейчас «источник вне проекта». Нужен термин в `CONTEXT.md`.
- **Чужой аккаунт или блокнот.** `NotebookNotFound` из-за другого Google-аккаунта тоже даёт подсказку «сначала синхронизируйте» — тот же корень, что «Не тот Google-аккаунт».
- **Гонка смены провайдера.** Клик «Синхронизировать» до завершения `save_settings` уходит к прежнему провайдеру; кандидат — блокировать кнопку на время сохранения.
- **Ветка 007.** `feat/007-notebook-chat` слита fast-forward и оставлена; удалить — по решению пользователя.
- **Следующий тикет.** Разблокированы 008 (инфографика) и 009 (синхронизация по хуку Stop).

### Ссылки

- Тикет: `issues/007-notebook-chat.md`
- Цитаты в ответе CLI: `research/002-notebook-link.md, раздел «Цитаты (для 007)»`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
