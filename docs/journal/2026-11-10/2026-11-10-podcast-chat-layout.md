# Подкаст по кнопке и окно в виде чата: 015 + 017 в main

**Дата:** 2026-11-10 · **Проект:** LivingDocs · main · 015 Подкаст по кнопке — done · 017 Окно в виде чата — done · 018 Видеообзор — needs-triage · 019 Хвосты ревью — needs-triage · main @ 5aebe99 — запушено

- **Коммиты:** 7 (с ed556a0)
- **Файлы:** 36
- **Строки:** +2757 −877
- **Rust-тесты:** 141 + 38 (core + src-tauri, cargo test --workspace -j 2)
- **UI-тесты:** 66 → 68 (vitest, утро)
- **Живой подкаст:** 20,8 МБ (Gemini Notebook, podcast.m4a)
- **Коммиты в main:** 7 (fast-forward ed556a0 → 5aebe99)

## Итог

- Кнопка «Подкаст» генерирует аудиообзор блокнота на русском, сохраняет `podcast.m4a` и играет его в окне; проверено на настоящем Gemini Notebook.
- Окно в три колонки: слева проект и файлы документации по пакетам с отметкой «в блокноте», по центру чат с цитатами, справа медиа.
- Пока идёт любая генерация медиа, вторая не запускается — и в бэкенде, и в UI.
- Итог синхронизации — строка-счётчик; списком только пакеты с причиной. Под медиа — имя файла, полный путь в подсказке.
- Документация продукта в `docs/`: как это работает, руководство, архитектура, разработка.
- `main` @ `5aebe99` запушен, `livingdocs.exe` для Stop-hook пересобран.

### Скриншоты

![Три колонки при 1280×800, фейковый провайдер (ночной снимок, до утренней косметики)](../../demo/017-layout-wide.png)
![Узкое окно 560 px: колонки друг под другом](../../demo/017-layout-narrow.png)

## Гайд

### Запуск

```bash
npm run tauri dev
"~/.claude-workspace/D--LivingDocs/research/002-notebook-link/.venv/Scripts/notebooklm.exe" auth check --test
```

### Проверить по шагам

1. Открыть окно: слева видны пакеты проекта и их файлы, без синхронизации.
2. «Синхронизировать» — отметки пакетов меняются на «в блокноте», над списком строка-счётчик.
3. Задать вопрос в центре — ответ пузырём с цитатами [1], [2].
4. Справа «Подкаст» — «Подкаст генерируется — обычно 10–30 минут · 0:00», кнопки медиа неактивны; затем плеер.
5. Перезагрузить окно (F5) — подкаст и инфографика на месте.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Медиа | только «Инфографика» | «Инфографика» и «Подкаст», одна генерация за раз |
| Левая колонка | итог синхронизации со всеми пакетами | счётчик + пакеты с причиной; файлы проекта с отметками |
| Чат | форма и ответ в одной колонке | история с прокруткой, поле вопроса внизу |
| Окно | размер по умолчанию меньше | 1280×800, минимум 480 |

### Ограничения

- Идущую генерацию переживает перезагрузка окна (F5), а не закрытие: закрытие завершает приложение вместе с генерацией.
- Фейковый провайдер держит блокнот в памяти: после перезапуска окна его нужно синхронизировать заново.
- Видео — отдельный тикет 018.

## Техника

### Что поменялось в коде

**Архитектура**

- [рефакторинг] `MediaKind` и `MediaGenerator::generate(kind, …)` — методы и пути только для инфографики → медиа по виду; `MediaStore::kept(key, kind)`
- [новое] `MediaRecipe` в `notebooklm_provider.rs` — аргументы CLI инфографики в коде шагов → слово CLI, бриф, опции и бюджет ожидания — в одной таблице по виду
- [новое] `ProviderError::MediaTimedOut` — таймаут — общий `Failed` с текстом CLI → отдельная ошибка с понятным текстом и минутами
- [новое] Команды `podcast`, `media_state`, `project_files` — `infographic_state` → `media_state` с обоими медиа и видом идущей генерации
- [изменено] Asset protocol и CSP — выключен → scope `$APPDATA/media/**`, `media-src asset:`

**Код**

