# Предложение правок и просмотр (048)

**Дата:** 2026-11-28 · **Проект:** LivingDocs · docs/journal-edit-proposal-view · PR #68 — слит · Тикет 048 — done

- **Коммиты:** 2 (с 7e083dc)
- **Файлы:** 18
- **Строки:** +1895 −51
- **cargo test:** 499 → 503 (первый полный прогон → после правок ревью; `edits` — 19 тестов)
- **vitest:** 150 → 158 (`npm test`; из них `ChatPanel.test.tsx` — 82)
- **Ревью:** 9 находок (`/code-review medium`, все исправлены до коммита)

## Итог

- В обсуждении есть кнопка «Предложить правки»: модель правок получает все реплики с номерами и временное зеркало проекта без секретов и возвращает правки.
- Ядро проверяет каждую правку само: путь по правилам черновика, файл на диске, видела ли модель файл, номер реплики, пометку вырезанного секрета; прежний фрагмент должен встречаться в файле ровно один раз без различия CRLF и LF.
- Окно показывает список правок с файлом, слоем, маленьким диффом, обоснованием и номером реплики; устаревшие и отброшенные — с причиной; «Закрыть» ничего не пишет.
- Фейковая модель правок даёт годную, устаревшую и отброшенную правку на любом проекте; при Gemini Notebook команда отказывает до тикета 049.
- Зеркало удаляется при любом исходе, в том числе при ошибке модели.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Выбрать папку проекта, «Синхронизировать», задать вопрос: в обсуждении появляются две реплики.
2. Нажать «Предложить правки»: пока идёт прогон, кнопка неактивна и видно «Модель правок ищет правки…».
3. В окне — три правки: годная с диффом, устаревшая и отброшенная с причинами.
4. «Закрыть» — на диске и в обсуждении ничего не меняется.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Пустое обсуждение | — | «Предложить правки» неактивна, подпись «Предлагать правки не из чего: обсуждение пусто.» |
| Gemini Notebook | — | отказ «Настоящая модель правок появится вместе с Claude Code…» |
| Черновик и правки | — | пока открыт один, другой недоступен |

### Ограничения

- Записи правок нет — тикет 050; принятие, отмена прогона, таймаут и разрешение на отправку — 049–051.
- Правки меняют только `.md` документации заказчика и технической документации, кроме оригиналов; код — тикет 053.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль ядра `edits` — — → шов `EditModel`, `propose_edits`, типы `SuggestedEdit`, `Edit`, `EditState`, `EditProposal`
- [новое] `FakeEditModel` — — → фейковая модель правок для демо и тестов
- [новое] Команда `propose_edits`, вид ошибки `edit_model` — — → фейковая модель без разрешения; при Gemini Notebook — отказ
- [изменено] `draft_path` — отказ — готовая строка `SyncError::Refused` → `check` возвращает `PathProblem`; `checked` для черновика пишет прежние сообщения

**Код**

- [новое] `SyncError::EditModel`, `SyncError::MirrorNotBuilt` — — → ошибка модели и ошибка сборки зеркала различаются
- [рефакторинг] `remark_line`, `draftable_in`, `pdf_twin` в `discussion` — внутри `draft_request` и `draftable_documents` → `pub(crate)`, общие для черновика и правок
- [новое] `EditsModal`, кнопка в `ChatPanel` — — → список правок; `DiffView` вынесен из `DraftModal`

### Как это работает

`propose_edits` читает обсуждение (пустое — отказ, повреждённое — ошибка до модели), берёт «Файлы проекта» через `project_files` и оставляет собранные пакеты. Из них строятся и список путей, которые правкам можно менять, и зеркало: временная папка `livingdocs-mirror-*`, куда каждый не-PDF файл кладётся через `composer::read_document`, то есть с вырезанными секретами. Зеркало живёт в блоке вокруг вызова модели, `TempDir` удаляет его в `Drop` и при `?`.

Ответ модели проверяет `Run::check`: правила пути черновика (`draft_path::check`), пустой или неизменный фрагмент, пометка вырезанной строки в новом тексте, номер реплики, файл с диска, видела ли модель файл. Файл читается один раз на прогон; все правки одного файла проверяются по одному тексту, его хеш идёт в `file_hashes`.

