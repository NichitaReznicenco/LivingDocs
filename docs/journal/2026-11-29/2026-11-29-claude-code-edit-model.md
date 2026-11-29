# Claude Code как модель правок: отдельное разрешение, таймаут и отмена

**Дата:** 2026-11-29 · **Проект:** LivingDocs · docs/journal-claude-code-edit-model · PR #70 — слит · Тикет 049 — done · /verify — PASS

- **Коммиты:** 4 (с 29f6b77)
- **Файлы:** 30
- **Строки:** +1725 −189
- **Тесты Rust:** 536 / 0 (cargo test --workspace -j 1, после ревью и фикса безопасности)
- **Тесты окна:** 158 → 170 (vitest)
- **Находки ревью:** 8 + 1 (/code-review medium и автоматическое ревью безопасности)

## Итог

- При провайдере Gemini Notebook «Предложить правки» запускает настоящий Claude Code CLI на подписке человека, только для чтения, в зеркале проекта.
- Отправка модели правок — отдельная галка «Разрешаю отправлять этот проект в Claude Code (Anthropic)», признак `edit_model_upload` в `.livingdocs.json`; разрешение на Gemini Notebook его не заменяет и для правок не нужно.
- Прогон ограничен 5 минутами и отменяется кнопкой «Отменить»; таймаут и отмена завершают `claude` вместе со всем, что он запустил.
- Окно различает «Нужен Claude Code: установите и войдите», «Войдите в Claude Code», неразборчивый ответ и таймаут.
- `ANTHROPIC_API_KEY` до `claude` не доходит, а зеркало не несёт файлов из скрытых папок, в том числе `.claude/settings.json` чужого репозитория.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Выбрать провайдер Gemini Notebook, открыть проект с непустым обсуждением.
2. Поставить галку «Разрешаю отправлять этот проект в Claude Code (Anthropic)» под папкой проекта.
3. Нажать «Предложить правки»: идёт прогон с таймером; «Отменить» прерывает его без сообщения об ошибке.
4. Прогон закончен — открывается список «Предложенные правки», как у фейковой модели.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| «Предложить правки» при Gemini Notebook | всегда отказ «Настоящая модель правок появится вместе с Claude Code» | запуск `claude` после проверки своего разрешения |
| Галки под папкой проекта | одна — Gemini Notebook | две — Gemini Notebook и Claude Code, независимые |
| Прогон модели правок | без индикатора времени и отмены | «… · 0:04», «Отменить», таймаут 5 минут |
| Зеркало для модели | все файлы пакетов, включая скрытые папки | без файлов из скрытых папок |

### Ограничения

- Принимать и записывать правки пока нельзя — тикет 050.
- Нужна нативная установка Claude Code (`claude.exe`); установка через npm (`claude.cmd`) даёт «Нужен Claude Code».
- Снятая галка Claude Code не останавливает уже идущий прогон.
- Признак «вход не выполнен» (`Please run /login`) — заготовка до живого образца из тикета 052.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Адаптер `ClaudeCodeEditModel` за швом `EditModel` и шов процесса `EditRunner` — только `FakeEditModel` → `claude -p` с флагами ADR 0007 и `--strict-mcp-config`, ответ из `structured_output`
- [новое] `BoundedRunner` — запуск с таймаутом и отменой — у `notebooklm` нет таймаута → общий механизм в ядре на job Windows, подключён только к `claude`
- [изменено] `.livingdocs.json`: признак `edit_model_upload` — один признак `notebook_upload` → два независимых признака с общими правилами недоверенного файла

**Код**