- [новое] `sync::project_files` — файлы видны только после синхронизации → компоновщик без git + сравнение хеша с манифестом
- [перенесено] `InfographicPanel` → `MediaPanel` — одна кнопка → таблица `KINDS`, плеер `<audio>`
- [новое] `ProjectFiles`, раскладка в `SyncPanel` — одна колонка → три колонки, на узком окне — одна
- [новое] Документация `docs/` — только README → how-it-works, user-guide, architecture, development

### Как это работает

Генерация медиа идёт по виду: `MediaGenerator::generate(kind, notebook, destination)`. Настоящий провайдер берёт `MediaRecipe::of(kind)` и проходит три шага CLI — `generate <слово> <бриф> … --language ru`, `artifact wait --timeout`, `download <слово> <dest> --force`. Фейк записывает вшитую заготовку (`include_bytes!`) тем же путём. Файл пишется через `.part`, поэтому неудачная генерация не трогает прежний.

Tauri держит одну отметку `generating: Mutex<Option<PathBuf>>` на всё приложение. `start_generating` выдаёт RAII-`GeneratingMark`, который снимает отметку при любом исходе. `media_state` по ней сообщает окну вид идущей генерации — после F5 панель показывает «…генерируется…» и опрашивает до результата.

Аудио попадает в окно через asset protocol: `convertFileSrc(path)` плюс `?v=made_at`, чтобы перегенерированный файл не брался из кэша. Инфографика осталась на `data:` URL.

`project_files` вызывает тот же компоновщик, что и синхронизация, но с пустой меткой коммита и без git: хеш пакета считается по телу без заголовка, поэтому сравнение с манифестом текущего провайдера остаётся точным.

#### тип `MediaRecipe` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
struct MediaRecipe { kind: MediaKind, command: &'static str, brief: &'static str, options: &'static [&'static str], ready_timeout_secs: u32, not_generated: &'static str }
```

Всё, чем виды медиа отличаются для CLI, собрано в одной таблице. Шаги генерации общие и читают рецепт; новый вид — новая ветка `of`, без правки шагов.

```rust
MediaKind::Podcast => Self {
    kind,
    command: "audio",
    brief: PODCAST_BRIEF,
    options: &["--format", "deep-dive", "--length", "default"],
    ready_timeout_secs: PODCAST_READY_TIMEOUT_SECS,
    not_generated: "подкаст не сгенерирован",
},
```

#### функция `wait_for_artifact` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn wait_for_artifact(&self, recipe: &MediaRecipe, notebook: &str, artifact: &str) -> Result<(), ProviderError>
```

`call` разделён на `run` и `read_reply`, чтобы до разбора ответа распознать таймаут: `artifact wait` при нём отвечает `{"status":"timeout"}` с кодом 1. Такой ответ становится `MediaTimedOut` с минутами из рецепта, а не общей ошибкой CLI.

```rust
let output = self.runner.run(&args, None)?;
if timed_out(&args, &output) {
    return Err(ProviderError::MediaTimedOut {
        kind: recipe.kind,
        minutes: recipe.ready_timeout_secs / SECS_PER_MINUTE,
    });
}
let _: Ignored =
    read_reply(&args, &output, None).map_err(|error| not_generated(recipe, error))?;
```

#### функция `start_generating` — `src-tauri/src/commands.rs`

```rust
fn start_generating(&self, target: PathBuf) -> Result<GeneratingMark<'_>, CommandError>
```

Одна отметка на все виды, проекты и провайдеры: квота аккаунта общая. `GeneratingMark` снимает отметку в `Drop`, поэтому ошибка, таймаут или паника не оставляют приложение навсегда «занятым».

```rust
let mut generating = lock(&self.generating);
if generating.is_some() {
    return Err(CommandError::busy(MEDIA_BUSY));
}
*generating = Some(target);
Ok(GeneratingMark(&self.generating))
```

#### функция `project_files` — `crates/livingdocs-core/src/sync.rs`

```rust
pub fn project_files(root: &Path, artifacts: Option<&Path>, store: &FileManifestStore) -> Result<Vec<PackageFiles>, SyncError>
```

Список строится без git, провайдера и сети: тот же `compose`, но `commit_label` возвращает пустую строку. Отметка — сравнение `content_hash` пакета с записью в манифесте; блокнота ещё нет — всё «не в блокноте».

