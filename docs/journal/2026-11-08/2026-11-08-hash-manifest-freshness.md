# Манифест хешей и свежесть блокнота (тикет 005)

**Дата:** 2026-11-08 · **Проект:** LivingDocs · main · issues/005-hash-manifest.md — done · main @ 7baf4f5 — слит fast-forward и запушен · feat/005-hash-manifest — ветка оставлена, worktree удалён

- **Коммиты:** 2 (с f27ae44)
- **Файлы:** 26
- **Строки:** +1748 −151
- **Rust-тесты:** 28 → 61 (cargo test --workspace)
- **UI-тесты:** 6 → 12 (vitest)
- **Ручные сценарии:** 4 / 4 (tauri dev, DemoProject)

## Итог

- Синхронизация инкрементальная: повтор без изменений не делает у провайдера ни одной записи.
- Изменённый пакет заменяется ровно один раз (добавить → удалить старый), исчезнувший или пропущенный удаляется из блокнота и манифеста.
- Прерванная на любой записи синхронизация доводится следующим проходом до согласованного блокнота.
- Манифест хранится у приложения по файлу на проект и переживает перезапуск.
- Окно показывает строку-счётчик итога и плашку «Блокнот устарел», если в репозитории есть коммиты новее последней синхронизации.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace
npx vitest run
```

### Проверить по шагам

1. Указать папку проекта и нажать «Синхронизировать» — первый раз пакеты «добавлены».
2. Повторить без правок — «без изменений N», блокнот не трогается.
3. Поправить документ и синхронизировать — «изменено 1».
4. Сделать коммит и вернуться в окно — плашка «Блокнот устарел»; синхронизация её снимает.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Повторная синхронизация | каждый раз добавляла дубль источника | без изменений — ноль записей |
| Статусы итога | синхронизирован / пропущен / ошибка | добавлен / заменён / без изменений / удалён / пропущен / ошибка |
| Пакет с ошибкой | — | прежний источник остаётся, коммит последней синхронизации не сдвигается |
| Перезапуск приложения | связь проекта с блокнотом терялась | манифест в %APPDATA%\dev.livingdocs.desktop\manifests |

### Ограничения

- Фейковый провайдер забывает блокнот при перезапуске: первая синхронизация после старта снова «добавляет» всё.
- Сбой между созданием блокнота и записью манифеста оставляет пустой блокнот-сироту.
- При неизменном теле в источнике остаётся шапка со старым коммитом.
- Ошибка проверки свежести (например, повреждённый манифест) в окне не показывается — видна при синхронизации.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `manifest`: `Manifest`, `FileManifestStore` — in-memory `NotebookRegistry` → JSON на проект, имя файла — SHA-256 канонического пути, запись tmp + rename
- [новое] Модуль `reconcile` (приватный): `Reconciler` — сверки не было, только `add_source` → сверка манифеста с `list_sources`, порядок add → save → delete
- [изменено] Шов `NotebookProvider` — create / add / list → + `delete_source`, `ProviderError::SourceNotFound` и `Failed`
- [изменено] API `sync` — `sync_project(root, provider, &mut registry, built_at)` → `sync_project(root, provider, store, built_at)`, `sync_packages`, `notebook_freshness`, `Freshness`
- [изменено] `CONTEXT.md` — Манифест, Итог синхронизации — новые статусы, термин «Устаревший блокнот»

**Код**

- [новое] `Package.content_hash` — SHA-256 тела без шапки
- [новое] `FakeProvider::writes()` — журнал операций записи для тестов «ноль записей»
- [новое] Tauri-команда `notebook_freshness`, `ErrorKind::Manifest`, `sync_lock`
- [изменено] `SyncPanel`: счётчик и плашка — проверка свежести при загрузке, после синхронизации и на `focus`
- [рефакторинг] Сверка вынесена из `sync.rs` в `reconcile.rs` — один вызов `delete_orphans` на пакет, `open` → `open_or_reset`

### Как это работает

`sync_project` канонизирует корень (ключ манифеста), берёт HEAD до компоновки, собирает пакеты и передаёт их в `sync_packages`. Тот открывает `Reconciler`: читает манифест и список живых источников блокнота. Если блокнот из манифеста не найден, манифест сбрасывается целиком и синхронизация идёт в новый блокнот.

Каждый пакет сравнивается с записью манифеста, но запись считается действительной, только пока её источник есть в `list_sources`. Поэтому источник, удалённый вручную, потерянный блокнот и прерванное удаление сводятся к одной ветке «предыдущего нет».

Согласованность держится на порядке записей, а не на транзакциях: новый источник добавляется и фиксируется в манифесте до удаления старого; удаление идёт до забывания записи. Обрыв оставляет только сироту (источник с именем нашего пакета, но не из манифеста), которую следующий проход удаляет. Источники с чужими названиями не трогаются.

Свежесть сравнивает HEAD с коммитом, записанным в `last_sync`. При хотя бы одном пакете с ошибкой коммит не сдвигается, и блокнот остаётся «устаревшим».

#### функция `sync_packages` — `crates/livingdocs-core/src/sync.rs`

```rust
pub fn sync_packages(target: &SyncTarget, outcomes: Vec<PackageOutcome>, provider: &dyn NotebookProvider, store: &FileManifestStore) -> Result<SyncSummary, SyncError>
```

Публичный шов сверки на произвольном наборе пакетов — на нём тестируется «изменён 1 из N», пока компоновщик собирает только глоссарий. Итог: сначала пакеты по порядку, затем исчезнувшие из манифеста.

```rust
let mut reconciler = Reconciler::open_or_reset(target, provider, store)?;
let current: BTreeSet<String> = outcomes.iter().map(|o| o.name().to_string()).collect();

