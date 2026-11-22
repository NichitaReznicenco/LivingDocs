# 012: Блокнот привязан к Google-аккаунту

Status: done
Spec: —
Blocked by: —
Touches: core/manifest, core/sync, core/provider, core/chat
Type: AFK
Triage: ready-for-agent

**Что сделать:** манифест запоминает Google-аккаунт, под которым синхронизация создала блокнот. Если синхронизация не находит блокнот из манифеста, а вход в Gemini Notebook выполнен под другим аккаунтом, синхронизация останавливается с понятной ошибкой, где названы оба аккаунта и подсказано войти под нужным. Манифест при этом не сбрасывается, второй блокнот не создаётся. Под тем же аккаунтом поведение прежнее: пропавший блокнот создаётся заново (ADR-0002). Манифест, записанный до этого тикета, аккаунта не знает: первая успешная синхронизация его дописывает. Фейковый провайдер аккаунта не имеет. Вопрос блокноту при чужом аккаунте даёт ту же подсказку вместо «сначала синхронизируйте».

Термин «Манифест» в `CONTEXT.md` дополняется аккаунтом.

**На демо:** войти в CLI под другим Google-аккаунтом → «Синхронизировать» → ошибка с обоими аккаунтами; в аккаунте не появился второй блокнот «LivingDocs».

## Критерии приёмки

- [x] Синхронизация записывает в манифест аккаунт, под которым работает провайдер.
- [x] Блокнот не найден и аккаунт другой — ошибка с обоими аккаунтами, манифест и блокноты не меняются. *В живую подсказка не появляется: под другим аккаунтом сервер отвечает «нет доступа», а не «не найден» — см. «Ручная проверка 2026-11-22» в Comments.*
- [x] Блокнот не найден и аккаунт тот же — новый блокнот, как раньше.
- [x] Манифест без аккаунта синхронизируется как раньше и получает аккаунт.
- [x] Вопрос блокноту и инфографика при чужом аккаунте показывают ту же подсказку.
- [x] `CONTEXT.md` и ADR-0002 отражают аккаунт в манифесте.

## Вне рамок

- Доступ коллеги к блокноту владельца (`notebooklm share add`): коллега проверяет проект у себя, первая синхронизация создаёт блокнот в его аккаунте. Если понадобится общий блокнот — отдельный тикет через триаж.
- Выбор профиля CLI в приложении (`notebooklm -p <профиль>`): приложение остаётся на профиле `default`.
- Явное действие «начать заново под этим аккаунтом» (кнопка, флаг CLI).

## Comments

**Допрос мейнтейнера 2026-11-22** (`/grill-me`). Поведение — как в «Что сделать» выше; уточнения:

1. **Откуда аккаунт.** `notebooklm auth check --json` → `account.email` (проверено на CLI 0.8.6: команда локальная, без сети; `profile list --json` отдаёт тот же аккаунт). Синхронизация спрашивает его один раз за проход: и чтобы записать в манифест, и чтобы сверить при пропаже блокнота.
2. **Сравнение** — без учёта регистра и пробелов по краям.
3. **Аккаунт не определён** (`account` равно `null`, команда упала, вывод не разобран), блокнот не найден, а в манифесте аккаунт есть → ошибка «не удалось определить аккаунт — проверьте вход в Gemini Notebook»; манифест и блокноты не меняются (fail-closed: неизвестный аккаунт не считается тем же). Манифест без аккаунта в этом случае ведёт себя как раньше.
4. **Фейковый провайдер** аккаунта не поддерживает — «не поддерживается», а не «не определён»: сверка пропускается, ошибки нет.
5. **Вопрос блокноту и инфографика** спрашивают аккаунт только при «блокнот не найден» — чтобы выбрать подсказку: чужой аккаунт (п. 1) или «сначала синхронизируйте».
6. **Email** хранится в манифесте в папке данных приложения и показывается в ошибке и окне; в репозиторий, журналы и логи синхронизации не пишется.
7. **Ограничение** записать в ADR-0002 и руководство пользователя: сознательно перейти на другой аккаунт для того же проекта на той же машине можно, только вернув прежний вход или удалив манифест проекта.

