# 009: Автосинхронизация по хуку Stop

Status: done
Blocked by: issues/005-hash-manifest.md

**Что сделать:** растягивающая цель. Приложение умеет запускаться без окна с командой синхронизации, а хук `Stop` Claude Code вызывает её в конце каждой сессии. Так замыкается цикл «Claude поработал над проектом → через минуту знание в блокноте». Сбой синхронизации не мешает Claude Code завершить сессию.

**На демо:** Claude дописывает ADR в терминале, сессия заканчивается, в окне приложения пакет «Архитектурные решения» обновился сам.

## Критерии приёмки

- [x] Синхронизацию можно запустить из командной строки без окна; код выхода отражает результат. — `livingdocs.exe sync` → 64, `sync D:\nowhere` → 1; тесты `background_sync_*`.
- [x] Хук `Stop` для LivingDocs настроен и вызывает синхронизацию. — `D:\LivingDocs\.claude\settings.local.json`; запись 2026-11-09 15:42:46: «История разработки» и «Спеки и тикеты» заменены в реальном блокноте.
- [x] Сбой синхронизации не блокирует и не роняет сессию Claude Code. — хук `async`, код 2 не используется; сессия продолжалась после срабатываний.
- [x] Окно приложения, если открыто, показывает результат фоновой синхронизации. — UI-тесты зелёные; окно само показало «Фоновая синхронизация в 15:49» с «Спеки и тикеты — заменён» (запись 15:49:17).

## План
- **Base:** `main` @ `6b8333f`; работа в worktree `D:\LivingDocs-009`, ветка `feat/009-stop-hook-sync`.
- **Seams:**
  - `cli::parse(&[String]) -> Launch` — запуск с окном или `sync <папка>` без окна.
  - `AppState::sync_in_background(root) -> HeadlessExit` и `AppState::last_background_sync(root) -> Option<BackgroundRecord>` — фоновая синхронизация, её запись и чтение окном.
  - `AppState::sync` — существующий шов; внутрипроцессный `Mutex` заменяется файловой блокировкой `<data>/sync.lock`, общей для окна и фонового процесса.
  - `SyncPanel` через `mockIPC` — существующий шов UI.
- **Решения:**
  - Один исполняемый файл: `livingdocs.exe sync <папка>` — без окна, любые другие аргументы — окно. Папка данных та же, что у окна: `dirs::data_dir()/<identifier>`; Tauri вычисляет `app_data_dir` так же.
  - Коды выхода: `0` — синхронизировано, `3` — синхронизировано, но в части пакетов ошибка, `1` — синхронизация не состоялась (ошибка или фейковый провайдер), `64` — неверные аргументы. Код `2` не используется никогда: у `Stop` он не даёт Claude остановиться.
  - Фейковый провайдер в фоне — отказ с кодом `1` и записью об ошибке: его блокнот живёт только в памяти окна.
  - Запись итога: `<data>/background/<провайдер>/<sha256 канонической папки>.json` = `{ root, finished_at, result: "synced", summary }` или `{ …, result: "failed", error: { kind, message } }`. Без канонической папки (её нет) запись не создаётся, только stderr и код `1`.
  - Окно опрашивает `last_background_sync` раз в 5 с и при фокусе; новую запись (другой `finished_at`) показывает как «Фоновая синхронизация в ЧЧ:ММ» с итогом по пакетам или ошибкой и перепроверяет свежесть.
  - Хук: `D:\LivingDocs\.claude\settings.local.json` (вне git, строка в `.gitignore`), `Stop` → `"D:/LivingDocs/target/debug/livingdocs.exe" sync "$CLAUDE_PROJECT_DIR"` с `"async": true`. `Stop` срабатывает в конце каждого хода Claude; хеш-манифест делает повтор без изменений дешёвым, пересечения разводит блокировка. Хук ставится только после слияния и сборки в основном checkout: старый exe без `sync` открыл бы окно на каждом ходе.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты разбора: `["sync","D:\p"]` → `Sync`, `[]` → `Window`, `["sync"]` → `Usage`; заглушка `parse` всегда отдаёт `Window` | `src-tauri/src/cli.rs` | `test-slot.sh -- cargo test -p livingdocs cli` → FAIL: `assertion left == right failed` (Window ≠ Sync) |