- [изменено] `AppState::propose_edits` и команды `cancel_edits`, `get_edit_model_consent`, `set_edit_model_consent` — отказ для настоящего провайдера → проверка разрешения, реестр единственного прогона, отмена по проекту
- [изменено] `SyncPanel` и `ChatPanel`: вторая галка, `EditModelConsent`, таймер и «Отменить» — одна галка, булев `consentMissing` → три состояния разрешения модели правок: `given` / `missing` / `unknown`
- [изменено] Зеркало без скрытых путей (`is_hidden`) — `.claude/settings.json` из пакета кода попадал в рабочую папку `claude` → любой путь с частью на точку в зеркало не кладётся
- [перенесено] Job Windows и таймер прошедшего времени — внутри `pdf_child.rs` и `MediaPanel.tsx` → `job.rs` (+`contain`) и `src/elapsed.ts`

### Как это работает

Окно вызывает `propose_edits`; `AppState` при Gemini Notebook проверяет `edit_model_upload`, регистрирует единственный прогон с флагом `Cancel` и собирает `ClaudeCodeEditModel` над `claude_runner`. Ядро строит зеркало, передаёт задание на stdin и проверяет каждую правку, как для фейковой модели.

`BoundedRunner` запускает процесс, сразу кладёт его в job Windows с `KILL_ON_JOB_CLOSE` и опрашивает `try_wait` каждые 50 мс, сверяясь с дедлайном и флагом отмены. Каналы читаются отдельными потоками; при остановке job завершается целиком, и `run` возвращает управление, не дожидаясь потоков чтения: процесс вне job мог бы держать канал.

Ответ `--output-format json` разбирается слоями: сначала как остановился процесс (`RunStop`), затем объект результата (`is_error`, `subtype`, `structured_output`), затем голый текст. Поэтому «не установлен» не смешивается с разбором вывода.

Окно держит разрешение модели правок в трёх состояниях: пока ответ не пришёл, кнопка неактивна, но подсказки об отказе нет. «Отменить» помечает прогон как отменённый здесь, и его ошибка не показывается; если отмена не дошла до приложения, пометка снимается.

#### функция `BoundedRunner::run` — `crates/livingdocs-core/src/bounded_process.rs`

```rust
pub fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop>
```

Запуск, job, потоки stdin/stdout/stderr, ожидание с дедлайном и флагом отмены. После любого исхода job завершается: так закрываются каналы, унаследованные потомками.

При таймауте и отмене потоки чтения не собираются — `run` возвращается сразу. Процесс, порождённый до назначения job, или любой процесс вне Windows не задержит вызов дольше таймаута.

```rust
let ended = self.wait(&mut child);
job.terminate();
let status = match ended {
    Ok(status) => status,
    Err(stop) => {
        end(&mut child);
        return Err(stop);
    }
};
```

#### функция `claude_runner` — `crates/livingdocs-core/src/claude_code_edit_model.rs`

```rust
pub fn claude_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner
```

Единственная сборка запуска `claude` для приложения: таймаут 5 минут, отмена, без `ANTHROPIC_API_KEY`. Тест переменной окружения идёт через эту функцию, а не через голый `BoundedRunner`, чтобы проверять настоящую сборку.

```rust
BoundedRunner::new(program, RUN_TIMEOUT, cancel).without_env(API_KEY_VARIABLE)
```

#### функция `read_reply` — `crates/livingdocs-core/src/claude_code_edit_model.rs`

```rust
fn read_reply(output: &CliOutput) -> Result<Vec<SuggestedEdit>, EditModelError>
```

Объект результата CLI: `is_error` с «Please run /login» — вход не выполнен; `subtype` `error_max_structured_output_retries` и отсутствие `structured_output` — неразборчивый ответ; прочее — сбой с текстом. Признак входа сужен до полной фразы после ревью: подстрока `/login` ловила упоминание страницы входа.

```rust
if reply.is_error {
    return Err(match () {
        _ if text.contains(SIGN_IN_HINT) => EditModelError::NotSignedIn,
        _ if reply.subtype == GAVE_UP_ON_SCHEMA => EditModelError::Unreadable(
            "модель так и не уложила ответ в схему правок".to_string(),
        ),
        _ if text.trim().is_empty() => EditModelError::Failed(reply.subtype),
        _ => EditModelError::Failed(excerpt(&text)),
    });
}
```

