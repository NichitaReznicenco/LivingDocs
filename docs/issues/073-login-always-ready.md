# 073: Приложение всегда готово к работе, пока открыто

Status: done — ветка feat/login-always-ready
Spec: ../specs/login-always-ready.md
Blocked by: —
Touches: core/notebook_login, core/keepalive, core/recovering, core/sync, tauri/commands, tauri/auto_sync, ui/Startup, ui/Shell, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** запрос разработчика 2026-12-11, заявки заказчика нет. Сценарии spec С1–С9.

**Что сделать:** открытое приложение само продлевает вход в Gemini Notebook раз в 15 минут и сразу после сна ПК; операция, упавшая на истёкшем входе, сама переподключается и повторяется один раз; если перезаход невозможен — экран входа поверх окна без потери работы, после входа упавший вопрос уходит сам. Stop-хук не меняется.

**Критерии готовности:**

- [x] Продление входа раз в 15 минут без браузера; «истёк» → тихий перезаход; нет связи — тихо до следующего тика (С1, С1а, С1б, С7)
- [x] После сна ПК продление в пределах минуты после пробуждения (С2)
- [x] Операция с истёкшим входом переподключается и повторяется один раз; две одновременные — один перезаход; повтор снова упал — дальше С4 (С3, С3а, С3б)
- [x] Пока вход ждёт человека, операции сразу получают «нужен вход», без новых перезаходов (С6)
- [x] Экран входа поверх окна; текст вопроса цел; после входа вопрос уходит сам один раз, keepalive и автосинхронизация снова работают (С4, С8)
- [x] «Продолжить без блокнота» — как в 065, keepalive стоит (С4а)
- [x] Фейковый провайдер или нет согласия — keepalive не запускается; смена провайдера на лету останавливает или запускает его (С5, С9)
- [x] Синхронизация Stop-хука при ошибке входа перезаход не вызывает (Р3-Б)

## План