**Ручная проверка 2026-11-22** (после слияния PR #33, `livingdocs.exe` из `main` @ `7b3d6cf`, notebooklm-py 0.8.6). Аккаунт A — владелец блокнота проекта, B — второй Google-аккаунт; адреса в репозиторий не пишутся (п. 6).

| Проверка | Итог |
|---|---|
| Манифест без аккаунта под A: `livingdocs sync D:/LivingDocs` | ✅ пакетов 12, ошибок 0; в манифест записан аккаунт A |
| Под B: манифест после синхронизации | ✅ SHA-256 файла манифеста до и после совпадает |
| Под B: второй блокнот «LivingDocs» | ✅ не создан, `notebooklm list` до и после одинаков |
| Под B: ошибка с обоими аккаунтами | ❌ вместо неё «Блокнот недоступен: Error: The server rejected this request (permission denied)…», код выхода 1 |
| Возврат на A | ✅ синхронизация проходит, аккаунт в манифесте прежний |

**Причина.** Чужой блокнот сервер отклоняет как «нет доступа» (`rpc_code=7`, gRPC `PERMISSION_DENIED`), а не «не найден». `NotebookLmProvider` переводит в `NotebookNotFound` только фразу `SERVER_NOT_FOUND` (`rejected this request (not found)`), поэтому сверка аккаунта в `Reconciler::open_or_reset` и `lost_notebook` до дела не доходит. Тесты прошли, потому что сценарий «чужой аккаунт» в них моделировался ответом «не найден». Fail-closed сработал: любая ошибка, кроме «не найден», останавливает синхронизацию без сброса манифеста — пострадал только текст ошибки.

Ответ CLI под B на `notebooklm source list -n <блокнот A> --json` (код выхода 1; в stderr — `RPC GET_NOTEBOOK failed … ClientError rpc_code=7`), готовая фикстура:

```json
{
  "error": true,
  "code": "NOTEBOOKLM_ERROR",
  "message": "Error: The server rejected this request (permission denied). If you have multiple Google accounts signed in, this is commonly an account-routing mismatch — the request defaults to account index 0 when no authuser is set. See issues #114 and #294 for context."
}
```

**Направление фикса** — баг-тикет `038-foreign-notebook-account-hint.md`. «Нет доступа» к блокноту из манифеста — повод сверить аккаунты, но не признак пропажи: блокнот существует, сброс манифеста под тем же аккаунтом создал бы дубль. Чужой аккаунт → `OtherAccount`; аккаунт не определён при записанном → `AccountUnknown`; тот же аккаунт → прежняя ошибка провайдера, манифест не трогается. Затронет провайдер (`source list`, `source add`, `ask`, генерацию медиа), сверку в синхронизации, чат и медиа.

**Как переключать аккаунт для проверки.** `notebooklm login --browser chrome --fresh`: без `--fresh` CLI берёт первый вошедший в браузер аккаунт (`authuser 0`), «добавить аккаунт» в окне входа не помогает. Перед этим скопировать `~/.notebooklm/profiles/default` (`storage_state.json` и `browser_profile`), вернуть A — копированием обратно; выход из Google в браузере отозвал бы cookies A на сервере.

## План

- **Base:** `feat/notebook-account` от `main` @ `b065768`, worktree `D:\LivingDocs-012`.
- **Seams:** `sync_packages` (`tests/reconcile.rs`), `ask_project` (`tests/chat.rs`), `project_media` (`tests/media.rs`), `NotebookLmProvider::account` через `ScriptedRunner` (`tests/notebooklm_provider.rs`), `CommandError::from(SyncError)` (юнит-тест в `src-tauri/src/commands.rs`). Аккаунт в тестах ядра даёт обёртка `SignedIn` над `FakeProvider` в `tests/common/` — сам фейк аккаунта не имеет.

**Форма решения.** `NotebookProvider::account() -> Account` с вариантами `NotSupported` (по умолчанию, фейк), `Unknown`, `Known(email)`. `Manifest.account: Option<String>` (старый манифест читается как `None`). Одна проверка `lost_notebook_account(recorded, current) -> Result<(), SyncError>` в `sync.rs`: чужой аккаунт → `SyncError::OtherAccount { recorded, current }`, неизвестный при записанном → `SyncError::AccountUnknown`, иначе `Ok`. Синхронизация спрашивает аккаунт в `Reconciler::open_or_reset` не больше одного раза и только когда он нужен: сверка при `NotebookNotFound`; `Known` записывается и сразу сохраняется, только если аккаунта в манифесте ещё нет (по ревью: записанный аккаунт не перезаписывается). Чат, медиа и анализ вместо `lost_notebook_is_not_synced` вызывают `lost_notebook(error, manifest, provider)`: аккаунт спрашивается только при `NotebookNotFound`. Обе новые ошибки в окне — `ErrorKind::Provider`, типы IPC не меняются.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Baseline затронутых модулей | — | `cargo test -p livingdocs-core --test reconcile --test chat --test media --test notebooklm_provider --test sync` → PASS |
| 2 | Тесты провайдера: `auth check --json` → `Known("owner@example.com")`; `account: null` → `Unknown`; ошибка CLI / не JSON → `Unknown`; фейк → `NotSupported`; фикстуры `28-auth-check.json`, `29-auth-check-no-account.json` | `tests/notebooklm_provider.rs`, `tests/fake_provider.rs`, `tests/fixtures/notebooklm/` | `cargo test -p livingdocs-core --test notebooklm_provider account` → FAIL на `assert_eq!`: в трейте уже есть `account()` по умолчанию `NotSupported`, у `NotebookLmProvider` своей реализации ещё нет |
| 3 | `Account`, `NotebookProvider::account`, реализация в `NotebookLmProvider` | `src/provider.rs`, `src/notebooklm_provider.rs` | та же команда → PASS |
| 4 | Тесты сверки: (а) синхронизация записывает аккаунт; (б) блокнот пропал, аккаунт другой → `OtherAccount` с обоими email, манифест байт в байт прежний, `writes()` пуст; (в) тот же аккаунт с другим регистром и пробелами → новый блокнот; (г) манифест без аккаунта → новый блокнот и аккаунт записан; (д) аккаунт `Unknown` при записанном → `AccountUnknown`, ничего не меняется; (е) `NotSupported` → новый блокнот, как раньше; обёртка `SignedIn` | `tests/reconcile.rs`, `tests/common/signed_in.rs`, `tests/common/mod.rs` | `cargo test -p livingdocs-core --test reconcile account` → FAIL: `assert` на поле `account` (заглушка `Manifest.account` всегда `None`) и на `Err` |
| 5 | `Manifest.account`, `SyncError::{OtherAccount, AccountUnknown}`, `lost_notebook_account`, сверка и запись в `Reconciler::open_or_reset` | `src/manifest.rs`, `src/sync.rs`, `src/reconcile.rs` | та же команда → PASS; `--test reconcile --test sync` → PASS |
| 6 | Тесты чата и медиа: блокнот пропал под чужим аккаунтом → `OtherAccount` вместо `NotSynced`; под тем же / без записанного аккаунта → `NotSynced`, как раньше | `tests/chat.rs`, `tests/media.rs` | `cargo test -p livingdocs-core --test chat --test media account` → FAIL: `NotSynced` вместо `OtherAccount` |
| 7 | `lost_notebook(error, manifest, provider)` вместо `lost_notebook_is_not_synced` в чате, медиа и анализе | `src/sync.rs`, `src/chat.rs`, `src/media.rs`, `src/analysis.rs` | та же команда → PASS |
| 8 | Тест: `OtherAccount` и `AccountUnknown` приходят в окно как `ErrorKind::Provider` с текстом ошибки | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib account` → FAIL на `assert_eq!(kind, Provider)`: после шага 5 новые варианты уже стоят в match как `Internal`, иначе не собрать |
| 9 | Маппинг в `Provider` | `src-tauri/src/commands.rs` | та же команда → PASS |
| 9a | Тест: `finish_background` с `OtherAccount` — в `report` (stderr хука) нет ни одного email, в записи для окна — полный текст с обоими | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib account` → FAIL: `report` содержит email |
| 9b | `SyncError::without_personal_data()` в ядре (текст `OtherAccount` без email, `None` для остальных) и поле `CommandError.redacted` с `#[serde(skip)]` (IPC и запись не меняются); `finish_background` печатает его вместо `message` | `src/sync.rs`, `src-tauri/src/commands.rs` | та же команда → PASS |
| 10 | Документация: «Манифест» в `CONTEXT.md`, последствия в ADR-0002, ограничение и строка ошибки в `docs/user-guide.md` (вместо «тикет 012») | `CONTEXT.md`, `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md`, `docs/user-guide.md` | вычитка |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` → 0 failures; `npm test` → 0 failures. Ручная — по желанию: войти в CLI под другим аккаунтом → «Синхронизировать» → ошибка с обоими аккаунтами, второго блокнота нет.
