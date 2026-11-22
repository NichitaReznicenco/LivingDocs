# Блокнот привязан к Google-аккаунту (тикет 012) и живая проверка

**Дата:** 2026-11-22 · **Проект:** LivingDocs · PR #33 — слит · docs/notebook-account-live-check — запушена, PR не открыт · тикет 038 — ready-for-agent

- **Коммиты:** 6 (с b065768 · без 2 чужих)
- **Файлы:** 24
- **Строки:** +922 −48
- **Живая проверка:** 4 / 5 (не прошла подсказка с обоими аккаунтами)
- **Блокноты аккаунта B:** 9 → 9 (второй «LivingDocs» не создан)
- **Сборка livingdocs.exe:** 118 с (cargo build -p livingdocs, exit 0)

## Итог

- Манифест проекта запоминает Google-аккаунт, под которым синхронизация создала блокнот; старый манифест получает аккаунт при первой успешной синхронизации.
- Блокнот не найден под другим аккаунтом — синхронизация, чат и медиа останавливаются с ошибкой, манифест не сбрасывается, второй блокнот не создаётся.
- Email не попадает в вывод `sync` хука `Stop`: там текст без адресов, полный — только в окне.
- Живая проверка под вторым аккаунтом: fail-closed работает, но подсказка с обоими аккаунтами не появляется — сервер отвечает на чужой блокнот «permission denied», а не «not found».
- Баг заведён тикетом 038 с настоящим ответом CLI как фикстурой; разбор проверки записан в Comments тикета 012.

## Гайд

### Запуск