- **Base:** `main` @ `07b614c` (слияние PR #92), ветка `feat/login-always-ready`, worktree `D:\LivingDocs-ready`. Baseline — гейты PR #92 на том же дереве (`git diff 5d19445 07b614c` пуст): `cargo test --workspace` 719/0, `npm test` 299/300 (1 известный нестабильный тест `Shell`).
- **Seams:** шов 1 — `NotebookLogin` + `ScriptedLogin` с фикстурами; шов 2 — чистое решение keepalive; шов 3 — обёртка над провайдером со `Scripted`; шов 4 — `AppState` с `.bat` вместо `notebooklm`; шов 5 — Vitest с `mockWindow`; приёмка — живое окно через CDP.
- **Устройство:**
  - `notebook_login`: шаг `keep_alive() -> KeepAlive` (`Kept | Expired | Offline { reason } | NotInstalled { reason } | Failed { reason }`), `auth refresh --verify --json`, лимит `KEEPALIVE_LIMIT` 30 с. «Истёк» — обёртка `AUTH_*` или exit 0 без `verified: true`.
  - Новый модуль ядра `keepalive`: `KEEPALIVE_INTERVAL` 15 мин, `KEEPALIVE_POLL` 60 с; `decide(last: Option<SystemTime>, now: SystemTime, active: bool) -> KeepAliveStep` (`Wait(Duration) | Renew`). Часы назад (`now < last`) — как 0 прошло.
  - Новый модуль ядра `recovering`: `LoginGate` (`Mutex` с поколением и состоянием `Live | AwaitingPerson`), трейт `Restorer { fn restore(&self) -> bool }`, `Recovering<'a>` поверх `&dyn NotebookProvider` — реализует `NotebookProvider` и `MediaGenerator`; каждая операция: запомнить поколение → вызвать → `AuthRequired` → под замком: поколение сменилось — повтор; `AwaitingPerson` — ошибка сразу; иначе `restore()`: успех — поколение +1 и повтор, неудача — `AwaitingPerson` и ошибка. Повтор один. `account()` не оборачивается.
  - `sync`/команды: `SyncError::Provider(AuthRequired)` и `NotGenerated(AuthRequired)` → новый `ErrorKind::LoginRequired` (`login_required`).
  - `AppState`: поле `login: LoginGate`; `with_provider` получает режим `Recovery::Window | Recovery::Hook`; окно (вопрос, синхронизация окна и автосинхронизация, сверка, документ, сводка, медиа) — `Window`, `sync_in_background` — `Hook` (без обёртки). Перезаход — `NotebookLogin::restore` с лимитом 60 с. `check_login` → `SignedIn`, `restore_login` → `Restored`, `log_in_notebook` → `Done` ставят `Live`; `log_in_notebook` → `Done` ещё и `auto.resync()` (С8).
  - Поток `run_keepalive` (как `run_auto_sync`): активен, если провайдер `NotebookLm`, есть открытый проект с согласием и `login` — `Live`; `Renew` → `keep_alive` под замком `LoginGate`; `Expired` → `restore`; неудача → `AwaitingPerson`; `Offline`/`Failed`/`NotInstalled` — тихо, `last` обновляется. Запускается в `lib.rs` рядом с `run_auto_sync`.
  - `KnowledgeStatus` (Rust и `api.ts`): поле `login_needed: bool` = `AwaitingPerson`.
  - Окно: `Startup` с `reopened` рисуется **поверх** `Shell` (`startup-overlay`, `position: fixed`), `Shell` не размонтируется. Открывается при `login_needed` из статуса или при ошибке `login_required` от любой команды (колбэк `onLoginRequired` из `ChatPanel`). `ChatPanel`: при `login_required` вопрос возвращается в поле (как при `refused`) и запоминается; `Shell` передаёт счётчик `loginRestored`, по его росту `ChatPanel` отправляет запомненный вопрос один раз.
  - `CONTEXT.md`: у «Вход в блокнот» — состояние «ждёт человека» и действие «продление входа».
- **Фикстуры:** `38-auth-refresh-verify-ok` (живой ответ на живом входе), `39-auth-refresh-verify-expired` (живой ответ на истёкшей копии `storage_state.json` из `~/.claude/backups/notebooklm-storage-20261211/` через `--storage` во временной папке). Email → `owner@example.com`, пути → `C:\Users\dev`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Снять фикстуры 38, 39 | `crates/livingdocs-core/tests/fixtures/notebooklm/38…39-*.json` | файлы без email и cookies: `rg -i "nichita\|rezni" fixtures/notebooklm/3[89]*` → пусто |
| 2 | Тесты `keep_alive`: 38 → `Kept`, аргументы `auth refresh --verify --json`; 39 → `Expired`; exit 0 без `verified` → `Expired`; `17-network-error` → `Offline`; `RunStop::NotFound` → `NotInstalled`; `TimedOut` → `Failed` «не ответил за 30 с» | `crates/livingdocs-core/tests/notebook_login.rs` | `cargo test -p livingdocs-core --test notebook_login` → FAIL: `not yet implemented` (заглушка метода) |
| 3 | `NotebookLogin::keep_alive` | `crates/livingdocs-core/src/notebook_login.rs` | → PASS |
| 4 | Тесты `keepalive::decide`: без тика → `Renew`; 5 мин → `Wait(60 с)`; 14 мин 30 с → `Wait(30 с)`; 15 мин → `Renew`; часы +3 ч (сон) → `Renew`; часы назад → `Wait(60 с)`; неактивен → `Wait(60 с)` | `crates/livingdocs-core/tests/keepalive.rs` | `cargo test -p livingdocs-core --test keepalive` → FAIL: `not yet implemented` |
| 5 | Модуль `keepalive` | `crates/livingdocs-core/src/keepalive.rs`, `lib.rs` | → PASS |
| 6 | Тесты `Recovering` (`Scripted` с отказом `AuthRequired` N раз, счётный `Restorer`): ответ после одного перезахода (С3); два отказа → ошибка, перезаход один (С3б); два потока одновременно → один перезаход, оба отвечены (С3а); `AwaitingPerson` → ошибка сразу, перезаходов 0 (С6); `Network` → без перезахода; неудачный перезаход → `AwaitingPerson`; медиа повторяется так же | `crates/livingdocs-core/tests/recovering.rs`, `tests/common/scripted_notebook.rs` | `cargo test -p livingdocs-core --test recovering` → FAIL: `not yet implemented` |
| 7 | Модуль `recovering` | `crates/livingdocs-core/src/recovering.rs`, `lib.rs` | → PASS |
| 8 | Тесты `AppState` с `.bat`-notebooklm (`AUTH_ERROR` на всё, `refresh` → `{"status":"ok","verified":true}`, вызовы — в журнал рядом): синхронизация окна → один `auth refresh --allow-headless`, два `create`, ошибка `login_required` (С3б); `sync_in_background` → ни одного `refresh`, один `create`, `login_required` (Р3-Б); после этого `knowledge_status.login_needed` — `false` (перезаход удался); фейковый провайдер → шаг keepalive не запускает процессов (С5) | `src-tauri/src/commands.rs` (tests) | `cargo test -p livingdocs --lib recovery` → FAIL: нет `login_required` / нет `Recovery` |
| 9 | `ErrorKind::LoginRequired`, `LoginGate` в `AppState`, `Recovery` в `with_provider`, `login_needed` в статусе, шаги входа ставят `Live` | `src-tauri/src/commands.rs`, `src-tauri/src/auto_sync.rs` | → PASS |
| 10 | Тест шага keepalive в `AppState` (`.bat`: `refresh` без `--allow-headless` → `AUTH_ERROR`, с ним → ok): истёк → перезаход → `Live`; `.bat` с `AUTH_ERROR` и на перезаход → `login_needed: true`, следующий шаг ничего не запускает (С1а, С6) | `src-tauri/src/commands.rs` (tests) | → FAIL: нет `keepalive_step` |
| 11 | `keepalive_step` и поток `run_keepalive`, запуск в `lib.rs` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | → PASS |
| 12 | Тесты окна: `login_needed: true` в статусе → «Вход в Gemini Notebook истёк» поверх окна, поле вопроса в DOM (С4); вопрос с ошибкой `login_required` → экран, текст вопроса в поле; «Войти в браузере» → `done` → `ask_in_discussion` второй раз с тем же вопросом (С4, С8); «Продолжить без блокнота» → шапка «Знания не обновляются — вход истёк» (С4а) | `src/Shell.test.tsx`, `src/ChatPanel.test.tsx` | `npx vitest run src/Shell.test.tsx src/ChatPanel.test.tsx` → FAIL: «Unable to find … Вход в Gemini Notebook истёк» |
| 13 | `startup-overlay`, `onLoginRequired`, `loginRestored`, `login_needed` в `api.ts`, `test-backend.ts`, `browserBackend.ts` | `src/Shell.tsx`, `src/ChatPanel.tsx`, `src/Startup.tsx`, `src/api.ts`, `src/test-backend.ts`, `src/dev/browserBackend.ts`, `src/App.css` | → PASS; весь `npx vitest run` — как baseline |
| 14 | `CONTEXT.md` | `CONTEXT.md` | ревью текста глазами |
| 15 | Приёмка через CDP (exe из ветки, cwd `D:\LivingDocs`, как в 065): С3 — истёкшая копия `storage_state.json` при открытом окне, вопрос → ответ; С4 — то же + переименованная папка `chromium_headless_shell-1248` → экран поверх окна, текст цел, «Войти в браузере» → ответ на тот же вопрос; затем всё вернуть | живое окно | шаги и скриншоты в `## Comments` |

**Итоговая проверка:** через очередь `cargo test --workspace -j 1` → 0 failures; `npm test` → как baseline; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npx tsc --noEmit`; `npm run renumber` перед PR; приёмка шага 15. С1 и С2 вживую не проверяются — закрыты тестами шагов 4 и 10, это будет названо в `## Comments`.

## Comments

**Приёмка в живом окне, 2026-12-11.** Окно — exe из кода ветки (`--no-default-features`, Vite из worktree), рабочая папка `D:\LivingDocs`. Вместо настоящего `notebooklm` — пакетный файл в scratchpad (`settings.json` → `notebooklm_path`, возвращён после): проверки входа и продление — «жив», вопрос и синхронизация — `AUTH_ERROR`, перезаход — «восстановлен» только при флаге `restore_ok`, `login` ставит отметку, после которой вопрос получает ответ. Журнал вызовов CLI — рядом с ним.

- **С1 (первый тик):** сразу после открытия — `auth refresh --verify --json`, без браузера.
- **С3б:** стартовая синхронизация: `source list` → `AUTH_ERROR` → ровно один `-vv auth refresh --allow-headless` → повтор `source list` → отказ → «Знания не обновились»; больше попыток нет.
- **С3:** вопрос «Что такое пакет?» → `ask` → `AUTH_ERROR` → перезаход → тот же `ask` с теми же источниками → в чате ответ, ошибки нет.
- **С4:** без `restore_ok`: `ask` → перезаход не удался → поверх окна «Вход в Gemini Notebook истёк» с обеими кнопками; окно не размонтировано, в поле вопроса цел текст «Как устроен keepalive?».
- **С6:** пока вход «ждёт человека», ждавший вопрос получил «нужен вход» без вызова CLI и без перезахода.
- **С8:** «Войти в браузере» → `login --browser chrome` → проверка → экран закрылся, вопрос ушёл сам после пересинхронизации и получил ответ.
- **Не вживую:** С1 (15 минут), С2 (сон ПК), С3а (две операции разом) — закрыты тестами `keepalive` и `recovering`; С4а — тест `Shell`.
- **Почему не на старых cookies:** живой вход дважды умер примерно через час после того, как в профиль подставлялась старая копия `storage_state.json` (13:56) и после `auth refresh` на истёкшей копии (15:01), во второй раз — вместе с Google-сессией браузерного профиля. Гипотеза (не проверена): Google завершает сессию при повторном использовании уже ротированных cookies. Подмена cookies для приёмки больше не используется.
- **Найдено вживую:** (1) каждая неудачная попытка вопроса из-за входа оставляла в чате красную реплику со старым текстом «…Выполните `notebooklm login --browser chrome`…», хотя поверх окна уже кнопка «Войти в браузере» — **исправлено**: вопрос, упавший с `login_required`, не оставляет хода в чате (он в поле и уйдёт после входа); тест `Shell` «leaves no error in the chat» (RED → GREEN), повтор вживую: в чате один вопрос и один ответ, «Блокнот недоступен» не найдено; у сводки, документа и сверки реплика остаётся — сами они не повторяются; (2) повторный вопрос после входа ждёт пересинхронизацию, которую запускает вход, — как и любой вопрос во время синхронизации; оставлено как есть.
- После приёмки: окно и Vite остановлены, `settings.json` возвращён, 4 реплики приёмки удалены из чата «Какой порядок действий в окне…» (копия до чистки — `~/.claude/backups/login-ready-acceptance-20261211/`).

**Ревью `/review 07b614c` (Standards + Spec, opus), 2026-12-11.** Исправлено в этом же изменении по TDD:

- Тик keepalive шёл мимо замка перезахода, а сам замок держался всё время перезахода (до 60 с), и на нём же читались поколение и «ждёт человека» — опрос статуса окном и операции ждали перезахода. `LoginGate` разделён: очередь работы с входом (mutex — перезаход и продление по одному) и атомарное состояние (чтение без ожидания). Тесты: чтение во время перезахода отвечает сразу; продление ждёт конца перезахода; продление, нашедшее вход истёкшим, перезаходит один раз.
- С3б доводил до экрана входа только вопрос: повтор, упавший после удачного перезахода, оставлял вход «жив». Теперь такой повтор ставит «ждёт человека» — `login_needed` поднимает экран для любой операции, автосинхронизация больше не тратит время на перезаходы.
- С9: память о последнем тике сбрасывается, пока keepalive неактивен, — после возврата на Gemini Notebook первый тик сразу. Тест на переключение туда и обратно.
- С5: тест — фейковый провайдер keepalive ничего не запускает.
- Не правилось (в открытые вопросы журнала): перезаход без связи ставит «ждёт человека» (редкий случай); гонка `handledStatus` по идентичности объекта статуса (гипотеза); дубли сборки `NotebookLogin` и проверки `verified`, разные слова restore / repair / Recovering / Recovery — кандидат в отдельный ♻️; `login_needed?:` в `api.ts` необязателен намеренно — десятки литералов статуса в тестах окна.
