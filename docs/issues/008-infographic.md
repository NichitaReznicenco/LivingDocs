# 008: Инфографика по кнопке

Status: done
Blocked by: issues/006-notebooklm-provider.md

**Что сделать:** кнопка «Инфографика» запускает генерацию по источникам блокнота, показывает, что генерация идёт (это минуты), скачивает готовую картинку и выводит её в окне. Генерация запускается только по запросу. Если провайдер медиа не поддерживает, кнопка скрыта. Фейковый провайдер отдаёт заготовленную картинку.

**На демо:** нажатие → прогресс → инфографика по проекту LivingDocs в окне.

## Критерии приёмки

- [x] Генерация запускается кнопкой, во время генерации повторный запуск недоступен.
- [x] Готовая картинка сохраняется локально и показывается в окне.
- [x] Ошибка или превышение лимита генерации показываются понятным текстом.
- [x] Провайдер без медиа скрывает кнопку.

## План
- **Base:** `main` @ `70af34d`; работа в worktree `D:\LivingDocs-008`, ветка `feat/008-infographic`. Перед шагом 1 — baseline `cargo test --workspace` и `npx vitest run` в worktree.
- **Seams:**
  1. `NotebookProvider::media() -> Option<&dyn MediaGenerator>` — новая способность шва, по умолчанию `None` (провайдер без медиа). `MediaGenerator::infographic(notebook, destination: &Path) -> Result<(), ProviderError>` генерирует инфографику по источникам блокнота и пишет PNG в `destination`. Тестируется на `FakeProvider` и на `NotebookLmProvider` через `ScriptedRunner` с фикстурами.
  2. `media::project_infographic(root, provider, manifests, media_store) -> Result<PathBuf, SyncError>` (новый `crates/livingdocs-core/src/media.rs`): блокнот из манифеста, генерация во временный файл, затем rename в `MediaStore`.
  3. `AppState::infographic(root)` / `AppState::media_supported()` и команды `infographic`, `media_supported` (`src-tauri`).
  4. `InfographicPanel` (UI) через `mockIPC`.
- **Решения:**
  - Реальная генерация — три вызова CLI, без `--wait` (вывод 002): `generate infographic "<описание>" --language ru -n <nb> --json` → `task_id`; `artifact wait <task_id> -n <nb> --timeout 900 --json`; `download infographic <путь> -a <task_id> --force -n <nb> --json`. Описание — константа «Ключевые понятия, архитектура и решения проекта»: живой образец 12 прошёл с похожим текстом через argv, ведущего `-` у константы нет.
  - Ошибки: `RATE_LIMITED` → новый `ProviderError::RateLimited` «Gemini Notebook исчерпал лимит генерации медиа. Попробуйте снова через несколько часов»; `GENERATION_FAILED` и неуспешный `artifact wait` (`failed`, `timeout`) → `Failed("инфографика не сгенерирована: <причина>")`; блокнот пропал → `NotSynced`, как в чате. Фикстуры `generate` без `--wait`, `RATE_LIMITED` и неуспешного `wait` собраны по исходнику `notebooklm-py 0.8.6` (`generate_cmd.py`, `artifact_cmd.py`) — живыми их не снимали. Фикстура `download` взята из образца 13.
  - Хранение: `<app data>/media/<провайдер>/<sha256 ключа проекта>/infographic.png`, по аналогии с манифестами. Хранится последняя картинка. Генерация пишет в `infographic.png.part` и переименовывает только при успехе, поэтому сбой не портит прежнюю картинку.
  - Фейковый провайдер пишет заготовленный PNG `crates/livingdocs-core/assets/fake-infographic.png` (небольшой, сгенерирован разовым скриптом на stdlib Python, сам скрипт в репо не входит). Для чужого блокнота — `NotebookNotFound`.
  - Окно получает картинку как `data:image/png;base64,…`: CSP уже разрешает `img-src data:`, asset-протокол и правка CSP не нужны. Новая зависимость `base64` в `src-tauri` (версия, которая уже есть в `Cargo.lock`).
  - Повторный запуск: в UI кнопка неактивна, пока идёт генерация. В `AppState` есть `media_lock` (`try_lock`): второй запуск сразу получает `kind: busy` «Инфографика уже генерируется». Это защита квоты (≈9% пятичасового окна за картинку) от перезагрузки окна посреди генерации.
  - Прогресс — статус «Инфографика генерируется — обычно 2–3 минуты · 0:42» со счётчиком прошедшего времени. Этапов и событий Tauri нет (YAGNI).
  - Кнопка скрыта, пока `media_supported` не ответил `true`. Ответ запрашивается заново при каждой смене провайдера.
  - Вне объёма: показ прежней картинки после перезапуска, проверка квоты через `usage` до генерации, выбор стиля и ориентации.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Worktree, ветка, baseline; PNG-заготовка; фикстуры `18-generate-infographic-started`, `19-artifact-wait-completed`, `20-artifact-wait-failed`, `21-generate-rate-limited`, `13-download-infographic` | `assets/fake-infographic.png`, `tests/fixtures/notebooklm/*.json` | `test-slot.sh -- cargo test --workspace` → exit 0; `npx vitest run` → PASS |