```bash
D:/LivingDocs/target/debug/livingdocs.exe sync D:/LivingDocs
notebooklm auth check --json
notebooklm login --browser chrome --fresh
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Синхронизация, блокнот не найден, аккаунт другой | манифест сбрасывался, создавался второй блокнот | ошибка с обоими аккаунтами, ничего не меняется |
| Синхронизация, блокнот не найден, аккаунт не определён | манифест сбрасывался | ошибка «аккаунт определить не удалось», ничего не меняется |
| Чат и медиа, блокнот не найден под чужим аккаунтом | «сначала синхронизируйте» | та же подсказка про аккаунт |
| Блокнот чужого аккаунта в живую (permission denied) | «Блокнот недоступен: …permission denied…» | без изменений — тикет 038 |

### Ограничения

- Перейти на другой аккаунт для того же проекта можно, только вернув прежний вход или удалив манифест проекта в `manifests/`.
- Приложение работает с профилем CLI `default`; выбор профиля и общий доступ к блокноту — вне рамок.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] `Account` и `NotebookProvider::account()` — провайдер не знал, под каким аккаунтом работает → `NotSupported` (фейк, по умолчанию), `Unknown`, `Known(email)`
- [изменено] `Manifest.account` — манифест хранил блокнот и пакеты → плюс аккаунт; старый манифест читается как `None`
- [новое] `SyncError::OtherAccount`, `SyncError::AccountUnknown` — пропавший блокнот всегда означал сброс → сброс только под тем же аккаунтом или без записанного
- [изменено] ADR-0002, `CONTEXT.md`, `docs/user-guide.md` — манифест без аккаунта → аккаунт в манифесте, ограничение и строки ошибок

**Код**

- [изменено] `Reconciler::open_or_reset` — `NotebookNotFound` → сброс манифеста → сверка аккаунта до сброса; аккаунт спрашивается не больше раза и записывается, только если его нет
- [рефакторинг] `lost_notebook` вместо `lost_notebook_is_not_synced` — чат, медиа и анализ сразу отвечали `NotSynced` → сначала сверка аккаунта
- [новое] `CommandError.redacted` и `SyncError::without_personal_data` — stderr хука печатал полный текст ошибки → текст без email; IPC не менялся
- [новое] Обёртка `SignedIn` над `FakeProvider` в тестах, фикстуры `28-auth-check.json`, `29-auth-check-no-account.json` — — → аккаунт в тестах ядра без изменения фейка

### Как это работает

Аккаунт читается из сохранённого входа `notebooklm auth check --json` без сети; любая ошибка CLI или пустой `account` дают `Account::Unknown`. Email обрезается один раз — в провайдере.

Сверка — одна функция `lost_notebook_account(recorded, current)`: без записанного аккаунта или у фейка — `Ok`, неизвестный при записанном — `AccountUnknown`, другой — `OtherAccount`. Синхронизация зовёт её в `Reconciler::open_or_reset` только на `NotebookNotFound`; чат, медиа и анализ — через `lost_notebook`.

Срабатывание держится на том, что провайдер переводит ответ CLI в `NotebookNotFound`. `classify()` знает только `NOT_FOUND` и фразу `rejected this request (not found)`; чужой блокнот в живую отвечает `permission denied` (`rpc_code=7`) и уходит в `ProviderError::Failed` — сверка не запускается, но и сброса нет.

#### функция `lost_notebook_account` — `crates/livingdocs-core/src/sync.rs`

```rust
pub(crate) fn lost_notebook_account(recorded: Option<&str>, current: &Account) -> Result<(), SyncError>
```

Решает, пропал ли блокнот на самом деле или он в другом аккаунте. Неизвестный аккаунт никогда не принимается за записанный (fail-closed); манифест без аккаунта ведёт себя как до тикета.

Сравнение — `same_account`: без регистра и пробелов по краям.

```rust
let Some(recorded) = recorded else {
    return Ok(());
};
match current {
    Account::NotSupported => Ok(()),
    Account::Unknown => Err(SyncError::AccountUnknown),
    Account::Known(current) if same_account(recorded, current) => Ok(()),
    Account::Known(current) => Err(SyncError::OtherAccount {
        recorded: recorded.to_string(),
        current: current.clone(),
    }),
}
```

#### функция `Reconciler::open_or_reset` — `crates/livingdocs-core/src/reconcile.rs`

```rust
pub(crate) fn open_or_reset(target: &'a SyncTarget, provider: &'a dyn NotebookProvider, store: &'a FileManifestStore) -> Result<Self, SyncError>
```

Аккаунт кешируется в `Option` и спрашивается не больше раза: при `NotebookNotFound` для сверки и в конце — чтобы записать, если в манифесте его ещё нет. При сбросе манифеста аккаунт переносится в новый (`manifest.account.take()`).

Записанный аккаунт не перезаписывается (находка 1 ревью); `auth check` не вызывается, когда аккаунт уже есть (находка 3).

```rust
Err(ProviderError::NotebookNotFound(_)) => {
    let current = account.insert(provider.account());
    lost_notebook_account(manifest.account.as_deref(), current)?;
    manifest = Manifest {
        account: manifest.account.take(),
        ..Manifest::default()
    };
    store.save(target.key, &manifest)?;
    // …
}
// …
if manifest.account.is_none()
    && let Account::Known(email) = account.unwrap_or_else(|| provider.account())
{
    manifest.account = Some(email);
    store.save(target.key, &manifest)?;
}
```

#### функция `NotebookLmProvider::account` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn account(&self) -> Account
```

Читает `account.email` из `auth check --json` — команда локальная, без сети. Любой сбой — `Unknown`, а не ошибка: решение, что с ним делать, остаётся сверке.

```rust
self.call::<AuthChecked>(&["auth", "check", "--json"], None, None)
    .ok()
    .and_then(|checked| checked.account?.email)
    .map(|email| email.trim().to_string())
    .filter(|email| !email.is_empty())
    .map_or(Account::Unknown, Account::Known)
```

#### функция `SyncError::without_personal_data` — `crates/livingdocs-core/src/sync.rs`

```rust
pub fn without_personal_data(&self) -> Option<&'static str>
```

Stderr хука `Stop` попадает в транскрипт Claude Code, поэтому `finish_background` печатает этот текст вместо полного. В запись для окна идёт полный текст с обоими аккаунтами; поле `CommandError.redacted` помечено `#[serde(skip)]`, IPC не меняется.

```rust
match self {
    SyncError::OtherAccount { .. } => Some(OTHER_ACCOUNT_WITHOUT_EMAILS),
    _ => None,
}
```

### Сверка аккаунта при пропавшем блокноте

```mermaid
stateDiagram-v2
  [*] --> ListSources
  ListSources --> Ok: источники получены
  ListSources --> NotFound: not found
  ListSources --> Failed: permission denied (чужой аккаунт в живую)
  NotFound --> Reset: аккаунт тот же / не записан / фейк
  NotFound --> OtherAccount: аккаунт другой
  NotFound --> AccountUnknown: аккаунт не определён
  Reset --> [*]: новый блокнот
  OtherAccount --> [*]: ничего не меняется
  AccountUnknown --> [*]: ничего не меняется
  Failed --> [*]: сырая ошибка CLI, ничего не меняется (тикет 038)
  Ok --> [*]
```
Ветка Failed — находка живой проверки: fail-closed держится, подсказки нет.

### Затронутые модули

```mermaid
flowchart LR
  P[provider / notebooklm_provider]:::touched --> R[reconcile]:::touched
  M[manifest]:::touched --> R
  R --> S[sync]:::touched
  S --> C[chat]:::touched
  S --> MD[media]:::touched
  S --> A[analysis]:::touched
  S --> T[tauri commands]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +1 −1 | «Манифест» дополнен аккаунтом |
| `crates/livingdocs-core/src/analysis.rs` | +3 −3 | `lost_notebook` вместо `lost_notebook_is_not_synced` |
| `crates/livingdocs-core/src/chat.rs` | +2 −2 | `lost_notebook` вместо `lost_notebook_is_not_synced` |
| `crates/livingdocs-core/src/manifest.rs` | +3 −0 | поле `account: Option<String>` |
| `crates/livingdocs-core/src/media.rs` | +2 −2 | `lost_notebook` вместо `lost_notebook_is_not_synced` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +22 −2 | `account()` через `auth check --json`, обрезка email |
| `crates/livingdocs-core/src/provider.rs` | +15 −0 | `Account` и `NotebookProvider::account()` с реализацией по умолчанию `NotSupported` |
| `crates/livingdocs-core/src/reconcile.rs` | +21 −4 | сверка аккаунта в `open_or_reset`, запись аккаунта только при его отсутствии |
| `crates/livingdocs-core/src/sync.rs` | +63 −4 | `OtherAccount`, `AccountUnknown`, `lost_notebook_account`, `lost_notebook`, `without_personal_data` |
| `crates/livingdocs-core/tests/chat.rs` | +83 −1 | чужой аккаунт → `OtherAccount` вместо `NotSynced` |
| `crates/livingdocs-core/tests/common/mod.rs` | +1 −0 | подключение `signed_in` |
| `crates/livingdocs-core/tests/common/signed_in.rs` (новый) | +87 −0 | обёртка `SignedIn` над `FakeProvider` с заданным аккаунтом |
| `crates/livingdocs-core/tests/fake_provider.rs` | +7 −1 | фейк — `NotSupported` |
| `crates/livingdocs-core/tests/fixtures/notebooklm/28-auth-check.json` (новый) | +21 −0 | ответ `auth check --json` с аккаунтом |
| `crates/livingdocs-core/tests/fixtures/notebooklm/29-auth-check-no-account.json` (новый) | +13 −0 | ответ без аккаунта |
| `crates/livingdocs-core/tests/manifest.rs` | +23 −0 | старый манифест читается без аккаунта |
| `crates/livingdocs-core/tests/media.rs` | +51 −0 | то же для медиа |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +64 −1 | `account()`: известный, `null`, сбой CLI |
| `crates/livingdocs-core/tests/reconcile.rs` | +199 −1 | сценарии сверки: запись аккаунта, чужой, тот же с регистром, без аккаунта, неизвестный, фейк |
| `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md` | +2 −1 | последствия: аккаунт в манифесте |
| `docs/issues/012-notebook-account.md` | +75 −7 | решения допроса, план, закрытие, разбор живой проверки |
| `docs/issues/038-foreign-notebook-account-hint.md` (новый) | +79 −0 | баг-тикет с брифом и фикстурой |
| `docs/user-guide.md` | +3 −1 | строки ошибок про аккаунт и ограничение смены аккаунта |
| `src-tauri/src/commands.rs` | +82 −17 | новые ошибки → `ErrorKind::Provider`, поле `redacted` для stderr фоновой синхронизации |

### Решения

#### Неизвестный аккаунт — ошибка, а не «тот же»
- **Почему:** ложный сброс манифеста создаёт второй блокнот, а ошибку можно снять входом
- **Отвергли:** считать `Unknown` совпадением и сбрасывать манифест, как до тикета
- **Риск:** —

#### Записанный аккаунт не перезаписывается (ревью, находка 1)
- **Почему:** иначе синхронизация под другим аккаунтом с найденным блокнотом (общий доступ) переписала бы владельца
- **Отвергли:** обновлять аккаунт при каждой синхронизации
- **Риск:** —

#### `auth check` — лениво (ревью, находка 3)
- **Почему:** лишний вызов CLI на каждой синхронизации хука `Stop`
- **Отвергли:** спрашивать аккаунт в начале каждого прохода
- **Риск:** —

#### Email — только в окне
- **Почему:** stderr хука `Stop` попадает в транскрипт Claude Code
- **Отвергли:** одинаковый текст ошибки везде
- **Риск:** —

#### «permission denied» — отдельный вариант ошибки, без сброса (тикет 038)
- **Почему:** блокнот существует; сброс под тем же аккаунтом создал бы дубль
- **Отвергли:** считать «permission denied» тем же, что «not found»
- **Риск:** —

#### Смена аккаунта для проверки — `--fresh` и копия профиля
- **Почему:** без `--fresh` CLI берёт `authuser 0`; выход из Google отозвал бы cookies сохранённого входа
- **Отвергли:** «добавить аккаунт» в окне входа или выйти из Google
- **Риск:** —

### Ошибки и разборы

#### Подсказка 012 не появляется в живую
- **Симптом:** Блокнот недоступен: Error: The server rejected this request (permission denied). If you have multiple Google accounts signed in, this is commonly an account-routing mismatch…
- **Причина:** чужой блокнот сервер отклоняет как `permission denied` (`rpc_code=7`); `classify()` переводит в `NotebookNotFound` только `not found`, а тесты моделировали чужой аккаунт ответом «not found»
- **Исправление:** тикет 038; ответ CLI сохранён фикстурой в тикете
- **Урок:** ответ внешнего сервиса на граничный случай фиксировать в живую до того, как писать по нему фикстуру

#### Аккаунт не записывался после пересборки
- **Симптом:** Блокнот недоступен: вход в Gemini Notebook истёк или не выполнен.
- **Причина:** вход CLI истёк; аккаунт пишется только после успешного `list_sources`
- **Исправление:** `notebooklm login --browser chrome`, затем синхронизация — аккаунт записан

#### Удаление веток на origin отклонено
- **Симптом:** Permission for this action was denied by the Claude Code auto mode classifier.
- **Причина:** массовый `git push origin --delete` 17 влитых веток
- **Исправление:** удалены только локальные ветки через `git branch -d`; команда для origin передана пользователю

### Проверка

- cargo build -p livingdocs (main @ 7b3d6cf): exit 0, 118 с
- Живая синхронизация под A: пакетов 12, ошибок 0; аккаунт записан
- Под B: манифест: SHA-256 до и после совпадает
- Под B: второй блокнот: не создан, 9 → 9
- Под B: ошибка с обоими аккаунтами (тикет 038): сырой «permission denied», exit 1
- Возврат на A: синхронизация проходит, аккаунт прежний

Автотесты, clippy и fmt прогонялись в сессии реализации до слияния PR #33 и здесь не перезапускались.

### Коммиты

- `755a037` 📝 [#badge-link-in-quote] Journal the badge link in quote session — влито из main
- `7c9db1c` 🔀 Merge pull request #32 from NichitaReznicenco/docs/journal-badge-link-in-quote — влито из main
- `ece6acb` ✨ [#notebook-account] Tie the project notebook to its Google account
- `d0aa4ea` ♻️ [#notebook-account] Trim the signed-in email once, in the provider
- `5fd67c3` 📝 [#notebook-account] Close the notebook account ticket
- `7b3d6cf` 🔀 Merge pull request #33 from NichitaReznicenco/feat/notebook-account
- `4b25719` 📝 [#notebook-account] Record the live account check of ticket 012
- `8ca9d1b` 📝 [#foreign-notebook-account-hint] Triage the foreign notebook account bug

### Ход сессии

1. **Реализация.** Допрос, план и TDD по тикету 012 в worktree `D:\LivingDocs-012`, ревью `/code-review medium`, находки 1, 3, 4 исправлены, PR #33 слит.
2. **Уборка.** `git pull`, сняты worktree 012 и 037, удалены пять влитых локальных веток, пересобран `livingdocs.exe` для хука `Stop`.
3. **Живая проверка.** Вход A восстановлен, аккаунт записан в манифест; бэкап профиля CLI; вход B через `--fresh`; синхронизация под B упала с сырым «permission denied»; вход A восстановлен из бэкапа.
4. **Разбор.** Причина найдена в `classify()`; разбор и ответ CLI записаны в Comments тикета 012.
5. **Триаж.** Тикет 038 — bug, `ready-for-agent`; решение мейнтейнера: под тем же аккаунтом — понятная ошибка «нет доступа».

## Дальше

### Открытые вопросы

- **Тикет 038.** Подсказка про аккаунт на «permission denied»; после — повторная живая проверка под вторым аккаунтом.
- **PR docs/notebook-account-live-check.** Ветка с разбором проверки, тикетом 038 и этим журналом запушена, PR не открыт; после слияния `D:\LivingDocs` вернуть на `main`.
- **Влитые ветки на origin.** 17 веток влиты в `origin/main`, не удалены — удаление отклонено классификатором.
- **Следующие тикеты.** 038 и 016 — `ready-for-agent`; 019 — `needs-triage`.

### Закрыто

- **Не тот Google-аккаунт** (2026-11-09)

### Ссылки

- Тикет 012: `docs/issues/012-notebook-account.md`
- Тикет 038: `docs/issues/038-foreign-notebook-account-hint.md`
- ADR: `docs/adr/0002-app-side-manifest-reconciled-with-notebook.md`
