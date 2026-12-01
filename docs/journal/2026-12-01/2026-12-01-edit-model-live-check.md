# Модель правок на настоящем Claude Code: изоляция, отказы, ACC-04

**Дата:** 2026-12-01 · **Проект:** LivingDocs-052 · feat/edit-model-live-check · Тикет 052 — done · ADR 0007 — в силе

- **Коммиты:** 0 (с 9a5a8b0)
- **Файлы:** 9
- **Строки:** +80 −18
- **cargo test:** 555 / 555 (--workspace -j 1)
- **vitest:** 178 / 178 (npm test)
- **Прогон модели правок:** 11–17 с (LivingDocs, 3 договорённости)
- **Таймаут:** 5 → 3 мин

## Итог

- Изоляция `--safe-mode --restricted --strict-mcp-config` подтверждена вживую: ни `CLAUDE.md`, ни хуков, ни плагинов, ни MCP, ни коннекторов claude.ai; контрольный прогон без флагов видит всё это.
- ACC-04 подтверждён в окне на LivingDocs: две правки предложены, одна принята, одна отклонена, записана только принятая; второй прогон отклонённое не вернул.
- Живой образец «вход не выполнен» в фикстурах; признак `Please run /login` подтверждён.
- `ANTHROPIC_API_KEY` в окружении важнее подписки — снятие ключа в `claude_runner` обязательно.
- Подсказка «не установлен» советует `claude install` тем, кто ставил Claude Code через npm; `claude.cmd` не ищется.
- Таймаут прогона — 3 минуты по замеру.

## Гайд

### Запуск

```bash
cargo test -p livingdocs-core --test claude_code_edit_model
npm run tauri dev -- -- -j 1
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Подсказка без Claude Code | «Нужен Claude Code: установите и войдите» | то же + «Ставили через npm — выполните «claude install»» |
| Таймаут прогона | 5 минут, заготовка | 3 минуты, ≈10 самых долгих живых прогонов |

### Ограничения

- Ключ API, заданный в управляемых (managed) настройках Claude Code, `--restricted` не отключает.
- Модель не предложила договорённость о `CONTEXT.md` ни в одном из двух прогонов; задание не менялось.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] Таймаут `RUN_TIMEOUT` — 5 минут, «уточнить на живой проверке» → 3 минуты по замеру 11–17 с
- [изменено] Текст `EditModelError::NotInstalled` — без пути для установки через npm → советует `claude install`
- [изменено] «Примечания» spec модели правок — открытые вопросы изоляции и ключа → раздел «Живая проверка 2026-12-01» с образцами, временем и решениями

**Код**

- [изменено] Фикстура `not-signed-in.json` — заготовка «Invalid API key · Please run /login» → живой образец «Not logged in · Please run /login»
- [новое] Тест `a_program_missing_from_path_is_not_found` — только отсутствующий абсолютный путь → поиск по `PATH` по голому имени, как у `claude`

### Как это работает

Изоляцию проверял зонд: временная папка с маркерным проектным `CLAUDE.md`, хуками `SessionStart` и `UserPromptSubmit`, которые пишут файл следа, и `.mcp.json` со stdio-сервером, чей запуск тоже пишет след. Глобальные настройки — настоящие из `~/.claude`. Объективные следы: событие `init` в `--output-format stream-json` (tools, mcp_servers, plugins), события хуков (`--include-hook-events`), `--debug-file` и файлы следа.

Сначала — контрольный прогон без флагов изоляции: только он доказывает, что зонд вообще способен увидеть настройки. Затем те же условия с флагами адаптера. Из окружения зонда убраны переменные `CLAUDE*` и `ANTHROPIC*` текущей сессии, чтобы запуск совпадал с запуском из приложения.

Отказы сняты без вмешательства в вход пользователя: «вход не выполнен» — через пустой `CLAUDE_CONFIG_DIR`, поведение ключа — через заведомо неверный `ANTHROPIC_API_KEY` при выполненном входе (ошибка до любого платного вызова).

ACC-04 проверен в окне, запущенном из worktree, на проекте `D:\LivingDocs` с настоящим NotebookLM; длительность прогонов снимал наблюдатель за процессом `claude.exe` с `--json-schema`.

#### функция `claude_runner` — `crates/livingdocs-core/src/claude_code_edit_model.rs`

```rust
pub fn claude_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner
```

Запуск `claude` с таймаутом прогона, отменой и без `ANTHROPIC_API_KEY` в окружении. Живая проверка показала, что ключ CLI берёт даже при выполненном входе по подписке, поэтому снятие ключа — не перестраховка, а то, что держит прогон на подписке.

```rust
pub fn claude_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner {
    BoundedRunner::new(program, RUN_TIMEOUT, cancel).without_env(API_KEY_VARIABLE)
}
```

#### тест `a_program_missing_from_path_is_not_found` — `crates/livingdocs-core/tests/claude_code_edit_model.rs`

```rust
fn a_program_missing_from_path_is_not_found()
```

Образец «не установлен»: имя, которого нет на `PATH`, ищется так же, как `claude`, и даёт `RunStop::NotFound`. `PATH` в тестовом процессе не меняется — параллельные тесты того же бинарника ищут по нему `cmd` и `findstr`.

```rust
let runner = claude_runner("livingdocs-no-such-claude", Cancel::new());