| 2 | Реализация `parse` | `src-tauri/src/cli.rs` | та же команда → PASS |
| 3 | Тесты фона: завершённая синхронизация записана и даёт `0`; пакет с ошибкой → `3`; недоступный CLI `notebooklm` → `1` и запись `failed`/`provider`; фейк → `1`, запись с отказом, манифест не создан; несуществующая папка → `1` без записи; ни один `HeadlessExit` не равен `2`. Заглушки `sync_in_background` → `Synced` без записи, `last_background_sync` → `None` | `src-tauri/src/background.rs`, `src-tauri/src/commands.rs`; `Deserialize` у `SyncSummary`/`PackageSummary`/`PackageStatus`, `pub` у `sync::project_key` и `package::hex_sha256` | `test-slot.sh -- cargo test -p livingdocs background` → FAIL: `left: None` / `left: Synced, right: Failed` |
| 4 | Реализация записи, отказа фейка и кодов выхода | те же | та же команда → PASS |
| 5 | Тест: пока `sync.lock` держит другой дескриптор, `AppState::sync` не завершается за 300 мс, после освобождения завершается | `src-tauri/src/commands.rs` | `test-slot.sh -- cargo test -p livingdocs sync_waits` → FAIL: `sync finished while another process held the lock` |
| 6 | Файловая блокировка вместо `sync_lock: Mutex` | `src-tauri/src/commands.rs` | та же команда → PASS |
| 7 | Развилка в `run()`: `Launch::Sync` → `AppState` на `dirs::data_dir()/identifier`, итог в stdout, ошибка в stderr, `std::process::exit(code)`; команда `last_background_sync` | `src-tauri/src/lib.rs`, `src-tauri/Cargo.toml` (`dirs`), `src-tauri/src/commands.rs` | `cargo clippy -p livingdocs` → 0 warnings; `target/debug/livingdocs.exe sync` → код 64; `… sync D:\nowhere` → код 1 и «Папка проекта не найдена» |
| 8 | UI-тесты: запись, появившаяся при опросе, показывается как «Фоновая синхронизация в ЧЧ:ММ» с пакетами; запись `failed` показывается ошибкой «Фоновая синхронизация не удалась: …»; `mockBackend` получает обработчик `last_background_sync` (по умолчанию `null`) | `src/SyncPanel.test.tsx`, `src/api.ts` (тип и `lastBackgroundSync`) | `npx vitest run src/SyncPanel.test.tsx` → FAIL: `Unable to find an element with the text: /Фоновая синхронизация в/` |
| 9 | Опрос раз в 5 с и при фокусе, показ записи, перепроверка свежести | `src/SyncPanel.tsx` | та же команда → PASS; `npx tsc --noEmit` → 0 |
| 10 | `.claude/settings.local.json` в `.gitignore`; после слияния — сборка exe в `D:\LivingDocs` и хук `Stop` | `.gitignore`; вне репо `D:\LivingDocs\.claude\settings.local.json` | ручная проверка ниже |

**Итоговая проверка:** `test-slot.sh -- cargo test --workspace` → 0 failed; `npm test` → 0 failed; `npx tsc --noEmit` → 0; `cargo fmt --check` только по своим файлам. Ручная (`/verify`): окно открыто с провайдером Gemini Notebook и папкой `D:\LivingDocs` → правка документа (ADR или тикет в хранилище) → ход Claude в `D:\LivingDocs` завершается → в течение минуты окно показывает «Фоновая синхронизация в ЧЧ:ММ» с заменённым пакетом; хук с несуществующим exe даёт только «Stop hook error», сессия не блокируется.
