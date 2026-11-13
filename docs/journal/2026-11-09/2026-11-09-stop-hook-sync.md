# Автосинхронизация по хуку Stop (тикет 009)

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · main @ 21c4628 — запушен в origin · issues/009-stop-hook-sync.md — done · feat/009-stop-hook-sync — ветка оставлена, worktree удалён

- **Коммиты:** 2 (с 6b8333f)
- **Файлы:** 17
- **Строки:** +719 −51
- **Тесты Rust:** 142 → 153 (cargo test --workspace)
- **Тесты UI:** 33 → 36 (vitest)
- **Находки ревью:** 10 (6 исправлено, 1 в ♻️, 1 отложена, 2 отклонены)
- **Живые срабатывания хука:** 2 (15:42 и 15:49, реальный блокнот)

## Итог

- `livingdocs.exe sync <папка>` синхронизирует проект без окна; коды выхода 0, 3, 1, 64, код 2 не используется.
- Хук `Stop` в `D:\LivingDocs\.claude\settings.local.json` запускает синхронизацию асинхронно в конце каждого хода Claude.
- Открытое окно само показывает «Фоновая синхронизация в ЧЧ:ММ» с итогом по пакетам или ошибкой.
- Окно и хук делят межпроцессную файловую блокировку: окно отказывает с `busy`, хук ждёт своей очереди.
- Фейковый провайдер в фоне отклоняется: его блокнот живёт только в памяти окна.
- Атомарная запись JSON и имя файла по ключу проекта вынесены в модуль ядра `store_file`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
bash ~/.claude/scripts/test-slot.sh -- cargo build -p livingdocs
target/debug/livingdocs.exe sync D:\LivingDocs
npm run tauri dev
```

### Проверить по шагам

1. Откройте окно, укажите папку `D:\LivingDocs` и провайдер Gemini Notebook.
2. Измените документ проекта: ADR в репозитории или тикет в хранилище артефактов.
3. Дождитесь конца хода Claude в сессии с cwd `D:\LivingDocs`.
4. В течение минуты окно показывает «Фоновая синхронизация в ЧЧ:ММ» с изменённым пакетом «заменён».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Запуск exe | всегда открывает окно | `sync <папка>` — без окна, иначе окно |
| Синхронизация в окне при занятой блокировке | ожидание внутрипроцессного мьютекса | сразу отказ «Синхронизация уже идёт в фоне — дождитесь её итога» |
| Итог синхронизации в окне | только после нажатия кнопки | и после фоновой синхронизации, если она закончилась при открытом окне |

### Ограничения

- Release-сборка собрана с `windows_subsystem = "windows"`: у `sync` нет консоли, из PowerShell и cmd вывод и код выхода не видны.
- Окно показывает только записи новее своего открытия; время — без даты.
- С фейковым провайдером фоновая синхронизация всегда завершается кодом 1.
- Хук срабатывает только в сессиях с cwd `D:\LivingDocs`; сессии в worktree его не видят.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Подкоманда `sync <папка>` того же exe — exe только открывал окно → `cli::parse` выбирает окно, синхронизацию без окна или ошибку использования
- [изменено] Блокировка синхронизации — `sync_lock: Mutex<()>` внутри процесса → файл `sync.lock` в папке данных, `File::lock` / `try_lock`
- [новое] Запись фонового итога — — → `background/<провайдер>/<sha>.json` с `finished_at` и `synced`/`failed`
- [новое] IPC-команда `last_background_sync` — — → окно читает запись по папке и текущему провайдеру

**Код**

- [новое] Опрос в `SyncPanel` — — → `useBackgroundSync`: сразу, раз в 5 с и при фокусе
- [изменено] Типы итога в ядре — `SyncSummary` только `Serialize` → `Serialize` + `Deserialize`; `sync::project_key` публичный
- [рефакторинг] Модуль ядра `store_file` — четыре копии temp+rename и SHA-имени → `project_key_name`, `write_json_atomically`; `hex_sha256` снова `pub(crate)`
- [новое] Хук `Stop` вне репо — — → `.claude/settings.local.json` с `async: true`, файл в `.gitignore`

### Как это работает

Claude Code в конце хода запускает async-хук `Stop`: `livingdocs.exe sync "$CLAUDE_PROJECT_DIR"`. `run()` разбирает `args_os`; на `sync` он не строит Tauri-приложение, а берёт папку данных как `dirs::data_dir()/<identifier>` — так же, как Tauri вычисляет `app_data_dir`. Поэтому фоновый процесс и окно делят настройки, манифесты и блокировку.

`AppState::sync_in_background` ждёт `sync.lock`, отклоняет фейкового провайдера, синхронизирует и пишет запись итога, не отпуская блокировку. Записи ложатся в порядке синхронизаций, временный `.tmp` двух записей не сталкивается. Ключ записи — SHA-256 канонической папки, поэтому `D:/LivingDocs` из хука и `D:\LivingDocs` из окна попадают в один файл.

Окно опрашивает `last_background_sync` для введённой папки. Запись применяется, только если она новее момента открытия окна и последнего показанного для этой папки итога, включая синхронизацию по кнопке. Затем перепроверяется свежесть блокнота.

Код выхода 2 исключён на уровне типа: у `Stop` он не даёт Claude остановиться. Неверные аргументы дают 64, несостоявшаяся синхронизация — 1, пакеты с ошибкой — 3.

#### функция `sync_in_background` — `src-tauri/src/commands.rs`

```rust
pub fn sync_in_background(&self, root: &Path) -> BackgroundRun
```

Блокировка берётся в режиме ожидания и живёт до конца функции, то есть до записи итога. Ошибка блокировки, отказ фейка и сбой синхронизации идут в одну ветку `Err` и одинаково записываются для окна.

Без канонической папки (её нет на диске) запись не создаётся: остаются только stderr и код 1.

```rust
let lock = self.lock_sync(LockWait::Wait);
let result = match (&lock, self.settings().provider) {
    (Err(error), _) => Err(error.clone()),
    (Ok(_), ProviderChoice::Fake) => Err(CommandError::provider(FAKE_IN_BACKGROUND)),
    (Ok(_), ProviderChoice::NotebookLm) => self.sync_holding_lock(root),
};
let run = self.finish_background(root, result);
drop(lock);
run
```

#### функция `lock_sync` — `src-tauri/src/commands.rs`

```rust
fn lock_sync(&self, wait: LockWait) -> Result<fs::File, CommandError>
```

`File::lock` на Windows — `LockFileEx` на дескриптор, поэтому два потока окна исключают друг друга так же, как окно и процесс хука; мьютекс больше не нужен. ОС снимает блокировку вместе с дескриптором, и зависшего lock-файла не бывает.

Окно вызывает `LockWait::Refuse` и получает `busy`, хук — `LockWait::Wait`.

```rust
match wait {
    LockWait::Wait => file.lock().map_err(unavailable)?,
    LockWait::Refuse => match file.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            return Err(CommandError::busy(SYNC_BUSY));
        }
        Err(fs::TryLockError::Error(error)) => return Err(unavailable(error)),
    },
}
```

#### тип `HeadlessExit` — `src-tauri/src/background.rs`

```rust
pub enum HeadlessExit { Synced, NotSynced, PartlySynced, Usage }
```

Коды выхода собраны в одном `match`, и значения 2 среди них нет: для хука `Stop` оно означает «не дать Claude остановиться».

```rust
pub fn code(self) -> i32 {
    match self {
        Self::Synced => 0,
        Self::NotSynced => 1,
        Self::PartlySynced => 3,
        Self::Usage => 64,
    }
}
```

#### функция `parse` — `src-tauri/src/cli.rs`

```rust
pub fn parse(args: &[OsString]) -> Launch
```

Принимает `OsString`: `std::env::args()` паниковал бы на не-Unicode аргументе ещё до открытия окна. Без окна запускает только первый аргумент `sync`; всё остальное открывает окно, как раньше.

```rust
match args {
    [command, rest @ ..] if command.to_str() == Some("sync") => match rest {
        [root] => Launch::Sync {
            root: PathBuf::from(root),
        },
        _ => Launch::Usage,
    },
    _ => Launch::Window,
}
```

#### хук `useBackgroundSync` — `src/SyncPanel.tsx`

```ts
function useBackgroundSync(root: string, onRecord: (root: string, record: BackgroundSync) => void)
```

Опрос перезапускается на каждую папку и сразу делает первый запрос. Устаревшие ответы отсекает флаг `cancelled` из очистки эффекта, а колбэк получает опрошенную папку, а не текущую.

`shownAt` — `Map` папка → время; по умолчанию отсчёт идёт от `openedAt`. `markShown` вызывается после синхронизации по кнопке, чтобы более старая фоновая запись её не перекрыла.

```ts
lastBackgroundSync(root)
  .then((record) => {
    if (!record || cancelled) return;
    const finishedAt = Date.parse(record.finished_at);
    if (!(finishedAt > (shownAt.current.get(root) ?? openedAt.current))) return;
    shownAt.current.set(root, finishedAt);
    onRecordRef.current(root, record);
  })
  .catch(() => {});