#### функция `AppState::propose_edits` — `src-tauri/src/commands.rs`

```rust
fn propose_edits(&self, root: &Path) -> Result<EditProposal, CommandError>
```

Разрешение проверяется до регистрации прогона и до запуска процесса. Отметка прогона живёт, пока идёт `edits::propose_edits`, и снимается в `Drop` при любом исходе.

```rust
ProviderChoice::NotebookLm => {
    self.require_edit_model_consent(root)?;
    let running = self.start_editing(core_sync::project_key(root)?)?;
    let runner = claude_runner(&self.edit_model_program, running.cancel.clone());
    let model = ClaudeCodeEditModel::new(runner);
    edits::propose_edits(root, &model, &manifests, &discussions)
}
```

#### функция `AppState::cancel_edits` — `src-tauri/src/commands.rs`

```
fn cancel_edits(&self, root: &Path)
```

Ставит флаг только прогону своего проекта; без прогона ничего не делает. Отложенная отмена отвергнута: нажатие «Отменить» сразу после конца прогона отменило бы следующий.

#### функция `is_hidden` — `crates/livingdocs-core/src/edits.rs`

```rust
fn is_hidden(file: &str) -> bool
```

Пакеты кода собираются с `.hidden(false)`, а `.json` считается кодом, поэтому `.claude/settings.json` с хуками входил в пакет. Блокноту это безопасно — он только читает; зеркало — рабочая папка `claude`, туда такие файлы больше не кладутся.

```rust
file.split('/').any(|part| part.starts_with('.'))
```

#### тип `EditModelConsent` — `src/ChatPanel.tsx`

```
export type EditModelConsent = "given" | "missing" | "unknown";
```

`SyncPanel` выводит его из ответа `get_edit_model_consent`: нет ответа или ошибка — `unknown`, кнопка неактивна без подсказки об отказе. Фейковому провайдеру разрешение не нужно — `given`.

#### функция `cancelShownEdits` — `src/ChatPanel.tsx`

```ts
function cancelShownEdits()
```

Помечает папку, для которой нажата отмена, чтобы ошибка «отменён» не стала алертом. Если сама команда отмены упала, пометка снимается, и настоящий итог прогона (например, таймаут) остаётся виден.

```ts
const cancelled = project;
cancelledFor.current = cancelled;
cancelEdits(cancelled).catch(() => {
  if (cancelledFor.current === cancelled) cancelledFor.current = null;
});
```

### Затронутые модули

```mermaid
flowchart LR
  SP[SyncPanel]:::touched --> CP[ChatPanel]:::touched
  CP --> API[api.ts]:::touched
  API --> CMD[commands.rs AppState]:::touched
  CMD --> CON[consent.rs]:::touched
  CMD --> ED[edits.rs]:::touched
  ED --> CC[claude_code_edit_model.rs]:::touched
  CC --> BP[bounded_process.rs]:::touched
  BP --> JOB[job.rs]:::touched
  PDF[pdf_child.rs]:::touched --> JOB
  BP --> CLI((claude))
  classDef touched stroke-width:2px
```

### Прогон и отмена

