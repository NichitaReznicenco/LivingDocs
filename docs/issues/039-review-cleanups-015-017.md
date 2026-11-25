# 039: Запахи кода из ревью веток 015 и 017

Status: done
Spec: —
Blocked by: 019-review-followups-015-017.md
Touches: core/sync, core/project_files, core/provider, tauri/commands, ui/MediaPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** раздел «Чистота кода» тикета `019-review-followups-015-017.md` (`/review ed556a0`, 2026-11-10), выделен на триаже 2026-11-25. Ждёт 019: оба меняют `core/sync` и `ui/MediaPanel`.

## Бриф для агента

> *Сгенерировано ИИ при триаже.*

**Категория:** enhancement (рефакторинг, без изменения поведения)

**Кратко:** четыре мелких рефакторинга в медиа и «Файлах проекта»: именованная константа вместо голого `60`, говорящее имя состояния пакета, русский текст вне модуля шва провайдера, ветвление генерации через таблицу видов медиа.

### Сейчас

1. `formatElapsed` в панели медиа делит секунды на голое `60`.
2. `FilesState` (состояние пакета в «Файлах проекта»: в блокноте, изменён, не в блокноте, пропущен, сбой) по имени похож на «состояние файлов», хотя описывает положение пакета относительно блокнота.
3. `project_files` (список пакетов для окна, без git и сети) живёт в модуле синхронизации; `minutes_ru` (склонение «минута/минуты/минут» для текста `MediaTimedOut`) — в модуле шва провайдера, рядом с трейтами `NotebookProvider` и `MediaGenerator`.
4. `generate` в панели медиа ветвится `if (kind === "infographic") … else if (kind === "podcast") … else …` по команде и по полю состояния, хотя кнопки, подписи и время ожидания уже берутся из таблицы `KINDS`.

### Должно быть

1. Секунды в минуте — именованная константа.
2. `FilesState` переименован под смысл «где пакет относительно блокнота» (имя выбрать по `CONTEXT.md`: «Пакет», «Блокнот», «Устаревший блокнот»); сериализованные значения `state` для окна не меняются.
3. `project_files` — в модуле, который отвечает за вид проекта для окна, или остаётся в синхронизации с обоснованием в Comments; русский текст склонения — не в модуле шва провайдера (рядом с текстами ошибок или в отдельном модуле текстов).
4. Команда генерации и место хранения результата для вида медиа берутся из таблицы видов (`KINDS` или рядом), а не из цепочки `if`; новый вид медиа добавляется одной строкой таблицы, и TypeScript не даёт её пропустить (`Record<MediaKind, …>`).

### Ключевые интерфейсы

- `FilesState` и `PackageFiles.state` — новое имя типа, прежний JSON (`"state": "in_notebook" | "changed" | …`).
- `minutes_ru` — новое место; текст `ProviderError::MediaTimedOut` не меняется.
- Таблица `KINDS` в панели медиа — расширяется командой генерации и сеттером результата.

### Критерии приёмки

- [x] `cargo test --workspace -j 1`, `npm test`, `npx tsc --noEmit`, `cargo clippy --workspace --all-targets -- -D warnings` — зелёные без правки ожидаемых значений в тестах (поведение не меняется).
- [x] В панели медиа нет сравнения `kind === "…"` для выбора команды генерации.
- [x] Модуль шва провайдера не содержит русского текста склонения.
- [x] Коммиты — ♻️, по одному на пункт или один общий; без изменений поведения.

### Вне рамок

- Любые изменения текстов, IPC и вида окна.
- Пункты поведения и безопасности — тикет 019.

## План
- **Base:** `main` @ `6ec10be`; ветка `refactor/review-cleanups-015-017`, worktree `D:\LivingDocs-039`.
- **Seams:** только существующие публичные — `livingdocs_core::project_files` (`tests/project_files.rs`), `ProviderError::MediaTimedOut` как текст (`Display`, `tests/media.rs`, `src-tauri` `commands::tests`), `<MediaPanel>` (`src/MediaPanel.test.tsx`). Рефакторинг без нового поведения: RED нет; новые тесты — только характеризующие, они проходят сразу и фиксируют текст до переноса.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | `SECONDS_PER_MINUTE` вместо голого `60` в `formatElapsed` | `src/MediaPanel.tsx` | `npx vitest run src/MediaPanel.test.tsx` → PASS («1:05», «0:00») |
| 2 | `FilesState` → `PackageStanding` («где пакет относительно блокнота»); JSON `state` прежний | `crates/livingdocs-core/src/sync.rs`, `tests/project_files.rs` (только импорт и имя типа) | `cargo test -p livingdocs-core --test project_files` → PASS; `cargo test -p livingdocs --lib project_files` → PASS (JSON `"state": "in_notebook"` не тронут) |
| 3 | `project_files`, `PackageFiles`, `PackageStanding`, `notebook_state` — в новый модуль `project_files.rs` (вид проекта для окна; файл тестов уже так называется); `project_name` — `pub(crate)` в `sync` | `crates/livingdocs-core/src/{lib,sync,project_files}.rs`, `tests/project_files.rs`, `src-tauri/src/commands.rs` (только `use`) | `cargo check --workspace --tests -j 1` → exit 0; `cargo test -p livingdocs-core --test project_files` → PASS |
| 4a | Характеризующий тест текста таймаута: 1 минуту, 3 минуты, 11 минут, 21 минуту, 45 минут; вид — инфографику, подкаст, видео | `crates/livingdocs-core/tests/media.rs` | `cargo test -p livingdocs-core --test media media_timeout_text` → PASS сразу (на старом коде) |
| 4b | `minutes_ru` и падеж `accusative` — в `wording.rs` (`pub(crate)`, тексты склонения); `ProviderError::MediaTimedOut` зовёт их оттуда | `crates/livingdocs-core/src/{lib,provider,wording}.rs` | тот же тест → PASS; `cargo test -p livingdocs --lib media_not_generated` → PASS |
| 5 | Таблица `KINDS` в `MediaPanel` получает `generate`; три `useState` (`image`/`podcast`/`video`) → одна запись `kept: { [K in MediaKind]: Kept<MediaItem[K]> \| null }`; `generate(kind)` без `if (kind === …)` | `src/MediaPanel.tsx` | `npx vitest run src/MediaPanel.test.tsx` → PASS без правки тестов; `npx tsc --noEmit` → exit 0; `grep 'kind === "' src/MediaPanel.tsx` → пусто |

Коммиты — по одному ♻️ на пункт (1, 2, 3, 4a+4b, 5).

**Итоговая проверка:** `cargo test --workspace -j 1` (через очередь), `npm test`, `npx tsc --noEmit`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` → 0 failures; `git diff main -- '*.test.tsx' crates/livingdocs-core/tests src-tauri` — только импорты/имя типа и добавленный тест 4a. Ручная проверка окна не нужна: вид и IPC не меняются.
