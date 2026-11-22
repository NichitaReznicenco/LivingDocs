# 038: Чужой блокнот — подсказка про аккаунт, а не сырой «permission denied»

Status: done
Spec: —
Blocked by: —
Touches: core/provider, core/sync, core/chat, core/media, core/analysis, tauri/commands
Type: AFK
Triage: ready-for-agent

**Откуда:** ручная проверка тикета `012-notebook-account.md` 2026-11-22 (раздел «Ручная проверка 2026-11-22» в его Comments). Подтверждено в живую на notebooklm-py 0.8.6 и чтением кода при триаже.

## Бриф для агента

**Категория:** bug

**Кратко:** когда блокнот из манифеста недоступен потому, что вход выполнен под другим Google-аккаунтом, синхронизация, вопрос блокноту и медиа показывают обещанную в 012 подсказку с обоими аккаунтами, а не сырой текст CLI.

### Сейчас

012 сверяет аккаунты, только когда провайдер сообщает «блокнот не найден» (`ProviderError::NotebookNotFound`). В живую сервер отвечает на чужой блокнот иначе — «нет доступа»: `NOTEBOOKLM_ERROR` с фразой `The server rejected this request (permission denied)` (в stderr CLI — `rpc_code=7`). Разбор ответов CLI в `NotebookLmProvider` считает «не найден» только `NOT_FOUND` и фразу `rejected this request (not found)`, всё прочее становится `ProviderError::Failed(сообщение)`. Поэтому `SyncError::OtherAccount` и `SyncError::AccountUnknown` в живую не возникают: под чужим аккаунтом окно и CLI показывают «Блокнот недоступен: Error: The server rejected this request (permission denied). If you have multiple Google accounts signed in…», код выхода `sync` — 1.

Fail-closed при этом работает: манифест не меняется, второй блокнот не создаётся. Тесты 012 этого не поймали — в них чужой аккаунт моделировался ответом «не найден».

Настоящий ответ CLI на `notebooklm source list -n <чужой блокнот> --json` (код выхода 1) — фикстура:

```json
{
  "error": true,
  "code": "NOTEBOOKLM_ERROR",
  "message": "Error: The server rejected this request (permission denied). If you have multiple Google accounts signed in, this is commonly an account-routing mismatch — the request defaults to account index 0 when no authuser is set. See issues #114 and #294 for context."
}
```

### Должно быть

«Нет доступа» к блокноту — повод сверить аккаунты, но **не** признак пропажи: блокнот существует, и сброс манифеста создал бы второй блокнот. Поэтому на «нет доступа» синхронизация никогда не сбрасывает манифест и не создаёт блокнот; меняется только ошибка:

| Аккаунт в манифесте | Текущий аккаунт провайдера | Ошибка |
|---|---|---|
| A | B (другой, сравнение как в 012: без регистра и пробелов по краям) | `OtherAccount` с обоими аккаунтами — тот же текст, что в 012 |
| A | не определён | `AccountUnknown` — как в 012 |
| A | A | новая понятная ошибка: нет доступа к блокноту проекта под этим аккаунтом (например, доступ отозван или блокнот чужой); подсказать проверить доступ к блокноту в Gemini Notebook |
| нет | любой | та же новая ошибка «нет доступа» |
| — (провайдер аккаунт не поддерживает) | — | та же новая ошибка «нет доступа» |

- Вопрос блокноту, инфографика и прочие медиа, анализ несоответствий при «нет доступа» дают ту же ошибку по той же таблице — вместо «сначала синхронизируйте» и вместо сырого текста CLI.
- Аккаунт спрашивается только при «нет доступа» или «не найден», как в 012; на обычном пути лишних вызовов `auth check` нет.
- Поведение при «не найден» не меняется (012 и ADR-0002): тот же аккаунт или аккаунт не записан — новый блокнот.
- Ошибки авторизации (`AUTH_*`), сети и лимита классифицируются как сейчас.
- В окне новая ошибка — `ErrorKind::Provider`, типы IPC не меняются. Email, если он есть в тексте, показывается в окне, но не попадает в вывод `sync` хука и в логи — как `OtherAccount` в 012 (`SyncError::without_personal_data`).
- Строка новой ошибки — в таблице сообщений `docs/user-guide.md`.

### Ключевые интерфейсы