let stopped = runner.run(&["-p"], here(), "");

assert!(matches!(stopped, Err(RunStop::NotFound)), "{stopped:?}");
```

### Зонд изоляции: контроль и проверка

```mermaid
flowchart LR
  P[Папка-зонд в TEMP<br/>CLAUDE.md, хуки, .mcp.json] --> A[claude -p без флагов]
  P --> B[claude -p с флагами адаптера]
  G[~/.claude: CLAUDE.md, хуки, плагины, MCP] --> A
  G --> B
  A --> AT[След есть: маркер, hook-trace, mcp-trace, 19 событий хуков]
  B --> BT[Следа нет: tools Read Grep Glob, mcp_servers пуст]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/claude_code_edit_model.rs` | +6 −4 | таймаут 3 минуты по замеру; комментарии к ключу API и признаку входа по живым образцам |
| `crates/livingdocs-core/src/edits.rs` | +5 −1 | текст `NotInstalled` с советом `claude install` |
| `crates/livingdocs-core/tests/claude_code_edit_model.rs` | +11 −1 | тест поиска по `PATH`; комментарий к живому образцу входа |
| `crates/livingdocs-core/tests/fixtures/claude_code/not-signed-in.json` | +1 −1 | живой образец «Not logged in · Please run /login» |
| `docs/issues/052-edit-model-live-check.md` | +38 −7 | «План», отступления, `Status: done`, критерии отмечены |
| `docs/specs/edit-model.md` | +13 −2 | раздел «Живая проверка 2026-12-01» в «Примечаниях» |
| `docs/user-guide.md` | +1 −0 | в «Ограничения» — пункт про `claude.exe` и `claude install`, записанный самой моделью правок в живом прогоне |
| `src-tauri/src/commands.rs` | +4 −1 | ожидание нового текста подсказки в тесте команды |
| `src/ChatPanel.test.tsx` | +1 −1 | текст отказа в моке приведён к новой подсказке |

### Решения

#### `--setting-sources` не добавлять
- **Почему:** пустой список CLI принимает, но наблюдаемо ничего не меняет: `--restricted` и так не читает user, project и local settings
- **Отвергли:** добавить флаг «на всякий случай» — лишняя хрупкость при обновлениях CLI
- **Риск:** —

#### `claude.cmd` не искать
- **Почему:** JSON-схема в аргументе batch-файла прошла бы через разбор `cmd.exe`; `claude install` ставит нативную сборку
- **Отвергли:** искать `.cmd` по `PATH` и экранировать аргументы под `cmd.exe`
- **Риск:** —

#### Таймаут 3 минуты
- **Почему:** ≈10 самых долгих живых прогонов (17 с): большее обсуждение помещается, зависший прогон не держит окно 5 минут
- **Отвергли:** оставить 5 минут без замера
- **Риск:** обсуждение с десятками договорённостей на большом проекте не замерялось

#### Задание модели не менять
- **Почему:** пропуск договорённости о `CONTEXT.md` — один случай без обоснования модели
- **Отвергли:** переписать задание под один пропуск
- **Риск:** пропуски договорённостей могут повторяться

### Ошибки и разборы

#### Слепой зонд в scratchpad
- **Симптом:** [CLAUDE.md] not loading …\scratchpad\runs\A-control\work\CLAUDE.md: it, or what it links to, is in a session's scratchpad
- **Причина:** CLI не грузит `CLAUDE.md` из папок, устроенных как scratchpad сессии Claude Code
- **Исправление:** зонд перенесён в `%TEMP%\livingdocs-052-probe`
- **Урок:** зонды Claude Code — вне scratchpad; контрольный прогон обязателен

#### Сборка окна убита нехваткой памяти
- **Симптом:** linking with `link.exe` failed: exit code: 0xc0000142
- **Причина:** линковка `livingdocs` (lib) рядом с rust-analyzer и Chrome на 6 ГБ
- **Исправление:** rust-analyzer погашен, Chrome закрыт, сборка в очереди `cargo build -p livingdocs --no-default-features -j 1`, затем `tauri dev` на готовой сборке

#### Окно открыло worktree вместо проекта
- **Симптом:** пустое обсуждение `edbc16…` и отдельный блокнот `d22b53ef-…`
- **Причина:** в окне выбрана папка `D:\LivingDocs-052`; ключ хранилища — SHA-256 канонического пути
- **Исправление:** выбрана папка `D:\LivingDocs`
- **Урок:** сверять ключ хранилища с SHA-256 `\\?\<путь>`, когда окно «не синхронизирует»

### Проверка

- cargo test --workspace -j 1: 555 passed, 0 failed (30 бинарников)
- npm test: 178 / 178
- cargo clippy --workspace --all-targets -D warnings: без предупреждений
- cargo fmt --check: чисто после `cargo fmt`
- RED подсказки: тест команды Tauri упал на старом тексте, затем 95 / 95

### Ход сессии

1. **Порядок.** 053 отложен до 052: код открывается только после подтверждённой изоляции.
2. **План.** «План» в тикете: зонды с контрольным прогоном, образцы без вмешательства во вход пользователя, живой прогон в окне.
3. **Изоляция.** Контроль в scratchpad оказался слепым к `CLAUDE.md`; после переноса в `%TEMP%` контроль видит всё, флаги адаптера — ничего.
4. **Отказы.** Образцы входа и ключа сняты; `--setting-sources` проверен и отклонён.
5. **Код.** Фикстура, тест поиска по `PATH`, подсказка про `claude install` (RED → GREEN), таймаут.
6. **ACC-04.** Две попытки окна убиты памятью; после освобождения — обсуждение из трёх договорённостей, два прогона, Stop-хук выключен на время шага.
7. **Итог.** Spec, тикет, полный прогон тестов.

## Дальше

### Открытые вопросы

- **Пропуск договорённости моделью.** Модель дважды не предложила правку в `CONTEXT.md` по явной договорённости; повторится — смотреть задание.
- **Блокнот LivingDocs-052.** Окно, открытое на worktree, могло создать в NotebookLM отдельный блокнот `d22b53ef-…`; удалить вручную, если он есть.
- **Следующий тикет.** 053 — правки кода: блокер 052 снят.

### Закрыто

- **Тикет 052** (2026-11-29)
- **Изоляция `--safe-mode` и `--restricted`** (2026-11-28)
- **`ANTHROPIC_API_KEY` в окружении** (2026-11-28)
- **Следующий тикет** (2026-12-01)

### Ссылки

- Тикет: `docs/issues/052-edit-model-live-check.md`
- Spec: `docs/specs/edit-model.md`
- ADR: `docs/adr/0007-edit-model-claude-code-read-only-mirror.md`
