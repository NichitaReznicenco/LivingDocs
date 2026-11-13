# Реальный провайдер Gemini Notebook (тикет 006)

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · issues/006-notebooklm-provider.md — done · main @ 562b3ba — запушен в origin · feat/006-notebooklm-provider — ветка оставлена, worktree удалён

- **Коммиты:** 2 (с 5a8ef53)
- **Файлы:** 24
- **Строки:** +1225 −19
- **Rust-тесты:** 85 → 107 (cargo test --workspace)
- **UI-тесты:** 12 → 15 (vitest)
- **Ручная проверка:** 6 / 6 (tauri dev, реальный блокнот)
- **Находки ревью:** 10 + 7 (Standards + Spec, 1 Important)

## Итог

- Синхронизация заливает пакеты в настоящий блокнот Gemini Notebook через `notebooklm-py` 0.8.6; повтор ничего не меняет, изменённый пакет заменяется.
- В окне появился блок «Провайдер»: фейковый или Gemini Notebook и путь к `notebooklm.exe`; переключение действует без перезапуска.
- У каждого провайдера свой каталог манифестов — переключение туда и обратно не создаёт второй реальный блокнот.
- Истёкший вход, отсутствующий CLI, неверный путь и сетевые сбои показываются в окне текстом с подсказкой, что сделать.
- Живые образцы показали, что пропавший блокнот CLI сообщает как `NOTEBOOKLM_ERROR`, а не `NOT_FOUND`; провайдер распознаёт его по фразе сервера.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
notebooklm login --browser chrome
```

### Проверить по шагам

1. В списке «Провайдер» выбрать «Gemini Notebook (notebooklm-py)».
2. В поле «Путь к notebooklm» указать `notebooklm.exe` (пусто — искать в `PATH`) и щёлкнуть мимо поля.
3. Указать папку проекта `D:\LivingDocs` и нажать «Синхронизировать» — на notebooklm.google.com появится блокнот «LivingDocs» с пакетами.
4. После правки документа повторная синхронизация показывает один пакет «заменён»; открытую вкладку сайта обновить через F5.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Провайдер | только фейковый, в памяти | фейковый или реальный, выбор хранится в `settings.json` |
| Манифесты | общий каталог `manifests/` | `manifests/fake/` и `manifests/notebooklm/` |
| Ошибка блокнота | одна строка `Failed` | вход, сеть, установка, путь — свой текст с подсказкой |

### Ограничения

- Открытая вкладка notebooklm.google.com не узнаёт о замене источника через CLI — нужен F5.
- Синхронизация пакета занимает 15–20 с: загрузка и ожидание обработки (`source wait`).
- Название блокнота — имя папки проекта; синхронизация из worktree создала бы блокнот с именем worktree.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Шов `CliRunner` на границе процесса — у провайдера не было своей границы ввода-вывода → `NotebookLmProvider<R: CliRunner>`; в тестах — записанные ответы CLI
- [изменено] `ProviderError` — `NotebookNotFound`, `SourceNotFound`, `Failed` → плюс `AuthRequired`, `Network`, `NotInstalled` с подсказками в `Display`
- [изменено] `AppState` — один `FakeProvider` и один каталог манифестов → настройки, выбор провайдера на каждый вызов, каталог манифестов на провайдер

**Код**

- [новое] `ProcessRunner` — UTF-8 для Python, `CREATE_NO_WINDOW`, запись stdin в отдельном потоке
- [новое] `settings.rs` — `Settings`, `ProviderChoice`, атомарное сохранение, нормализация пути
- [новое] IPC `get_settings` / `save_settings` и блок `ProviderSettings` — выбор применяется только после сохранения
- [новое] Фикстуры `tests/fixtures/notebooklm/` — ответы CLI из прототипа 002 и живых прогонов этой сессии
- [рефакторинг] `562b3ba` — константы наверх, один `impl ProcessRunner`, `NotebookLm`, `manifests_for`

### Как это работает

Сверка (`reconcile.rs`) не менялась: она по-прежнему говорит с блокнотом через `NotebookProvider`. Новая реализация `NotebookLmProvider` превращает каждый вызов в команду `notebooklm … --json` и отдаёт её `CliRunner`. В приложении это `ProcessRunner`, в тестах — `ScriptedRunner` с записанными ответами.

CLI отвечает JSON в stdout при любом коде выхода. Ответ с `error: true` — конверт ошибки, его `code` и `message` переводятся в `ProviderError`. Что значит «не найдено», решает вызывающая операция: для списка источников — пропал блокнот, для удаления — пропал источник, для ожидания — пакет не обработан.

Текст пакета идёт в stdin (`source add -`), потому что пакет до 1 МБ не помещается в командную строку Windows. `add_source` возвращает id только после `source wait`, поэтому при замене старый источник удаляется, когда новый уже готов.

`AppState` читает настройки заново на каждую синхронизацию и проверку свежести. Фейковый провайдер живёт столько же, сколько приложение, а у каждого провайдера свой `FileManifestStore`: id фейкового блокнота никогда не попадает в манифест реального.

#### функция `classify` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn classify(reply: &serde_json::Value, missing: Option<ProviderError>) -> ProviderError
```

