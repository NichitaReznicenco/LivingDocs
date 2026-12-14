# 065: Проверка и восстановление входа в Gemini Notebook при запуске

Status: done — ветка feat/notebook-login-check
Spec: ../specs/notebook-login-check.md
Blocked by: —
Touches: core/notebook_login, core/bounded_process, tauri/commands, ui/Startup, ui/Shell, ui/KnowledgeStatus
Type: AFK
Triage: ready-for-agent

**Откуда:** запрос разработчика 2026-12-11, заявки заказчика нет. Сценарии spec С1–С10.

**Что сделать:** при запуске окно показывает экран загрузки и проверяет вход в Gemini Notebook у сервера. Истёкшая сессия — переподключение через сохранённый браузерный профиль, не вышло — вход в браузере в один клик или «Продолжить без блокнота». Пока вход истёк, проект не синхронизируется, шапка и профиль говорят об этом.

**Критерии готовности:**

- [x] Живой вход: экран «Проверяю вход в Gemini Notebook…» → окно, синхронизация стартует после проверки (С1, С1а)
- [x] Истёкшая сессия и удачный перезаход → «Сессия истекла — переподключаюсь…» → окно (С2); перезаход дольше 60 с — неудача (С2а)
- [x] Неудачный перезаход → причина и кнопки «Войти в браузере», «Продолжить без блокнота» (С3); вход в браузере возвращает в окно (С3а), неудача — снова кнопки (С3б)
- [x] «Продолжить без блокнота» → окно без синхронизации, шапка «Знания не обновляются — вход истёк», профиль «вход истёк»; клик по шапке — экран входа (С3в, С8); вход оттуда запускает синхронизацию (С9)
- [x] Без сети → «Нет связи — вход не проверен» → окно как обычно (С4)
- [x] Фейковый провайдер — без шага входа (С5)
- [x] Нет браузера для перезахода → причина с командой `playwright install chromium-headless-shell` (С6); нет `notebooklm` → нынешнее сообщение и «Продолжить без блокнота» (С7)
- [x] Закрытие окна во время входа или перезахода не оставляет процесса `notebooklm` (С10)
- [x] README: разовая установка `chrome-headless-shell`; `CONTEXT.md`: термин «Вход в блокнот»

## План