let mut packages = Vec::with_capacity(outcomes.len());
for outcome in outcomes {
    packages.push(reconciler.apply(outcome)?);
}
packages.extend(reconciler.remove_vanished(&current)?);

let notebook_matches_head = !packages
    .iter()
    .any(|p| matches!(p.status, PackageStatus::Failed { .. }));
reconciler.finish(notebook_matches_head.then(|| LastSync {
    commit: target.head_commit.clone(),
}))?;
```

#### функция `Reconciler::upload` — `crates/livingdocs-core/src/reconcile.rs`

```rust
fn upload(&mut self, package: &Package) -> Result<PackageStatus, SyncError>
```

Тот же хеш и живой источник — `unchanged` без записей. Иначе `add` (провайдер → `live` → манифест → save) и только потом удаление старого. Блокнот ни на миг не остаётся без пакета.

```rust
let previous = self.live_entry(&package.name);
if let Some(entry) = &previous
    && entry.content_hash == package.content_hash
{
    return Ok(PackageStatus::Unchanged {
        source_id: entry.source_id.clone(),
    });
}
let source_id = self.add(package)?;
Ok(match previous {
    Some(old) => {
        self.delete(&old.source_id)?;
        PackageStatus::Replaced { source_id }
    }
    None => PackageStatus::Added { source_id },
})
```

#### функция `Reconciler::delete_orphans` — `crates/livingdocs-core/src/reconcile.rs`

```rust
fn delete_orphans(&mut self, name: &str) -> Result<(), SyncError>
```

Удаляет источники с названием пакета, на которые манифест не указывает. Вызывается один раз на пакет после того, как определён статус. Без этого шага тест прерывания падает при сбое на второй записи: в блокноте остаётся дубль B.

```rust
let kept = self.manifest.packages.get(name).map(|e| e.source_id.clone());
let orphans: Vec<SourceId> = self
    .live
    .iter()
    .filter(|s| s.title == name && Some(&s.id) != kept.as_ref())
    .map(|s| s.id.clone())
    .collect();
for orphan in orphans {
    self.delete(&orphan)?;
}
```

#### класс `FileManifestStore` — `crates/livingdocs-core/src/manifest.rs`

```rust
pub fn save(&self, project_key: &Path, manifest: &Manifest) -> Result<(), ManifestError>
```

Файл на проект, имя — SHA-256 ключа. Отсутствующий файл — пустой манифест; повреждённый — ошибка `Corrupt`, а не сброс, чтобы битый файл не вызвал повторную заливку всех пакетов.

```rust
let temp = path.with_extension("json.tmp");
fs::create_dir_all(&self.dir)
    .and_then(|()| fs::write(&temp, json))
    .and_then(|()| fs::rename(&temp, &path))
    .map_err(|error| io_error(path, &error))
```

#### функция `notebook_freshness` — `crates/livingdocs-core/src/sync.rs`

```rust
pub fn notebook_freshness(root: &Path, store: &FileManifestStore) -> Result<Freshness, SyncError>
```

Вне git или без коммитов — `Untracked` (плашки нет). Учитываются любые коммиты, не только по документам.

```rust
Ok(match store.load(&key)?.last_sync {
    None => Freshness::NeverSynced,
    Some(LastSync { commit }) if commit.as_deref() == Some(head.as_str()) => {
        Freshness::UpToDate
    }
    Some(_) => Freshness::Stale,
})
```

#### хук `useStaleNotebook` — `src/SyncPanel.tsx`

```ts
function useStaleNotebook()
```

Флаг обновляет только последняя проверка: счётчик `latestCheck` отбрасывает ответы, пришедшие не по порядку, чтобы медленная проверка до синхронизации не вернула плашку после неё.

```ts
const id = ++latestCheck.current;
notebookFreshness(trimmed)
  .then((freshness) => {
    if (id === latestCheck.current) setStale(freshness.state === "stale");
  })
  .catch(() => {
    if (id === latestCheck.current) setStale(false);
  });