| 1 | Каркас: `MediaGenerator`, `media()` по умолчанию `None`, `ProviderError::RateLimited`/`MediaUnsupported`; у фейка `media()` → `Some(self)`, `infographic` → `Failed("не реализовано")`. Тесты фейка: (а) инфографика пишет PNG (сигнатура `\x89PNG`) в путь назначения; (б) чужой блокнот → `NotebookNotFound`, файла нет | `src/provider.rs`, `src/fake_provider.rs`, `tests/fake_provider.rs` | `… -p livingdocs-core --test fake_provider` → FAIL: `Failed("не реализовано")` |
| 2 | `FakeProvider::infographic` через `include_bytes!` | `src/fake_provider.rs` | PASS |
| 3 | Каркас `NotebookLmProvider::media()` → `Some(self)`, `infographic` → `Failed("не реализовано")`. Тесты: (а) три вызова с точными argv, `task_id` из `generate` идёт в `wait` и `download`, путь назначения — в `download`; (б) `RATE_LIMITED` → `RateLimited`, `wait` не вызывается; (в) `wait` неуспешен → `Failed`, в тексте «инфографика не сгенерирована», `download` не вызывается; (г) `AUTH_ERROR` → `AuthRequired` | `src/notebooklm_provider.rs`, `tests/notebooklm_provider.rs` | `… --test notebooklm_provider` → FAIL: `не реализовано` |
| 4 | `NotebookLmProvider::infographic` | `src/notebooklm_provider.rs` | PASS |
| 5 | Каркас `media.rs`: `MediaStore`, `project_infographic` → `Err(NotSynced)`. Тесты: (а) сквозной на фейке: `sync_project` → `project_infographic` → файл в `MediaStore` с PNG-сигнатурой, путь стабилен для того же проекта; (б) не синхронизирован → `NotSynced`, провайдер не вызывается; (в) провайдер упал → ошибка, прежняя картинка цела, `.part` не остаётся; (г) провайдер без медиа → `Provider(MediaUnsupported)`; (д) блокнот пропал → `NotSynced` | `src/media.rs`, `src/lib.rs`, `tests/media.rs` | `… --test media` → FAIL: (а, в, г) `NotSynced` вместо ожидаемого |
| 6 | `project_infographic` и `MediaStore` | `src/media.rs` | PASS |
| 7 | Каркас `AppState::infographic` → `internal("не реализовано")`, `media_supported` → `false`. Тесты: (а) после синхронизации на фейке ответ содержит путь в `media/fake/…` и `data_url`, начинающийся с `data:image/png;base64,iVBOR`; (б) до синхронизации → `kind: not_synced`; (в) второй запуск при занятом `media_lock` → `kind: busy`; (г) `media_supported` → `true` для фейка | `src-tauri/src/commands.rs`, `src-tauri/Cargo.toml` | `… -p livingdocs` → FAIL: `Internal` / `left: false` |
| 8 | `AppState::infographic`, `media_supported`, команды, регистрация, `ErrorKind::Busy` | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs` | PASS |
| 9 | Каркас `InfographicPanel` (возвращает `null`) и `generateInfographic`/`mediaSupported` в `api.ts`. Тесты: (а) нажатие → статус «Инфографика генерируется» и кнопка неактивна → картинка с `alt` и путь «Сохранено: …»; (б) счётчик времени идёт (fake timers: через 65 с — «1:05»); (в) ошибка лимита → текст ошибки в `role=alert`, кнопка снова активна; (г) `not_synced` → подсказка; (д) `media_supported: false` → кнопки нет; (е) пустая папка проекта → кнопка неактивна | `src/InfographicPanel.tsx`, `src/InfographicPanel.test.tsx`, `src/api.ts` | `npx vitest run src/InfographicPanel.test.tsx` → FAIL: `Unable to find role="button" name="Инфографика"` |
| 10 | `InfographicPanel`, встраивание в `SyncPanel` (получает `root` и `provider`), стили; mock в `SyncPanel.test.tsx` дополняется `media_supported` | `src/InfographicPanel.tsx`, `src/SyncPanel.tsx`, `src/SyncPanel.test.tsx`, `src/App.css` | `npx vitest run` → PASS; `npx tsc --noEmit` → 0 |
| 11 | Ручная проверка в `tauri dev`: фейк — заготовка в окне; реальный провайдер — инфографика по LivingDocs (нужен свежий `notebooklm login --browser chrome`); заодно живьём проверяем фикстуры 18/19 | — | окно показывает картинку; отклонения фикстур → правка и тест |

## Итог реализации (2026-11-09)
- Rust `cargo test --workspace` 142/0, clippy `-D warnings` чисто, rustfmt по своим файлам чисто (старые 4 огреха `fake_provider.rs` на `main` не тронуты); UI vitest 33/33, `tsc` 0.
- Ревью `/review 70af34d` (Standards + Spec, sonnet) → исправлено в этом же изменении: картинка показывается только для своей папки и не пропадает после неудачного повтора (`Kept { root, project, image }`); `.part` удаляется и при сбое `rename`; `SyncError::MediaStore` без `#[from] io::Error` (явный `map_err`). Отклонено: `notSynced` как в `ChatPanel`, шов `MediaGenerator`, третий аргумент `with_provider`. Рефакторинг (дубли в `NotebookLmProvider::infographic`, `clock` → `formatElapsed`, место `not_generated`) — отдельным коммитом.
- Отклонение от плана: `RATE_LIMITED` распознаётся в общем `classify`, текст нейтральный «Gemini Notebook исчерпал лимит генерации…», без слова «медиа», т.к. код может прийти и на вопрос чата.
- Шаг 11: фейк проверен в окне `tauri dev` через WebView2 CDP (кнопка блокируется, статус со счётчиком, картинка 640×360 и путь в `media\fake\…`); кнопка обёрнута в `.row` ради общего стиля. Реальный провайдер проверен пользователем: инфографика по `D:\LivingDocs` сгенерирована и показана (файл 4,2 МБ в `media\notebooklm\…`) — живой путь `generate` без `--wait` → `artifact wait <task_id>` → `download` подтверждён. Неуспешный `wait` (20) и `RATE_LIMITED` (21) живьём не снимались.

**Итоговая проверка:** `test-slot.sh -- cargo test --workspace` → 0 failures; `cargo clippy --workspace --all-targets -- -D warnings` → чисто; `cargo fmt --check` по изменённым файлам; `npx vitest run` → PASS; `npx tsc --noEmit` → 0; шаг 11.
