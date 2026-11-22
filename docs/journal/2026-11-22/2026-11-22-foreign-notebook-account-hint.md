# Чужой блокнот: подсказка про аккаунт на «permission denied»

**Дата:** 2026-11-22 · **Проект:** LivingDocs-038 · docs/journal-foreign-notebook-account-hint · PR #34 — слит · PR #35 — слит · Тикет 038 — done

- **Коммиты:** 4 (с ba8852d)
- **Файлы:** 15
- **Строки:** +468 −18
- **Тесты:** 368 → 385 (cargo test --workspace -j 1)
- **Новые тесты:** 17 (провайдер 5, синхронизация 7, вопрос 2, медиа 2, Tauri 1)

## Итог

- Ответ CLI «rejected this request (permission denied)» на вызовы к блокноту становится `ProviderError::NotebookAccessDenied`, а не сырым `Failed`.
- Синхронизация, вопрос блокноту и медиа при отказе в доступе называют оба аккаунта (`OtherAccount`) или просят проверить вход (`AccountUnknown`), как в 012 при «не найден».
- Под тем же аккаунтом или без записанного аккаунта — новая ошибка «Нет доступа к блокноту проекта под текущим аккаунтом Gemini Notebook…» вместо «Блокнот недоступен: Error: …».
- Отказ в доступе никогда не сбрасывает манифест и не создаёт второй блокнот — и при открытии, и при отказе записи посреди синхронизации (блокнот, расшаренный на просмотр).
- Живая проверка под вторым Google-аккаунтом: `OtherAccount`, хеш манифеста прежний, нового блокнота нет; под владельцем — «пакетов 12, с ошибкой 0».

## Гайд

### Запуск

```bash
livingdocs.exe sync D:\LivingDocs; $LASTEXITCODE
notebooklm auth check --test --json
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Синхронизация под чужим аккаунтом | «Блокнот недоступен: Error: The server rejected this request (permission denied)…» | «Блокнот проекта создан под аккаунтом A, а вход … выполнен под B. Войдите под A…» |
| Нет доступа под тем же аккаунтом | сырой текст CLI | «Нет доступа к блокноту проекта под текущим аккаунтом Gemini Notebook…» |
| Вопрос блокноту и медиа при отказе | сырой текст CLI | те же ошибки, что у синхронизации, а не «сначала синхронизируйте» |
| Вывод `sync` хука и консоли | текст CLI целиком | текст без email; адреса — только в окне |

### Ограничения

- Выбор `authuser` или профиля CLI в приложении нет: войти под нужным аккаунтом — `notebooklm login --browser chrome`.
- Текст `AccountUnknown` по-прежнему начинается с «Блокнот проекта не найден» и при отказе в доступе — так требует тикет («как в 012»).

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] `ProviderError::NotebookAccessDenied(NotebookId)` — отказ в доступе — `Failed(сообщение)` → свой вариант для вызовов, где «не найден» значит `NotebookNotFound`
- [новое] `SyncError::NotebookAccessDenied` — ошибка для отказа, который не объясняется другим аккаунтом; в окне — `ErrorKind::Provider`
- [изменено] ADR-0002: отказ в доступе — не пропажа — правило только для «не найден» → отказ сверяет аккаунты, но никогда не сбрасывает манифест

**Код**

- [изменено] `classify` в `notebooklm_provider.rs` — фраза `permission denied` при ожидаемом `NotebookNotFound` → `NotebookAccessDenied` с тем же id
- [новое] `denied_notebook` в `sync.rs` — сверка аккаунтов при отказе поверх `lost_notebook_account`
- [изменено] `Reconciler::open_or_reset` и `Reconciler::add` — отказ на `list_sources` и на `add_source` → `denied_notebook`, без сброса
- [изменено] `lost_notebook` (вопрос, медиа, анализ) — ветка `NotebookAccessDenied` → `denied_notebook`
- [новое] Тестовая обёртка `Denying` и фикстура `30-list-permission-denied.json` — отказ на всё или только на запись (`read_only`), записи видны во внутреннем `FakeProvider`

### Как это работает

Отказ распознаётся в одном месте — `classify`. Он превращается в `NotebookAccessDenied` только там, где вызов уже передал `NotebookNotFound` как значение «не найден»; удаление источника передаёт `SourceNotFound`, поэтому остаётся `Failed` без отдельного кода.

Решение о том, какую ошибку показать, принимает `denied_notebook`: он вызывает ту же сверку `lost_notebook_account`, что и пропажа из 012, но её `Ok` читает как «аккаунт не объясняет отказ». Таблица из тикета (другой, неизвестный, тот же, не записан, не поддерживается) живёт в одной функции.

Синхронизация ловит отказ в двух местах: на `list_sources` при открытии и на `add_source` посреди прохода. В обоих — возврат ошибки до любого `store.save`, поэтому манифест байт в байт прежний, а аккаунт не дописывается и в старый манифест без аккаунта.

#### функция `classify` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn classify(reply: &serde_json::Value, missing: Option<ProviderError>) -> ProviderError
```

