# NNN: Слои правятся в настройках, новые файлы размечаются сами

Status: done — 93ff95d на ветке `feat/layers-marked-on-opening`
Spec: ../specs/agent-layers.md
Blocked by: NNN-layers-marked-on-opening.md
Touches: core/consent, core/composer, core/auto_sync, tauri/commands, ui/Shell, ui/KnowledgeStatus, ui/SettingsPopover
Type: AFK
Triage: ready-for-agent

**Откуда:** F-006, REQ-025, REQ-026, ACC-16. Сценарии spec С1а, С3, С6, С8; причины и «Повторить» из С4 и С5.

**Что сделать:** в настройках проекта появляется пункт «Слои»: видно слой каждого файла и кто его поставил, слой можно сменить, и Claude Code эту правку не перезаписывает. Новые файлы он размечает сам перед ближайшей синхронизацией окна; пока файл не размечен, в синхронизацию и сверку он не идёт.

**Критерии готовности:**

- [x] С1а: «Слои» показывают счётчики, поиск и список файлов со слоем и тем, кто его поставил; неразмеченные — сверху
- [x] С1а: смена слоя, включая «вне слоёв», сохраняется сразу, приводит к синхронизации и переживает следующую разметку (ACC-16)
- [x] Разметки от Claude Code нет → правка человека действует поверх правил по папкам, остальные файлы идут как раньше
- [x] С4, С5: в «Слоях» написано, почему разметки нет и что сделать; «Повторить» запускает её снова
- [x] С3: новый файл размечается перед синхронизацией окна; прежние файлы слой не меняют
- [x] С6: разметить не удалось → прежние файлы синхронизированы, новые ждут, видно «Не размечено файлов: N», слой им можно поставить вручную
- [x] Неудачная попытка не повторяется сама, пока не изменится набор неразмеченных файлов
- [x] С8: переименованный файл размечается как новый; прежняя запись Claude Code убрана, запись человека осталась
- [x] Синхронизация хука `Stop` не запускает Claude Code, новые файлы названы в её итоге
- [x] Живая приёмка в окне: смена слоя, новый файл, ошибка с «Повторить», светлая и тёмная темы — скриншоты
- [x] `docs/architecture.md` описывает разметку слоёв

## План

- **Base:** `feat/layers-marked-on-opening` @ `2ae9c01`, та же ветка: вливать оба тикета вместе. Baseline — полный гейт первого тикета на `ef07ce4`, после него менялся только его файл
- **Seams:** `layers::{files, unmarked, set_by_person, add_claude_code}` и `composer::compose` на временном проекте; `layer_marking::propose_new` с подставной `LayerModel`; команды `AppState` (`auto_sync_step`, `project_layers`, `set_file_layer`, `mark_layers_again`, `finish_background`); окно — `SettingsPopover`, `KnowledgeStatus`, `Shell`

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты: правка человека поверх папок, список слоёв с автором, неразмеченные сверху, запись правки, С9 для правки | `tests/layers.rs` | `cargo test -p livingdocs-core --test layers` → FAIL: правка без разметки не действует |
| 2 | Слои по папкам одним списком для сборки и окна, правка человека, неразмеченные | `layers.rs`, `composer.rs` | `--test layers`, `--test composer` без правок → PASS |
| 3 | Тесты и код разметки новых файлов: правила только к новым, образец в запросе, С8, правка человека переживает (ACC-16) | `tests/layer_marking.rs`, `layer_marking.rs`, `layers.rs` | `--test layer_marking` → FAIL → PASS |
| 4 | Тесты и код порядка: С3, С6, без повтора, «Повторить», правка → синхронизация, итог хука `Stop` | `src-tauri/src/commands.rs`, `src-tauri/src/auto_sync.rs`, `src-tauri/src/lib.rs` | `cargo test -p livingdocs --lib layers` → FAIL → PASS |
| 5 | Окно: пункт «Слои», «Не размечено файлов: N», «Повторить» | `api.ts`, `LayersSettings.tsx`, `SettingsPopover.tsx`, `KnowledgeStatus.tsx`, `Shell.tsx`, `App.css`, `dev/browserBackend.ts` | `npx vitest run src/SettingsPopover.test.tsx src/KnowledgeStatus.test.tsx src/Shell.test.tsx` → FAIL → PASS |
| 6 | Живое приложение с настоящим Claude Code: смена слоя, новый файл, ошибка с «Повторить», обе темы | итоги тикета | скриншоты |
| 7 | Разметка слоёв в архитектуре | `docs/architecture.md` | вычитка |

**Ticket-гейт** (меняется IPC → полный): `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npx tsc --noEmit`; `npm test` → 0 failures; окно — живой прогон со скриншотами.