```mermaid
sequenceDiagram
  participant W as Окно
  participant A as AppState
  participant R as BoundedRunner
  participant C as claude
  W->>A: propose_edits(root)
  A->>A: edit_model_upload? start_editing
  A->>R: run(args, зеркало, задание)
  R->>C: spawn + job
  W->>A: cancel_edits(root)
  A->>R: Cancel::cancel
  R->>C: TerminateJobObject
  R-->>A: RunStop::Cancelled
  A-->>W: edit_model «Прогон модели правок отменён»
  W->>W: отмена своя — без алерта
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/bounded_process.rs` (новый) | +173 −0 | `Cancel`, `RunStop`, `BoundedRunner` с таймаутом, отменой, job и удалением переменных окружения |
| `crates/livingdocs-core/src/claude_code_edit_model.rs` (новый) | +179 −0 | адаптер `ClaudeCodeEditModel`, шов `EditRunner`, схема правок, разбор ответа, `claude_runner` |
| `crates/livingdocs-core/src/consent.rs` | +28 −7 | `read_edit_model` / `write_edit_model` на общих `read_mark` / `write_mark` |
| `crates/livingdocs-core/src/edits.rs` | +9 −3 | зеркало пропускает пути со скрытыми частями |
| `crates/livingdocs-core/src/job.rs` (новый) | +113 −0 | job Windows вынесен из `pdf_child.rs`, добавлен `contain` без лимитов |
| `crates/livingdocs-core/src/lib.rs` | +3 −0 | модули `bounded_process`, `claude_code_edit_model`, `job` |
| `crates/livingdocs-core/src/pdf_child.rs` | +1 −93 | job берётся из `job.rs` |
| `crates/livingdocs-core/tests/claude_code_edit_model.rs` (новый) | +371 −0 | адаптер на подменённом запуске и `BoundedRunner` на настоящих процессах (`cmd /c ping`, `findstr`) |
| `crates/livingdocs-core/tests/consent.rs` | +105 −0 | тесты отдельного признака модели правок |
| `crates/livingdocs-core/tests/edits.rs` | +38 −0 | зеркало без скрытых папок при том, что файлы есть в пакетах |
| `crates/livingdocs-core/tests/fixtures/claude_code/api-error.json` (новый) | +1 −0 | образец ответа: ошибка API |
| `crates/livingdocs-core/tests/fixtures/claude_code/max-structured-retries.json` (новый) | +1 −0 | образец ответа: модель не уложилась в схему |
| `crates/livingdocs-core/tests/fixtures/claude_code/no-edits.json` (новый) | +1 −0 | образец ответа: пустой список правок |
| `crates/livingdocs-core/tests/fixtures/claude_code/not-signed-in.json` (новый) | +1 −0 | заготовка образца «вход не выполнен» |
| `crates/livingdocs-core/tests/fixtures/claude_code/text-only.json` (новый) | +1 −0 | образец ответа без `structured_output` |
| `crates/livingdocs-core/tests/fixtures/claude_code/two-edits.json` (новый) | +1 −0 | образец ответа с двумя правками |
| `crates/livingdocs-core/tests/fixtures/claude_code/wrong-shape.json` (новый) | +1 −0 | образец ответа не по схеме |
| `docs/issues/049-claude-code-edit-model.md` | +41 −7 | «План», `Status: done`, отмеченные критерии |
| `docs/issues/052-edit-model-live-check.md` | +2 −2 | проверки npm-установки, подложенного хука и `--setting-sources` |
| `docs/user-guide.md` | +13 −0 | галка Claude Code, нативная установка, кнопка с таймером и отменой, новые сообщения |
| `src-tauri/src/commands.rs` | +285 −39 | разрешение модели правок, реестр прогона, `propose_edits` с `claude`, три команды |
| `src-tauri/src/lib.rs` | +3 −0 | регистрация новых команд |
| `src/App.css` | +10 −0 | вторая галка и строка прогона |
| `src/ChatPanel.test.tsx` | +120 −1 | кнопка без разрешения и при неизвестном разрешении, подпись о лимите, таймер, отмена |
| `src/ChatPanel.tsx` | +63 −6 | `EditModelConsent`, подписи, индикатор с таймером, «Отменить» |
| `src/MediaPanel.tsx` | +1 −22 | таймер берётся из `elapsed.ts` |
| `src/SyncPanel.test.tsx` | +74 −0 | вторая галка: чтение, запись, ожидание ответа, ошибка файла |
| `src/SyncPanel.tsx` | +48 −9 | `useConsent` для двух разрешений, вторая галка |
| `src/api.ts` | +14 −0 | `cancelEdits`, `getEditModelConsent`, `setEditModelConsent` |
| `src/elapsed.ts` (новый) | +24 −0 | `formatElapsed` и `useElapsedSeconds`, вынесенные из `MediaPanel.tsx` |