Годная правка несёт дифф всего файла до и после замены, обрезанный до двух строк по краям; устаревшая и отброшенная — дифф только своих фрагментов. Состояние сплющено в JSON правки (`state`, `reason`), поэтому обоснование модели называется `rationale`.

#### функция `propose_edits` — `crates/livingdocs-core/src/edits.rs`

```rust
pub fn propose_edits(root: &Path, model: &dyn EditModel, manifests: &FileManifestStore, discussions: &FileDiscussionStore) -> Result<EditProposal, SyncError>
```

Один набор собранных пакетов питает и задание, и зеркало: модели не предлагается файл, которого она не видит. Это первая находка ревью — раньше список строился по всем пакетам, а зеркало по собранным.

Зеркало создаётся внутри блока и уничтожается на выходе из него, до проверки правок, — в том числе когда модель вернула ошибку.

```rust
let editable = draftable_in(root, &packages);
let request = edit_request(&discussion, &editable);
let suggested = {
    let mirror = mirror(root, &packages).map_err(SyncError::MirrorNotBuilt)?;
    model.propose(mirror.path(), &request)?
};
```

#### функция `occurrences` — `crates/livingdocs-core/src/edits.rs`

```rust
fn occurrences(text: &str, part: &str) -> usize
```

Считает и перекрывающиеся вхождения: «аа» в «ааа» — дважды, значит правка устаревшая. Сдвиг — на один символ, а не байт: шаг в байт посреди кириллицы дал бы панику на срезе `text[from..]`.

```rust
while let Some(at) = text[from..].find(part) {
    count += 1;
    let start = from + at;
    from = start + text[start..].chars().next().map_or(1, char::len_utf8);
}
```

#### функция `small_diff` — `crates/livingdocs-core/src/edits.rs`

```rust
fn small_diff(text: &str, old: &str, new: &str) -> Vec<DiffBlock>
```

Строит `line_diff` всего файла до и после единственной замены и обрезает крайние блоки «без изменений» до `CONTEXT_LINES` (2). Внутренние неизменные строки фрагмента остаются целиком.

```rust
let mut blocks = line_diff(text, &text.replacen(old, new, 1));
if let Some(first) = blocks.first_mut().filter(|b| b.kind == DiffKind::Unchanged) {
    let cut = first.lines.len().saturating_sub(CONTEXT_LINES);
    first.lines.drain(..cut);
}
if let Some(last) = blocks.last_mut().filter(|b| b.kind == DiffKind::Unchanged) {
    last.lines.truncate(CONTEXT_LINES);
}
```

#### класс `FakeEditModel` — `crates/livingdocs-core/src/fake_edit_model.rs`

```
pub struct FakeEditModel;
```

Берёт первую непустую строку первого `.md` под `docs/` зеркала (кроме оригиналов) — годная правка на любом проекте; тот же файл с отсутствующим фрагментом — устаревшая; `docs/client/originals/brief.md` — отброшенная. На LivingDocs первым оказывается `docs/README.md`: байтовая сортировка ставит `R` раньше `a`.

#### компонент `EditsModal` — `src/EditsModal.tsx`

```
export function EditsModal({ proposal, onClose }: { proposal: EditProposal; onClose: () => void })
```

Нумерованный список `EditView`: путь, слой из `LAYER_NAMES`, «Устарела: …» или «Отброшена: …», `DiffView` из `DraftModal`, обоснование и «реплика N». Esc и клик по фону закрывают, фокус возвращается.

### Затронутые модули

```mermaid
flowchart LR
  ChatPanel:::touched --> EditsModal:::touched
  EditsModal --> DraftModal:::touched
  ChatPanel --> api[api.ts]:::touched
  api --> commands[src-tauri commands]:::touched
  commands --> edits:::touched
  commands --> fake[fake_edit_model]:::touched
  edits --> discussion:::touched
  edits --> draft_path:::touched
  edits --> document_file
  edits --> project_files
  edits --> composer
  classDef touched stroke-width:2px
```

### Прогон «Предложить правки»