- `ProviderError` — новый вариант «нет доступа к блокноту» с `NotebookId` (по образцу `NotebookNotFound`), его выдаёт `NotebookLmProvider` на `permission denied` для вызовов, где «не найден» уже значит `NotebookNotFound` (список источников, добавление источника, вопрос, генерация медиа).
- `SyncError` — новый вариант для строк таблицы с ошибкой «нет доступа»; `without_personal_data()` учитывает его.
- Сверка аккаунта при пропавшем блокноте в синхронизации (`lost_notebook_account`) и в чате, медиа и анализе (`lost_notebook`) — расширяется на «нет доступа», но ветка «нет доступа» никогда не ведёт к сбросу манифеста.
- `CommandError::from(SyncError)` в Tauri — маппинг нового варианта в `ErrorKind::Provider`.

### Критерии приёмки

- [x] Ответ CLI из фикстуры выше `NotebookLmProvider` переводит в новый вариант «нет доступа»; ответы «не найден», `AUTH_*`, сеть и лимит — как раньше.
- [x] Синхронизация под чужим аккаунтом при «нет доступа» → `OtherAccount` с обоими аккаунтами; манифест байт в байт прежний, записей в провайдер нет.
- [x] Аккаунт не определён при записанном → `AccountUnknown`; ничего не меняется.
- [x] Тот же аккаунт, манифест без аккаунта или провайдер без аккаунта → новая ошибка «нет доступа»; манифест прежний, новый блокнот не создан.
- [x] Вопрос блокноту и медиа при «нет доступа» под чужим аккаунтом → `OtherAccount`; под тем же — новая ошибка, а не `NotSynced`.
- [x] Новая ошибка приходит в окно как `ErrorKind::Provider`; в выводе фоновой синхронизации нет email.
- [x] Строка ошибки в `docs/user-guide.md`.
- [x] Ручная проверка, как в 012: под вторым аккаунтом «Синхронизировать» → ошибка с обоими аккаунтами, второго блокнота нет (способ переключать аккаунт — в Comments 012).

### Вне рамок

- Выбор `authuser` или профиля CLI в приложении, маршрутизация между несколькими аккаунтами в одном браузере.
- Общий доступ к блокноту (`notebooklm share add`) и явное «начать заново под этим аккаунтом» — вне рамок 012, так и остаются.
- «Нет доступа» к отдельному источнику (`SourceNotFound` и удаление источников) — без изменений.

## План
- **Base:** `fix/foreign-notebook-account-hint` @ `ba8852d` (ответвлена от `docs/notebook-account-live-check`; код совпадает с `main` @ `7b3d6cf`), worktree `D:\LivingDocs-038`
- **Seams:** `NotebookLmProvider` поверх `ScriptedRunner` (ответ CLI → `ProviderError`); `sync_project`, `ask_project`, `project_media` поверх `FakeProvider`, обёрнутого в новую тестовую обёртку `Denying` (отказывает в доступе к блокноту на `list_sources`, `add_source`, `ask`, `generate`; создание блокнота и удаление источников отдаёт внутреннему `FakeProvider`, чтобы лишние записи были видны в `writes()`) и в `SignedIn`; `CommandError::from(SyncError)` в Tauri

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Каркас без поведения: `ProviderError::NotebookAccessDenied(NotebookId)` («нет доступа к блокноту {0}»), `SyncError::NotebookAccessDenied` (текст ниже), маппинг в `ErrorKind::Provider` в `CommandError::from` (match исчерпывающий, без него не компилируется); фикстура `30-list-permission-denied.json` — ответ CLI из тикета; обёртка `Denying` | `core/src/provider.rs`, `core/src/sync.rs`, `src-tauri/src/commands.rs`, `core/tests/fixtures/notebooklm/30-list-permission-denied.json`, `core/tests/common/denying.rs`, `core/tests/common/mod.rs` | `cargo check --workspace --tests` → OK |
| 1 | Провайдер: `permission denied` в `source list`, `source add`, `ask`, `generate` → `NotebookAccessDenied`; `source delete` с тем же ответом → `Failed`, как раньше (вне рамок) | `core/tests/notebooklm_provider.rs` | `cargo test -p livingdocs-core --test notebooklm_provider denied` → FAIL: `left: Failed("Error: The server rejected this request (permission denied)…")`, `right: NotebookAccessDenied(…)` (тест про `delete` проходит сразу — он фиксирует неизменность) |
| 2 | `classify`: фраза `rejected this request (permission denied)` при `NOTEBOOKLM_ERROR` и ожидаемом `NotebookNotFound` → `NotebookAccessDenied` с тем же id | `core/src/notebooklm_provider.rs` | та же команда → PASS; весь `--test notebooklm_provider` → PASS |
| 3 | Синхронизация при отказе в доступе: аккаунт A в манифесте, вход B → `OtherAccount`; аккаунт не определён → `AccountUnknown`; тот же аккаунт (без учёта регистра), манифест без аккаунта, провайдер без аккаунтов → `SyncError::NotebookAccessDenied`; во всех случаях манифест байт в байт прежний, `writes()` пуст; аккаунт спрошен один раз | `core/tests/reconcile.rs` | `cargo test -p livingdocs-core --test reconcile denied` → FAIL: `Provider(NotebookAccessDenied(…))` вместо ожидаемого варианта |
| 4 | `denied_notebook(recorded, current) -> SyncError` рядом с `lost_notebook_account` в `sync.rs` (переиспользует его сверку; `Ok` значит «нет доступа», а не сброс) и ветка `Err(NotebookAccessDenied)` в `Reconciler::open_or_reset`, всегда с возвратом ошибки до сброса манифеста | `core/src/sync.rs`, `core/src/reconcile.rs` | та же команда → PASS; `--test reconcile` и `--test sync` → PASS |
| 5 | Вопрос и медиа при отказе в доступе: вход B → `OtherAccount`; тот же аккаунт → `SyncError::NotebookAccessDenied`, не `NotSynced` | `core/tests/chat.rs`, `core/tests/media.rs` | `cargo test -p livingdocs-core --test chat denied` и `--test media denied` → FAIL: `Provider(NotebookAccessDenied(…))` |
| 6 | Ветка `NotebookAccessDenied` в `lost_notebook` → `denied_notebook(…)`; анализ несоответствий идёт через синхронизацию (шаг 4) и через `lost_notebook` (шаг 6), поэтому отдельного кода не требует | `core/src/sync.rs` | те же команды → PASS |
| 7 | Tauri: новая ошибка → `ErrorKind::Provider`, `redacted` пуст (в тексте нет email). Тест проходит сразу: маппинг задан на шаге 0 исчерпывающим match; тест держит его от регрессии | `src-tauri/src/commands.rs` (tests) | `cargo test -p livingdocs --lib access_denied` → PASS |
| 8 | Документация: строка ошибки в таблице `docs/user-guide.md` и абзац про аккаунт; в ADR-0002 — фраза «нет доступа — не пропажа: манифест не сбрасывается, блокнот не создаётся»; статус тикета | `docs/user-guide.md`, `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md`, этот тикет | — |