Переводит конверт ошибки CLI в ошибку провайдера. Порядок охранных условий — это политика: вход и сеть проверяются раньше «не найдено», чтобы истёкший вход вёл к подсказке про `login`, а не к сбросу манифеста.

Пропавший блокнот `notebooklm-py` 0.8.6 сообщает не кодом `NOT_FOUND`, а `NOTEBOOKLM_ERROR` с фразой сервера; это выяснилось на живом образце. Любая другая `NOTEBOOKLM_ERROR` остаётся `Failed`: ложное «блокнот пропал» сбросило бы манифест и создало второй блокнот.

```rust
let code = reply["code"].as_str().unwrap_or_default();
let message = reply["message"].as_str().unwrap_or(code).to_string();
let is_missing =
    code == "NOT_FOUND" || (code == "NOTEBOOKLM_ERROR" && message.contains(SERVER_NOT_FOUND));
match missing {
    _ if code.starts_with("AUTH_") => ProviderError::AuthRequired,
    _ if code == "NETWORK_ERROR" => ProviderError::Network(message),
    Some(missing) if is_missing => missing,
    _ => ProviderError::Failed(message),
}
```

#### функция `NotebookLmProvider::call` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn call<T: DeserializeOwned>(&self, args: &[&str], stdin: Option<&str>, missing: Option<ProviderError>) -> Result<T, ProviderError>
```

Общий путь всех операций. Сначала stdout разбирается как JSON, и только потом смотрится код выхода. В ответах `source wait` поле `error` — строка с описанием, а не флаг, поэтому конверт ошибки опознаётся строго по `error: true`.

```rust
let output = self.runner.run(args, stdin)?;
let reply: serde_json::Value =
    serde_json::from_str(&output.stdout).map_err(|_| unreadable_reply(args, &output))?;
if reply.get("error") == Some(&serde_json::Value::Bool(true)) {
    return Err(classify(&reply, missing));
}
if output.exit_code != Some(0) {
    return Err(
        match reply.get("error").and_then(serde_json::Value::as_str) {
            Some(reason) => ProviderError::Failed(reason.to_string()),
            None => unreadable_reply(args, &output),
        },
    );
}
serde_json::from_value(reply).map_err(|_| unreadable_reply(args, &output))
```

#### функция `ProcessRunner::run` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<CliOutput, ProviderError>
```

`PYTHONUTF8=1` и `PYTHONIOENCODING=utf-8`: на консоли cp1251 Python падает на кириллице и эмодзи. `CREATE_NO_WINDOW` убирает мигающее консольное окно на каждый вызов из GUI-приложения.

stdin пишется из потока `thread::scope`, пока `wait_with_output` вычитывает stdout и stderr: так пакет в 1 МБ не блокируется на заполненном канале, а текст не копируется. Отсутствующая программа даёт `NotInstalled`, любая другая ошибка запуска (например, путь к каталогу) — `Failed` с подсказкой про настройки.

```rust
let mut child = command.spawn().map_err(|error| self.spawn_error(&error))?;
let pipe = child.stdin.take();
let output = thread::scope(|scope| {
    if let (Some(mut pipe), Some(text)) = (pipe, stdin) {
        scope.spawn(move || pipe.write_all(text.as_bytes()));
    }
    child.wait_with_output()
})
.map_err(|error| ProviderError::Failed(format!("notebooklm прервался: {error}")))?;
```

#### функция `AppState::with_provider` — `src-tauri/src/commands.rs`

```rust
fn with_provider<T>(&self, run: impl FnOnce(&dyn NotebookProvider, &FileManifestStore) -> T) -> T
```

Настройки читаются на каждый вызов, поэтому смена провайдера действует со следующей синхронизации без перезапуска. Реальный провайдер дёшев и собирается заново; фейковый хранится в `AppState`, чтобы его блокнот пережил переключение туда и обратно.

```rust
let settings = self.settings();
let manifests = self.manifests_for(settings.provider);
match settings.provider {
    ProviderChoice::Fake => run(&self.fake, &manifests),
    ProviderChoice::NotebookLm => {
        let runner = ProcessRunner::new(settings.notebooklm_program());
        run(&NotebookLmProvider::new(runner), &manifests)
    }
}
```

