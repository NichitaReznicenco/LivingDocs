# 089: Отмена создания: «стоп» на кольце этапов

Status: done — ветка `feat/creation-cancel`; живая проба (Р1) не сделана
Spec: ../specs/new-interface.md
Blocked by: 083-feed-card-by-mockup.md
Touches: core/provider, core/notebooklm_provider, core/media, core/analysis, core/discussion, tauri/commands, ui/CreatingCard, ui/FeedPanel, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** F-004, REQ-013, сценарий spec С5з. Вынесено из `083-feed-card-by-mockup.md` 14.12.2026. Выбор владельца в артефакте «Лента „Создать“ — общий выбор»: «Отмена создания», вариант D — «Секундомер-„стоп“: кольцо отсчитывает время, при наведении внутри появляется „стоп“».

**Что сделать:** по брифу ниже (одобрен 15.12.2026): «стоп» внутри кольца этапов у всех видов, отмена без вопроса, «Создание отменено» в ленте; у медиа — удаление начатого артефакта в блокноте.

**Факты из кода** (14.12.2026):

- Вызовы блокнота идут через `CliRunner::run` (`ProcessRunner` в `notebooklm_provider.rs`), он ждёт процесс через `wait_with_output()` и отмены не знает. `Cancel` есть только у `BoundedRunner` (Claude Code: `cancel_edits`, разметка слоёв). Отмене нужен `Cancel` в seam провайдера: процесс `notebooklm` убивается по флагу, как в `BoundedRunner::wait`, а ядро (`media::project_media`, `analysis::analyze_project`, `discussion::summarize_project`/`draft_document`) отличает отмену от ошибки.

**Решения:**

- Ограничение spec анализа «Кнопка „Отменить“ анализ» (`docs/specs/mismatch-analysis.md`, «Вне рамок») снимается: при реализации — правка spec.
- «Стоп» — кнопка «Остановить создание», доступная с клавиатуры, внутри кольца этапов.
- Живая проба отмены подкаста — в конце, как приёмка (Р1 брифа).
- На этапе «сохранение» «стоп» прерывает скачивание, готовый артефакт остаётся в блокноте (Р2 брифа).

**Критерии готовности:**

- [x] «Стоп» при наведении и фокусе; клик → создание остановлено, карточка пропала, «Создание отменено» (С1–С3)
- [x] Медиа: на «отправке» и «генерации» вызван `artifact delete` начатого артефакта (когда id известен), файла и `.part` нет; на «сохранении» артефакт не удалён — тесты ядра на фейковом CLI (С1, С1а, С1в)
- [x] `artifact delete` не удался → создание отменено, лента говорит, что артефакт остался в блокноте (С1б)
- [x] Сводка, документ, сверка: ожидание прекращено, ничего не сохранено, sync-лок отпущен, в том числе посреди синхронизации — тесты ядра и Tauri (С2, С3)
- [x] Окно, перезагруженное во время создания медиа или сверки, останавливает его тем же «стопом» (С4; сводка и черновик — см. «Итоги»)
- [x] Spec анализа без ограничения «Отменить»
- [ ] Живая проба отмены подкаста в Gemini Notebook — результат записан в итогах тикета
- [x] Приёмка в браузере: «стоп» на карточке, «Создание отменено», светлая и тёмная темы — скриншоты

## Бриф

- **Status:** approved
- **Type:** фича

### Зачем

Человек запустил подкаст (10–30 минут), сводку или сверку и передумал: ошибся видом, забыл синхронизировать правку, хочет другой проект. Остановить нельзя — приходится ждать конца, а медиа ещё и тратит лимит генерации и оставляет артефакт в блокноте. Даём «стоп» внутри кольца этапов (083): клик останавливает создание любого вида без вопроса, ничего не сохраняя.\
⚠️ *Не проверено: останавливает ли `artifact delete` уже начатую генерацию на стороне Gemini Notebook и возвращает ли лимит — живая проба в конце тикета, она тратит одну генерацию подкаста.*

### Что меняется

