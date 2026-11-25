# Консольный двойник livingdocs-cli для sync из оболочки (тикет 016)

**Дата:** 2026-11-25 · **Проект:** LivingDocs · main · PR #37 — слит · issues/016-release-sync-console.md — done · feat/release-sync-console — удалена локально и на origin

- **Коммиты:** 3 (с 2ec4feb)
- **Файлы:** 11
- **Строки:** +161 −18
- **Тесты:** 390 passed (cargo test --workspace -j 1, 2026-11-22)
- **Бинари:** 1 → 2 (livingdocs.exe + livingdocs-cli.exe)

## Итог

- Рядом с оконным `livingdocs.exe` появился консольный `livingdocs-cli.exe`: `sync <папка>` печатает итог или ошибку в ту же консоль PowerShell и cmd и возвращает код выхода.
- `livingdocs-cli.exe` никогда не открывает окно: без аргументов печатает подсказку и выходит с кодом `64`.
- `livingdocs.exe` и хук `Stop` не менялись: двойной клик по-прежнему открывает только окно, без консоли.
- Ручные проверки пройдены: cmd `sync D:\LivingDocs` → `0`, `sync D:\nowhere` → `1`; окно release-сборки открывается без консоли.
- Тикет 016 закрыт, PR #37 слит, ветка `feat/release-sync-console` и worktree `D:\LivingDocs-016` удалены.

## Гайд

### Запуск

```bash
target\release\livingdocs-cli.exe sync D:\LivingDocs; $LASTEXITCODE
target\release\livingdocs-cli.exe sync D:\nowhere & echo %ERRORLEVEL%
```

### Проверить по шагам

1. Синхронизация из оболочки — через `livingdocs-cli.exe sync <папка проекта>`; оболочка ждёт завершения, вывод приходит до prompt'а.
2. Окно — как раньше, через `livingdocs.exe` или ярлык.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| release `livingdocs.exe sync` из PowerShell | prompt возвращается сразу, вывод и код выхода теряются | без изменений; для оболочки — `livingdocs-cli.exe` |
| `livingdocs-cli.exe` без аргументов | бинаря не было | подсказка `использование: livingdocs-cli sync <папка проекта>`, код `64` |
| подсказка `USAGE` | `livingdocs sync <папка проекта>` | `livingdocs-cli sync <папка проекта>` |

### Ограничения

- Попадает ли `livingdocs-cli.exe` в установщик NSIS, не проверено: шаг 8 плана не выполнялся.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Бинарь `livingdocs-cli` в console-подсистеме — один GUI-бинарь `livingdocs` → два бинаря на одном `livingdocs_lib`, `default-run = "livingdocs"`
- [изменено] Документация запуска — README, development, how-it-works, user-guide называют `livingdocs-cli sync`

**Код**

- [рефакторинг] `run()` → общий `launch(Launch)` — разбор аргументов внутри `run()` → `run()` и `run_without_window()` разбирают аргументы по-своему и зовут `launch`
- [новое] `cli::parse_without_window` — `Launch::Window` превращается в `Launch::Usage`
- [новое] Integration-тесты `tests/console_cli.rs` — код выхода, stderr и чтение PDF дочерним процессом консольного бинаря

### Как это работает

Windows выбирает подсистему exe при линковке: GUI-процесс оболочка не ждёт, console-процесс при запуске из «Пуска» показывает консоль. Один exe не закрывает оба случая, поэтому бинарей стало два, а логика осталась одна — в `livingdocs_lib`.

`livingdocs.exe` (`main.rs` с `windows_subsystem = "windows"`) зовёт `run()`, `livingdocs-cli.exe` (`src/bin/livingdocs-cli.rs` без атрибута) — `run_without_window()`. Обе точки собирают аргументы через `command_line()` и передают разобранный `Launch` в общий `launch`.

Режим `pdf-pages` работает и в консольном бинаре: `sync` из консоли читает PDF заказчика в дочернем процессе того же `livingdocs-cli.exe`, поэтому тест проверяет `ChildReader` на нём.

