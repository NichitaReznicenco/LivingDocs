# NNN: Отправка в блокнот только с разрешения проекта

Status: done
Spec: ../specs/mismatch-analysis.md
Blocked by: —
Touches: core/consent, tauri/commands, tauri/background, ui/SyncPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** NFR-003 заказчика — документы и код уходят в Gemini Notebook только после явного разрешения для проекта. Сейчас приложение отправляет их без вопросов: по кнопке и хуком после каждого хода Claude. Анализ несоответствий впервые отправит документы самого заказчика, поэтому разрешение идёт первым.

**Что сделать:**
- У папки проекта появляется галка «Разрешаю отправлять этот проект в Gemini Notebook».
- Разрешение хранится в самом проекте, в файле `.livingdocs.json` в корне. Галка записывает разрешение, снятая галка — запрет. Файл при этом остаётся, чтобы отзыв тоже был виден в истории git.
- Нет файла или признака — отправка не разрешена. Это касается и проектов, синхронизированных до этого тикета. Нечитаемый файл тоже считается запретом, подсказка называет файл.
- Без разрешения любая синхронизация с настоящим провайдером отказывает до запуска CLI новым видом ошибки `no_consent` — и из окна, и из хука после хода Claude.
- Хук без разрешения записывает причину в итог фоновой синхронизации.
- В окне без разрешения кнопка «Синхронизировать» неактивна и объясняет почему.
- Фейковому провайдеру разрешение не нужно, и галка при нём не показывается.
- Чат и медиа разрешение не проверяют: файлов проекта они не отправляют.
- Снятая галка не трогает блокнот и уже отправленное.
- `.livingdocs.json` в блокнот не попадает.
- Руководство пользователя и описание устройства говорят о разрешении.

**На демо:**
1. Настоящий провайдер, папка без `.livingdocs.json`: «Синхронизировать» неактивна, рядом подсказка.
2. Ход Claude: в итоге фоновой синхронизации записана причина «нет разрешения».
3. Ставим галку: `.livingdocs.json` появился в изменениях git, синхронизация идёт.

## Критерии приёмки

- [x] Галка видна при настоящем провайдере и записывает `.livingdocs.json`; снятая записывает запрет. — `SyncPanel.test.tsx` «upload consent»; `commands.rs` `consent_is_kept_in_the_project_and_read_back`; `tests/consent.rs`
- [x] Без разрешения синхронизация из окна отказывает с `no_consent` раньше запуска CLI: отказ приходит, даже если программа `notebooklm` не найдена. — `real_provider_without_consent_refuses_before_looking_for_the_cli`
- [x] Хук без разрешения ничего не отправляет и пишет причину в итог фоновой синхронизации. — `background_sync_without_consent_exits_1_and_records_why`
- [x] С разрешением синхронизация работает как раньше. — `real_provider_with_consent_goes_on_to_the_cli` и прежние тесты фоновой синхронизации; настоящая отправка вживую — за тикетом live-check
- [x] Фейковый провайдер синхронизирует без разрешения. — `fake_provider_syncs_without_consent`
- [x] Нечитаемый `.livingdocs.json` считается запретом, подсказка называет файл. — `unreadable_consent_file_is_a_refusal_that_names_the_file`; «shows why a consent file could not be read»
- [x] `.livingdocs.json` не попадает ни в один пакет. — `upload_consent_file_is_in_no_package` (проверен мутацией: без фильтра имён с точки падает)
- [x] Руководство пользователя и описание устройства говорят о разрешении. — `docs/user-guide.md`, `docs/how-it-works.md`

## План

- **Base:** `feat/mismatch-analysis` @ `38105ac` (baseline: cargo 199/199, vitest 78/78, scripts 18/18)
- **Seams:**
  - ядро — `livingdocs_core::consent::{read, write}` (новый модуль, тесты в `crates/livingdocs-core/tests/consent.rs`);
  - ядро — `sync::project_files` (существующий шов: `.livingdocs.json` не входит ни в один пакет);
  - Tauri — `AppState::{sync, sync_in_background, consent, set_consent}` и JSON-форма `CommandError` (тесты в `src-tauri/src/commands.rs`);
  - окно — `SyncPanel` через `mockIPC` (`src/SyncPanel.test.tsx`).