**Уточнение к «не повторяется, пока не изменится набор»:** повтор — только когда появился файл, о котором ещё не спрашивали. Если набор уменьшился, потому что человек сам поставил слой, Claude Code не запускается: иначе ручная разметка нескольких файлов тратила бы лимит на каждый.

## План

- **Base:** `feat/layers-marked-on-opening` @ `2ae9c01`, та же ветка: вливать оба тикета вместе. Baseline — полный гейт первого тикета на `ef07ce4`, после него менялся только его файл
- **Seams:** `layers::{files, unmarked, set_by_person, add_claude_code}` и `composer::compose` на временном проекте; `layer_marking::propose_new` с подставной `LayerModel`; команды `AppState` (`auto_sync_step`, `project_layers`, `set_file_layer`, `mark_layers_again`, `finish_background`); окно — `SettingsPopover`, `KnowledgeStatus`, `Shell`

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты: правка человека поверх папок, список слоёв с автором, неразмеченные сверху, запись правки, С9 для правки | `tests/layers.rs` | `cargo test -p livingdocs-core --test layers` → FAIL: правка без разметки не действует |
| 2 | Слои по папкам одним списком для сборки и окна, правка человека, неразмеченные | `layers.rs`, `composer.rs` | `--test layers`, `--test composer` без правок → PASS |
| 3 | Тесты и код разметки новых файлов: правила только к новым, образец в запросе, С8, правка человека переживает (ACC-16) | `tests/layer_marking.rs`, `layer_marking.rs`, `layers.rs` | `--test layer_marking` → FAIL → PASS |
| 4 | Тесты и код порядка: С3, С6, без повтора, «Повторить», правка → синхронизация, итог хука `Stop` | `src-tauri/src/commands.rs`, `src-tauri/src/auto_sync.rs`, `src-tauri/src/lib.rs` | `cargo test -p livingdocs --lib layers` → FAIL → PASS |
| 5 | Окно: пункт «Слои», «Не размечено файлов: N», «Повторить» | `api.ts`, `LayersSettings.tsx`, `SettingsPopover.tsx`, `KnowledgeStatus.tsx`, `Shell.tsx`, `App.css`, `dev/browserBackend.ts` | `npx vitest run src/SettingsPopover.test.tsx src/KnowledgeStatus.test.tsx src/Shell.test.tsx` → FAIL → PASS |
| 6 | Живое приложение с настоящим Claude Code: смена слоя, новый файл, ошибка с «Повторить», обе темы | итоги тикета | скриншоты |
| 7 | Разметка слоёв в архитектуре | `docs/architecture.md` | вычитка |

**Ticket-гейт** (меняется IPC → полный): `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `npx tsc --noEmit`; `npm test` → 0 failures; окно — живой прогон со скриншотами.

**Уточнение к «не повторяется, пока не изменится набор»:** повтор — только когда появился файл, о котором ещё не спрашивали. Если набор уменьшился, потому что человек сам поставил слой, Claude Code не запускается: иначе ручная разметка нескольких файлов тратила бы лимит на каждый.

## Итоги

**Гейт:** `cargo test --workspace` — 896 passed, 0 failed; `npm test` — 469 passed; `tsc --noEmit`, `cargo fmt --check`, `cargo clippy -D warnings` чистые.

**Живая приёмка** (настоящее приложение с отдельной папкой данных, настоящий Claude Code, вместо `notebooklm` — заглушка; проект тот же, что в первом тикете):

- Claude Code недоступен → синхронизация по папкам, в «Слоях» причина и «Повторить»; Claude Code вернулся, «Повторить» → 14 файлов размечены за 12 с.
- `notes/dev-setup.md` поставлен «вне слоёв» вручную → ушёл из пакетов и остался таким после разметки нового файла (ACC-16).
- Новое письмо в `notes/` → через 30 с тишины размечено за 11 с и попало в «Документацию заказчика».
- Ещё один новый файл без Claude Code → «Не размечено файлов: 1», прежние синхронизированы; слой поставлен вручную → файл в пакете. Светлая и тёмная темы.

**Решения по ходу:**

- Смена слоя синхронизируется после обычных 30 с тишины, а не сразу: несколько правок подряд дают одну синхронизацию.
- Прежние PDF при разметке новых файлов в зеркало не кладутся: читать их долго, а их слой есть в запросе.
- Документ `.md`, который ждёт разметки (например, только что оформленный), можно открыть, хотя в пакеты он не идёт. В «Файлах проекта» его нет до разметки.
- Слой «Код» для PDF не предлагается.

**Ревью** (`/code-review medium`): пять находок исправлены, шестая — отдельный тикет `NNN-damaged-settings-replaced-knowingly.md`.