Порядок веток сохранён: `AUTH_*`, сеть и лимит распознаются раньше «не найден» и «нет доступа». Отказ сопоставляется по фразе внутри `NOTEBOOKLM_ERROR`: отдельного кода у notebooklm-py 0.8.6 для него нет, `rpc_code=7` виден только в stderr.

```rust
let server_says = |phrase| code == "NOTEBOOKLM_ERROR" && message.contains(phrase);
let is_missing = code == "NOT_FOUND" || server_says(SERVER_NOT_FOUND);
let is_denied = server_says(SERVER_PERMISSION_DENIED);
match missing {
    _ if code.starts_with("AUTH_") => ProviderError::AuthRequired,
    _ if code == "NETWORK_ERROR" => ProviderError::Network(message),
    _ if code == "RATE_LIMITED" => ProviderError::RateLimited,
    Some(missing) if is_missing => missing,
    Some(ProviderError::NotebookNotFound(notebook)) if is_denied => {
        ProviderError::NotebookAccessDenied(notebook)
    }
    _ => ProviderError::Failed(message),
}
```

#### функция `denied_notebook` — `crates/livingdocs-core/src/sync.rs`

```rust
pub(crate) fn denied_notebook(recorded: Option<&str>, current: &Account) -> SyncError
```

Возвращает ошибку всегда: у отказа нет исхода «можно начать заново». Другой или неопределённый аккаунт — ошибки 012, всё остальное — `SyncError::NotebookAccessDenied`.

```rust
match lost_notebook_account(recorded, current) {
    Ok(()) => SyncError::NotebookAccessDenied,
    Err(error) => error,
}
```

#### функция `Reconciler::refused` — `crates/livingdocs-core/src/reconcile.rs`

```rust
fn refused(&self, error: ProviderError) -> SyncError
```

Появился по итогам ревью: блокнот, расшаренный только на просмотр, отдаёт список источников, и отказ приходит лишь на `source add`. Без этой обёртки он уходил наверх как `SyncError::Provider` без сверки аккаунтов.

```rust
match error {
    ProviderError::NotebookAccessDenied(_) => {
        denied_notebook(self.manifest.account.as_deref(), &self.provider.account())
    }
    other => other.into(),
}
```

#### тест `Denying` — `crates/livingdocs-core/tests/common/denying.rs`

```
pub struct Denying<'a> { inner: &'a dyn NotebookProvider, lists: bool }
```

Отказывает на `add_source`, `ask`, `generate` и (кроме `read_only`) на `list_sources`; создание блокнота и удаление источников отдаёт внутреннему `FakeProvider`, так что ошибочный сброс с новым блокнотом виден в `writes()`. Аккаунт не реализует — снаружи его задаёт `SignedIn`, без него остаётся `Account::NotSupported`.

### Путь отказа в доступе

```mermaid
flowchart LR
  CLI["notebooklm CLI: permission denied"] --> C[classify]:::touched
  C --> E["ProviderError::NotebookAccessDenied"]:::touched
  E --> O["open_or_reset: list_sources"]:::touched
  E --> A["Reconciler::add: add_source"]:::touched
  E --> L["lost_notebook: ask, generate"]:::touched
  O --> D[denied_notebook]:::touched
  A --> D
  L --> D
  D --> OA[OtherAccount]
  D --> AU[AccountUnknown]
  D --> ND["SyncError::NotebookAccessDenied"]:::touched
  OA --> W["CommandError: ErrorKind::Provider"]
  AU --> W
  ND --> W
  classDef touched stroke-width:2px
```