#### компонент `ProviderSettings` — `src/SyncPanel.tsx`

```ts
function ProviderSettings({ onSaved }: { onSaved: () => void })
```

Выбор применяется в состоянии только после успешного `save_settings`: иначе при ошибке записи селект показывал бы провайдера, которым бэкенд не пользуется (находка ревью). `onSaved` перезапускает проверку свежести — у другого провайдера другой манифест.

```ts
async function save(next: Settings) {
  setError(null);
  try {
    await saveSettings(next);
    setSettings(next);
    onSaved();
  } catch (failure) {
    setError(errorMessage(failure));
  }
}
```

### Затронутые модули

```mermaid
flowchart LR
  UI[SyncPanel / ProviderSettings]:::touched --> IPC[commands.rs AppState]:::touched
  IPC --> SET[settings.rs]:::touched
  IPC --> SYNC[sync.rs]
  SYNC --> REC[reconcile.rs]
  REC --> SEAM{{NotebookProvider}}
  SEAM --> FAKE[FakeProvider]
  SEAM --> REAL[NotebookLmProvider]:::touched
  REAL --> RUN{{CliRunner}}:::touched
  RUN --> PROC[ProcessRunner]:::touched
  PROC --> CLI[(notebooklm.exe)]
  classDef touched stroke-width:2px
```

### Замена изменённого пакета

