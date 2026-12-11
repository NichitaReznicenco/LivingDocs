# 077: Экран входа не всплывает на фейковом провайдере

Status: done — ветка fix/login-gate-follows-provider
Spec: ../specs/login-always-ready.md
Blocked by: —
Touches: core/recovering, tauri/commands, tauri/auto_sync, ui/Shell
Type: AFK
Triage: ready-for-agent

**Откуда:** ревью кода тикета 073 (2026-12-11), находка подтверждена чтением кода `main` @ `3ecf8c8`. Нарушает сценарий spec С9: «смена провайдера на фейковый → keepalive останавливается», а экран входа при этом продолжает появляться.

**Что сделать:** признак «нужен вход» относится только к Gemini Notebook. Смена провайдера или пути к `notebooklm` даёт входу начать заново, а окно показывает экран входа один раз на каждое появление этого признака, а не на каждый опрос статуса.

**Критерии готовности:**

- [x] Вход ждёт человека, провайдер фейковый → статус знаний говорит «вход не нужен» — тест `AppState`
- [x] Вход ждёт человека → смена провайдера или пути к `notebooklm` снимает ожидание; смена темы или другой настройки — нет — тест `AppState`
- [x] Признак «нужен вход» держится в нескольких опросах подряд, экран входа закрыт без входа → экран не открывается снова, пока признак не сбросится и не появится заново — тест `Shell`
- [x] Существующие тесты входа (073, 065) зелёные без правки ожиданий

## Бриф для агента

> *Создано ИИ при триаже.*

**Категория:** баг
**Кратко:** после неудачного перезахода в Gemini Notebook окно на фейковом провайдере снова и снова показывает экран входа.

**Сейчас:**
Перезаход не удался, и состояние входа приложения (`LoginGate`) перешло в «ждёт человека» (`awaits_person() == true`). Из этого состояния его выводит только вход, проверка или восстановление, которые прошли успешно (`set_live`). Затем человек переключает провайдер на фейковый:

- `AppState::set_settings` не трогает `LoginGate`, ни при смене провайдера, ни при смене `notebooklm_path`.
- `AppState::knowledge_status` заполняет `KnowledgeStatus::login_needed` из `awaits_person()` при любом провайдере, так что статус говорит «нужен вход» и на фейковом.
- Вход на фейковом провайдере ничего не запускает (`with_login` → `Login::NotNeeded`), поэтому `set_live` не вызывается, и признак не сбрасывается никогда.
- Окно (`Shell`) открывает экран входа, когда `login_needed` истинно и объект статуса не тот, что уже обработан. Опрос статуса раз в секунду приносит новый объект, поэтому экран открывается снова сразу после закрытия. Пользоваться окном на фейковом провайдере невозможно.

**Должно быть:**
- `KnowledgeStatus::login_needed` истинно, только если выбран провайдер Gemini Notebook и вход ждёт человека.
- Смена провайдера или пути к программе `notebooklm` в `set_settings` возвращает `LoginGate` в «живой» (`set_live`): прежний отказ относился к другому провайдеру или другой программе. Если вход и правда сломан, следующая операция снова упадёт и запросит вход, как в С3–С4.
- Окно открывает экран входа по переходу признака «нужен вход» из «нет» в «да», а не на каждый новый объект статуса. Закрытие экрана без входа («Продолжить без блокнота», «вход не нужен») не приводит к его повторному показу, пока признак не сбросится и не появится снова.

**Ключевые интерфейсы:**
- `KnowledgeStatus { login_needed: bool }` — значение зависит от выбранного провайдера.
- `LoginGate::set_live()` / `awaits_person()` — сброс при смене провайдера или пути.
- `AppState::set_settings(settings)` — сравнивает прежние и новые `provider` и `notebooklm_path`, как уже сравнивает `mode` и путь для пересинхронизации.
- В окне — эффект в `Shell`, который ставит `loginAgain` по `knowledge.login_needed`: сейчас он отличает статусы по идентичности объекта (`handledStatus`).

**Критерии приёмки:**
- [x] `AppState`: `LoginGate` в «ждёт человека», настройки с фейковым провайдером → `knowledge_status(root).login_needed == false`.
- [x] `AppState`: «ждёт человека», затем `set_settings` с другим провайдером → `awaits_person() == false`; то же при другом `notebooklm_path`.
- [x] `AppState`: «ждёт человека», затем `set_settings` с другой темой при том же провайдере и пути → `awaits_person() == true`.
- [x] `Shell` (Vitest, `mockWindow`): статус с `login_needed: true` приходит в нескольких опросах; экран входа закрыт исходом «вход не нужен» → экран больше не открывается; статус с `login_needed: false`, затем снова `true` → экран открывается один раз.
- [x] Сценарии С4, С4а, С8 из тестов 073 зелёные без правки ожиданий.

**Вне рамок:**
- Логика перезахода и keepalive (`LoginGate::repair`, `renew`, `keepalive_step`).
- Как считать нечитаемый ответ `auth refresh` — отдельный тикет `076-keepalive-unreadable-reply.md`.
- Отложенный до входа вопрос в чате — отдельный тикет `078-login-question-not-lost.md`.

## План

- **Base:** `fix/login-gate-follows-provider` от `main` @ `5de6921`, worktree `D:\LivingDocs-077`
- **Seams:** `AppState::knowledge_status` и `AppState::set_settings` (тесты в `src-tauri/src/commands.rs`, ожидание человека ставится через `state.login.await_person()`); окно `Shell` через `mockWindow` (Vitest)

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест: вход ждёт человека, режим тестовый (фейковый провайдер) → `knowledge_status(root).login_needed == false` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib login_gate_` → FAIL: `assertion failed: !state.knowledge_status(&root).login_needed` |
| 2 | `knowledge_status` берёт `login_needed` из `awaits_person()` только для `ProviderChoice::NotebookLm` | `src-tauri/src/commands.rs` | тот же тест → PASS |
| 3 | Тесты: «ждёт человека» + `set_settings` с другим режимом → `awaits_person() == false`; с другим `notebooklm_path` → `false`; с другой темой при том же режиме и пути → `true` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib login_gate_` → FAIL у режима и пути (`awaits_person()` остаётся `true`), тема — PASS сразу (охранный тест) |
| 4 | `set_settings`: смена провайдера или `notebooklm_path` → `self.login.set_live()` | `src-tauri/src/commands.rs` | тот же фильтр → PASS |
| 5 | Тест `Shell`: `login_needed: true` в нескольких опросах, экран входа закрыт исходом «вход не нужен» (`log_in_notebook` → `not_needed`) → после двух новых опросов экрана нет; затем `false`, снова `true` → экран открывается | `src/Shell.test.tsx` | `npx vitest run src/Shell.test.tsx -t "once per"` → FAIL: экран «Вход в Gemini Notebook истёк» снова в документе |
| 6 | Эффект в `Shell` открывает экран по переходу `login_needed` из «нет» в «да» (ref с прошлым значением вместо `handledStatus`); `loginDone` больше не помнит статус | `src/Shell.tsx` | тот же тест → PASS; весь `src/Shell.test.tsx` → PASS |

**Итоговая проверка:** ticket → integration (меняется `commands.rs`): `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` через очередь → 0 failures; `npx tsc --noEmit`; `npm test` (при флейках под нагрузкой — `--maxWorkers=2`) → 0 failures; существующие тесты 073 и 065 без правки ожиданий.