### Ветки и PR

```mermaid
gitGraph
  commit id: "7b3d6cf #33"
  branch docs/notebook-account-live-check
  commit id: "4b25719"
  commit id: "8ca9d1b"
  commit id: "ba8852d"
  branch fix/foreign-notebook-account-hint
  commit id: "9112e46"
  commit id: "f59dbe0"
  checkout main
  merge docs/notebook-account-live-check id: "f2bb6a6 #34"
  merge fix/foreign-notebook-account-hint id: "af2876e #35"
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +10 −2 | константа `SERVER_PERMISSION_DENIED`, ветка отказа в `classify` |
| `crates/livingdocs-core/src/provider.rs` | +2 −0 | вариант `ProviderError::NotebookAccessDenied` |
| `crates/livingdocs-core/src/reconcile.rs` | +21 −2 | отказ в `open_or_reset` и в `add` через `Reconciler::refused` |
| `crates/livingdocs-core/src/sync.rs` | +18 −1 | вариант `SyncError::NotebookAccessDenied`, `denied_notebook`, ветка отказа в `lost_notebook` |
| `crates/livingdocs-core/tests/chat.rs` | +32 −0 | вопрос при отказе: чужой аккаунт и тот же |
| `crates/livingdocs-core/tests/common/denying.rs` (новый) | +83 −0 | обёртка `Denying` (`new`, `read_only`) |
| `crates/livingdocs-core/tests/common/mod.rs` | +1 −0 | модуль `denying` |
| `crates/livingdocs-core/tests/fixtures/notebooklm/30-list-permission-denied.json` (новый) | +5 −0 | настоящий ответ CLI на чужой блокнот |
| `crates/livingdocs-core/tests/media.rs` | +42 −0 | инфографика при отказе: чужой аккаунт и тот же |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +52 −0 | отказ на list, add, ask, infographic; delete остаётся `Failed` |
| `crates/livingdocs-core/tests/reconcile.rs` | +149 −0 | 7 тестов: таблица аккаунтов при отказе и отказ записи в блокнот на просмотр |
| `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md` | +1 −0 | последствие: отказ в доступе — не пропажа |
| `docs/issues/038-foreign-notebook-account-hint.md` | +33 −9 | «План», статус done, критерии, итоги ревью и живой проверки |
| `docs/user-guide.md` | +2 −1 | строка ошибки в таблице сообщений и абзац в ограничениях |
| `src-tauri/src/commands.rs` | +17 −3 | маппинг в `ErrorKind::Provider` и тест без `redacted` |

### Решения

#### Отказ сверяется той же функцией, что и пропажа
- **Почему:** таблица аккаунтов одна на «не найден» и «нет доступа»; различается только трактовка `Ok`
- **Отвергли:** отдельная таблица сверки для отказа
- **Риск:** смена правил сверки в 012 меняет и поведение при отказе

#### `classify` без нового параметра
- **Почему:** отказ различается только там, где ожидаемая ошибка — `NotebookNotFound`; удаление источника остаётся вне рамок само
- **Отвергли:** отдельный параметр или перечисление «что значит отказ» для каждого вызова
- **Риск:** —

#### Текст новой ошибки без email
- **Почему:** аккаунт тот же или неизвестен — называть нечего; выводу хука нечего скрывать
- **Отвергли:** email текущего входа с редактированным вариантом, как у `OtherAccount`
- **Риск:** —

#### Отказ записи посреди синхронизации — тоже через сверку (ревью)
- **Почему:** блокнот на просмотр проходит `list_sources` и отказывает только на `source add`
- **Отвергли:** сверка только при открытии синхронизации
- **Риск:** —

#### Ручная проверка подменой профиля из бэкапа
- **Почему:** профиль B сохранён в проверке 012; хватило `mv` и копии вместо `login --fresh`
- **Отвергли:** новый вход под B с нуля
- **Риск:** —

#### Два PR стеком
- **Почему:** PR #35 содержал только два коммита 038, docs-коммиты ушли в #34
- **Отвергли:** один PR с пятью коммитами
- **Риск:** —

### Ошибки и разборы

#### Истёкший вход при подмене профиля
- **Симптом:** Блокнот недоступен: вход в Gemini Notebook истёк или не выполнен
- **Причина:** у сохранённых профилей B и затем A истекла серверная сессия; `auth check` без `--test` читает только файл и показывал аккаунт
- **Исправление:** `notebooklm login --browser chrome` под каждым аккаунтом
- **Урок:** свежесть сохранённого входа проверять `auth check --test` (`token_fetch`) до живой проверки

#### Фильтр теста пропустил один RED
- **Симптом:** 0 passed; 1 failed; 33 filtered out
- **Причина:** фильтр `refused` не совпал с именем `notebook_shared_for_viewing_…`
- **Исправление:** второй тест проверен в полном прогоне `--test reconcile`; его RED отдельно не наблюдался
- **Урок:** общее слово в именах тестов одного шага задавать до RED-прогона

### Проверка

- baseline cargo test --workspace -j 1 (ba8852d): 368 / 368
- RED провайдера: 4 падения, 1 зелёный (delete без изменений)
- RED синхронизации, вопроса, медиа: 9 падений: Provider(NotebookAccessDenied(…))
- cargo test --workspace -j 1 (#35): 385 / 385
- cargo fmt --check: чисто
- cargo clippy -D warnings: 0 предупреждений
- /code-review medium: 1 important исправлен, 3 nit отклонены
- Живая проверка под вторым аккаунтом: OtherAccount, манифест прежний, блокнотов у B — 0

Дерево `main` после слияния #35 совпадает с проверенным деревом `f59dbe0`. `npm test` не запускался: файлов фронтенда в диффе нет. Текст с обоими адресами в окне проверен тестом `CommandError::from`, кнопкой в живом окне — нет.

### Коммиты

- `9112e46` 🐛 [#foreign-notebook-account-hint] Show the account hint when a notebook is refused
- `f59dbe0` 📝 [#foreign-notebook-account-hint] Close the foreign notebook account ticket
- `f2bb6a6` 🔀 Merge pull request #34 from NichitaReznicenco/docs/notebook-account-live-check
- `af2876e` 🔀 Merge pull request #35 from NichitaReznicenco/fix/foreign-notebook-account-hint

### Ход сессии

1. **План.** «План» в тикете 038, worktree `D:\LivingDocs-038` от `ba8852d`, baseline 368/368.
2. **Каркас.** Варианты ошибок, маппинг в Tauri, фикстура ответа CLI, обёртка `Denying`; документация — во время baseline.
3. **TDD.** Провайдер RED → GREEN в `classify`; синхронизация, вопрос и медиа RED → GREEN через `denied_notebook`.
4. **Ревью.** `/code-review medium`: отказ записи посреди синхронизации — исправлен с двумя тестами; три замечания отклонены.
5. **Живая проверка.** Подмена профиля на B из бэкапа, обновление входа, `sync` → `OtherAccount`; профиль A возвращён, обычная синхронизация — 12 пакетов без ошибок.
6. **Завершение.** Коммиты `9112e46` и `f59dbe0`, PR #34 и #35 слиты, ветки удалены локально и на origin.

## Дальше

### Открытые вопросы

- **Пересобрать exe в D:\LivingDocs.** Stop-хук запускает `target/debug/livingdocs.exe` основного checkout, собранный до 038.
- **Влитые ветки на origin.** Старые ветки прошлых тикетов, влитые в `origin/main`, по-прежнему не удалены.
- **Следующие тикеты.** 016 — `ready-for-agent`; 019 — `needs-triage`, его `Blocked by: 017` устарел.

### Закрыто

- **Тикет 038** (2026-11-22)
- **PR docs/notebook-account-live-check** (2026-11-22)

### Ссылки

- Тикет: `docs/issues/038-foreign-notebook-account-hint.md`
- ADR: `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md`
- Руководство: `docs/user-guide.md`