```mermaid
sequenceDiagram
  participant W as Окно
  participant T as propose_edits (Tauri)
  participant E as edits
  participant M as EditModel
  W->>T: propose_edits(root)
  T->>E: propose_edits(root, FakeEditModel)
  E->>E: обсуждение, собранные пакеты
  E->>E: зеркало без секретов
  E->>M: propose(mirror, request)
  M-->>E: SuggestedEdit[]
  E->>E: зеркало удалено
  E->>E: Run::check каждой правки
  E-->>W: EditProposal
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/Cargo.toml` | +1 −3 | `tempfile` из dev- в обычные зависимости |
| `crates/livingdocs-core/src/discussion.rs` | +23 −13 | `remark_line`, `draftable_in`, `pdf_twin` — `pub(crate)` |
| `crates/livingdocs-core/src/draft_path.rs` | +44 −21 | `PathProblem` и `check`; `checked` поверх него |
| `crates/livingdocs-core/src/edits.rs` (новый) | +402 −0 | новый модуль: шов, зеркало, задание, проверка правок, маленький дифф |
| `crates/livingdocs-core/src/fake_edit_model.rs` (новый) | +85 −0 | фейковая модель правок |
| `crates/livingdocs-core/src/lib.rs` | +2 −0 | модули `edits`, `fake_edit_model` |
| `crates/livingdocs-core/src/sync.rs` | +5 −0 | варианты `EditModel` и `MirrorNotBuilt` |
| `crates/livingdocs-core/src/wording.rs` | +21 −0 | `times` и `remarks` — склонения «раз» и «реплика» |
| `crates/livingdocs-core/tests/edits.rs` (новый) | +712 −0 | 19 тестов через `propose_edits` с заглушкой `EditModel` |
| `docs/issues/048-edit-proposal-view.md` | +47 −8 | «План», критерии отмечены, `Status: done` |
| `src-tauri/src/commands.rs` | +107 −1 | `AppState::propose_edits`, команда, `ErrorKind::EditModel`, два теста |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `propose_edits` |
| `src/App.css` | +54 −0 | стили списка правок |
| `src/ChatPanel.test.tsx` | +197 −0 | 8 тестов окна правок |
| `src/ChatPanel.tsx` | +75 −2 | кнопка, подпись, ожидание, ошибка; взаимная блокировка с черновиком; прогон помнит папку |
| `src/DraftModal.tsx` | +2 −2 | `DiffView` экспортирован |
| `src/EditsModal.tsx` (новый) | +80 −0 | окно списка правок |
| `src/api.ts` | +37 −1 | типы `Edit`, `EditProposal`, `proposeEdits`, вид ошибки `edit_model` |

### Решения

#### Зеркало — из «Файлов проекта» через `read_document`
- **Почему:** Allowlist, `.gitignore`, вырезание секретов и отказ от ссылок наследуются от компоновщика: модель видит ровно то, что уходит в блокнот.
- **Отвергли:** Свой обход папки для зеркала с отдельными правилами.
- **Риск:** —

#### Отказ пути — тип `PathProblem`
- **Почему:** Правки переформулируют «документ оформляется только в .md» без разбора строки; черновик сохраняет прежние сообщения.
- **Отвергли:** Срезать префикс пути и подменять текст готового `SyncError::Refused`.
- **Риск:** —

#### Обоснование — `rationale`
- **Почему:** Состояние сплющено `#[serde(flatten)]` и несёт `reason`; одноимённое поле правки затёрло бы его в JSON.
- **Отвергли:** Вложить состояние отдельным объектом — расходится с формой `PackageStanding`.
- **Риск:** —

#### Фейковая модель берёт строку из зеркала
- **Почему:** Годная правка получается на любом проекте, демо идёт на самом LivingDocs.
- **Отвергли:** Заготовленные фрагменты — на чужом проекте все правки устарели бы.
- **Риск:** —

#### Gemini Notebook — отказ `edit_model`, кнопка активна
- **Почему:** Выбор пользователя: сообщение называет, чего не хватает; тикет 049 заменит отказ на Claude Code.
- **Отвергли:** Гасить кнопку при настоящем провайдере.
- **Риск:** —

#### Файл читается один раз на прогон
- **Почему:** Все правки файла проверяются по одному тексту, хеш в предложении ему соответствует — на это опирается запись в 050.
- **Отвергли:** Читать файл заново для каждой правки.
- **Риск:** —

### Ошибки и разборы