Текст `SyncError::NotebookAccessDenied`: «Нет доступа к блокноту проекта под текущим аккаунтом Gemini Notebook: доступ мог быть отозван, или блокнот принадлежит другому аккаунту. Проверьте доступ к блокноту на notebooklm.google.com». Email в тексте нет, поэтому `without_personal_data()` для него — `None`.

**Итоговая проверка:** ticket-гейт — `cargo test -p livingdocs-core --test {notebooklm_provider,reconcile,sync,chat,media,analysis}`, `cargo test -p livingdocs --lib`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`; затронут `commands.rs` → integration: `cargo test --workspace -j 1` (через очередь) → 0 failures и `npm test`; ручная проверка, как в 012: под аккаунтом B «Синхронизировать» → ошибка с обоими аккаунтами, второго блокнота нет.

## Comments

**Триаж 2026-11-22.** Решение мейнтейнера: под тем же аккаунтом при «нет доступа» — понятная ошибка вместо сырого текста CLI (а не «как сейчас»); категория bug, `ready-for-agent`.

**Ревью 2026-11-22** (`/code-review medium`, незакоммиченное дерево). Принято и исправлено в этом же изменении: отказ на записи посреди синхронизации (блокнот, расшаренный только на просмотр: список источников отдаётся, `source add` отклоняется) тоже проходит сверку аккаунтов — `Reconciler::refused`, тесты `notebook_shared_for_viewing_with_another_account_names_both_on_the_first_write` и `write_refused_under_the_same_account_says_access_is_denied`. Отклонено: нейтральный текст `AccountUnknown` (таблица тикета требует «как в 012»), отдельный тест анализа (анализ останавливается в синхронизации, а её путь покрыт), кэш аккаунта в ветке отказа (ветка сразу возвращает ошибку, `account_checks() == 1` под тестом).

**Ручная проверка 2026-11-22.** Debug-сборка этой ветки, `livingdocs.exe sync D:\LivingDocs` под аккаунтом B (профиль B из бэкапа 012, вход обновлён `notebooklm login --browser chrome`): вывод «Блокнот проекта создан под другим Google-аккаунтом, чем текущий вход в Gemini Notebook. Подробности — в окне LivingDocs» (это редактированный текст `OtherAccount` для консоли и хука), код выхода 1; хеш манифеста `D:\LivingDocs` до и после совпадает, блокнотов «LivingDocs» у B — 0 до и после. Текст с обоими аккаунтами в окне закрыт тестом `CommandError::from`, кнопкой «Синхронизировать» в окне не проверялся. Профиль A возвращён.
