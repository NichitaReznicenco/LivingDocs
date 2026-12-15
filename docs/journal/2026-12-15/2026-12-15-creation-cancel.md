# Отмена создания: «стоп» на кольце этапов

**Дата:** 2026-12-15 · **Проект:** LivingDocs-089 · feat/creation-cancel · Тикет 089 — done · Живая проба отмены подкаста — не сделана

- **Коммиты:** 0 (с 84dfa1c)
- **Файлы:** 29
- **Строки:** +1454 −169
- **Rust-тесты:** 926 → 947 (cargo test --workspace -j 1)
- **Тесты окна:** 502 → 508 (vitest)
- **Находки ревью:** 4 → 1 открыта (/code-review high)

## Итог

- На карточке «создаётся…» внутри кольца этапов — кнопка «Остановить создание»: видна при наведении и фокусе, останавливает без вопроса.
- Отмена работает у медиа, сводки, черновика и сверки; сверку можно остановить и посреди синхронизации.
- У медиа начатый артефакт удаляется из блокнота; готовый, на этапе «сохранение», остаётся, и лента об этом говорит.
- Лента показывает «Создание отменено» на 5 секунд, а не ошибку.
- Все вызовы `notebooklm` идут в job-объекте: отмена гасит и Python под лаунчером.

## Гайд

### Запуск

```bash
npx vite --port 1431 --strictPort
npm run tauri dev
```

### Проверить по шагам

1. Нажать «Видео» — навести на иконку карточки «создаётся…»: внутри кольца квадратная кнопка «стоп».
2. Нажать её — карточка пропадает, в ленте «Создание отменено».
3. Запустить подкаст и остановить на «сохранении» — «Создание отменено, подкаст остался в блокноте».
4. «Сводка» → «стоп» — ожидание в чате исчезает, файл сводки не создаётся.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Карточка «создаётся…» | только ждать конца | «стоп» при наведении и фокусе |
| Медиа на «генерации» | — | ожидание прервано, артефакт удалён из блокнота |
| Медиа на «сохранении» | — | скачивание прервано, артефакт остаётся в блокноте |
| Сверка | «Отменить» вне рамок spec | останавливается на любом этапе, отчёт не сохраняется |

### Ограничения

- Сводку и черновик нельзя остановить после перезагрузки окна или смены чата: их карточка «создаётся…» не подхватывается.
- Влияние `artifact delete` на лимит генерации не проверено живьём.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `ProcessRunner` — `wait_with_output()` без отмены → через `BoundedRunner` в job-объекте, с `Cancel`, лимит 24 ч
- [новое] `ProviderError::Cancelled { started }`, `StartedArtifact` — — → отмена отличается от сбоя и несёт начатый артефакт
- [новое] `MediaGenerator::discard`, `media::discard_leftover`, `Leftover` — — → уборка начатого артефакта после отмены
- [новое] Команда `cancel_creation`, `ErrorKind::Cancelled` — отменить можно было только правки Claude Code → по проекту и виду: медиа, сводка, черновик, сверка

**Код**

- [новое] Реестр `creations` в `AppState` — — → список `Cancel` на (проект, вид), `drop` убирает свой
- [изменено] `project_media` — одна попытка удалить `.part` → повторы до 3 с
- [изменено] `CreatingCard`, `ActionSet` — без управления → `stop` и `notice`
- [изменено] Spec анализа — «Кнопка „Отменить“ анализ» вне рамок → снято, запись в «Примечаниях»

### Как это работает

Отмена — на границе процесса: `Cancel` гасит дерево процессов `notebooklm`, ядро видит `ProviderError::Cancelled` как любую ошибку и ничего не сохраняет — отчёт, сводка и медиа пишутся только в конце. Поэтому почти вся логика — в `ProcessRunner`, реестре `AppState` и окне.

Медиа знает больше: `generate` помечает отмену id артефакта и тем, успел ли он стать готовым. Уборку ведёт `AppState` уже свежим провайдером — отменённый `Cancel` не дал бы вызвать `artifact delete`.

Окно получает отмену как `kind: "cancelled"` с текстом и показывает его уведомлением ленты; «стоп» живёт в `Creating.stop`, уведомление чата — в `ActionSet.notice`.