### Решения

#### Общий запуск с таймаутом в ядре на job Windows
- **Почему:** Job завершает всё дерево, в том числе потомков, чей родитель уже умер; механизм уже был в `pdf_child.rs`.
- **Отвергли:** `taskkill /T` по PID — теряет сирот; перевод `notebooklm` на новый запуск в этом тикете — у его `wait` свои бюджеты в CLI.
- **Риск:** Процесс, порождённый до назначения job, из него выпадает; `run` всё равно возвращается сразу.

#### `ANTHROPIC_API_KEY` не передаётся `claude`
- **Почему:** Прогон должен идти по подписке, без платы сверх неё (NFR-006).
- **Отвергли:** Оставить окружение как есть до живой проверки.
- **Риск (закрыт):** Человек только с ключом правок не получит — это и есть отвергнутый в ADR 0007 вариант.

#### Разрешение модели правок в трёх состояниях в окне
- **Почему:** Пока ответ не пришёл, подсказка «не разрешена» мигала и при ошибке IPC оставалась навсегда.
- **Отвергли:** Булев `editModelConsentMissing`, как у разрешения блокнота.
- **Риск:** У разрешения Gemini Notebook то же мигание осталось.

#### Ранняя «Отменить» до регистрации прогона не исправляется
- **Почему:** Кнопка появляется после перерисовки, а запись прогона — через доли миллисекунды после IPC.
- **Отвергли:** Отложенная отмена без прогона — отменила бы следующий прогон; токен прогона из окна — избыточен.
- **Риск:** Теоретическое окно гонки.

#### Второй слой изоляции: зеркало без скрытых папок и `--strict-mcp-config`
- **Почему:** `.claude/settings.json` чужого репозитория доходил до рабочей папки `claude`; защита держалась только на `--safe-mode` и `--restricted`.
- **Отвергли:** Ждать живой проверки 052 и полагаться на справку флагов; `--setting-sources` с пустым списком вслепую.
- **Риск:** Изоляция флагами вживую не подтверждена.

#### Подпись о лимите подписки — только при Gemini Notebook
- **Почему:** Фейковая модель лимит не тратит.
- **Отвергли:** Показывать всегда, как «3 вопроса блокноту» у анализа.
- **Риск:** —

### Ошибки и разборы

#### Мёртвый код для обычной сборки
- **Симптом:** error: method `with_edit_model_program` is never used
- **Причина:** Метод нужен только тестам, а модуль `commands` не публичный.
- **Исправление:** `#[cfg(test)]` на методе.

#### Недоказательный RED через `git stash`
- **Симптом:** × shows how the run ended when «Отменить» did not reach the app
- **Причина:** `git stash` откатил весь `ChatPanel.tsx` вместе с кнопкой «Отменить», так что падение ничего не говорило о фиксе.
- **Исправление:** Откат одной строки фикса: тест упал на `Unable to find role="alert"`.
- **Урок:** «Падает без фикса» — без строки фикса, а не без всего изменения.

#### Окно не запустилось при подмене `PATH`
- **Симптом:** Термин "npm" не распознается как имя …
- **Причина:** В PowerShell `"…;" + (…) -join ';'` склеил `PATH` неправильно.
- **Исправление:** Склеить отфильтрованный список отдельной переменной.
- **Урок:** Выражения с `-join` в PowerShell — в отдельной переменной или в скобках.

#### Прогон остался висеть после проверки
- **Симптом:** TypeError: Cannot convert undefined or null to object
- **Причина:** `cancel_edits` возвращает `null`, а скрипт проверки звал на нём `Object.keys`; отмена не дошла.
- **Исправление:** Отдельный вызов `cancel_edits`; скрипт исправлен.
- **Урок:** Снятая галка не останавливает идущий прогон — вынесено в открытые вопросы.

