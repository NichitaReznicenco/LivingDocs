# 016: Вывод синхронизации без окна в release-сборке

Status: done
Spec: —
Blocked by: —
Touches: tauri/main
Type: AFK
Triage: ready-for-agent

**Что сделать:** установленная (release) версия, запущенная как `livingdocs sync <папка>` из PowerShell или cmd, печатает итог синхронизации или ошибку в ту же консоль и возвращает код выхода, как debug-сборка. Сейчас release-сборка — оконное приложение без консоли: вывод и код выхода теряются. Запуск без аргументов по-прежнему открывает окно без лишнего консольного окна, хук `Stop` продолжает работать.

**На демо:** в PowerShell `livingdocs-cli.exe sync D:\LivingDocs; $LASTEXITCODE` (консольный двойник, см. «План») у установленной версии — итог по пакетам и `0`; с неверной папкой — ошибка и ненулевой код.

## Критерии приёмки

- [x] Release `sync` из PowerShell и cmd печатает итог или ошибку. — PowerShell, 2026-11-22: `livingdocs-cli.exe sync D:\LivingDocs` → «Проект LivingDocs: пакетов 12, с ошибкой 0», `sync D:\nowhere` → «Папка проекта не найдена: D:\nowhere» до prompt'а. Для сравнения GUI-`livingdocs.exe` отпускает prompt сразу, ошибка приходит позже. cmd, 2026-11-25 (проверил пользователь): `sync D:\LivingDocs` → `%ERRORLEVEL%` `0`, `sync D:\nowhere` → `1`; лишний аргумент → подсказка `использование: livingdocs-cli sync <папка проекта>` до prompt'а.
- [x] Код выхода release `sync` совпадает с debug. — `livingdocs-cli.exe`: `0` и `1`, debug `livingdocs.exe sync D:\nowhere` → `1`, без аргументов `64`; тест `console_binary_answers_bad_sync_arguments_as_the_window_binary_does`.
- [x] Запуск без аргументов открывает только окно, без консоли. — PE-заголовок release-`livingdocs.exe`: подсистема 2 (GUI), `main.rs` не менялся; двойной клик в Проводнике, 2026-11-25 (проверил пользователь): только окно, консоль не появилась.
- [x] Хук `Stop` на release-сборке работает без всплывающих окон. — хук остаётся на `livingdocs.exe` в GUI-подсистеме: консоль не создаётся. С перехваченными pipe (Bash) `sync D:/nowhere` → `1`, ошибка в stderr.

## План
- **Base:** `feat/release-sync-console` от `main` @ `2ec4feb`, worktree `D:\LivingDocs-016`
- **Подход (решение 2026-11-22):** один GUI-exe не может и не показывать консоль при запуске окна, и заставить PowerShell или cmd дождаться себя. В интерактиве оболочки не ждут GUI-подсистему, поэтому `AttachConsole` дал бы вывод после prompt'а и без `$LASTEXITCODE`. Console-подсистема с `FreeConsole` мигает консолью при запуске из «Пуска» на Windows 10. Поэтому рядом с GUI-`livingdocs.exe` появится второй бинарь `livingdocs-cli.exe` в console-подсистеме: тот же `livingdocs_lib`, режимы `sync`, `pdf-pages` и подсказка, окна он не открывает. `livingdocs.exe` и хук `Stop` не меняются.
- **Seams:** `cli::parse_without_window` (unit) и процесс `livingdocs-cli.exe`, запущенный тестом через `CARGO_BIN_EXE_livingdocs-cli` (integration): код выхода, stderr, ответ дочернего `pdf-pages`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты `parse_without_window`: без аргументов и с `--help` — `Usage`; `sync <папка>` — `Sync`; `pdf-pages` — `PdfPages`. Заглушка возвращает `parse(args)` | `src-tauri/src/cli.rs` | `cargo test -p livingdocs --lib cli` → FAIL: `left: Window, right: Usage` в `console_binary_without_arguments_prints_usage` |
| 2 | `parse_without_window`: `Window` → `Usage` | `src-tauri/src/cli.rs` | `cargo test -p livingdocs --lib cli` → PASS |
| 3 | Integration-тесты консольного бинаря: (а) без аргументов — код 64, в stderr `использование: livingdocs-cli sync <папка проекта>`, процесс завершается сам, окна нет; (б) `sync` и `sync a b` — тот же код и stderr, что у `livingdocs.exe`; (в) `ChildReader` на `livingdocs-cli.exe` читает две страницы `cyrillic-two-pages.pdf`. Заглушка `src/bin/livingdocs-cli.rs` с пустым `main`, `default-run = "livingdocs"` в `Cargo.toml` | `src-tauri/tests/console_cli.rs`, `src-tauri/src/bin/livingdocs-cli.rs`, `src-tauri/Cargo.toml` | `cargo test -p livingdocs --test console_cli` → FAIL: `left: Some(0), right: Some(64)`; чтение PDF — `Err(..)` вместо двух страниц |
| 4 | `livingdocs_lib::run_without_window()` и общий `launch(Launch)` для `run()`; бинарь вызывает `run_without_window`. В `USAGE` — `livingdocs-cli` | `src-tauri/src/lib.rs`, `src-tauri/src/cli.rs`, `src-tauri/src/bin/livingdocs-cli.rs` | `cargo test -p livingdocs --test console_cli --test pdf_child` → PASS |
| 5 | Документация: команда `livingdocs-cli sync`, какой exe ставить в хук; текст тикета и демо | `README.md`, `docs/development.md`, `docs/how-it-works.md`, `docs/user-guide.md`, этот тикет | вычитка; `node scripts/renumber.mjs --check` |
| 6 | Ticket-гейт | — | `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test -p livingdocs -j 1` → 0 failures |
| 7 | Release-проверка (очередь, `-j 1`; LTO линкует оба бинаря) | — | `cargo build --release -p livingdocs -j 1`; подсистема в PE-заголовке: `livingdocs.exe` = 2 (GUI), `livingdocs-cli.exe` = 3 (console); PowerShell: `target\release\livingdocs-cli.exe sync D:\LivingDocs; $LASTEXITCODE` → итог по пакетам и `0`, `sync D:\nowhere` → ошибка и `1`, как у `target\debug\livingdocs.exe sync D:\nowhere`; путь хука (процесс с перехваченными pipe, Bash-тул): `target/release/livingdocs.exe sync D:/nowhere; echo $?` → ошибка в stderr и `1`; `Start-Process target\release\livingdocs.exe` → только окно. cmd проверяет пользователь |
| 8 | Установщик, по согласию (тяжёлый) | — | `npm run tauri build -- --bundles nsis` → `livingdocs-cli.exe` лежит в папке установки рядом с `livingdocs.exe` |

**Итоговая проверка:** `cargo test --workspace -j 1` → 0 failures; шаг 7 вручную.
