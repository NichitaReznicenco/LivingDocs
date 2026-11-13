# 006: Реальный провайдер Gemini Notebook

Status: done
Blocked by: issues/002-notebook-link-prototype.md, issues/005-hash-manifest.md

**Что сделать:** провайдер на `notebooklm-py` реализует тот же шов `NotebookProvider`, что и фейковый, — по выводам прототипа через CLI или REST-режим. Провайдер выбирается в настройках. Один проект — один блокнот; при первой синхронизации блокнот создаётся, его id сохраняется в манифесте. Ошибки входа и сети показываются в UI понятным текстом, а не обрывают приложение.

**На демо:** после «Синхронизировать» пакеты LivingDocs появляются источниками в веб-интерфейсе Gemini Notebook.

## Критерии приёмки

- [x] Синхронизация LivingDocs создаёт блокнот и заливает все пакеты; повторная ничего не меняет.
- [x] Замена изменённого пакета работает на реальном блокноте.
- [x] Переключение на фейковый провайдер и обратно не требует перезапуска сборки.
- [x] Протухший вход или отсутствие `notebooklm-py` дают в UI сообщение с подсказкой, что сделать.
- [x] Разбор ответов провайдера проверен тестами на образцах из прототипа.

## План
- **Base:** `main` @ `5a8ef53`; работа в worktree `D:\LivingDocs-006`, ветка `feat/006-notebooklm-provider`.
- **Seams:**
  1. `NotebookLmProvider` (новый `crates/livingdocs-core/src/notebooklm_provider.rs`) — реализует `NotebookProvider`; в тестах получает `CliRunner` — шов на границе процесса (вход: аргументы и stdin; выход: код выхода, stdout, stderr). Тестовый runner отдаёт stdout из образцов прототипа и записывает вызовы.
  2. `ProcessRunner` — настоящий `CliRunner`: `std::process::Command`, `PYTHONUTF8=1` и `PYTHONIOENCODING=utf-8`, stdout и stdin в UTF-8, `CREATE_NO_WINDOW` (без мигающей консоли под GUI), stdin пишется в отдельном потоке (иначе взаимная блокировка на пакете в 1 МБ).
  3. `AppState` (`src-tauri`): настройки провайдера и смена провайдера на лету.
  4. `SyncPanel` (UI): выбор провайдера и путь к CLI.
- **Решения:**
  - Текст пакета передаётся через stdin: `source add - --type text --title <пакет> -n <nb> --json`, затем `source wait <id> -n <nb> --timeout 300 --json`. `add_source` возвращает id только для готового источника, то есть порядок «добавить → дождаться → удалить старый» из 002 сохраняется. Через argv нельзя: лимит Windows 32 КБ, а пакет бывает до 1 МБ.
  - Разбор: stdout всегда читается как JSON при любом коде выхода. Ошибка — это `error: true` плюс `code`:
    - `AUTH_*` → `ProviderError::AuthRequired`;
    - `NETWORK_ERROR` → `ProviderError::Network`; `RATE_LIMITED` → `Failed` с сообщением CLI (поправка при реализации: подсказка «проверьте подключение» для лимита неверна);
    - «не найдено» зависит от операции: `list_sources`/`add_source` → `NotebookNotFound`, `delete_source` → `SourceNotFound`, `source wait` → `Failed` с именем пакета. Пропавший блокнот CLI отдаёт не как `NOT_FOUND`, а как `NOTEBOOKLM_ERROR` с фразой «rejected this request (not found)» (живой образец, поправка при реализации); любая другая `NOTEBOOKLM_ERROR` — обычный `Failed`;
    - остальные коды и вывод не в JSON → `Failed` с сообщением или выдержкой из stderr;
    - программа не найдена (`io::ErrorKind::NotFound`) → `ProviderError::NotInstalled`; другая ошибка запуска (например, путь к каталогу) → `Failed` с подсказкой указать путь в настройках.
  - Подсказки в `Display`: для входа — «Выполните `notebooklm login --browser chrome` и дойдите до notebooklm.google.com»; для установки — `pip install "notebooklm-py[browser]==0.8.6"` или путь к `notebooklm.exe` в настройках.
  - Таймаута на процесс нет (YAGNI): у HTTP-запросов CLI свой таймаут 30 с, у ожидания источника — `--timeout 300`.
  - У каждого провайдера свой каталог манифестов: `manifests/fake/` и `manifests/notebooklm/`. Иначе после переключения id фейкового блокнота сбросил бы манифест, и при возврате появился бы второй реальный блокнот. Это нарушило бы правило «один проект — один блокнот».
  - Настройки (`settings.json` в app data): `provider: fake | notebooklm` (по умолчанию `fake`) и `notebooklm_path` (пусто — искать в `PATH`). Повреждённый или отсутствующий файл → значения по умолчанию.
  - Фикстуры: `stdout_json` из образцов 002 лежат в `crates/livingdocs-core/tests/fixtures/notebooklm/`. Нужен ещё образец `NOT_FOUND` для несуществующего блокнота и источника: его снимают read-only вызовы шага 0.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Снять образцы `NOT_FOUND`: `source list -n 00000000-0000-0000-0000-000000000000 --json` и `source delete 00000000 -n 25a31d2e-… -y --json` через CLI из venv прототипа; сложить фикстуры | `tests/fixtures/notebooklm/*.json`, `research/002-notebook-link/samples/14-*.json` | JSON с `code: NOT_FOUND`, exit 1 |