#### функция `parse_without_window` — `src-tauri/src/cli.rs`

```rust
pub fn parse_without_window(args: &[OsString]) -> Launch
```

Обёртка над `parse`: всё, что открыло бы окно (нет аргументов, `--help`), консольный бинарь превращает в подсказку. `sync` и `pdf-pages` разбираются так же, как у оконного бинаря, поэтому коды выхода совпадают.

```rust
pub fn parse_without_window(args: &[OsString]) -> Launch {
    match parse(args) {
        Launch::Window => Launch::Usage,
        launch => launch,
    }
}
```

#### функция `run_without_window` — `src-tauri/src/lib.rs`

```rust
pub fn run_without_window()
```

Точка входа `livingdocs-cli`. `run()` и она отличаются только разбором аргументов; ветки `Window`, `Sync`, `PdfPages`, `Usage` живут в одном `launch`, так что поведение `sync` у двух бинарей не может разойтись.

```rust
pub fn run() {
    launch(cli::parse(&command_line()))
}

pub fn run_without_window() {
    launch(cli::parse_without_window(&command_line()))
}

fn command_line() -> Vec<std::ffi::OsString> {
    std::env::args_os().skip(1).collect()
}
```

#### тест `console_binary_answers_bad_sync_arguments_as_the_window_binary_does` — `src-tauri/tests/console_cli.rs`

```rust
fn console_binary_answers_bad_sync_arguments_as_the_window_binary_does()
```

Запускает оба бинаря через `CARGO_BIN_EXE_*` с `sync` и `sync a b` и сравнивает код выхода и stderr побайтно. Так равенство с оконным бинарём держится тестом, а не ручной сверкой.

```rust
for args in [&["sync"][..], &["sync", "a", "b"][..]] {
    let console = run(CONSOLE_EXE, args);
    let window = run(WINDOW_EXE, args);

    assert_eq!(console.status.code(), Some(USAGE_EXIT), "{args:?}");
    assert_eq!(console.status.code(), window.status.code(), "{args:?}");
    assert_eq!(console.stderr, window.stderr, "{args:?}");
}
```

### Два бинаря, одна логика