```

#### тест `interrupted_sync_is_completed_by_the_next_one` — `crates/livingdocs-core/tests/reconcile.rs`

```
fn interrupted_sync_is_completed_by_the_next_one()
```

`FlakyProvider` роняет k-ю запись для каждого k из 4 записей сценария «заменить B, добавить D, убрать C». После здорового прохода каждое название встречается ровно раз, id в манифесте совпадают с блокнотом, следующий проход — ноль записей.

### Затронутые модули

```mermaid
flowchart LR
  UI[SyncPanel]:::touched --> CMD[commands.rs]:::touched
  CMD --> SYNC[sync]:::touched
  SYNC --> COMP[composer]:::touched
  SYNC --> GIT[git]:::touched
  SYNC --> REC[reconcile]:::touched
  REC --> MAN[manifest]:::touched
  REC --> PROV[NotebookProvider]:::touched
  PROV --> FAKE[FakeProvider]:::touched
  classDef touched stroke-width:2px
```

### Замена пакета и точки обрыва

```mermaid
sequenceDiagram
  participant R as Reconciler
  participant P as Provider
  participant M as Manifest
  R->>P: list_sources
  R->>P: add_source(B new)
  Note over R,P: обрыв: сирота B new, чистится по названию
  R->>M: save(B → new)
  R->>P: delete_source(B old)
  Note over R,P: обрыв: сирота B old, чистится по названию
  R->>M: save(last_sync = HEAD)
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +6 −2 | термины Манифест, Итог синхронизации, Устаревший блокнот |
| `Cargo.lock` | +2 −0 | зависимости ядра |
| `Cargo.toml` | +2 −0 | workspace-зависимости `sha2`, `serde_json` |
| `crates/livingdocs-core/Cargo.toml` | +2 −0 | `sha2`, `serde_json` в ядре |
| `crates/livingdocs-core/src/composer.rs` | +11 −1 | `content_hash` в пакете, `PackageOutcome::name()` |
| `crates/livingdocs-core/src/fake_provider.rs` | +39 −0 | `delete_source`, журнал `writes()` и `WriteOp` |
| `crates/livingdocs-core/src/git.rs` | +5 −0 | `head_sha` через `rev-parse --verify` |
| `crates/livingdocs-core/src/lib.rs` | +2 −0 | модули `manifest` и приватный `reconcile` |
| `crates/livingdocs-core/src/manifest.rs` (новый) | +96 −0 | `Manifest`, `FileManifestStore`, атомарная запись |
| `crates/livingdocs-core/src/package.rs` | +14 −0 | `content_hash`, `hex_sha256` |
| `crates/livingdocs-core/src/provider.rs` | +18 −3 | `delete_source`, `SourceNotFound`, `Failed`, `Deserialize` для id |
| `crates/livingdocs-core/src/reconcile.rs` (новый) | +208 −0 | алгоритм сверки |
| `crates/livingdocs-core/src/sync.rs` | +85 −53 | статусы итога, `sync_packages`, `notebook_freshness`; без `NotebookRegistry` |
| `crates/livingdocs-core/tests/common/mod.rs` | +32 −0 | git-хелперы перенесены сюда |
| `crates/livingdocs-core/tests/composer.rs` | +33 −0 | хеш не зависит от даты и коммита |
| `crates/livingdocs-core/tests/fake_provider.rs` | +62 −2 | удаление и журнал записей |
| `crates/livingdocs-core/tests/git.rs` | +25 −25 | `head_sha`, общие хелперы |
| `crates/livingdocs-core/tests/manifest.rs` (новый) | +107 −0 | пустой, перезапуск, раздельность проектов, битый JSON |
| `crates/livingdocs-core/tests/reconcile.rs` (новый) | +565 −0 | 14 тестов сверки, включая прерывание и два регрессионных из ревью |
| `crates/livingdocs-core/tests/sync.rs` | +154 −37 | на манифесте; свежесть в 4 состояниях |
| `src-tauri/src/commands.rs` | +60 −9 | store в `AppState`, `sync_lock`, команда `notebook_freshness`, `ErrorKind::Manifest` |
| `src-tauri/src/lib.rs` | +10 −2 | манифесты в `app_data_dir()/manifests` через `setup` |
| `src/App.css` | +19 −1 | плашка, счётчик, цвета новых статусов |
| `src/SyncPanel.test.tsx` | +103 −8 | счётчик, удалённый пакет, плашка, перепроверка после синхронизации и на фокус |
| `src/SyncPanel.tsx` | +77 −6 | `tally`, `useStaleNotebook`, новые статусы |
| `src/api.ts` | +11 −2 | типы статусов, `Freshness`, `notebookFreshness` |