- **Base:** `main` @ `d2667d2`, ветка `feat/notebook-login-check`, worktree `D:\LivingDocs-login`. Baseline — до правок: `cargo test --workspace -j 1` и `npm test` через очередь.
- **Seams:** шов 1 — новый модуль ядра `notebook_login` с подменённым запуском процесса (`Result<CliOutput, RunStop>`, как `claude_code_edit_model`) и фикстурами живых ответов CLI; шов 2 — Vitest с `mockWindow` (`Startup`, `Shell`); команды окна — unit-тесты `commands.rs`; приёмка — живое окно через CDP.
- **Устройство:**
  - Ядро `notebook_login.rs`: трейт `LoginRunner` (`run(args) -> Result<CliOutput, RunStop>`, реализован для `BoundedRunner`), `NotebookLogin<R>` с `check() -> LoginCheck`, `restore() -> Restore`, `log_in() -> LogIn`.
    `LoginCheck = SignedIn { email: Option<String> } | Expired | Offline(String) | Failed(String)`;
    `Restore = Restored | GoogleSignedOut | NoBrowser | Offline(String) | Failed(String)`;
    `LogIn = Done | NotDone(String)`.
  - `check`: `auth check --test --passive --json`. Обёртка `{error: true, code}` → `AUTH_*` — `Expired`, `NETWORK_ERROR` — `Offline`; иначе `status: "ok"` → `SignedIn`; `checks.token_fetch: false` → по `details.error`: «signed-out page» / «Authentication expired» → `Expired`, сетевая причина → `Offline`, прочее → `Failed`.
  - `restore`: `-vv auth refresh --allow-headless --verify --json`; успех — exit 0. Неудача — по stderr: «browser's Google session is signed out» → `GoogleSignedOut`; «Executable doesn't exist» → `NoBrowser`; `NETWORK_ERROR` → `Offline`; иначе `Failed(message)`. `-vv` нужен ради этих причин: без него CLI пишет только «Layer-3 re-auth errored: Error». Stderr только разбирается, никуда не пишется.
  - `log_in`: `login --browser chrome`, затем `check`; `Done` только при `SignedIn`, иначе `NotDone` с причиной из ответа `login` или проверки.
  - `RunStop`: `NotFound` → нынешний текст `ProviderError::NotInstalled`; `TimedOut` → «notebooklm не ответил за N с»; `Cancelled` → «остановлено» — всё как `Failed`/`NotDone`.
  - `BoundedRunner` получает `with_env(name, value)`: `PYTHONUTF8=1`, `PYTHONIOENCODING=utf-8`, как у `ProcessRunner`. Лимиты: проверка 30 с, перезаход 60 с, вход 320 с. Дерево процесса — в job с `KILL_ON_JOB_CLOSE`: окно закрылось — `notebooklm` и его браузер умирают (С10).
  - Команды `check_login`, `restore_login`, `log_in_notebook` — `spawn_blocking`, программа из настроек; для фейкового провайдера — `{ state: "not_needed" }` без запуска процесса. Ответы с тегом `state` в snake_case, как `Accounts`.
  - Окно: `Startup.tsx` — экран загрузки и автомат шагов `loading → checking → restoring → failed | logging_in → done`, итог `signed_in | offline | skipped | not_needed`. `Shell` рисует его вместо окна, пока итога нет; для `provider: "fake"` шаг входа пропускается без вызова команд. `useKnowledge` получает `ready` только при итоге не `skipped`: при «Продолжить без блокнота» нет ни `open_project`, ни автосинхронизации. Шапка в этом случае — состояние окна `login_expired` («Знания не обновляются — вход истёк»), клик открывает `Startup` на шаге неудачи. Профиль: `skipped` → «вход истёк» (warn). Проверка — только при запуске окна; смена провайдера в настройках её не повторяет.
  - `src/dev/browserBackend.ts` и `test-backend.ts`: `check_login` → `signed_in` по умолчанию.