```mermaid
flowchart LR
  GUI["livingdocs.exe\nmain.rs, GUI"] --> run["run()"]
  CLI["livingdocs-cli.exe\nbin/livingdocs-cli.rs, console"]:::touched --> rww["run_without_window()"]:::touched
  run --> parse["cli::parse"]
  rww --> pww["cli::parse_without_window"]:::touched
  pww --> parse
  parse --> launch["launch(Launch)"]:::touched
  launch --> W[Window]
  launch --> S[Sync]
  launch --> P[PdfPages]
  launch --> U[Usage]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `README.md` | +2 −2 | команда `livingdocs-cli sync` |
| `docs/architecture.md` | +2 −1 | два бинаря на одном `livingdocs_lib` |
| `docs/development.md` | +1 −1 | какой exe для sync из оболочки |
| `docs/how-it-works.md` | +1 −1 | запуск синхронизации из оболочки |
| `docs/issues/016-release-sync-console.md` | +24 −6 | план, доказательства критериев, `Status: done` |
| `docs/user-guide.md` | +2 −3 | `livingdocs-cli.exe sync` вместо `livingdocs.exe sync` |
| `src-tauri/Cargo.toml` | +2 −0 | `default-run = "livingdocs"` |
| `src-tauri/src/bin/livingdocs-cli.rs` (новый) | +7 −0 | консольный бинарь, зовёт `run_without_window` |
| `src-tauri/src/cli.rs` | +32 −2 | `parse_without_window`, `USAGE` с `livingdocs-cli`, unit-тесты |
| `src-tauri/src/lib.rs` | +15 −2 | `run_without_window`, `command_line`, общий `launch` |
| `src-tauri/tests/console_cli.rs` (новый) | +73 −0 | integration-тесты консольного бинаря |

### Решения

#### Второй бинарь в console-подсистеме вместо переделки `livingdocs.exe`
- **Почему:** Оболочки в интерактиве не ждут GUI-процесс; отдельный console-бинарь даёт вывод до prompt'а и `$LASTEXITCODE`, а окно и хук `Stop` не трогаются.
- **Отвергли:** `AttachConsole(ATTACH_PARENT_PROCESS)` в GUI-exe — вывод после prompt'а, без кода выхода; console-подсистема с `FreeConsole` — мигание консоли при запуске из «Пуска» на Windows 10.
- **Риск:** Не проверено, кладёт ли установщик NSIS `livingdocs-cli.exe` рядом с `livingdocs.exe`.

#### Хук `Stop` остаётся на `livingdocs.exe`
- **Почему:** С перехваченными pipe код выхода и stderr GUI-exe доходят до хука (`sync D:/nowhere` → `1`), консоль не создаётся.
- **Отвергли:** Переключить хук на `livingdocs-cli.exe` — без выгоды, с риском всплывающей консоли.
- **Риск:** —

### Ошибки и разборы

#### Release-сборку снесло по памяти
- **Симптом:** `cargo build --release -p livingdocs -j 1` прерван при линковке
- **Причина:** LTO линкует два бинаря при ~6 ГБ RAM.
- **Исправление:** Повтор с закэшированными зависимостями — 264 с.
- **Урок:** Release-сборка двух бинарей — только `-j 1` и в тишине.

#### Первая проверка в cmd не дала результата
- **Симптом:** вставленные команды склеились в одну строку
- **Причина:** Несколько команд вставлены в cmd одним блоком.
- **Исправление:** Повтор по одной команде: `0` и `1`.

### Проверка

- cargo test --workspace -j 1 (68f3796): 390 passed
- PE-подсистема release: livingdocs.exe = 2 (GUI), livingdocs-cli.exe = 3 (console)
- cmd sync, ручная (критерий 1): `0` / `1`
- окно без консоли, ручная (критерий 3): только окно
- установщик NSIS (шаг 8): не запускался

Тесты и PE-заголовок — 2026-11-22 в worktree `D:\LivingDocs-016`; ручные проверки — 2026-11-25.

### Коммиты

- `68f3796` ✨ [#release-sync-console] Add livingdocs-cli console twin for sync from a shell
- `d7195e7` 📝 [#release-sync-console] Close the release sync console ticket
- `63e17e5` 🔀 Merge pull request #37 from NichitaReznicenco/feat/release-sync-console

### Ход сессии

1. **Дизайн.** Сравнены `AttachConsole`, console-подсистема с `FreeConsole` и второй бинарь; выбран второй бинарь.
2. **TDD.** RED на `parse_without_window` (`left: Window, right: Usage`) и на integration-тестах (`Some(0)` вместо `Some(64)`), затем GREEN.
3. **Гейты.** fmt, clippy, `cargo test --workspace -j 1` — 390 passed; коммит `68f3796`, draft PR #37.
4. **Release.** Сборка `-j 1` со второй попытки; PE-подсистемы проверены, PowerShell-проверка `0`/`1`.
5. **Ручные проверки.** Вход в NotebookLM восстановлен через `notebooklm.exe login --browser chrome`; cmd и окно проверил пользователь; коммит `d7195e7` закрыл тикет.
6. **Завершение.** PR #37 слит (`63e17e5`), debug-`livingdocs.exe` для хука пересобран в 14:20, worktree и ветка удалены.

## Дальше

### Открытые вопросы

- **Установщик и `livingdocs-cli.exe`.** `npm run tauri build -- --bundles nsis` не запускался: не проверено, что консольный бинарь попадает в папку установки.
- **Следующие тикеты.** 012 — `ready-for-agent`; 019 — `needs-triage`, нужен `/triage`.

### Закрыто

- **Консоль в release-сборке** (2026-11-09)

### Ссылки

- Тикет: `docs/issues/016-release-sync-console.md`
