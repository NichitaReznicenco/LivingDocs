# 076: Нечитаемый ответ продления входа — сбой, а не истёкший вход

Status: done — ветка fix/login-question-not-lost
Spec: ../specs/login-always-ready.md
Blocked by: —
Touches: core/notebook_login
Type: AFK
Triage: ready-for-agent

**Откуда:** ревью кода тикета 073 (2026-12-11), подтверждено чтением кода `main` @ `3ecf8c8`. Spec считает «истёк» продление с обёрткой `AUTH_*` или с непрошедшим `--verify`; случай, когда ответ CLI вообще не читается, в spec и тестах не рассмотрен.

**Что сделать:** шаг продления входа понимает ответ `auth refresh --verify --json`, который завершился кодом 0, но не читается как JSON или не содержит ключа `verified`, как «не удалось», а не «истёк» — решение spec Р4-Б, принято разработчиком 2026-12-11.

**Критерии готовности:**

- [x] Решение записано в spec `login-always-ready.md` (Р4) с причиной
- [x] Шаг продления следует решению Р4-Б — тесты `NotebookLogin` на фикстурах: не-JSON, строка перед JSON, JSON без `verified`
- [x] Живые ответы (`verified: true`, `verified: false`, обёртка `AUTH_*`) понимаются как сейчас — существующие тесты зелёные без правки ожиданий

## Бриф для агента

> *Создано ИИ при триаже.*

**Категория:** баг
**Кратко:** любой ответ `auth refresh` с кодом 0 без явного `"verified": true` сейчас считается истёкшим входом, в том числе нечитаемый.

**Сейчас:**
`NotebookLogin::keep_alive` разбирает stdout как JSON. При коде выхода 0 результат — `KeepAlive::Kept`, только если в ответе `"verified": true`, а во всех остальных случаях — `KeepAlive::Expired`. Остальные случаи — это:
- явный `"verified": false`;
- stdout, который не разбирается как JSON (например, предупреждение CLI перед JSON);
- JSON без ключа `verified` (например, другая версия CLI).

`Expired` в шаге keepalive сразу запускает перезаход через профиль браузера (`auth refresh --allow-headless`). Если и он не удался, вход переходит в «ждёт человека», и все операции с блокнотом сразу отказывают с «нужен вход», пока человек не войдёт.

**Должно быть (spec Р4-Б, решено разработчиком 2026-12-11):**
- Код 0 и нечитаемый ответ (не JSON, текст перед JSON, JSON без ключа `verified`) — `KeepAlive::Failed` с причиной, в которой виден ответ CLI. Тик молча ждёт следующего, как при прочих сбоях (С1б).
- «Истёк» (`KeepAlive::Expired`) — только явный `"verified": false` при коде 0 или ошибка входа `AUTH_*` в обёртке при ненулевом коде.
- Причина: ложное «истёк» запускает браузерный перезаход, а его неудача блокирует все операции до входа; настоящее истечение и так поймает первая операция и сама перезайдёт (С3). Отвергнуто: оставить нечитаемый ответ «истёкшим» (Р4-А).

**Ключевые интерфейсы:**
- `NotebookLogin::keep_alive() -> KeepAlive` (`Kept | Expired | Offline { reason } | NotInstalled { reason } | Failed { reason }`).
- Шаг keepalive в `AppState` перезаходит только на `KeepAlive::Expired`; остальные исходы ждут следующего тика.

**Критерии приёмки:**
- [x] Код 0, stdout не JSON → `KeepAlive::Failed` с причиной, в которой виден ответ CLI.
- [x] Код 0, строка-предупреждение перед JSON с `"verified": true` → `KeepAlive::Failed`: JSON из смешанного вывода не выделяется.
- [x] Код 0, JSON без ключа `verified` → `KeepAlive::Failed`.
- [x] Код 0, `"verified": false` → `KeepAlive::Expired`, как сейчас.
- [x] Код не 0 с обёрткой `AUTH_*` → `KeepAlive::Expired`, как сейчас.

**Вне рамок:**
- Разбор ответа восстановления `restore` (`--allow-headless`): у него та же проверка `verified`, но другой исход; если решение Б распространится и на него, это оговаривается в spec отдельно.
- Частота продления и решение keepalive по времени.

## План

- **Base:** `fix/login-question-not-lost` @ `ef1423a` (078 поверх `origin/main` `5de6921`), worktree `D:\LivingDocs-078`; ветку вливает сессия тикета 077 в общий PR 076–078.
- **Seams:** `NotebookLogin::keep_alive()` через `LoginRunner` со сценарием ответов (`ScriptedLogin` в `crates/livingdocs-core/tests/notebook_login.rs`).

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты: код 0 и stdout не JSON; строка-предупреждение перед JSON с `"verified": true`; JSON без `verified` → `KeepAlive::Failed` с причиной «notebooklm вернул неожиданный ответ (код выхода 0): <последняя строка stdout>» | `crates/livingdocs-core/tests/notebook_login.rs` | `bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test notebook_login -j 1` → FAIL: `left: Expired`, `right: Failed { … }` в трёх тестах |
| 2 | `keep_alive` при коде 0: `verified: true` → `Kept`, `verified: false` → `Expired`, иначе `Failed { reason: unreadable(&output) }` | `crates/livingdocs-core/src/notebook_login.rs` | то же → PASS, включая прежние `verified: false` и `AUTH_*` без правки ожиданий |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy -p livingdocs-core --all-targets -- -D warnings`; `cargo test -p livingdocs-core --test notebook_login` и `--test keepalive` через очередь → 0 failures. Полный `cargo test --workspace` — на общей ветке после слияния с 077.