#### Коллизия ключа `reason`
- **Симптом:** Обоснование модели и причина состояния сериализуются в один ключ `reason`
- **Причина:** `Edit` с полем `reason` и `#[serde(flatten)] state`, где `Stale { reason }` и `Refused { reason }`.
- **Исправление:** Поле переименовано в `rationale`; Tauri-тест сверяет, что `reason` и `rationale` различаются.
- **Урок:** При `#[serde(flatten)]` проверять пересечение имён полей с вариантами — serde не предупреждает.

#### Демо спросило до конца синхронизации
- **Симптом:** Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»
- **Причина:** CDP-скрипт ждал кнопку «Синхронизировать», а она меняет текст на «Синхронизация…» не сразу после клика.
- **Исправление:** Повтор: ждать возвращения «Синхронизировать» после синхронизации, затем спрашивать.
- **Урок:** Ждать в скрипте завершения действия по состоянию, которое оно выставляет, а не по исходному.

#### Новые файлы вне ревью
- **Симптом:** `/code-review` читает `git diff HEAD` — неотслеживаемые файлы в нём не видны
- **Причина:** `edits.rs`, `fake_edit_model.rs`, `tests/edits.rs`, `EditsModal.tsx` не добавлены в индекс.
- **Исправление:** `git add -N` перед запуском; ревью нашло 9 проблем именно в них.
- **Урок:** Перед `/code-review` по незакоммиченному дереву — `git add -N` новых файлов.

### Проверка

- baseline cargo test --workspace (main 7e083dc): exit 0
- baseline vitest (main 7e083dc): 150 / 150
- RED edits (до реализации): 0 / 15
- cargo test --test edits: 19 / 19
- cargo test -p livingdocs --lib: 88 / 88
- cargo test --workspace -j 1 (#68): 503 / 503
- npm test (#68): 158 / 158
- clippy -D warnings, fmt, tsc: ok
- /code-review medium: 9 находок исправлено
- демо в окне (CDP): 3 правки, «Закрыть» без записи

Вывод baseline `cargo test` был обрезан `tail`: известен код выхода, не общий счёт.

### Коммиты

- `1e3b8ba` ✨ [#edit-proposal-view] Propose edits from the discussion and list them
- `da5b2eb` 🔀 Merge pull request #68 from NichitaReznicenco/feat/edit-proposal-view

### Ход сессии

1. **План.** Worktree `D:\LivingDocs-048` от `main` `7e083dc`, «План» из 19 шагов в тикете согласован; при Gemini Notebook — отказ с подсказкой.
2. **Ядро.** 15 тестов `edits` RED, затем зеркало, задание, проверка путей и фрагментов, дифф, фейковая модель — GREEN; `discussion_draft` 36/36.
3. **Tauri.** Два теста RED, команда `propose_edits`; коллизия `reason` найдена при подготовке фикстуры окна, поле переименовано.
4. **Окно.** 4 теста RED, `EditsModal` и кнопка — 78/78, `tsc` чисто.
5. **Проверка.** `cargo test --workspace` 499/499, `npm test` 154/154; демо через CDP: три правки, «Закрыть» не меняет ни обсуждение, ни `git status`.
6. **Ревью.** `/code-review medium`: 9 находок, 8 новых тестов RED, все исправлены; 503/503 и 158/158.
7. **Завершение.** Коммит `1e3b8ba`, PR #68 слит, `main` перемотан, worktree удалён, exe Stop-хука пересобран.

## Дальше

### Открытые вопросы

- **Тикеты 049 и 050.** Claude Code CLI с разрешением и запись принятых правок — оба разблокированы и независимы.
- **Секрет в контексте диффа.** Соседние строки диффа берутся с диска: строка, похожая на секрет, видна в окне правок открытым текстом (так же, как в диффе черновика). Решить на 050 — показывать пометку вместо неё.
- **Прогон в другой папке.** Окно помнит одну папку прогона: вернувшись в папку, где прогон ещё идёт, индикатора не видно. Отмена и индикатор с временем — тикет 049.

### Закрыто

- **Тикет 048** (2026-11-28)

### Ссылки

- Тикет: `docs/issues/048-edit-proposal-view.md`
- Spec: `docs/specs/edit-model.md`
- ADR: `docs/adr/0007-edit-model-claude-code-read-only-mirror.md`
