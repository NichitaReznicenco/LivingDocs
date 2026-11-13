# 005: Манифест хешей и статус свежести

Status: done
Blocked by: issues/003-first-sync-tracer.md

**Что сделать:** синхронизация становится инкрементальной. Манифест хранит хеш содержимого каждого пакета и id соответствующего источника в блокноте. Повторная синхронизация без изменений ничего не трогает. Изменённый пакет заменяется: старый источник удаляется, новый добавляется. Пакет, которого больше нет, удаляется из блокнота. UI показывает итог и предупреждает, если в репозитории есть коммиты новее последней синхронизации.

**На демо:** «изменено 1, без изменений 4» после правки одного ADR; плашка «блокнот устарел» после нового коммита.

## Критерии приёмки

- [x] Повторная синхронизация без изменений не вызывает у провайдера ни одной операции записи; это проверено тестом на фейковом провайдере.
- [x] Изменённый пакет заменяется ровно один раз, остальные не трогаются.
- [x] Удалённый пакет удаляется из блокнота и из манифеста.
- [x] Манифест переживает перезапуск приложения.
- [x] Если синхронизация прервалась посередине, следующая доводит блокнот до согласованного состояния.
- [x] UI показывает число изменённых и неизменённых пакетов и предупреждение о свежести.

## Решения (раунд 1, 2026-11-08)

1. Хеш — SHA-256 (`sha2`) от тела пакета без шапки; при неизменном теле шапка источника остаётся со старым коммитом.
2. Манифест — `<app data>/manifests/<sha256 канонического пути>.json`, по файлу на проект; атомарная запись (tmp + rename) после каждой записи у провайдера; заменяет `NotebookRegistry`.
3. `NotebookProvider::delete_source` + `ProviderError::SourceNotFound`; `FakeProvider::writes()` — журнал операций записи.
4. Сверка через `list_sources`: пропавший из блокнота источник заливается заново; источник с именем нашего пакета и id не из манифеста — сирота, удаляется; чужие названия не трогаются.
5. Блокнот из манифеста не найден → новый блокнот, записи о пакетах сбрасываются, всё заливается.
6. «Пропущен» при наличии записи → источник удаляется (`removed`); «ошибка» → старый источник остаётся.
7. Статусы итога: `added` / `replaced` / `unchanged` / `removed` / `skipped` / `failed`; в UI строка-счётчик по ненулевым.
8. Свежесть: HEAD sha успешной синхронизации в манифесте; команда `notebook_freshness`; UI проверяет при загрузке, после синхронизации и при фокусе окна; учитываются любые коммиты.
9. Seams — ниже. Ветка `feat/005-hash-manifest`.
10. (ревью, 2026-11-09) При хотя бы одном `failed` HEAD в манифест не пишется — блокнот остаётся «устаревшим», пока сбой не починен. Сброс из-за потерянного блокнота обнуляет весь манифест, включая `last_sync`.
11. (ревью) `AppState::sync_lock` в Tauri сериализует синхронизации: две одновременные гонялись бы за манифест (раньше эту роль играл мьютекс `NotebookRegistry`). Ошибка проверки свежести в UI молча гасит плашку — принято, ошибка манифеста видна при синхронизации.
12. Работа шла в worktree `D:\LivingDocs-005`: параллельная сессия взяла 004 в том же checkout.

## План
- **Base:** `main` @ `f27ae44` → ветка `feat/005-hash-manifest`
- **Seams:**
  - `NotebookProvider` / `FakeProvider` (`delete_source`, `writes()`);
  - `composer::compose` → `Package.content_hash`;
  - `manifest::FileManifestStore` (`load` / `save` по ключу-корню);
  - `sync::sync_packages(target, outcomes, provider, store)` — сверка на произвольном наборе пакетов;
  - `sync::sync_project(root, provider, store, built_at)` — интеграция с файлами и git;
  - `sync::notebook_freshness(root, store)` + `git::head_sha`;
  - `CommandError` (Tauri) — `From<SyncError>`;
  - `SyncPanel` (vitest + `mockIPC`).