| 1 | Каркас `NotebookLmProvider<R: CliRunner>`: методы возвращают `Failed("не реализовано")`; тест — `create_notebook` вызывает `create <title> --json` и возвращает id из `02-create` | `src/notebooklm_provider.rs`, `src/lib.rs`, `tests/notebooklm_provider.rs` | `cargo test -p livingdocs-core --test notebooklm_provider` → FAIL: `left: Err(Failed("не реализовано"))` |
| 2 | Реализовать `create_notebook` и общий разбор ответа | `src/notebooklm_provider.rs` | тот же → PASS |
| 3 | Тест: `add_source` передаёт текст в stdin, вызывает `source add - --type text --title … -n … --json`, затем `source wait …`, возвращает id | `tests/notebooklm_provider.rs` | FAIL: `не реализовано` |
| 4 | Реализовать `add_source` | `src/notebooklm_provider.rs` | PASS |
| 5 | Тест: `source wait` с exit 2 (таймаут) → `Failed` с упоминанием источника; `delete_source` не вызывается | `tests/notebooklm_provider.rs` | FAIL: `left: Ok(SourceId(..))` |
| 6 | Код выхода `wait` | `src/notebooklm_provider.rs` | PASS |
| 7 | Тесты: `list_sources` разбирает `05-list` в `SourceInfo`; `delete_source` вызывает `source delete <id> -n <nb> -y --json` | `tests/notebooklm_provider.rs` | FAIL: `не реализовано` |
| 8 | Реализовать `list_sources` и `delete_source` | `src/notebooklm_provider.rs` | PASS |
| 9 | Тесты ошибок: `AUTH_REQUIRED` (образец 00) → `AuthRequired`, текст содержит `notebooklm login --browser chrome`; `NOT_FOUND` на list → `NotebookNotFound`, на delete → `SourceNotFound`; `NETWORK_ERROR` → `Network`; вывод не в JSON с exit 2 → `Failed` с выдержкой из stderr | `src/provider.rs`, `tests/notebooklm_provider.rs` | FAIL: варианты `ProviderError` ещё не сопоставлены (`left: Failed(..)`) |
| 10 | Сопоставление кодов и новые варианты `ProviderError` с подсказками | `src/provider.rs`, `src/notebooklm_provider.rs` | PASS |
| 11 | Тест: `ProcessRunner` с несуществующей программой → `NotInstalled`, текст содержит `notebooklm-py[browser]==0.8.6` | `tests/notebooklm_provider.rs` | FAIL: `left: Failed(..)` |
| 12 | Реализовать `ProcessRunner` (env, UTF-8, stdin-поток, `CREATE_NO_WINDOW`) | `src/notebooklm_provider.rs` | PASS |
| 13 | Тесты настроек: файла нет → `fake`; сохранение и загрузка возвращают те же значения; повреждённый файл → `fake` | `src-tauri/src/settings.rs` | `cargo test -p livingdocs settings` → FAIL: `не реализовано` |
| 14 | Реализовать `settings.rs` | `src-tauri/src/settings.rs` | PASS |
| 15 | Тест `AppState` (временный проект без git): sync на `fake` → Ok; переключение на `notebooklm` с несуществующим путём → ошибка `provider` с подсказкой; обратно на `fake` → Ok без пересоздания `AppState`; манифесты лежат в `manifests/fake` | `src-tauri/src/commands.rs`, `src-tauri/Cargo.toml` (dev-dep `tempfile`) | `cargo test -p livingdocs` → FAIL: `AppState::set_settings` возвращает `не реализовано` |
| 16 | `AppState` с настройками, каталог манифестов на провайдер, команды `get_settings`/`save_settings` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | PASS |
| 17 | UI-тест: блок «Провайдер» загружает настройки, смена на «Gemini Notebook» вызывает `save_settings` и перепроверяет свежесть, поле «Путь к notebooklm» видно только у реального провайдера | `src/SyncPanel.test.tsx` | `npx vitest run` → FAIL: `Unable to find role "combobox"` |
| 18 | `api.ts` (`getSettings`/`saveSettings`) и блок провайдера в `SyncPanel` | `src/api.ts`, `src/SyncPanel.tsx` | `npx vitest run` → PASS; `npx tsc --noEmit` → 0 ошибок |

