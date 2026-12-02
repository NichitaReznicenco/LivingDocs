# Сводка через «Материалы обсуждения»

**Дата:** 2026-12-02 · **Проект:** LivingDocs-056 · Тикет 056 — закрыт · feat/summary-through-materials — ветка

- **Коммиты:** 0 (с 4a790ca)
- **Файлы:** 19
- **Строки:** +1001 −140
- **cargo test --workspace:** 573 / 573 (-j 1, --no-fail-fast, 30 целей)
- **npm test:** 181 → 182 (vitest)
- **Тесты сводки:** 23 (tests/discussion_summary.rs)
- **Находки ревью:** 6 → 4 исправлено (/code-review medium)

## Итог

- Сводка с отчётом о несоответствиях любой длины больше не отказывает: отчёт уходит в источник блокнота «Материалы обсуждения», а вопрос остаётся коротким и ссылается на него.
- Материалы загружаются заново, только если отчёт изменился или источника нет в блокноте; лишние источники с тем же названием удаляются.
- Обычный вопрос в чате и черновик документа спрашивают только по источникам пакетов: ни материалы, ни источники, добавленные вручную, в ответ не попадают.
- Синхронизация материалы не удаляет и не теряет запись о них, даже если идёт одновременно со сводкой.
- Пока материалы загружаются, окно показывает «Готовлю материалы для блокнота…», затем «Блокнот составляет сводку…».

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Нажать «Сводка» в проекте с отчётом о несоответствиях: сначала видно «Готовлю материалы для блокнота…», затем «Блокнот составляет сводку…».
2. Нажать «Сводка» ещё раз на том же отчёте: шага загрузки нет, сразу ожидание ответа.
3. В веб-версии блокнота виден источник «Материалы обсуждения» с последним отчётом; строки, похожие на секреты, в нём вырезаны.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Сводка с отчётом | отчёт вкладывается в вопрос; на настоящем проекте отказ «не помещается в один вопрос» | отчёт в «Материалах обсуждения», вопрос короткий |
| Вопрос в чате | по всем источникам блокнота | только по источникам пакетов из манифеста |
| Оформить документ | по всем источникам блокнота | только по источникам пакетов |
| Ожидание сводки | «Блокнот составляет сводку…» | «Готовлю материалы для блокнота…» на время загрузки, затем прежний текст |

### Ограничения

- Сноски сводки на материалы пока показываются как сноски на источник вне проекта (тикет 058).
- После перезагрузки окна идущая сводка и её шаг не восстанавливаются.
- «Новое обсуждение» и отзыв разрешения материалы из блокнота не удаляют.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль ядра `materials` — длинный текст шёл в вопросе → `ensure` кладёт текст в один источник «Материалы обсуждения» и возвращает его id
- [изменено] `Manifest.materials` — только пакеты → ещё id и хеш материалов; старые манифесты читаются
- [изменено] Вопрос блокноту в `chat` и `draft_document` — `sources: &[]` — весь блокнот → `package_sources(&manifest)`, у сводки плюс материалы
- [изменено] `summarize_project` — отчёт в вопросе, отказ по пределу → отчёт в материалах, колбэк шага `DiscussionStep`
- [новое] Команда `discussion_step` — шаг идущей сводки по проекту: `materials`, `asking` или `null`

**Код**

- [изменено] `Reconciler::save` — сохранял свою копию манифеста целиком → берёт `materials` из хранилища при каждом сохранении
- [изменено] `ChatPanel.summarize` — опрашивает шаг раз в секунду, пока сводка ждёт ответа
- [изменено] Заглушка `Scripted` — записывает добавленные и удалённые источники и список источников у каждого вопроса

### Как это работает

`summarize_project` читает последний отчёт и, если он есть, передаёт его Markdown после `redact` в `materials::ensure`. Тот сверяет хеш текста с записью в манифесте и список источников блокнота: совпало — возвращает прежний id, иначе загружает новый источник, записывает его в заново прочитанный манифест и удаляет все прочие источники с названием «Материалы обсуждения». Затем вопрос задаётся по источникам пакетов плюс id материалов.

Сводка не берёт блокировку синхронизации. Гонку закрывают с двух сторон: `ensure` перечитывает манифест перед записью, а `Reconciler::save` берёт поле `materials` из хранилища. У полей манифеста по сути один хозяин: пакеты пишет синхронизация, материалы — сводка.