```

#### функция `write_json_atomically` — `crates/livingdocs-core/src/store_file.rs`

```rust
pub fn write_json_atomically(path: &Path, value: &impl Serialize) -> io::Result<()>
```

Одна реализация temp+rename для манифеста, фоновых записей и настроек; рядом `project_key_name` — общее имя по ключу проекта для манифеста, медиа и записей.

```rust
let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
if let Some(dir) = path.parent() {
    fs::create_dir_all(dir)?;
}
let temp = path.with_extension("json.tmp");
fs::write(&temp, json)?;
fs::rename(&temp, path)
```

### Поток фоновой синхронизации

```mermaid
sequenceDiagram
  participant CC as Claude Code
  participant CLI as livingdocs.exe sync
  participant L as sync.lock
  participant NB as notebooklm-py
  participant R as background record
  participant W as Окно
  CC->>CLI: Stop (async)
  CLI->>L: lock (ждёт)
  CLI->>NB: синхронизация пакетов
  NB-->>CLI: итог
  CLI->>R: write_json_atomically
  CLI->>L: снять
  CLI-->>CC: код 0 / 1 / 3
  loop раз в 5 с и при фокусе
    W->>R: last_background_sync
  end
  R-->>W: запись новее показанной
  W->>W: «Фоновая синхронизация в ЧЧ:ММ»