#### функция `begun` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn begun(error: ProviderError, artifact: &str, ready: bool) -> ProviderError
```

Отмена на `artifact wait` — артефакт начат, не готов; на `download` — готов. До возврата `generate` id нет, `started` остаётся `None`.

```rust
match error {
    ProviderError::Cancelled { .. } => ProviderError::Cancelled {
        started: Some(StartedArtifact {
            id: artifact.to_string(),
            ready,
        }),
    },
    other => other,
}
```

#### функция `discard_leftover` — `crates/livingdocs-core/src/media.rs`

```
pub fn discard_leftover(root: &Path, provider: &dyn NotebookProvider, manifests: &FileManifestStore, started: Option<&StartedArtifact>) -> Leftover
```

Готовый артефакт не трогает (Р2 Б), неизвестный — не может; иначе удаляет из блокнота проекта и возвращает причину сбоя для текста ленты.

#### тип `CreationMark` — `src-tauri/src/commands.rs`

```
struct CreationMark<'a> { creations: &'a Mutex<Creations>, key: (PathBuf, CreationKind), cancel: Cancel }
```

На ключ — список `Cancel`: второе создание того же вида (отказ «занято» или другое окно) не затирает и не удаляет чужой. `drop` убирает свой по `Cancel::is` (`Arc::ptr_eq`).

#### функция `remove_partial` — `crates/livingdocs-core/src/media.rs`

```
fn remove_partial(partial: &Path)
```

`TerminateJobObject` асинхронен: Python ещё мгновение держит `.part` без `FILE_SHARE_DELETE`. До 30 попыток по 100 мс; нет файла — сразу выход.

### Отмена медиа

```mermaid
sequenceDiagram
  participant W as Окно
  participant A as AppState
  participant R as ProcessRunner
  participant M as media
  W->>A: podcast(root)
  A->>R: generate / artifact wait (Cancel)
  W->>A: cancel_creation(root, media)
  A->>R: Cancel → TerminateJobObject
  R-->>A: Cancelled { started: id, ready }
  A->>M: discard_leftover (свежий провайдер)
  M-->>A: Leftover
  A-->>W: cancelled + текст
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/bounded_process.rs` | +5 −0 | `Cancel::is` |
| `crates/livingdocs-core/src/fake_provider.rs` | +5 −0 | `discard` |
| `crates/livingdocs-core/src/media.rs` | +61 −3 | `Leftover`, `discard_leftover`, `remove_partial` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +83 −54 | `ProcessRunner` через `BoundedRunner`, `begun`, `discard` |
| `crates/livingdocs-core/src/provider.rs` | +17 −0 | `Cancelled`, `StartedArtifact`, `MediaGenerator::discard` |
| `crates/livingdocs-core/src/recovering.rs` | +5 −0 | `discard` через ремонт входа |
| `crates/livingdocs-core/tests/analysis.rs` | +22 −0 | отменённая сверка без отчёта |
| `crates/livingdocs-core/tests/common/scripted_cli.rs` | +14 −5 | ответ-ошибка, `cancelled()` |
| `crates/livingdocs-core/tests/common/scripted_notebook.rs` | +17 −1 | `cancelled`, `cancelled_from` |
| `crates/livingdocs-core/tests/discussion_draft.rs` | +22 −0 | отменённый черновик |
| `crates/livingdocs-core/tests/discussion_summary.rs` | +23 −0 | отменённая сводка |
| `crates/livingdocs-core/tests/fixtures/notebooklm/40-artifact-delete.json` (новый) | +4 −0 | ответ `artifact delete --json` |
| `crates/livingdocs-core/tests/media.rs` | +215 −2 | отмена без файлов, `Leftover`, удерживаемый `.part` |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +140 −2 | отмена процесса, этапы, `discard` |
| `docs/architecture.md` | +4 −4 | отмена в `provider`, `notebooklm_provider`, `media`, ошибках команд |
| `docs/issues/089-creation-cancel.md` | +118 −16 | бриф, план, критерии, итоги |
| `docs/specs/mismatch-analysis.md` | +1 −1 | снято «Отменить» из «Вне рамок» |
| `src-tauri/src/commands.rs` | +325 −51 | реестр, `cancel_creation`, `with_provider_stopped_by`, уборка медиа, `ErrorKind::Cancelled`, тесты |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды |
| `src/App.css` | +41 −0 | «стоп», уведомление |
| `src/ChatPanel.test.tsx` | +31 −1 | «стоп» черновика; `creating` с `stop` |
| `src/ChatPanel.tsx` | +30 −7 | «стоп» сводки, черновика, сверки; отмена не ошибка |
| `src/CreatingCard.tsx` | +7 −1 | кнопка «стоп» |
| `src/FeedPanel.test.tsx` | +116 −0 | «стоп» медиа, тексты, смена проекта, resumed |
| `src/FeedPanel.tsx` | +54 −6 | «стоп» медиа по своему проекту, уведомление |
| `src/Shell.test.tsx` | +23 −0 | «стоп» сводки из ленты |
| `src/api.ts` | +12 −0 | `cancelCreation`, `CreationKind`, вид `cancelled` |
| `src/dev/browserBackend.ts` | +48 −11 | прерываемые этапы и `cancel_creation` |
| `src/feedActions.ts` | +10 −4 | `Creating.stop`, `ActionSet.notice`, `NOTICE_MS` |

### Решения

#### Живая проба — в конце (Р1 Б)
- **Почему:** `artifact delete` нужен при любом её исходе
- **Отвергли:** проба до реализации — тратит лимит при любом решении
- **Риск:** —

#### На «сохранении» артефакт остаётся (Р2 Б)
- **Почему:** результат готов и оплачен лимитом
- **Отвергли:** удалять и его; не показывать «стоп» на сохранении
- **Риск:** —

#### Уборка — свежим провайдером
- **Почему:** отменённый `Cancel` откажет любому вызову CLI
- **Отвергли:** исключение из отмены внутри провайдера
- **Риск:** —

#### Список `Cancel` на ключ
- **Почему:** второе создание того же вида не отнимает «стоп» у первого
- **Отвергли:** одно значение на ключ (найдено ревью)
- **Риск:** —

### Ошибки и разборы

#### Тесты «стопа» видели «resumed» до клика
- **Симптом:** expected document not to contain element, found <svg
- **Причина:** двойник `media_generating` с самого начала отвечал «идёт генерация»
- **Исправление:** `null` до старта и после отмены

#### «Стоп» не появлялся при программном фокусе
- **Симптом:** скриншот stop-on-focus без кнопки
- **Причина:** видимость через `:focus-visible`
- **Исправление:** видимость по `:focus`, обводка — по `:focus-visible`

### Проверка

- cargo fmt --check: чисто
- cargo clippy -D warnings: exit 0
- cargo test --workspace -j 1: 947 passed, 0 failed
- tsc --noEmit: exit 0
- vitest: 508 / 508
- Приёмка в браузере: «стоп», уведомления, светлая и тёмная
- /code-review high: 3 исправлены, 1 вынесена
- Живая проба Gemini Notebook: не сделана

### Ход сессии

1. **Бриф.** Р1 Б, Р2 Б; бриф в тикете, как в 085.
2. **Ядро.** `ProcessRunner` с `Cancel`, этапы отмены, `discard`, `discard_leftover`.
3. **Tauri.** Реестр, `cancel_creation`, уборка медиа, тексты.
4. **Окно.** «Стоп» в кольце, уведомления, чат.
5. **Ревью.** 4 находки: 3 исправлены с тестами, 1 — отдельная задача.

## Дальше

### Открытые вопросы

- **Живая проба отмены подкаста.** подкаст в Gemini Notebook, «стоп» на «генерации»: пропал ли артефакт, вернулся ли лимит; итог — в тикет 089.
- **Сводка и черновик после перезагрузки.** команда «что создаётся в проекте» по реестру `creations` и подхват карточки «создаётся…» с «стопом».
- **PR и слияние 089.** ветка `feat/creation-cancel`; после слияния — обновить main, пересобрать `livingdocs.exe`, убрать worktree `D:\LivingDocs-089`.

### Ссылки

- Тикет: `docs/issues/089-creation-cancel.md`
- Spec: `docs/specs/mismatch-analysis.md`
