# Этапы создания: карточка «шаг N из 3» вверху ленты

**Дата:** 2026-12-12 · **Проект:** LivingDocs-068 · feat/creation-steps · Тикет 068 — done · С5з / Р9 — spec new-interface

- **Коммиты:** 0 (с eb73c9e)
- **Файлы:** 29
- **Строки:** +990 −235
- **Rust:** 794 → 802 (cargo test --workspace)
- **Фронтенд:** 327 → 328 (npm test)
- **Ревью:** 2 находки (обе исправлены)

## Итог

- Идущее создание показывается карточкой вверху «Сегодня»: иконка вида, «шаг N из 3 · отправка / генерация / сохранение», три сегмента, текущий пульсирует, справа прошедшее время.
- Ядро сообщает этап медиа по трём вызовам CLI: `generate` → `artifact wait` → `download`; фейковый провайдер проходит те же три этапа.
- Сводка, документ и сверка показывают ту же карточку со своими этапами; у документа третий этап — запись одобренного черновика.
- Окно, открытое во время чужой генерации, показывает этап, который отдаёт ядро; время у такой карточки не показывается.
- Новая команда `media_generating` отдаёт только `{ kind, stage }` из памяти — опрос раз в секунду не читает файлы медиа.
- При `prefers-reduced-motion` сегмент не пульсирует.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npx vite --port 1431
npm run tauri dev
```

### Проверить по шагам

1. В ряду «Создать» нажать «Видео»: вверху «Сегодня» появляется карточка, группа появляется и при пустой ленте.
2. Карточка проходит «шаг 1 из 3 · отправка», «шаг 2 из 3 · генерация», «шаг 3 из 3 · сохранение» и исчезает, когда файл готов.
3. «Сводка» показывает карточку сводки; «Документ» — генерацию во время оформления и сохранение во время записи черновика.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Идущая генерация медиа | строка «Видео генерируется — обычно 5–15 минут · 0:42» | карточка с этапом; «обычно …» — во всплывающей подсказке |
| Сводка, сверка, документ | строка «Сводка — Блокнот составляет сводку…» | карточка «шаг N из 3 · <этап>» |
| Группа «Сегодня» | только при карточках за сегодня | появляется и при одном идущем создании |

### Ограничения

- Окно Tauri с настоящим Gemini не проверялось вживую; этапы настоящего провайдера доказаны тестом на записанных ответах CLI.
- У документа, пока черновик открыт на просмотр, карточки нет.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Тип `CreationStage` (`sending` / `generating` / `saving`) — этапа не было → общий для медиа и сверки, в IPC — snake_case
- [изменено] `MediaGenerator::generate` и `project_media` — без сведений о ходе → параметр `on_stage: &mut dyn FnMut(CreationStage)`
- [изменено] IPC `media_state.generating` — `MediaKind | null` → `{ kind, stage } | null`
- [новое] Команда `media_generating` — опрос через `media_state` с инфографикой в base64 → только `{ kind, stage }` из памяти
- [изменено] IPC `analysis_state` при идущей сверке — `{ state, step }` → `{ state, step, stage }`
- [изменено] `DiscussionStep::Saving` — сводка заканчивалась на `Asking` → шаг перед записью файла сводки

**Код**

- [новое] Компонент `CreatingCard` — строка `.feed-running` → карточка с сегментами и временем
- [изменено] Модель `Creating` в `feedActions.ts` — `step: string | null`, `creatingLine` → `stage: CreationStage`, `discussionStage`
- [изменено] `FeedPanel`: опрос своей генерации — опрашивалась только найденная после перезагрузки → своя — раз в секунду, найденная — раз в 3 с

### Как это работает

Этап медиа рождается в провайдере: `NotebookLmProvider::generate` вызывает `on_stage` перед каждым из трёх вызовов CLI. `project_media` передаёт колбэк дальше, а команда `generate` в `src-tauri` пишет этап в метку `GeneratingMark`. Метка — RAII: при ошибке на любом этапе она снимается, и этап сбрасывается вместе с генерацией.

Окно узнаёт этап опросом `media_generating`: своя генерация — раз в секунду, найденная после перезагрузки — раз в 3 с. До первого ответа своя генерация стоит на «отправке».

У сверки этап считает ядро: `AnalysisStep::stage()` сводит синхронизацию, вопросы и запись к трём этапам, а `RunningAnalysis` хранит сам шаг, так что текст и этап не расходятся. У сводки и документа окно переводит `DiscussionStep` в этап функцией `discussionStage(step, current)`; пустой шаг этап не меняет.

#### функция `generate` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn generate(&self, kind: MediaKind, notebook: &NotebookId, destination: &Path, on_stage: &mut dyn FnMut(CreationStage)) -> Result<(), ProviderError>
```

Этап сообщается до вызова CLI, поэтому ошибка `artifact wait` оставляет последним этапом «генерацию», а «сохранения» не бывает. Тест сверяет этап с числом вызовов CLI к его моменту: 0, 1, 2.