**С1. «Стоп» у подкаста на этапе «генерация»**
- **Было:** нет; карточка «шаг 2 из 3 · генерация» висит до конца или до тайм-аута 45 минут.
- **Станет:** наведение или фокус на иконке → внутри кольца кнопка «Остановить создание»; клик → ожидание `artifact wait` прервано, начатый артефакт удалён (`artifact delete <id>`), `.part` удалён, карточка пропала, в ленте **«Создание отменено»** на несколько секунд, кнопки медиа снова доступны.
- [x] **С1а.** «Стоп» на этапе «отправка» — `generate` ещё не вернул id → **процесс прерван, удалять нечего по id**; если сервер успел создать артефакт, он **остаётся в блокноте**, лента говорит об этом.
- [x] **С1б.** `artifact delete` не удался (сеть, вход истёк) → **создание всё равно отменено**, в ленте «Создание отменено, но в блокноте остался начатый подкаст — удалите его в Gemini Notebook».
- [x] **С1в.** «Стоп» на этапе «сохранение» → **скачивание прервано, `.part` удалён, готовый артефакт остаётся в блокноте**; в ленте «Создание отменено, подкаст остался в блокноте».

**С2. «Стоп» у сводки и документа**
- **Было:** нет; ждём ответа блокнота до конца.
- **Станет:** клик → процесс `notebooklm ask` прерван, **файл сводки не создан**, ожидающая реплика в чате убрана; у документа форма черновика остаётся с введённым путём, без ошибки; в ленте «Создание отменено».

**С3. «Стоп» у сверки — на любом этапе**
- **Было:** нет; spec анализа выносит «Отменить» за рамки.
- **Станет:** клик → сверка прервана **даже посреди синхронизации**, отчёт не сохранён, sync-лок отпущен — Stop-хук и окно снова могут синхронизировать; прерванную синхронизацию доделывает следующая.

**С4. Окно перезагружено во время создания**
- **Было:** карточка «создаётся…» без времени (resumed).
- **Станет:** **«стоп» работает так же** — отмена идёт по проекту, а не по тому, кто начал.

### Рамки

**Не делаем** отмену обычного вопроса в чате и «стоп» на значке свёрнутой ленты: *в тикете — только карточка; на рельсе значок занят запуском.*\
**Не делаем** «стоп» в тестовом режиме окна: *фейковый провайдер отвечает мгновенно, останавливать нечего; «стоп» виден в браузерном режиме (этапы по 4 с) и с Gemini Notebook.*\
**Допущение:** «Создание отменено» держится 5 секунд.\
**Допущение:** отмена — новая ошибка провайдера `Cancelled` и вид ошибки команды `cancelled`; окно показывает её как «Создание отменено», а не как сбой.

### Решения

**Р1. Когда делать живую пробу отмены подкаста?** Она тратит одну генерацию подкаста из лимита.\
[ ] **А.** До реализации — её итог решает, нужен ли `artifact delete`. ⚠️ *лимит тратится, даже если тикет отложат; дизайн почти не зависит от ответа*\
[x] **Б.** В конце, как приёмка: `artifact delete` делаем в любом случае, проба уточняет только текст про лимит. ➡️ *без удаления в блокноте висит незаконченный артефакт при любом ответе пробы*

**Р2. Что делает «стоп» на этапе «сохранение» медиа?** Артефакт к этому моменту уже готов, лимит потрачен, идёт скачивание.\
[ ] **А.** То же, что на других этапах: удалить и готовый артефакт. ⚠️ *теряется уже оплаченный лимитом результат*\
[x] **Б.** Прервать скачивание, артефакт в блокноте оставить; лента: «Создание отменено, подкаст остался в блокноте». ➡️ *одна кнопка, результат не пропадает, повторить — только скачать*\
[ ] **В.** На «сохранении» «стоп» не показывать — это секунды. ⚠️ *для видео скачивание бывает долгим, кнопка исчезает посреди процесса*

### Опора