- **RED в Rust:** новый API сначала появляется скелетом с `todo!()`, чтобы тест компилировался и падал паникой `not yet implemented` или на ассерте, а не на компиляции.
- **Синхронизация (алгоритм):** загрузить манифест → `list_sources` (`NotebookNotFound` → сброс) → по каждому пакету: `Ready` с тем же хешем и живым источником = `unchanged`; иначе `add_source` → save → `delete_source(старый)` → save (`added` / `replaced`); `Skipped` с записью → delete → `removed`; `Failed` → источник не трогается. Записи манифеста без пакета → delete → `removed`. Сироты по названиям (пакеты ∪ манифест) удаляются. В конце — `last_sync.commit = HEAD` → save. Блокнот создаётся лениво, только если есть что заливать.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Ветка; `sha2`, `serde_json` в workspace и core; термин «Итог синхронизации» в `CONTEXT.md` под новые статусы | `Cargo.toml`, `crates/livingdocs-core/Cargo.toml`, `CONTEXT.md` | `cargo check -p livingdocs-core` → OK |
| 1 | Тесты: `delete_source` убирает источник; неизвестный → `SourceNotFound`; `writes()` пишет `CreateNotebook`/`AddSource`/`DeleteSource` по порядку | `tests/fake_provider.rs`; скелет в `src/provider.rs`, `src/fake_provider.rs`; `UnreachableProvider` в `tests/sync.rs` | `cargo test -p livingdocs-core --test fake_provider` → FAIL: `not yet implemented` |
| 2 | Реализация `delete_source` и журнала записей | `src/fake_provider.rs` | то же → PASS |
| 3 | Тест: `content_hash` глоссария не зависит от `built_at` и метки коммита и равен литералу SHA-256 тела (литерал — из `Get-FileHash`) | `tests/composer.rs`; скелет `Package.content_hash` = `""` | `--test composer` → FAIL: `assertion left == right` (пустой хеш) |
| 4 | `package::content_hash(body)` через `sha2`, заполнение в компоновщике | `src/package.rs`, `src/composer.rs` | то же → PASS |
| 5 | Тесты манифеста: нет файла → пустой; save → load новым store на ту же папку → равны (перезапуск); разные корни → разные файлы; битый JSON → `ManifestError::Corrupt` | `tests/manifest.rs`; скелет `src/manifest.rs`, `src/lib.rs` | `--test manifest` → FAIL: `not yet implemented` |
| 6 | `FileManifestStore`: JSON (`BTreeMap` для стабильного порядка), имя файла — sha256 ключа, tmp + rename | `src/manifest.rs` | то же → PASS |
| 7 | Тесты сверки `sync_packages` на 3–5 пакетах: первый проход → все `added`, один блокнот; повтор → `writes()` пуст, все `unchanged`; правка одного → ровно `[AddSource, DeleteSource(старый)]`, итог «replaced 1, unchanged N−1»; пакет исчез → удалён из блокнота и манифеста; `Skipped` с записью → `removed`; `Failed` с записью → источник жив; новый store на ту же папку → ноль записей; новый `FakeProvider` (блокнот пропал) → новый блокнот, всё `added`; источник удалён вручную → заливается заново; чужой источник «Мои заметки» не трогается | `tests/reconcile.rs`; скелет `sync_packages` с `todo!()` | `--test reconcile` → FAIL: `not yet implemented` |
| 8 | Реализация сверки по алгоритму; `NotebookRegistry` удаляется; `SyncError::Manifest` | `src/sync.rs` | то же → PASS |
| 9 | Тест прерывания: для каждого k провайдер-обёртка падает на k-й записи синхронизации с правкой; затем здоровый проход → каждое название пакета ровно один раз, id в манифесте = id в блокноте, содержимое последнее | `tests/reconcile.rs` | `--test reconcile` → ожидаю PASS сразу (поведение заложено в шаге 8); доказательство — временно отключить удаление сирот → FAIL: «название встречается 2 раза», вернуть → PASS |
| 10 | `sync_project` на store: тест «повторная синхронизация — один источник» вместо `repeated_sync_duplicates…`; остальные тесты переводятся на store | `tests/sync.rs`, `src/sync.rs` | `--test sync` → FAIL (старое дублирование) → PASS |
| 11 | Тесты свежести: вне git → `untracked`; не синхронизирован → `never_synced`; после синхронизации → `up_to_date`; новый коммит → `stale`. Git-хелперы — в `tests/common` | `tests/sync.rs`, `tests/common/mod.rs`, `tests/git.rs`; скелет `notebook_freshness`, `git::head_sha` | → FAIL: `not yet implemented` |
| 12 | `git::head_sha` (rev-parse HEAD, тот же безопасный `git_output`), `notebook_freshness` | `src/git.rs`, `src/sync.rs` | → PASS |
| 13 | Tauri: тест `CommandError` для `SyncError::Manifest` → `kind: "manifest"`; `AppState` со store из `app_data_dir()/manifests` в `setup`; команда `notebook_freshness` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | `cargo test -p livingdocs` → FAIL → PASS |
| 14 | Vitest: счётчик «изменено 1, без изменений 4»; `removed` в списке с причиной; плашка «Блокнот устарел…» при `stale`, нет плашки при `up_to_date`; повторная проверка после синхронизации и при `focus` окна | `src/SyncPanel.test.tsx` | `npx vitest run` → FAIL: нет текста счётчика/плашки |
| 15 | Типы и команда в `api.ts`, счётчик и плашка в `SyncPanel.tsx`, стили | `src/api.ts`, `src/SyncPanel.tsx`, `src/App.css` | `npx vitest run` → PASS; `npx tsc --noEmit` → 0 ошибок |

**Итоговая проверка:** `bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace` → 0 failures; `cargo clippy --workspace --all-targets -- -D warnings` → чисто; `npx vitest run` → 0 failures; `npm run tauri dev` вручную: синхронизация LivingDocs → «добавлено 1», повтор → «без изменений 1», правка `CONTEXT.md` → «изменено 1», новый коммит → плашка «Блокнот устарел».

**Известное ограничение:** сбой между `create_notebook` и сохранением манифеста оставляет пустой блокнот-сироту (окно — одна запись на диск).