#### `.claude/settings.json` в зеркале
- **Симптом:** Remote code execution via untrusted project config (Claude Code hooks)
- **Причина:** Пакеты кода берут скрытые папки, а зеркало повторяло пакеты.
- **Исправление:** Зеркало без скрытых путей, `--strict-mcp-config`, отдельный коммит `799b582`.
- **Урок:** Набор файлов, безопасный для читающего блокнота, небезопасен там, где инструмент выполняется.

### Проверка

- cargo test --workspace -j 1 (#70): 536 / 0
- vitest (npm test) (#70): 170 / 170
- cargo clippy -D warnings, cargo fmt --check, tsc --noEmit (#70): чисто
- /code-review medium (#70): 8 находок: 6 исправлено, 1 в документацию и 052, 1 не исправлено
- ревью безопасности (автоматическое) (799b582): 1 HIGH подтверждён и исправлен
- /verify (#70): PASS, подставной `claude.exe` на `PATH`

Настоящий `claude` не запускался: изоляция флагами, живые образцы ответов и время прогона — тикет 052.

### Коммиты

- `f930d61` ♻️ [#claude-code-edit-model] Move the child job and elapsed timer to their own modules
- `b27c792` ✨ [#claude-code-edit-model] Propose edits with Claude Code behind its own consent
- `799b582` 🔒 [#claude-code-edit-model] Keep hidden folders out of the edit model's mirror
- `386b609` 🔀 Merge pull request #70 from NichitaReznicenco/feat/claude-code-edit-model

### Ход сессии

1. **План.** «План» в тикете: 11 шагов и префакторинг, решения по общему запуску, ключу API, подписи о лимите.
2. **Префакторинг.** Job Windows и таймер вынесены в свои модули отдельным коммитом `f930d61`.
3. **TDD ядра.** Разрешение, адаптер на фикстурах и `BoundedRunner` на настоящих процессах: RED на утверждениях, затем GREEN.
4. **TDD Tauri и окна.** `AppState` с реестром прогона и отменой, вторая галка, таймер и «Отменить»; коммит `b27c792`.
5. **Ревью.** /code-review medium: 8 находок; исправлены мигание подсказки, ошибка отмены, признак входа, потоки чтения при остановке.
6. **Безопасность.** Автоматическое ревью нашло `.claude/settings.json` в зеркале; RED подтвердил, фикс в `799b582`.
7. **Проверка.** /verify на живом окне с подставным `claude.exe`: аргументы, зеркало, ключ, отмена дерева процессов, `busy`.
8. **Завершение.** PR #70 слит, `livingdocs.exe` для хука `Stop` пересобран, worktree удалён.

## Дальше

### Открытые вопросы

- **Тикет 052.** Живая проверка Claude Code: изоляция `--safe-mode` и `--restricted`, подложенный хук, `--setting-sources`, образцы «не установлен» и «вход не выполнен», `ANTHROPIC_API_KEY`, время прогона, установка через npm.
- **Тикет 050.** Принятие и запись правок — разблокирован.
- **Отзыв разрешения во время прогона.** Снятая галка Claude Code не останавливает уже идущий прогон.
- **Мигание подсказок Gemini Notebook.** Анализ, сводка и оформление на мгновение показывают «не разрешена», пока разрешение читается; исправить тремя состояниями, как у модели правок.
- **Рецепт проверки с подставным `claude.exe`.** Решить, сохранить ли его в `.claude/skills/verify/SKILL.md` или только в память.

### Ссылки

- Тикет: `docs/issues/049-claude-code-edit-model.md`
- Spec: `docs/specs/edit-model.md`
- ADR: `docs/adr/0007-edit-model-claude-code-read-only-mirror.md`
- Живая проверка: `docs/issues/052-edit-model-live-check.md`