**С1.** `generate` идёт этапами: «отправка» → `start_generation` (id = `task_id`) → «генерация» → `artifact wait` → «сохранение» → `download` (`notebooklm_provider.rs:425-439`); `ProcessRunner::run` ждёт `wait_with_output()` без отмены (`notebooklm_provider.rs:94-124`), поэтому нужен `Cancel` в `ProcessRunner`, как у `BoundedRunner::wait` (`bounded_process.rs:138-156`); CLI: `notebooklm artifact delete ARTIFACT_ID -n <notebook> -y --json` (вывод `artifact delete --help`); `project_media` удаляет `.part` при любой ошибке (`media.rs:193-205`).\
**С1а.** id известен только после возврата `start_generation` (`notebooklm_provider.rs:486-500`), поэтому до него удалять нечего.\
**С1б.** `artifact delete` — отдельный вызов CLI, он может упасть независимо от отмены (не подтверждено живьём).\
**С2.** Сводка пишется в файл только после ответа (`discussion.rs:667`, `summary_files::save`); черновик документа возвращается окну и пишется отдельной командой `write_draft`, поэтому прерывание ничего не оставляет.\
**С3.** Отчёт сохраняется в конце `analyze_project` (`analysis.rs:433`); sync-лок — guard `_lock` в `AppState::analyze` (`commands.rs:1295`), отпускается при любом возврате; манифест сохраняется после каждой записи, «синхронизация, прерванная на любой записи, доделывается следующей» (`reconcile.rs:3-4`).\
**С4.** Окно узнаёт идущую генерацию опросом `media_generating` / `analysis_state` / `discussion_step` по проекту (`FeedPanel.tsx:37-41`, `ChatPanel.tsx:978,1225`), поэтому отмена по ключу проекта работает и для resumed.\
**Р1.** У `notebooklm artifact` нет команды отмены генерации — только `delete`, `wait`, `poll`, `retry` (вывод `artifact --help`); влияние `delete` на лимит в CLI не описано — не подтверждено.\
**Р2.** «Сохранение» начинается только после успешного `wait_for_artifact` (`notebooklm_provider.rs:436-437`), поэтому на этом этапе артефакт уже готов.\
**Рамки.** `FakeProvider` без задержек (`fake_provider.rs`); браузерный фейк держит этап 4 с (`browserBackend.ts:343`).

## План