```mermaid
sequenceDiagram
  participant R as Reconciler
  participant P as NotebookLmProvider
  participant C as notebooklm CLI
  R->>P: add_source(nb, пакет, текст)
  P->>C: source add - --type text --title … (текст в stdin)
  C-->>P: source.id = новый
  P->>C: source wait новый --timeout 300
  C-->>P: status: ready
  P-->>R: SourceId(новый)
  R->>R: манифест ← новый id
  R->>P: delete_source(nb, старый)
  P->>C: source delete старый -y
  C-->>P: deleted
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +1 −0 | `tempfile` у `livingdocs` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `notebooklm_provider` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` (новый) | +284 −0 | `CliRunner`, `ProcessRunner`, `NotebookLmProvider`, разбор и классификация ответов CLI |
| `crates/livingdocs-core/src/provider.rs` | +12 −0 | варианты `AuthRequired`, `Network`, `NotInstalled` с подсказками |
| `crates/livingdocs-core/tests/fixtures/notebooklm/00-auth-required.json` (новый) | +11 −0 | вход не выполнен, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/02-create.json` (новый) | +10 −0 | создание блокнота, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/03-add-text-03-tickets.json` (новый) | +8 −0 | добавление текстового источника, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/04-wait-01-glossary.json` (новый) | +6 −0 | источник готов, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/04-wait-timeout.json` (новый) | +7 −0 | таймаут ожидания, собран по исходникам `notebooklm-py` |
| `crates/livingdocs-core/tests/fixtures/notebooklm/05-list-before-delete.json` (новый) | +46 −0 | список источников, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/07-delete-source.json` (новый) | +7 −0 | удаление источника, образец 002 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/14-auth-expired.json` (новый) | +5 −0 | истёкший вход, живой образец этой сессии |
| `crates/livingdocs-core/tests/fixtures/notebooklm/15-list-missing-notebook.json` (новый) | +5 −0 | пропавший блокнот как `NOTEBOOKLM_ERROR`, живой образец |
| `crates/livingdocs-core/tests/fixtures/notebooklm/16-delete-missing-source.json` (новый) | +5 −0 | пропавший источник как `NOT_FOUND`, живой образец |
| `crates/livingdocs-core/tests/fixtures/notebooklm/17-network-error.json` (новый) | +5 −0 | сетевая ошибка, собрана по исходникам `notebooklm-py` |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` (новый) | +358 −0 | 16 тестов на `ScriptedRunner` и `ProcessRunner` |
| `src-tauri/Cargo.toml` | +2 −0 | `serde_json` в зависимостях, `tempfile` для тестов |
| `src-tauri/src/commands.rs` | +126 −13 | `AppState` с настройками и выбором провайдера, команды `get_settings`/`save_settings`, тест переключения |
| `src-tauri/src/lib.rs` | +6 −5 | `AppState::new` от каталога данных, регистрация новых команд |
| `src-tauri/src/settings.rs` (новый) | +140 −0 | `Settings`, `ProviderChoice`, `SettingsStore`, нормализация пути к CLI |
| `src/App.css` | +28 −0 | раскладка `.provider-settings` |
| `src/SyncPanel.test.tsx` | +62 −1 | 3 теста блока провайдера, моки `get_settings`/`save_settings` |
| `src/SyncPanel.tsx` | +77 −0 | блок `ProviderSettings` |
| `src/api.ts` | +13 −0 | тип `Settings`, `getSettings`, `saveSettings` |

### Решения

#### Шов на границе процесса, а не мок `NotebookProvider`
- **Почему:** разбор JSON, сопоставление кодов и порядок команд проверяются на настоящих ответах CLI; подменяется только запуск программы
- **Отвергли:** мокать `NotebookProvider` целиком — разбор остался бы непроверенным
- **Риск:** —

#### Текст пакета через stdin
- **Почему:** пакет до 1 МБ, а командная строка Windows ограничена 32 767 символами; `source add -` читает stdin
- **Отвергли:** текст в argv; временный файл с `--type file` — лишняя запись на диск и уборка
- **Риск:** —

#### Каталог манифестов на провайдер
- **Почему:** id фейкового блокнота в общем манифесте вызвал бы сброс при возврате к реальному и второй блокнот в аккаунте
- **Отвергли:** общий манифест с пометкой провайдера в записи
- **Риск:** —

#### Пропавший блокнот — по фразе сервера
- **Почему:** CLI 0.8.6 не даёт для него `NOT_FOUND`; версия зафиксирована, а промах даёт видимую ошибку, а не порчу данных
- **Отвергли:** считать пропавшим любой `NOTEBOOKLM_ERROR` — ложный сброс манифеста и дубль блокнота
- **Риск:** при входе не в тот Google-аккаунт сервер тоже отвечает «not found» — будет создан второй блокнот

#### Без таймаута на процесс
- **Почему:** у HTTP-запросов CLI свой таймаут 30 с, у ожидания источника — `--timeout 300`
- **Отвергли:** свой таймаут с убийством процесса — код опроса и потоков ради неподтверждённого зависания
- **Риск:** —

### Проверка

- cargo test --workspace (main @ 562b3ba): 107 / 107
- vitest (main @ 562b3ba): 15 / 15
- tsc --noEmit: 0 ошибок
- cargo clippy -D warnings: чисто
- Ручная проверка tauri dev (блокнот «LivingDocs»): 6 / 6 шагов
- /review 5a8ef53 (opus): Standards 10, Spec 7; Important 1 исправлен

rustfmt применён только к файлам тикета: файлы тикета 005 на main по-прежнему не проходят `cargo fmt --check`.

### Коммиты

- `e98877c` Add real notebooklm-py provider with switchable settings
- `562b3ba` Tidy notebooklm provider after review

### Ход сессии

1. **План.** По исходникам `notebooklm-py` найдены `source add -` (stdin) и коды ошибок CLI; «План» на 18 шагов и 4 шва согласован.
2. **Образцы.** Вход CLI прототипа истёк — вместо `NOT_FOUND` получен живой образец `AUTH_ERROR`.
3. **Ядро.** TDD шагов 1–12: `NotebookLmProvider` и `ProcessRunner`, 12 тестов на образцах 002.
4. **Приложение и UI.** Настройки, `AppState` с выбором провайдера, блок «Провайдер»; Bash дважды съел обратные слэши в литералах тестов.
5. **Живые образцы.** После входа выяснилось, что пропавший блокнот — `NOTEBOOKLM_ERROR`; RED на живом образце, исправление и защитный тест.
6. **Ручная проверка.** 6 шагов на реальном блокноте; правка «не видна» на сайте оказалась кэшем вкладки — текст сверен через `source fulltext`.
7. **Ревью.** Две оси на opus; исправлены откат селекта, имя пакета при `source wait`, префикс `AUTH_`, подсказка для неверного пути, raw-строка в тесте.
8. **Завершение.** Коммиты `e98877c` и `562b3ba`, fast-forward `main`, тесты на результате, worktree удалён, push.

## Дальше

### Открытые вопросы

- **Не тот Google-аккаунт.** ложный «блокнот не найден» сбросит манифест и создаст второй блокнот; кандидат — сверять `account` из `auth check --json` с запомненным в манифесте.
- **Название блокнота без `--`.** `create <title>` сломается на названии с ведущим `-`; передачу через `--` не проверяли на живом CLI.
- **Срок входа CLI.** вход прототипа истёк примерно за сутки при обещанном годе; причина не выяснена.
- **Невидимый блок до ответа.** `ProviderSettings` ничего не рисует, пока `get_settings` не ответил; кандидат — «Загрузка настроек…».
- **Ветка 006.** `feat/006-notebooklm-provider` слита fast-forward и оставлена; удалить — по решению пользователя.
- **Следующий тикет.** разблокированы 007 (чат с цитатами) и 008 (инфографика).

### Ссылки

- Тикет: `issues/006-notebooklm-provider.md`
- Прототип: `research/002-notebook-link.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