- **Решения:**
  - Формат файла — `{ "notebook_upload": true }`. Запись меняет только этот ключ, остальные ключи файла сохраняются; нечитаемый файл галка заменяет целиком.
  - `consent::read` возвращает `Ok(false)` для отсутствующего файла или ключа и ошибку с именем файла для нечитаемого файла или значения не `true/false`.
  - Проверка — в `AppState::sync_holding_lock`, только для `ProviderChoice::NotebookLm` и только если папка существует (иначе по-прежнему отвечает «папка не найдена»). Отказ — `ErrorKind::NoConsent` (`no_consent`).
  - Команды `get_consent(root)` и `set_consent(root, allowed)` возвращают `{ allowed, problem }`; `problem` — текст про нечитаемый файл.
  - Окно читает разрешение при смене папки и провайдера, только при настоящем провайдере.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты ядра: нет файла → запрет; `write(true)` → файл с литералом `"notebook_upload": true` и `read` = разрешено; `write(false)` оставляет файл с `false`; чужой ключ в файле переживает запись; мусор и `"notebook_upload": "yes"` → ошибка с `.livingdocs.json` в тексте | `crates/livingdocs-core/tests/consent.rs`, заготовка `src/consent.rs` с заглушками (`read` → `Ok(true)`, `write` → `Ok(())`), `src/lib.rs` | `cargo test -p livingdocs-core --test consent` → FAIL: `assertion failed` на «нет файла → запрет» и остальных |
| 2 | Реализация `consent::read` и `consent::write` (запись через `write_json_atomically`) | `crates/livingdocs-core/src/consent.rs` | та же команда → PASS |
| 3 | Тест: `.livingdocs.json` в корне проекта не входит в файлы ни одного пакета | `crates/livingdocs-core/tests/project_files.rs` | `cargo test -p livingdocs-core --test project_files` → PASS сразу: компоновщик уже пропускает имена с точки. Это страховочный тест, а не RED; проверю его мутацией — уберу фильтр `starts_with('.')` в `code_files.rs`, добавив `json`-файл с расширением кода в фикстуру, и верну |
| 4 | Тесты Tauri: настоящий провайдер без CLI и без разрешения → `ErrorKind::NoConsent`; с разрешением → `ErrorKind::Provider` (дошло до CLI); фейковый синхронизирует без разрешения; хук без разрешения → exit 1 и запись `Failed` с `NoConsent`; `set_consent`/`consent` туда-обратно; нечитаемый файл → `allowed: false`, `problem` называет файл; JSON `{"kind":"no_consent",…}` | `src-tauri/src/commands.rs` (mod tests; заготовки `NoConsent`, `consent`, `set_consent` без проверки) | `cargo test -p livingdocs --lib consent` → FAIL: `left: Provider, right: NoConsent` |
| 5 | Проверка в `sync_holding_lock`, методы и команды `get_consent`/`set_consent`, регистрация; существующие тесты фоновой синхронизации с настоящим провайдером получают разрешение в фикстуре | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | `cargo test -p livingdocs --lib` → PASS |
| 6 | Тесты окна: при фейковом галки нет и `get_consent` не зовётся; при настоящем без разрешения галка снята, «Синхронизировать» неактивна, видна подсказка; галка зовёт `set_consent {allowed: true}` и включает кнопку; снятие зовёт `allowed: false`; `problem` показан рядом с галкой | `src/SyncPanel.test.tsx` | `npx vitest run src/SyncPanel.test.tsx` → FAIL: `Unable to find a label with the text of: Разрешаю отправлять этот проект в Gemini Notebook` |
| 7 | Галка, подсказка, блокировка кнопки; типы и вызовы IPC | `src/SyncPanel.tsx`, `src/api.ts`, `src/App.css` | та же команда → PASS; `npx tsc --noEmit` → 0 ошибок |
| 8 | Документация: раздел о разрешении в руководстве пользователя и в описании устройства | `docs/user-guide.md`, `docs/how-it-works.md` | вычитка; `.livingdocs.json`, галка, поведение хука и фейкового провайдера названы в обоих |

**Итоговая проверка:** меняются `commands.rs` и `api.ts`, поэтому integration уже на тикете: `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 2` (через очередь) → 0 failures; `npx tsc --noEmit`; `npm test` → 0 failures. Живое окно (CDP): настоящий провайдер, временная папка без `.livingdocs.json` → кнопка неактивна; галка → файл появился. Шаги 2–3 демо (ход Claude, реальная отправка) требуют входа в Gemini Notebook — их доказывают тесты `AppState`, вживую остаются за тикетом live-check.