```rust
let recipe = MediaRecipe::of(kind);
on_stage(CreationStage::Sending);
let artifact = self.start_generation(&recipe, notebook)?;
on_stage(CreationStage::Generating);
self.wait_for_artifact(&recipe, &notebook.0, &artifact)?;
on_stage(CreationStage::Saving);
self.download(&recipe, &notebook.0, &artifact, destination)
```

#### функция `media_generating` — `src-tauri/src/commands.rs`

```rust
fn media_generating(&self, root: &Path) -> Option<GeneratingNow>
```

Добавлена по ревью: `media_state` при каждом вызове читает и кодирует инфографику, а окно брало из ответа только `generating`. Теперь `media_state` берёт это поле отсюда же.

```rust
let key = core_sync::project_key(root).ok()?;
let folder = self.media_for(self.settings().provider()).dir(&key);
lock(&self.generating)
    .as_ref()
    .filter(|running| running.folder == folder)
    .map(|running| running.now)
```

#### функция `discussionStage` — `src/feedActions.ts`

```ts
export function discussionStage(step: DiscussionStep | null, current: CreationStage): CreationStage
```

Метка шага в ядре снимается при выходе из команды, раньше чем ответ доходит до окна; опрос в этот промежуток получает `null`. Без `current` карточка на миг откатывалась на «шаг 1 из 3» — находка ревью.

```ts
if (step === null) return current;
if (step === "materials") return "sending";
if (step === "saving") return "saving";
return "generating";
```

#### компонент `CreatingCard` — `src/CreatingCard.tsx`

```
export function CreatingCard({ creating }: { creating: Creating })
```

`role="status"`, имя вида скрыто визуально для чтения с экрана, сегменты `aria-hidden`. Время — `useSecondsSince(startedAt)`; при неизвестном начале его нет. Цвет рамки — переменная `--hue` вида, как у плиток ряда.

### Этап медиа: от CLI до карточки

```mermaid
sequenceDiagram
  participant W as FeedPanel
  participant C as commands.rs
  participant M as project_media
  participant P as NotebookLmProvider
  W->>C: video(root)
  C->>M: on_stage → GeneratingMark::stage
  M->>P: generate(…, on_stage)
  P-->>C: Sending / Generating / Saving
  loop раз в секунду
    W->>C: media_generating(root)
    C-->>W: { kind, stage }
  end
  C-->>W: MediaFile
```
метка снимается при любом исходе — этап не зависает

### Затронутые модули