### Решения

#### Хеш — тело пакета без шапки
- **Почему:** шапка с датой сборки и коммитом меняется каждый раз — иначе «без изменений» невозможно
- **Отвергли:** коммит последней правки файлов (`git log -1 -- files`)
- **Риск:** в источнике остаётся шапка со старым коммитом

#### Сверка с `list_sources` вместо журнала намерений
- **Почему:** один механизм чинит обрыв, ручное удаление и потерю блокнота
- **Отвергли:** write-ahead запись pending-операций в манифест
- **Риск:** лишний вызов `list_sources` на каждую синхронизацию

#### Сироты — по названию пакета
- **Почему:** после обрыва между add и save id нового источника нигде не записан
- **Отвергли:** удалять все источники не из манифеста
- **Риск:** источник пользователя с названием нашего пакета будет удалён

#### Манифест у приложения, а не в проекте
- **Почему:** не засоряет репозиторий и не зависит от прав на папку проекта
- **Отвергли:** файл в хранилище артефактов проекта
- **Риск:** при переносе папки проекта манифест не найдётся (новый ключ)

#### Пакет с ошибкой не сдвигает коммит синхронизации (ревью)
- **Почему:** блокнот не соответствует HEAD — плашка должна оставаться
- **Отвергли:** записывать HEAD после любой завершённой синхронизации
- **Риск (закрыт):** —

#### Повреждённый манифест — ошибка, а не сброс
- **Почему:** тихий сброс заново залил бы все пакеты и оставил дубли
- **Отвергли:** считать битый файл пустым манифестом
- **Риск (закрыт):** —

### Проверка

- cargo test --workspace (main @ 7baf4f5): 61 passed, exit 0
- vitest (main @ 7baf4f5): 12 / 12
- cargo clippy -D warnings (workspace): exit 0
- tsc --noEmit: exit 0
- Ручная проверка tauri dev (DemoProject): 4 / 4 сценария
- /review (Standards + Spec, sonnet): 0 жёстких; 2 пробела spec исправлены

Первый прогон vitest на main упал на старте worker под нагрузкой cargo; повтор в тишине — 12 / 12.

### Коммиты

- `15dd33a` Add hash manifest and notebook freshness
- `7baf4f5` Extract reconciler into its own module

### Ход сессии

1. **Выбор.** Взят 005 вместо 004: убирает дубли источников и разблокирует 006 и 009.
2. **Дизайн.** Раунд из 10 решений; «План» из 16 шагов записан в тикет.
3. **Инцидент.** Параллельная сессия 004 переключила ветку в том же checkout; работа перенесена в worktree `D:\LivingDocs-005` через stash по путям.
4. **TDD.** RED через `todo!()`-скелеты, затем GREEN по шагам: провайдер, хеш, манифест, сверка, свежесть, Tauri, UI.
5. **Доказательство теста.** Тест прерывания прошёл сразу; без удаления сирот упал на `fail_at=2` — тест признан рабочим.
6. **Ручная проверка.** Четыре сценария в запущенном окне на одноразовом git-проекте.
7. **Ревью.** Standards — 11 оценочных; Spec — 3 пробела, два исправлены с регрессионными тестами.
8. **Завершение.** Коммит фичи и отдельный коммит рефакторинга; fast-forward в main, push, worktree удалён.

## Дальше

### Открытые вопросы

- **Rebase ветки 004.** `feat/004-doc-packages` отстаёт от main: `Package` требует `content_hash`, в ядре `sha2` и `serde_json`.
- **Следующий тикет.** 006 (реальный провайдер) и 009 (автосинхронизация по хуку Stop) разблокированы.
- **Doc-комментарий `BuildContext.commit_label`.** по-прежнему говорит «package source files» вместо «document files».
- **Путь по умолчанию в сборке.** git toplevel от cwd пуст при запуске из проводника; кандидат — запоминать последний путь.
- **Проверка боевого CSP.** нужен прогон `tauri build` через очередь и осмотр окна.
- **Ошибка свежести в окне.** повреждённый манифест при проверке свежести молча гасит плашку.

### Ссылки

- Тикет: `issues/005-hash-manifest.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
- Глоссарий: `CONTEXT.md`