```

### Затронутые модули

```mermaid
flowchart LR
  hook[Хук Stop]:::touched --> lib[lib.rs run]:::touched
  lib --> cli[cli.rs]:::touched
  lib --> cmd[commands.rs AppState]:::touched
  cmd --> bg[background.rs]:::touched
  bg --> sf[core store_file]:::touched
  cmd --> sync[core sync]:::touched
  sf --> man[core manifest]:::touched
  sf --> med[core media]:::touched
  sf --> set[settings.rs]:::touched
  ui[SyncPanel.tsx]:::touched --> api[api.ts]:::touched --> cmd
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `.gitignore` | +1 −0 | игнор `.claude/settings.local.json` с машинным хуком |
| `Cargo.lock` | +1 −0 | `dirs` в зависимостях приложения |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `store_file` |
| `crates/livingdocs-core/src/manifest.rs` | +5 −14 | запись и имя файла через `store_file` |
| `crates/livingdocs-core/src/media.rs` | +4 −3 | папка проекта через `project_key_name` |
| `crates/livingdocs-core/src/store_file.rs` (новый) | +26 −0 | `project_key_name`, `write_json_atomically` |
| `crates/livingdocs-core/src/sync.rs` | +5 −5 | `Deserialize` у итога, `project_key` публичный |
| `src-tauri/Cargo.toml` | +1 −0 | зависимость `dirs = "7"` |
| `src-tauri/src/background.rs` (новый) | +82 −0 | `HeadlessExit`, `BackgroundRecord`, `BackgroundStore` |
| `src-tauri/src/cli.rs` (новый) | +71 −0 | разбор аргументов `Launch` |
| `src-tauri/src/commands.rs` | +328 −15 | файловая блокировка, `sync_in_background`, `last_background_sync`, тесты |
| `src-tauri/src/lib.rs` | +38 −1 | развилка окно / `sync` без окна, папка данных через `dirs` |
| `src-tauri/src/settings.rs` | +3 −8 | запись через `write_json_atomically` |
| `src/SyncPanel.test.tsx` | +76 −3 | тесты фонового итога, сбоя и записи старше открытия окна |
| `src/SyncPanel.tsx` | +67 −2 | `useBackgroundSync`, строка «Фоновая синхронизация в ЧЧ:ММ» |
| `src/api.ts` | +10 −0 | тип `BackgroundSync`, `lastBackgroundSync` |
| `crates/livingdocs-core/src/package.rs` | +0 −0 | `hex_sha256` открыт, затем снова `pub(crate)` |

### Решения