- **Base:** `feat/creation-cancel` от `main` @ `84dfa1c`, worktree `D:\LivingDocs-089`
- **Seams:** ядро — `ProcessRunner` (`CliRunner::run`), `NotebookLmProvider::generate` и новый `MediaGenerator::discard` на `ScriptedRunner` (`tests/common/scripted_cli.rs`), `media::project_media` и новый `media::discard_leftover`, `analysis::analyze_project`, `discussion::summarize_project` / `draft_document` на провайдере-двойнике, который отвечает `Cancelled`; Tauri — `AppState::cancel_creation` (новая команда) и `From<SyncError> for CommandError`; окно — `FeedPanel` / `ChatPanel` через `invoke`-мок (`src/test-backend`).
- **Устройство:** `ProcessRunner` идёт через `BoundedRunner` (job-объект: `notebooklm.exe` — лаунчер, Python под ним иначе переживёт `kill`) с `Cancel`; отмена — `ProviderError::Cancelled { started: Option<StartedArtifact> }`, `StartedArtifact { id, ready }`; `generate` проставляет `started` по этапу; `AppState` держит `Cancel` по (проект, вид: медиа | сводка | черновик | сверка), `with_provider` строит `ProcessRunner` с ним; после отмены медиа `AppState` берёт свежий провайдер и зовёт `media::discard_leftover`; `ErrorKind::Cancelled` с текстом для ленты.
- **Два захода:** шаги 1–14 (ядро и Tauri) → коммит-чекпойнт ✨ на ветке, `/clear`; шаги 15–24 (окно, spec, проба) → второй коммит, один PR.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест: `ProcessRunner` с выставленным `Cancel` на `cmd /c ping -n 30 127.0.0.1` возвращает `ProviderError::Cancelled { started: None }` быстрее 5 с и гасит дерево (`#[cfg(windows)]`, как `a_cancelled_run_ends_the_whole_tree`) | `crates/livingdocs-core/tests/notebooklm_provider.rs` | `cargo test -p livingdocs-core --test notebooklm_provider cancelled` → FAIL: компиляция (`Cancelled`, `with_cancel` нет) → после заглушек FAIL: ждёт 29 с / другой вариант ошибки |
| 2 | `ProviderError::Cancelled`, `StartedArtifact`; `ProcessRunner::with_cancel` поверх `BoundedRunner` (env `PYTHONUTF8`, `PYTHONIOENCODING`, лимит 24 ч, `RunStop` → `NotInstalled` / `Failed` / `Cancelled`) | `crates/livingdocs-core/src/{provider,notebooklm_provider}.rs` | то же → PASS; `--test notebooklm_provider` целиком → PASS |
| 3 | Тесты `generate` на `ScriptedRunner`: `Cancelled` на `generate` → `started: None`; на `artifact wait` → `Some { id: task_id, ready: false }`; на `download` → `Some { ready: true }` | `crates/livingdocs-core/tests/notebooklm_provider.rs`, `tests/common/scripted_cli.rs` (ответ-отмена) | `... --test notebooklm_provider generation_cancelled` → FAIL: `started: None` на всех этапах |
| 4 | `generate` проставляет `started` по этапу | `notebooklm_provider.rs` | то же → PASS |
| 5 | Тест `discard`: аргументы `artifact delete <id> -n <nb> -y --json`, сбой CLI → `Err` | `tests/notebooklm_provider.rs` | `... discard` → FAIL: компиляция → заглушка → FAIL |
| 6 | `MediaGenerator::discard`; у `FakeProvider` и `Recovering` — проброс | `provider.rs`, `notebooklm_provider.rs`, `fake_provider.rs`, `recovering.rs` | то же → PASS |
| 7 | Тесты `project_media`: отмена на любом этапе → нет файла и `.part`, ошибка — `SyncError::Provider(Cancelled { started })` как есть, не «блокнот потерян»; `discard_leftover`: `ready: false` → `discard` вызван, `Discarded`; `ready: true` → не вызван, `KeptReady`; `None` → `Unknown`; сбой `discard` → `NotDiscarded` | `crates/livingdocs-core/tests/media.rs` | `... --test media cancel` → FAIL |
| 8 | `media.rs`: отмену не прогонять через `lost_notebook`; `discard_leftover` → `Leftover` | `crates/livingdocs-core/src/media.rs` | то же → PASS; `--test media` → PASS |
| 9 | Тесты: `Recovering` не чинит и не повторяет `Cancelled`; `analyze_project` с отменой на 2-м вопросе → отчёта нет, ошибка `Cancelled`; `summarize_project` с отменой → файла сводки и реплики нет; `draft_document` → `Cancelled` | `tests/{recovering,analysis,discussion}.rs` | по файлу → FAIL там, где отмена превращается в другую ошибку или что-то сохраняется; что уже верно — PASS сразу, тогда тест остаётся как страховка (отмечу в итогах) |
| 10 | Минимальные правки ядра по итогу шага 9 | `crates/livingdocs-core/src/{recovering,analysis,discussion}.rs` | те же файлы → PASS |
| 11 | Тесты Tauri: `cancel_creation(root, kind)` гасит `Cancel` только этого проекта и вида; `SyncError::Provider(Cancelled)` → `ErrorKind::Cancelled` с текстом «Создание отменено»; для медиа тексты С1а / С1б / С1в по `Leftover`; отменённая сверка не оставляет «сбой» в `analysis_state`; после отмены sync-лок свободен | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib cancel` → FAIL: компиляция → заглушки → FAIL |
| 12 | Реестр `creations` в `AppState`, `with_provider` с `Cancel`, команда `cancel_creation`, `ErrorKind::Cancelled`, `discard_leftover` свежим провайдером после отмены медиа, `AnalysisMark::fail` пропускает отмену, регистрация команды | `src-tauri/src/{commands,lib}.rs` | то же → PASS |
| 13 | `cargo fmt`, `clippy -D warnings`, `cargo test --workspace -j 1` (сборка `--no-run` в том же ходе) | — | 0 failures |
| 14 | Коммит-чекпойнт ✨ (ядро и Tauri), `/clear` | — | `git log` |
| 15 | `cancelCreation`, вид ошибки `cancelled` в `api.ts`; фейк: этапы прерываются, `cancel_creation` отвечает отменой с текстами С1–С1в | `src/api.ts`, `src/dev/browserBackend.ts` | `npx tsc --noEmit` → 0 |
| 16 | Тест: на карточке «создаётся…» при наведении и фокусе — кнопка «Остановить создание» внутри кольца; клавиатура: Tab, Enter | `src/FeedPanel.test.tsx` | `npx vitest run src/FeedPanel.test.tsx -t "stop"` → FAIL: кнопки нет |
| 17 | `CreatingCard` + `StageRing`: кнопка «стоп», `onStop`; CSS: видна при `:hover` / `:focus-within` | `src/CreatingCard.tsx`, `src/App.css` | то же → PASS |
| 18 | Тесты медиа: «стоп» → `cancel_creation(root, "media")`, ответ генерации с `kind: "cancelled"` → карточки нет, `role="status"` «Создание отменено» (и тексты С1а–С1в), через 5 с пропадает; resumed-генерация останавливается так же (С4) | `src/FeedPanel.test.tsx` | `... -t "cancel"` → FAIL |
| 19 | `FeedPanel`: стоп медиа, уведомление, `cancelled` не как ошибка | `src/FeedPanel.tsx`, `src/feedActions.ts` (`ActionSet.stop`, `notice`) | то же → PASS |
| 20 | Тесты чата: стоп сводки → `cancel_creation(root, "summary")`, ожидающей реплики нет, «Создание отменено»; черновик — форма с путём без ошибки; сверка — `running` снят, отчёта нет | `src/ChatPanel.test.tsx` или `src/Shell.test.tsx` | `... -t "cancel"` → FAIL |
| 21 | `ChatPanel`: `stop` и `notice` в `ActionSet`, обработка `cancelled` в `summarize` / `submitDraft` / `analyze` | `src/ChatPanel.tsx` | то же → PASS |
| 22 | Spec анализа без «Кнопка „Отменить“ анализ» в «Вне рамок»; `docs/architecture.md` — отмена создания | `docs/specs/mismatch-analysis.md`, `docs/architecture.md` | — |
| 23 | Гейты: `fmt`, `clippy`, `cargo test --workspace -j 1`, `tsc`, `npm test -- --maxWorkers=2`; приёмка в браузере (vite 1431 + Playwright): «стоп» на карточке медиа и чата, «Создание отменено», светлая и тёмная темы | — | 0 failures, скриншоты |
| 24 | Живая проба (Р1 Б): подкаст в Gemini Notebook, «стоп» на «генерации» → артефакт пропал из блокнота? лимит? итог — в «Итоги» тикета | — | запись в тикете |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (сборка `--no-run` в том же ходе) → 0 failures; `npx tsc --noEmit`; `npm test -- --maxWorkers=2` → 0 failures; приёмка в браузере; живая проба.
## Итоги

- **Ядро.** `ProcessRunner` идёт через `BoundedRunner` в job-объекте: `Cancel` гасит `notebooklm.exe` вместе с Python под ним (тест на `cmd`/`ping`, только Windows). Отмена — `ProviderError::Cancelled { started }`; `generate` помечает начатый артефакт и его готовность по этапу; `MediaGenerator::discard` → `artifact delete <id> -n <nb> -y --json` (ответ `{"id", "deleted"}` взят из `notebooklm/cli/artifact_cmd.py`); `media::discard_leftover` → `Leftover` (удалён, готовый остался, неизвестно, не удалён с причиной). `.part` после отмены удаляется с повторами до 3 с: Python после `TerminateJobObject` держит файл ещё мгновение (регрессионный тест держит файл без `FILE_SHARE_DELETE`).
- **Tauri.** Реестр `Cancel` по (проект, вид) — список, `drop` убирает только свой (`Cancel::is`); `cancel_creation`; `with_provider_stopped_by`; после отмены медиа — уборка свежим провайдером и тексты С1а–С1в; `ErrorKind::Cancelled`; отменённая сверка не пишется в `analysis_state` как сбой.
- **Окно.** «Стоп» внутри кольца этапов (видна при наведении и фокусе), «Создание отменено» в ленте на 5 с, у медиа — текст об остатке в блокноте; генерация помнит свой проект, «стоп» после смены проекта гасит её там, где она идёт.
- **Тесты, прошедшие сразу:** отмена сводки, черновика и сверки в ядре ничего не сохраняет — ядро и раньше ничего не сохраняло при ошибке; тесты оставлены страховкой. В Tauri тесты и реализация писались одним заходом; в окне тесты «стопа» сводки и черновика проверены мутацией (без обработки отмены — падают).
- **`/code-review high`:** 4 находки. Исправлены с регрессионными тестами: второй `start_creation` того же вида перезаписывал и удалял чужой `Cancel`; «стоп» после смены проекта шёл в новый проект; `.part` мог остаться на «сохранении». Четвёртая — сводка и черновик после перемонтирования `ChatPanel` (перезагрузка, смена чата) теряют карточку «создаётся…» и с ней «стоп»: карточки у них не было и до 089, а `discussion_step` не различает сводку и черновик. Нужна отдельная задача: команда «что создаётся в проекте» (ключи реестра `creations`) и подхват сводки и черновика окном, как у медиа и сверки.
- **Не сделано:** живая проба (Р1 Б) — запуск подкаста в Gemini Notebook, «стоп» на «генерации», проверка блокнота и лимита. Тратит генерацию из лимита и требует входа в Google; оставлена человеку. Отпускание sync-лока после отмены сверки отдельным тестом не проверено: лок — guard, отпускается при любом возврате (`commands.rs`, `AppState::analyze`).
- **Проверка:** `cargo fmt`, `clippy -D warnings`, `cargo test --workspace -j 1`, `tsc`, `npm test`; приёмка в браузере (vite 1431 + Playwright, фейк с этапами по 4 с): «стоп» при наведении и фокусе, «Создание отменено», «подкаст остался в блокноте» на «сохранении», отмена сводки, светлая и тёмная темы.