**Итоговая проверка:**
- `bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace` → 0 failures;
- `cargo clippy --workspace --all-targets -- -D warnings` → чисто;
- `npx vitest run` и `npx tsc --noEmit` → зелёные;
- ручная проверка в `tauri dev` (пользователь):
  1. переключить на Gemini Notebook и указать путь к `notebooklm.exe` из venv прототипа;
  2. синхронизировать LivingDocs → блокнот «LivingDocs» с пакетами виден в вебе;
  3. повторить синхронизацию → все пакеты «без изменений»;
  4. изменить документ и синхронизировать → один пакет «заменён»;
  5. указать неверный путь → подсказка об установке;
  6. переключить на фейковый провайдер и обратно без перезапуска.

## Комментарии

**2026-11-09, закрыт.** Ветка `feat/006-notebooklm-provider`: `e98877c` (провайдер, настройки, UI), `562b3ba` (рефакторинг после ревью). `cargo test --workspace` — 107 тестов, 0 падений; vitest 15/15; clippy и `tsc` чистые.

- Все критерии проверены вручную в `tauri dev` на реальном блокноте «LivingDocs» (`91854499-…`): создание и заливка, повтор «без изменений», замена пакета (новый текст подтверждён через `source fulltext`), подсказка при неверном пути, переключение фейк ↔ реальный без второго блокнота.
- Живые образцы опровергли реконструкцию по исходникам: пропавший блокнот приходит как `NOTEBOOKLM_ERROR` «rejected this request (not found)», а не `NOT_FOUND`. Распознаётся по фразе; любая другая `NOTEBOOKLM_ERROR` — обычная ошибка (защитный тест), чтобы не сбросить манифест по ошибке.
- Отклонения от плана: `RATE_LIMITED` → `Failed`; добавлены нормализация пути к CLI (кавычки, пробелы) и подсказка при любой ошибке запуска; фикстуры `04-wait-timeout` и `17-network-error` собраны по исходникам `notebooklm-py`, остальные — живые.
- Ревью `/review 5a8ef53` (opus): Important — UI показывал не тот провайдер при ошибке сохранения; исправлено вместе с четырьмя Minor в основном коммите.
- Открыто: риск «не тот Google-аккаунт» → ложный «блокнот не найден» → второй блокнот (записан в `research/002-notebook-link.md`); `create` передаёт название без `--` (не проверено на живом CLI); вход CLI прототипа истёк примерно за сутки — причина не выяснена.
- Сайт notebooklm.google.com не обновляет открытую вкладку после замены источника через CLI — нужен F5.