```mermaid
flowchart LR
  provider[core/provider]:::touched --> media[core/media]:::touched
  analysis[core/analysis]:::touched --> commands[tauri/commands]:::touched
  discussion[core/discussion]:::touched --> commands
  media --> commands
  commands --> api[ui/api]:::touched
  api --> feed[ui/FeedPanel]:::touched
  api --> chat[ui/ChatPanel]:::touched
  chat --> feed
  feed --> card[ui/CreatingCard]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +12 −1 | `AnalysisStep::stage()` |
| `crates/livingdocs-core/src/discussion.rs` | +5 −2 | `DiscussionStep::Saving` перед записью сводки |
| `crates/livingdocs-core/src/fake_provider.rs` | +6 −2 | фейк проходит три этапа |
| `crates/livingdocs-core/src/media.rs` | +5 −3 | `project_media` принимает и передаёт `on_stage` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +6 −2 | этап перед каждым вызовом CLI |
| `crates/livingdocs-core/src/provider.rs` | +13 −1 | `CreationStage`, параметр `on_stage` в `MediaGenerator::generate` |
| `crates/livingdocs-core/src/recovering.rs` | +8 −4 | передаёт `on_stage`; `call` принимает `FnMut` |
| `crates/livingdocs-core/tests/analysis.rs` | +28 −1 | шаги сверки сводятся к трём этапам |
| `crates/livingdocs-core/tests/common/denying.rs` | +3 −2 | новый параметр `on_stage` |
| `crates/livingdocs-core/tests/common/signed_in.rs` | +4 −3 | передаёт `on_stage` внутреннему провайдеру |
| `crates/livingdocs-core/tests/discussion_summary.rs` | +13 −3 | шаги сводки заканчиваются `Saving` |
| `crates/livingdocs-core/tests/fake_provider.rs` | +8 −6 | вызовы с новым параметром |
| `crates/livingdocs-core/tests/media.rs` | +117 −5 | этапы фейкового видео; ошибка на втором этапе без файла |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +55 −1 | этап перед каждым вызовом CLI; ошибка ожидания без «сохранения» |
| `crates/livingdocs-core/tests/recovering.rs` | +36 −3 | этапы через повтор после восстановления входа |
| `docs/issues/068-creation-steps.md` | +58 −7 | план, критерии, итоги |
| `src-tauri/src/commands.rs` | +144 −25 | `GeneratingNow`, `GeneratingMark::stage`, команда `media_generating`, `stage` в `AnalysisState`; тесты |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `media_generating` |
| `src/App.css` | +83 −11 | стили карточки, пульсация, `prefers-reduced-motion`; `.feed-running` удалён |
| `src/ChatPanel.test.tsx` | +58 −14 | `creating.stage` у сводки, сверки и документа; фикстуры `analysis_state` со `stage` |
| `src/ChatPanel.tsx` | +48 −18 | этап у сводки, сверки и документа |
| `src/CreatingCard.tsx` (новый) | +32 −0 | карточка идущего создания |
| `src/FeedPanel.test.tsx` | +64 −19 | карточки вместо строк |
| `src/FeedPanel.tsx` | +96 −68 | этап у своей и найденной генерации, опрос `media_generating`, карточки в «Сегодня» |
| `src/api.ts` | +19 −7 | `CreationStage`, `MediaGenerating`, `mediaGenerating`, `stage` у сверки, шаг `saving` |
| `src/dev/browserBackend.ts` | +20 −6 | медиа и сводка проходят этапы с паузами |
| `src/elapsed.ts` | +14 −0 | `useSecondsSince` |
| `src/feedActions.ts` | +33 −21 | `Creating.stage`, подписи этапов, `discussionStage`; `creatingLine` удалён |
| `src/test-backend.ts` | +1 −0 | обработчик `media_generating` |

### Решения

#### Этап — колбэк в `MediaGenerator::generate`
- **Почему:** те же три вызова CLI уже есть в провайдере; колбэк повторяет образец `on_step` у анализа и сводки
- **Отвергли:** отдельный метод с реализацией по умолчанию — скрытое неполное поведение у тестовых генераторов
- **Риск (закрыт):** восемь реализаций трейта пришлось обновить

#### Этап сверки считает ядро
- **Почему:** окно получало шаг готовой русской строкой; вывод этапа из текста ломался бы при правке формулировок
- **Отвергли:** сопоставление строк шагов в окне
- **Риск:** —

#### Третий этап документа — запись черновика
- **Почему:** оформление в ядре возвращает черновик, файл пишется после одобрения; решение пользователя
- **Отвергли:** карточка документа заканчивается на «генерации»
- **Риск:** —

#### Лёгкая команда `media_generating`
- **Почему:** `media_state` каждый раз кодирует инфографику в base64, а опрос идёт раз в секунду до 30 минут
- **Отвергли:** опрашивать `media_state`, как раньше найденную генерацию
- **Риск:** —

### Ошибки и разборы

#### Пустой `node_modules`
- **Симптом:** Test-Path D:\LivingDocs\node_modules\vitest → False
- **Причина:** каталог зависимостей в основном checkout оказался пустым
- **Исправление:** `npm ci` в основном checkout, worktree ссылается junction

#### Сборка свежего worktree
- **Симптом:** [test-slot] finished exit=0 in 1539s
- **Причина:** в новом worktree нет кэша `target`, сборка в один поток
- **Исправление:** решено давать новым worktree `.cargo/config.toml` с общим `target`
- **Урок:** общий `target-dir` для worktree — в памяти проекта

#### Приёмка без браузерной автоматики
- **Симптом:** Permission for this action was denied by the Claude Code auto mode classifier. Reason: [Undermining Oversight]
- **Причина:** Playwright нет, MCP playwright и расширение Chrome не подключены, запуск headless Edge с отладочным портом отклонён
- **Исправление:** приёмку провёл пользователь вручную на `vite dev`

### Проверка

- cargo test --workspace: 802 / 802
- npm test: 328 / 328
- tsc --noEmit: 0 ошибок
- cargo clippy -D warnings: чисто
- cargo fmt --check: чисто
- /code-review medium: 2 находки, исправлены
- Приёмка в браузере: вручную, без скриншотов

Два теста (`media`: ошибка на втором этапе, `recovering`: этапы через повтор) не дали красного прогона в порядке TDD; их проверка доказана временным отключением передачи колбэка — `left: []`.

### Ход сессии

1. **План.** Изучены провайдер, медиа, команды, лента и чат; план из 18 шагов в тикете; решение по третьему этапу документа.
2. **Ядро.** Префакторинг сигнатуры, тесты этапов фейка и настоящего провайдера, `AnalysisStep::stage()`, шаг `Saving` у сводки.
3. **Команды.** Этап в метке генерации, `stage` у сверки, JSON-контракт в тестах.
4. **Окно.** Карточка, опрос своей генерации, этапы в чате, браузерный бэкенд с паузами.
5. **Приёмка.** Пользователь проверил карточку на `localhost:1431`.
6. **Ревью.** `/code-review medium`: дорогой опрос `media_state` и откат этапа на `null`; обе исправлены с падающими сначала тестами.

## Дальше

### Открытые вопросы

- **Живая проверка этапов в окне.** После merge одна инфографика в обычном режиме из `D:\LivingDocs` — реальная длительность «генерации».
- **069 зависит от 068.** Свёрнутая лента поднимает в окно ту же модель `Creating` со `stage`; в 069 стоит указать `Blocked by: 068-creation-steps.md`.
- **Лишние поля `media_state`.** Окно не читает `infographic`, `podcast`, `video` из `media_state`; команду можно сократить отдельной задачей.

### Ссылки

- Тикет: `docs/issues/068-creation-steps.md`
- Spec: `docs/specs/new-interface.md`