Шаг сводки идёт из ядра колбэком: «материалы» объявляет `ensure` перед загрузкой, «вопрос» — сама сводка. Tauri держит шаг в `discussion_steps` по ключу проекта, метка снимается в `Drop`. Окно опрашивает `discussion_step` из самой операции `summarize()` и меняет текст ожидания у своего хода.

#### функция `ensure` — `crates/livingdocs-core/src/materials.rs`

```rust
pub(crate) fn ensure(key: &Path, content: &str, provider: &dyn NotebookProvider, manifests: &FileManifestStore, on_upload: &mut dyn FnMut()) -> Result<SourceId, SyncError>
```

Один вход для любого действия, которому нужны материалы; 057 положит туда запись обсуждения. Уборка лишних источников идёт и на пути без загрузки: так исчезает копия, оставшаяся после неудачного удаления или гонки с синхронизацией (находка ревью).

Список источников берётся до загрузки, поэтому новый источник в нём не участвует и не может быть удалён.

```rust
let kept = match &manifest.materials {
    Some(entry)
        if entry.content_hash == hash
            && live.iter().any(|source| source.id == entry.source_id) =>
    {
        entry.source_id.clone()
    }
    _ => {
        on_upload();
        let source_id = provider
            .add_source(notebook, MATERIALS_TITLE, content)
            .map_err(lost)?;
        let mut recorded = manifests.load(key)?;
        recorded.materials = Some(MaterialsEntry {
            source_id: source_id.clone(),
            content_hash: hash,
        });
        manifests.save(key, &recorded)?;
```

#### функция `Reconciler::save` — `crates/livingdocs-core/src/reconcile.rs`

```rust
fn save(&mut self) -> Result<(), SyncError>
```

Синхронизация держит манифест, прочитанный в начале, и сохраняет его после каждой записи в блокнот. Без этой строки сводка, записавшая материалы посреди синхронизации, теряла запись, и следующая сводка загружала тот же отчёт заново.

Сброс потерянного блокнота сохраняет манифест напрямую через хранилище, поэтому материалы старого блокнота туда не возвращаются.

```rust
fn save(&mut self) -> Result<(), SyncError> {
    self.manifest.materials = self.store.load(self.key)?.materials;
    Ok(self.store.save(self.key, &self.manifest)?)
}
```

#### функция `ask_project_with` — `crates/livingdocs-core/src/chat.rs`

```rust
pub(crate) fn ask_project_with(root: &Path, question: &str, materials: Option<SourceId>, provider: &dyn NotebookProvider, store: &FileManifestStore) -> Result<ChatAnswer, SyncError>
```

Пустой список у `ask` означает весь блокнот, поэтому сужение до пакетов — единственный способ спрятать материалы от чата. Пустых пакетов здесь не бывает: `synced_notebook` раньше отвечает `NotSynced`.

```rust
let manifest = store.load(&project_key(root)?)?;
let notebook = synced_notebook(&manifest)?;
let mut sources = package_sources(&manifest);
sources.extend(materials);
```

#### функция `watchSummaryStep` — `src/ChatPanel.tsx`

```ts
function watchSummaryStep(id: number, folder: string): () => void
```

Опрос живёт внутри `summarize()` и гасится в `finally`, поэтому останавливается вместе с ответом или ошибкой. Анализ, наоборот, опрашивается эффектом и восстанавливается после перезагрузки окна; для сводки это не нужно.

```ts
function pollStep() {
  discussionStep(folder)
    .then((step) => {
      if (!stopped) setWait(id, step === "materials" ? MATERIALS_WAIT : SUMMARY_WAIT);
    })
    .catch(() => {})
    .finally(() => {
      if (!stopped) poll = setTimeout(pollStep, STEP_POLL_MS);
    });
}
```

#### тест `materials_recorded_by_a_summary_while_a_sync_runs_stay_recorded` — `crates/livingdocs-core/tests/discussion_summary.rs`

```
fn materials_recorded_by_a_summary_while_a_sync_runs_stay_recorded()
```

Обёртка `Alongside` запускает настоящую сводку внутри `add_source` синхронизации — ровно между загрузкой пакета и сохранением манифеста. Гонка воспроизводится без потоков и задержек; без фикса в `Reconciler::save` запись о материалах после синхронизации — `None`.