- **Фикстуры** (`tests/fixtures/notebooklm/`, email → `owner@example.com`, пути → `C:\Users\dev`): `32-auth-check-test-ok` (живой, после вашего входа), `33-auth-check-test-expired` (живой ответ 2026-12-11), `34-auth-check-test-offline` (живой, `HTTPS_PROXY=http://127.0.0.1:9` — сеть отрезана только этому процессу), `35-auth-refresh-ok` (живой, после входа), `36-auth-refresh-google-signed-out` и `37-auth-refresh-no-browser` (stdout + stderr, живые 2026-12-11, заново снимаются при реализации).

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Снять фикстуры 32–37 живыми вызовами (после вашего входа) | `crates/livingdocs-core/tests/fixtures/notebooklm/32…37-*.json` | файлы без cookies и токенов: `rg -i "SID\|token\|csrf" fixtures/notebooklm/3[2-7]*` → только имена cookie |
| 2 | Тесты `check`: жив → `SignedIn("owner@example.com")` и аргументы `auth check --test --passive --json`; истёк → `Expired`; нет сети → `Offline`; `RunStop::NotFound` → `Failed` с «программа notebooklm не найдена»; `TimedOut` → `Failed` «не ответил за 30 с» | `crates/livingdocs-core/tests/notebook_login.rs` | `cargo test -p livingdocs-core --test notebook_login` → FAIL: не компилируется (модуля нет) — заглушка модуля с `todo!()` → FAIL: `not yet implemented` |
| 3 | Модуль `notebook_login`: `LoginRunner`, `NotebookLogin::check`, разбор ответа | `crates/livingdocs-core/src/notebook_login.rs`, `lib.rs` | тот же тест → PASS |
| 4 | Тесты `restore`: успех → `Restored`, аргументы `-vv auth refresh --allow-headless --verify --json`; 36 → `GoogleSignedOut`; 37 → `NoBrowser`; `NETWORK_ERROR` → `Offline`; `TimedOut` → `Failed` «не ответил за 60 с» (С2а) | `tests/notebook_login.rs` | → FAIL: `not yet implemented` |
| 5 | `NotebookLogin::restore` | `notebook_login.rs` | → PASS |
| 6 | Тесты `log_in`: `login --browser chrome` + проверка 32 → `Done`; `login` exit 1 + проверка 33 → `NotDone` с причиной; `TimedOut` → `NotDone` «не ответил за 320 с» | `tests/notebook_login.rs` | → FAIL: `not yet implemented` |
| 7 | `NotebookLogin::log_in` | `notebook_login.rs` | → PASS |
| 8 | Тест `BoundedRunner::with_env`: дочерний `cmd /c echo %PYTHONUTF8%` видит `1` | `crates/livingdocs-core/src/bounded_process.rs` (тестовый модуль рядом с существующими) | `cargo test -p livingdocs-core bounded_process` → FAIL: нет метода |
| 9 | `with_env` | `bounded_process.rs` | → PASS |
| 10 | Тесты команд: фейковый провайдер → `check_login`, `restore_login`, `log_in_notebook` = `{"state":"not_needed"}` (С5); `notebooklm_path` в несуществующий файл → `check_login` = `{"state":"failed","reason":"программа notebooklm не найдена …"}` (С7) | `src-tauri/src/commands.rs` (tests) | `cargo test -p livingdocs --lib login` → FAIL: нет метода |
| 11 | Команды и регистрация; типы и функции в `api.ts`; обработчики в `browserBackend.ts` и `test-backend.ts` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src/api.ts`, `src/dev/browserBackend.ts`, `src/test-backend.ts` | → PASS; `npx tsc --noEmit` → 0 ошибок |
| 12 | Тесты `Startup`: С1 (шаг «Проверяю вход…», итог `signed_in`), С2 (`expired` → «Сессия истекла — переподключаюсь…» → `restored`), С3 (`google_signed_out` → причина и две кнопки), С3а (кнопка → «Войдите в открывшемся окне Chrome…» → `done`), С3б (`not_done` → кнопки и причина), С4 (`offline` → «Нет связи — вход не проверен»), С6 (`no_browser` → команда установки), С7 (`failed` с «программа notebooklm не найдена» → только «Продолжить без блокнота») | `src/Startup.test.tsx` | `npx vitest run src/Startup.test.tsx` → FAIL: нет модуля `./Startup` |
| 13 | `Startup.tsx` и стили экрана | `src/Startup.tsx`, `src/App.css` | → PASS |
| 14 | Тесты `Shell`: `open_project` уходит после `check_login` (С1); при «Продолжить без блокнота» `open_project` нет, шапка «Знания не обновляются — вход истёк», профиль «вход истёк», клик по шапке → экран с кнопками (С3в, С8); вход оттуда → `open_project` и «аккаунты подключены» (С9); `fake` → нет `check_login` (С5) | `src/Shell.test.tsx` | `npx vitest run src/Shell.test.tsx` → FAIL: «Unable to find … Знания не обновляются — вход истёк» и т. п. |
| 15 | Встроить `Startup` в `Shell`, `ready` для `useKnowledge`, состояние `login_expired` в `KnowledgeStatus`, «вход истёк» в профиле | `src/Shell.tsx`, `src/KnowledgeStatus.tsx` | → PASS; весь `npx vitest run` зелёный |
| 16 | README (установка `chrome-headless-shell`), `CONTEXT.md` (термин «Вход в блокнот») | `README.md`, `CONTEXT.md` | ревью текста глазами |
| 17 | Приёмка в живом окне через CDP: С1 после входа; С3 — подмена `storage_state.json` на истёкшую копию из `~/.claude/backups/notebooklm-storage-20261211/`, затем возврат; С6 — временное переименование `ms-playwright\chromium_headless_shell-1248`, затем возврат; С3в/С8 — клик «Продолжить без блокнота»; С10 — закрыть окно во время «Войти в браузере», `Get-Process` без `notebooklm` | живое окно `tauri dev` из worktree, проект `D:\LivingDocs` | скриншоты каждого шага в `## Comments` |