У пропущенного и упавшего пакета файлов нет: `PackageOutcome` их не несёт (тикет 019).

```rust
fn notebook_state(manifest: &Manifest, name: &str, content_hash: &str) -> FilesState {
    match manifest.packages.get(name) {
        _ if manifest.notebook.is_none() => FilesState::NotInNotebook,
        None => FilesState::NotInNotebook,
        Some(entry) if entry.content_hash == content_hash => FilesState::InNotebook,
        Some(_) => FilesState::Changed,
    }
}
```

#### компонент `ProjectFiles` — `src/ProjectFiles.tsx`

```ts
export function ProjectFiles({ root, provider, refresh }: { root: string; provider: Settings["provider"] | null; refresh: number })
```

Ответ хранится вместе с папкой и провайдером, для которых он получен, и показывается, только пока оба текущие — тот же приём, что `Kept<T>` в `MediaPanel`. После синхронизации (`refresh`) прежний список остаётся до нового ответа: папка та же, мелькание пустой колонки хуже короткой задержки отметок.

```ts
const answer =
  listing !== null && listing.root === requestedRoot && listing.provider === provider ? listing.answer : null;
```

#### конфиг `assetProtocol` — `src-tauri/tauri.conf.json`

```
"assetProtocol": { "enable": true, "scope": ["$APPDATA/media/**"] }
```

Окну открыта только папка медиа; в CSP `media-src 'self' asset: http://asset.localhost`, в `devCsp` то же. Нужна фича `protocol-asset` у `tauri` в `src-tauri/Cargo.toml`. Scope шире аудио (PNG и `*.part` тоже видны) — вопрос в тикете 019.

### Затронутые модули

```mermaid
flowchart LR
  UI["MediaPanel / ProjectFiles / SyncPanel"]:::touched --> CMD["commands.rs: podcast, media_state, project_files"]:::touched
  CMD --> MEDIA["media.rs: project_media, MediaStore"]:::touched
  CMD --> SYNC["sync.rs: project_files"]:::touched
  MEDIA --> PROV["provider.rs: MediaKind, MediaGenerator"]:::touched
  PROV --> NLM["notebooklm_provider.rs: MediaRecipe"]:::touched
  PROV --> FAKE["fake_provider.rs: заготовки"]:::touched
  SYNC --> COMP["composer.rs"]
  SYNC --> MAN["manifest"]
  NLM --> CLI["notebooklm.exe"]
  classDef touched stroke-width:2px
```

### Генерация подкаста на Gemini Notebook

```mermaid
sequenceDiagram
  participant W as Окно
  participant T as commands.rs
  participant P as NotebookLmProvider
  participant C as notebooklm CLI
  W->>T: podcast(root)
  T->>T: start_generating (иначе busy)
  T->>P: generate(Podcast, notebook, dest)
  P->>C: generate audio бриф --format deep-dive --language ru
  C-->>P: task_id
  P->>C: artifact wait --timeout 2700
  C-->>P: completed | timeout
  P->>C: download audio dest.part --force
  P-->>T: podcast.m4a
  T-->>W: path, made_at
  W->>W: audio src = convertFileSrc(path)?v=made_at
```

### Ветки