### Сводка с отчётом

```mermaid
sequenceDiagram
  participant W as ChatPanel
  participant T as AppState
  participant D as summarize_project
  participant M as materials::ensure
  participant N as Блокнот
  W->>T: summarize_project
  T->>D: on_step → discussion_steps
  D->>M: отчёт после redact
  M->>N: list_sources
  alt хеш совпал и источник есть
    M-->>D: прежний id
  else
    M->>T: шаг materials
    M->>N: add_source «Материалы обсуждения»
    M->>N: delete_source лишних
    M-->>D: новый id
  end
  D->>T: шаг asking
  D->>N: ask(пакеты + материалы)
  loop раз в секунду
    W->>T: discussion_step
  end
  T-->>W: ответ, метка шага снята
```

### Затронутые модули

```mermaid
flowchart LR
  ChatPanel:::touched --> commands:::touched
  commands --> discussion:::touched
  discussion --> materials:::touched
  discussion --> chat:::touched
  materials --> manifest:::touched
  reconcile:::touched --> manifest
  chat --> provider
  materials --> provider
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/chat.rs` | +29 −4 | `ask_project_with` и `package_sources`: вопрос только по пакетам |
| `crates/livingdocs-core/src/discussion.rs` | +53 −25 | сводка через материалы, `DiscussionStep`, короткий вопрос; черновик по пакетам |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `materials` |
| `crates/livingdocs-core/src/manifest.rs` | +10 −0 | поле `materials` и тип `MaterialsEntry` |
| `crates/livingdocs-core/src/materials.rs` (новый) | +62 −0 | `ensure`: переиспользование, загрузка, запись в манифест, уборка лишних источников |
| `crates/livingdocs-core/src/reconcile.rs` | +6 −2 | `save` сохраняет `materials` из хранилища |
| `crates/livingdocs-core/tests/chat.rs` | +12 −11 | тест ручного источника переписан под ADR 0008; поле `materials` в литералах |
| `crates/livingdocs-core/tests/common/scripted_notebook.rs` | +64 −7 | запись добавленных и удалённых источников и источников у вопросов |
| `crates/livingdocs-core/tests/discussion.rs` | +1 −0 | поле `materials` в литерале манифеста |
| `crates/livingdocs-core/tests/discussion_summary.rs` | +492 −57 | тесты материалов, шагов, источников вопроса, гонки с синхронизацией |
| `crates/livingdocs-core/tests/manifest.rs` | +1 −0 | поле `materials` в литерале манифеста |
| `docs/architecture.md` | +9 −7 | модуль `materials`, шаг сводки, вопрос по пакетам |
| `docs/issues/056-summary-through-materials.md` | +43 −10 | план, критерии отмечены, `Status: done` |
| `docs/user-guide.md` | +2 −2 | материалы обсуждения в описании сводки и чата |
| `src-tauri/src/commands.rs` | +110 −4 | `discussion_steps`, `DiscussionStepMark`, команда `discussion_step`, тесты |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `discussion_step` |
| `src/ChatPanel.test.tsx` | +49 −0 | тест смены шага ожидания сводки |
| `src/ChatPanel.tsx` | +44 −10 | `watchSummaryStep`, текст «Готовлю материалы для блокнота…», `STEP_POLL_MS` |
| `src/api.ts` | +12 −1 | `DiscussionStep`, `discussionStep` |

### Решения

#### Сводка без блокировки синхронизации
- **Почему:** Как в spec: сводка не должна отказывать или ждать минуты, пока идёт фоновая синхронизация.
- **Отвергли:** Брать `sync.lock` на время загрузки материалов.
- **Риск (закрыт):** Гонка за запись о материалах в манифесте; закрыта `Reconciler::save` и уборкой по названию.

#### Удалять все источники с названием материалов, кроме сохранённого
- **Почему:** Самоисцеление после прерванного прогона, неудачного удаления и гонки, по образцу уборки сирот у синхронизации.
- **Отвергли:** Удалять только источник, записанный в манифесте: сироты оставались бы в блокноте навсегда.
- **Риск:** Источник человека с тем же названием тоже будет удалён.

#### Шаг «материалы» объявляет `ensure` и только перед загрузкой
- **Почему:** Только `ensure` знает, будет ли загрузка; без неё окно сразу показывает ожидание ответа.
- **Отвергли:** Объявлять «материалы» на время сверки: текст мигал бы «ожидание → материалы → ожидание».
- **Риск:** —