**Итоговая проверка:** через очередь `cargo test --workspace -j 1` → 0 failures; `npm test` → 0 failures; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npx tsc --noEmit`; `node scripts/renumber.mjs --check` перед PR; приёмка шага 17 со скриншотами.

## Comments

**Приёмка в живом окне, 2026-12-11.** Окно собрано из кода ветки (`cargo build -p livingdocs --no-default-features`, Vite из worktree) и запущено с рабочей папкой `D:\LivingDocs`: `.livingdocs.json` с согласием лежит в репозитории, и окно, открытое на worktree, создало бы в Gemini лишний блокнот. Шаги сняты через CDP (`.startup`, шапка, профиль), скриншоты — в scratchpad сессии, в репозиторий не входят.

- **С1:** «Загружаю приложение…» → «Проверяю вход в Gemini Notebook…» (9,5 с, debug-сборка) → окно, «аккаунты подключены»; синхронизация стартовала после проверки и закончилась «Знания актуальны».
- **С2:** истёкший `storage_state.json` из бэкапа → «Сессия истекла — переподключаюсь…» (20 с) → окно. Перезаход через браузерный профиль сработал вживую впервые: файл входа переписан (новый хеш, 13:21). Риск из spec «С2 не воспроизведён» снят.
- **С6:** папка `chromium_headless_shell-1248` временно переименована → «Не удалось переподключиться», «Нет браузера для переподключения. Установите его: `playwright install chromium-headless-shell`», обе кнопки.
- **С3в, С8:** «Продолжить без блокнота» → шапка «Знания не обновляются — вход истёк», профиль «вход истёк» (оба цветом предупреждения); через 8 с синхронизации нет, процессов `notebooklm` нет. Клик по шапке → «Вход в Gemini Notebook истёк» с обеими кнопками.
- **С3а, С9:** «Войти в браузере» → «Войдите в открывшемся окне Chrome…» → вход прошёл сам за 27 с (браузерный профиль жив) → окно, синхронизация стартовала и закончилась «Знания актуальны».
- **С10:** во время «Войти в браузере» был 1 процесс `notebooklm`; окно закрыто обычным закрытием (exit 0) → 0 процессов `notebooklm`.
- **Не воспроизведены вживую:** С3 с причиной «сессия Google тоже истекла» (браузерный профиль сейчас жив; покрыт фикстурой 36 с живым ответом утра), С4 без сети в окне (покрыт фикстурой 34, снятой с отрезанной сетью), С7 (покрыт тестом команды с несуществующим путём).
- После приёмки возвращены папка браузера Playwright и живой вход (`auth check --test --passive` → `token_fetch: true`); `settings.json` окна не менялся.
- Найдено и исправлено по ходу: лишняя полоса прокрутки на экране (`box-sizing`), перенос команды установки посередине (`white-space: nowrap`).

**Ревью `/review d2667d2` (Standards + Spec, sonnet), 2026-12-11.** Жёстких нарушений стандартов и критичных расхождений со spec нет. Исправлено в этом же изменении по TDD:

- Окно не отличало «нет `notebooklm`» (С7) от прочих неудач проверки: после таймаута проверки пропадала «Войти в браузере», а в С7 профиль писал «вход истёк» вместо «нужен вход». Ядро отдаёт отдельный `LoginCheck::NotInstalled`; окно хранит причину работы без блокнота тегом (`expired` / `unchecked` / `not_installed`): «Войти в браузере» скрыта только для `not_installed`, профиль и шапка — «вход истёк» или «нужен вход», клик по шапке при `not_installed` открывает настройки блокнота.
- Перезаход считался успешным по одному коду выхода; теперь нужен `"verified": true` из ответа `--verify`.
- Попутно по замечаниям Standards: строки профиля сравниваются как теги, а не по русскому тексту; тройной `.catch` в `Startup` — один `settle`; клик шапки решается в одном месте; `onLogin` обязателен; таймер «Нет связи» очищается при размонтировании.
- Не правилось (вкус или уже покрыто): дословный заголовок С3, широкая подстрока `connection`, `Cancel` без взвода (С10 держится на job и проверен вживую), дубль `PYTHONUTF8` с `ProcessRunner`.