#### Один exe с подкомандой `sync`
- **Почему:** одна папка данных и один identifier с окном, одна сборка
- **Отвергли:** отдельный консольный бинарь: вторая сборка Tauri-зависимостей и риск разойтись в пути к данным
- **Риск:** release-сборка без консоли

#### Окно отказывает, хук ждёт
- **Почему:** у окна есть человек, которому нужен быстрый ответ; хук не может пропустить ход, иначе потеряются правки этого хода
- **Отвергли:** ждут оба (кнопка зависает за минутной фоновой синхронизацией) или хук пропускает при занятой блокировке
- **Риск:** очередь хуков из нескольких сессий выполняется последовательно

#### Файловая блокировка `File::lock`
- **Почему:** работает между процессами, ОС снимает её вместе с дескриптором
- **Отвергли:** lock-файл через `create_new`: остаётся после падения процесса
- **Риск (закрыт):** 

#### Запись итога + опрос окна
- **Почему:** без новых зависимостей и потоков, окно может быть закрыто
- **Отвергли:** наблюдение за папкой через `notify` и Tauri-событие
- **Риск (закрыт):** задержка до 5 с

#### Фейковый провайдер в фоне отклоняется
- **Почему:** новый процесс получил бы пустой фейк и сбросил бы манифест окна
- **Отвергли:** синхронизировать в собственный фейк процесса
- **Риск (закрыт):** 

#### Хук в `settings.local.json` вне git
- **Почему:** срабатывает только в основном checkout
- **Отвергли:** `.claude/settings.json` в git: сессии в worktree создали бы блокнот «LivingDocs-0NN»
- **Риск:** exe нужно пересобирать после слияний

### Проверка

- cargo test --workspace (до и после ♻️): 153 / 153
- vitest: 36 / 36
- tsc --noEmit: 0
- cargo clippy --workspace --tests: 0 предупреждений
- /code-review high: 10 находок, 6 исправлено
- Живой хук Stop: синхронизация 15:42 и 15:49, окно обновилось само

Первый полный прогон Rust был остановлен при нехватке памяти (`link.exe` 0xc0000142); повтор с `-j 2` прошёл.

### Коммиты

- `8430e30` Sync without a window from the Claude Code Stop hook
- `21c4628` Share per-project file naming and atomic JSON writes

### Ход сессии

1. **План.** Решения: запись + опрос, отказ фейка с кодом 1, хук в `settings.local.json`; «План» записан в тикет, worktree `D:\LivingDocs-009`.
2. **Baseline.** Rust 142/0, UI 33/33 на `6b8333f`.
3. **UI.** RED на отсутствии опроса; первый опрос ждал 5 с, пока папка пуста, — опрос перенесён на смену папки; таймаут под поддельными таймерами снят возвратом настоящих.
4. **Rust.** RED по 8 тестам одним прогоном; тест блокировки сначала прошёл без блокировки из-за медленных запусков `git` — окно расширено до 2 с, получен честный RED.
5. **Нехватка памяти.** Полный прогон остановлен системой; после закрытия игры повтор с `-j 2` дал 151/0.
6. **Ревью.** `/code-review high`: исправлены общий `shownAt`, показ старых записей, ожидание окна за хуком, запись после снятия блокировки, `env::args`, гонка папки в колбэке.
7. **♻️.** `store_file` вместо четырёх копий; 153/0 до и после.
8. **Живая проверка.** Слияние fast-forward, сборка exe в `D:\LivingDocs`, хук; записи 15:42 и 15:49, окно показало итог само; пуш в origin, worktree удалён.

## Дальше

### Открытые вопросы

- **Консоль в release-сборке.** `windows_subsystem = "windows"` скрывает вывод и код выхода `sync` в PowerShell и cmd; кандидат — `AttachConsole(ATTACH_PARENT_PROCESS)` в режиме без окна.
- **Хук на каждом ходе.** `Stop` срабатывает в конце каждого хода; число вызовов `notebooklm-py` при синхронизации без изменений не измерено.
- **Exe хука.** Хук запускает `D:\LivingDocs\target\debug\livingdocs.exe`; после слияний его нужно пересобирать, иначе работает прежний код.
- **Ветка 009.** `feat/009-stop-hook-sync` слита fast-forward и оставлена; удалить — по решению пользователя.
- **Следующий тикет.** 010 — сценарий демо (`ready-for-human`).

### Ссылки

- Тикет: `issues/009-stop-hook-sync.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