#### Чат и черновик спрашивают по списку пакетов (ADR-0008)
- **Почему:** Иначе материалы с отчётом попадали бы в ответы чата и в текст черновика без привязки к файлам.
- **Отвергли:** Пустой список источников — весь блокнот.
- **Риск:** Как `notebooklm ask -s` отвечает на id пакета, удалённого в веб-версии, не проверено (059).

#### Опрос шага внутри `summarize()`
- **Почему:** Опрос гарантированно гаснет вместе с ответом, без отдельного состояния окна.
- **Отвергли:** Эффект с восстановлением после перезагрузки, как у анализа.
- **Риск:** После перезагрузки окна идущая сводка не видна.

### Ошибки и разборы

#### Прогон тестов снят из-за нехватки памяти
- **Симптом:** Background command … was stopped because the system is running low on memory
- **Причина:** rust-analyzer этой сессии (1,7–1,9 ГБ) перезапускался после каждой правки `.rs`; свободно оставалось ≈0,9 ГБ.
- **Исправление:** Останавливать дерево rust-analyzer перед каждой сборкой; `-j 1`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`.
- **Урок:** Одной остановки LSP мало: он возвращается после следующей правки `.rs`.

#### Первое ревью смотрело не то дерево
- **Симптом:** git diff origin/HEAD...HEAD пуст; в рабочем дереве изменена одна строка
- **Причина:** `/code-review medium` без пути проверил основной checkout `D:\LivingDocs`, а не worktree.
- **Исправление:** Повтор `/code-review medium D:\LivingDocs-056`.

#### Фильтр теста отсеял чужую цель
- **Симптом:** running 0 tests … 14 filtered out
- **Причина:** Фильтр `summary` в `cargo test` применился и к `--test chat`.
- **Исправление:** Повтор без фильтра.
- **Урок:** Фильтр имени действует на все выбранные цели сразу.

### Проверка

- cargo test --workspace -j 1 --no-fail-fast: 573 / 573
- npm test: 182 / 182
- cargo clippy --workspace --all-targets: 0 предупреждений
- cargo fmt --all --check: чисто
- npx tsc --noEmit: 0 ошибок
- renumber.mjs --check: номера в порядке
- /code-review medium: 6 находок: 4 исправлены, 2 отклонены

Находки 1, 2 и 4 закрыты регрессионными тестами, падавшими без фикса. Отклонены: пустые пакеты (закрыто `synced_notebook`) и пересечение двух сводок одного проекта (окно одно, кнопка заблокирована).

### Ход сессии

1. **План.** Раздел «План» в тикете, 11 шагов; решение — без блокировки синхронизации.
2. **RED ядра.** `Scripted` пишет источники; 12 из 20 тестов сводки падают на утверждениях.
3. **GREEN ядра.** Модуль `materials`, поле манифеста, сводка и чат по источникам; тест ручного источника переписан под ADR 0008.
4. **Tauri.** `discussion_step` и метка шага: RED `Null` вместо `"materials"`, затем 97 / 97.
5. **Окно.** Опрос шага в `summarize()`: RED без «Готовлю материалы…», затем 101 / 101.
6. **Ревью.** `/code-review medium` по worktree: уборка на пути без загрузки, черновик по пакетам, гонка в `Reconciler::save`, комментарии.
7. **Проверка.** Полный прогон 573 / 573, vitest 182 / 182, clippy и fmt чисты.

## Дальше

### Открытые вопросы

- **Живая проверка материалов.** Тикет 059: время загрузки, ответ `notebooklm ask -s` на id пакета, удалённого в веб-версии.
- **Медиа видят материалы.** Инфографика, подкаст и видео генерируются по всему блокноту и могут опереться на отчёт из «Материалов обсуждения».
- **Сноски сводки на материалы.** Тикет 058: привязка к строкам файла отчёта.
- **Черновик через материалы.** Тикет 057: запись обсуждения и текст документа в материалах через `materials::ensure`.

### Ссылки

- Тикет: `docs/issues/056-summary-through-materials.md`
- Spec: `docs/specs/summary-and-discussion.md`
- ADR: `docs/adr/0008-discussion-materials-source.md`