```mermaid
gitGraph
  commit id: "ed556a0"
  branch feat/015-podcast-button
  commit id: "99d398b"
  commit id: "65143cb"
  branch feat/017-chat-layout
  commit id: "caeadbe"
  commit id: "72baae3"
  commit id: "2003540"
  commit id: "e441b95"
  commit id: "5aebe99"
  checkout main
  merge feat/017-chat-layout
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +7 −0 | фича protocol-asset у tauri |
| `README.md` | +4 −3 | ссылки на документацию docs/ |
| `crates/livingdocs-core/assets/fake-podcast.m4a` (новый) | +0 −0 | заготовка фейка: AAC-тон ≈3 с |
| `crates/livingdocs-core/src/fake_provider.rs` | +17 −5 | generate по виду, заготовленное аудио |
| `crates/livingdocs-core/src/media.rs` | +24 −17 | project_media(kind), MediaStore::path/kept по виду |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +142 −54 | MediaRecipe, подкаст, распознавание таймаута, call = run + read_reply |
| `crates/livingdocs-core/src/provider.rs` | +46 −2 | MediaKind, MediaTimedOut, generate(kind, …) |
| `crates/livingdocs-core/src/sync.rs` | +74 −0 | project_files, FilesState, PackageFiles |
| `crates/livingdocs-core/tests/fake_provider.rs` | +21 −3 | тесты под generate(kind) и заготовку подкаста |
| `crates/livingdocs-core/tests/fixtures/notebooklm/22-generate-audio-started.json` (новый) | +4 −0 | ответ CLI на старт подкаста |
| `crates/livingdocs-core/tests/fixtures/notebooklm/23-download-audio.json` (новый) | +10 −0 | ответ CLI на скачивание аудио |
| `crates/livingdocs-core/tests/fixtures/notebooklm/24-artifact-wait-timeout.json` (новый) | +5 −0 | ответ artifact wait при таймауте |
| `crates/livingdocs-core/tests/media.rs` | +179 −22 | подкаст: файл ftyp, kept, прежний файл при сбое |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +140 −2 | аргументы CLI подкаста, лимит, сбой, таймаут |
| `crates/livingdocs-core/tests/project_files.rs` (новый) | +107 −0 | до/после синхронизации, правка файла, нет папки |
| `docs/README.md` (новый) | +14 −0 | оглавление документации |
| `docs/architecture.md` (новый) | +111 −0 | модули, шов провайдера, asset protocol |
| `docs/development.md` (новый) | +62 −0 | сборка, тесты, живая проверка, рецепт вида медиа с MediaKind::ALL |
| `docs/how-it-works.md` (новый) | +88 −0 | пакеты, манифест, синхронизация, медиа |
| `docs/user-guide.md` (новый) | +90 −0 | окно, колонки, медиа; F5 vs закрытие окна; итог синхронизации |
| `src-tauri/Cargo.toml` | +1 −1 | фича protocol-asset |
| `src-tauri/src/commands.rs` | +231 −52 | podcast, media_state, project_files, одна отметка генерации |
| `src-tauri/src/lib.rs` | +3 −1 | регистрация команд |
| `src-tauri/tauri.conf.json` | +10 −4 | assetProtocol, CSP media-src, окно 1280×800, минимум 480 |
| `src/App.css` | +217 −29 | три колонки, чат, плеер, файлы проекта, узкое окно |
| `src/ChatPanel.test.tsx` | +12 −0 | подсказка в пустом чате, поле внизу |
| `src/ChatPanel.tsx` | +45 −27 | история с прокруткой, форма внизу |
| `src/InfographicPanel.test.tsx` | +0 −373 | переименован в MediaPanel.test.tsx |
| `src/InfographicPanel.tsx` | +0 −211 | заменён MediaPanel |
| `src/MediaPanel.test.tsx` (новый) | +492 −0 | подкаст, одна генерация, восстановление после F5, подпись с именем файла |
| `src/MediaPanel.tsx` (новый) | +256 −0 | KINDS, плеер через convertFileSrc, SavedAs |
| `src/ProjectFiles.test.tsx` (новый) | +107 −0 | список без синхронизации, смена папки и провайдера |
| `src/ProjectFiles.tsx` (новый) | +92 −0 | пакеты и файлы, ответ привязан к папке и провайдеру |
| `src/SyncPanel.test.tsx` | +35 −7 | три колонки, счётчик вместо списка пакетов |
| `src/SyncPanel.tsx` | +81 −58 | раскладка, итог — счётчик и пакеты с причиной |
| `src/api.ts` | +30 −6 | MediaKind, MediaState, generatePodcast, projectFiles |

### Решения

#### Аудио через asset protocol
- **Почему:** файл 20 МБ; плеер читает его напрямую с диска
- **Отвергли:** `data:` URL через IPC, как у инфографики: base64 раздувает передачу
- **Риск:** scope `$APPDATA/media/**` шире аудио — тикет 019

#### Одна генерация медиа на всё приложение
- **Почему:** квота аккаунта общая для всех видов и проектов
- **Отвергли:** блокировка на вид или на проект
- **Риск:** отметка в памяти — закрытие окна прерывает генерацию

#### Файлы проекта из компоновщика без git
- **Почему:** список виден сразу и совпадает с тем, что уйдёт в блокнот
- **Отвергли:** `list_sources` у провайдера — сеть на каждое открытие; обход файловой системы — расходится с пакетами
- **Риск:** у пропущенного пакета файлов не видно — 019

#### Итог синхронизации — счётчик и пакеты с причиной
- **Почему:** добавленные и неизменные уже видны отметками в «Файлах проекта»
- **Отвергли:** два полных списка пакетов в одной колонке
- **Риск:** —

#### Список файлов привязан к папке и провайдеру
- **Почему:** чужой список не виден ни мгновения; после синхронизации нет мелькания
- **Отвергли:** сброс списка в начале каждого эффекта
- **Риск:** —

#### Видео — отдельный тикет 018
- **Почему:** свой формат, своя квота и заготовка mp4 без ffmpeg
- **Отвергли:** добавить видео в 017 вместе с раскладкой
- **Риск:** —

### Проверка

- cargo test --workspace -j 2 (через очередь): exit 0 · core 141, src-tauri 38
- vitest: 68 / 68
- tsc --noEmit: 0
- /review Standards (Opus): 0 жёстких, 4 + 5 запахов
- /review Spec (Opus) (остальное — 019): 7 мелких, 3 исправлены
- Живой подкаст, Gemini Notebook: играет в окне, 20,8 МБ
- cargo build -p livingdocs (exe для Stop-hook): exit 0

fmt и clippy прогнаны ночью, утром Rust-код не менялся и они не перезапускались. Статус CI на push не проверен.

### Коммиты

- `99d398b` Generalize media generation over a media kind
- `65143cb` Generate a podcast of the project's notebook on request
- `caeadbe` Lay the window out as a chat: files, conversation, media
- `72baae3` Explain how the project works in docs/
- `2003540` Stop repeating packages in the sidebar and shorten media captions
- `e441b95` Show project files only for the folder and provider they were listed for
- `5aebe99` Correct what survives a running generation and the media recipe

### Ход сессии

1. **Ночь.** Отдельная сессия: префакторинг медиа по виду и подкаст (015), раскладка-чат и `project_files` (017), `docs/`. Полный `cargo test --workspace` остановлен из-за нехватки памяти.
2. **Сверка.** Решения 017 утверждены: видео в 018, список из компоновщика, окно 1280×800. Замечены дубль пакетов слева и длинный путь под медиа.
3. **Baseline.** `cargo test --workspace -j 2` через очередь — exit 0. Первый vitest не стартовал воркеры, пока шла сборка: перезапуск после неё.
4. **Косметика.** TDD: счётчик вместо списка пакетов, имя файла с путём в подсказке — `2003540`.
5. **Ревью.** `/review ed556a0` по двум осям на Opus. Обе оси независимо нашли устаревший список файлов при смене папки.
6. **Фиксы.** `e441b95` — список привязан к папке и провайдеру (2 теста RED → GREEN); `5aebe99` — строка про F5 и рецепт вида медиа. Остальное — 019.
7. **Живая проверка.** Перелогин `notebooklm login --browser chrome`; подкаст по `D:\LivingDocs` сгенерирован и играет. Ответы CLI, составленные по исходникам, совпали с живыми.
8. **Выпуск.** Fast-forward в `main`, push, пересборка `livingdocs.exe`, worktree удалён, ветки оставлены.

## Дальше

### Открытые вопросы

- **018 Видеообзор.** Решить формат (`explainer`/`brief`/`cinematic`/`short`), бюджет ожидания и заготовку mp4 без ffmpeg; до кода — вывести `MediaKind::ALL` из исчерпывающего `match`.
- **019 Хвосты ревью.** Префикс «Блокнот недоступен» у таймаута и лимита, `overflow-wrap` на 480 px, файлы у пропущенного пакета, scope asset protocol, запахи.
- **Статус CI.** Прогон GitHub Actions на `5aebe99` не проверен.
- **Stop-hook на новом exe.** Синхронизация хуком после пересборки не наблюдалась отдельно.
- **Свободные тикеты.** 016 (вывод sync без окна в release) и 012 (блокнот и Google-аккаунт) — `ready-for-agent`.

### Ссылки

- Тикет 015: `issues/015-podcast-button.md`
- Тикет 017: `issues/017-chat-layout.md`
- Тикет 018: `issues/018-video-media.md`
- Тикет 019: `issues/019-review-followups-015-017.md`
- Рецепт вида медиа: `docs/development.md`
