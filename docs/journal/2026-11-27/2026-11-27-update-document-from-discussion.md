# Обновление существующего документа по итогам обсуждения

**Дата:** 2026-11-27 · **Проект:** LivingDocs · docs/journal-update-document-from-discussion · PR #60 — слит · Тикет 045 — done · /verify — PASS

- **Коммиты:** 2 (с 1a06d87)
- **Файлы:** 19
- **Строки:** +1089 −84
- **Тесты черновика:** 20 → 36 (cargo, discussion_draft)
- **Тесты Tauri:** 84 → 86 (cargo, livingdocs --lib)
- **npm test:** 146 → 150 (vitest)
- **cargo test --workspace:** 482 / 482 (после ревью)

## Итог

- «Оформить документ» переписывает **существующий** `.md` проекта: список «Существующий документ» или путь, введённый вручную.
- Блокнот получает текст файла **с диска**, а не свою копию; язык документа сохраняется, секреты и старый раздел «Источники» вырезаются.
- Просмотр существующего файла — построчный дифф «было / стало», блоки без изменений свёрнуты.
- Запись отказывает, если файл изменён, удалён или назван в другом регистре после оформления; файл не трогается.
- Предупреждения: PDF-двойник, вырезанные строки-секреты, свои числа документа в `[n]`, пометка вырезанной строки в черновике.
- Ревью `/code-review high` нашло 10 проблем: 7 исправлены с регрессионными тестами, 3 записаны в тикет.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test discussion_draft -j 1
```

### Проверить по шагам

1. Синхронизировать проект и задать в чате вопрос-другой.
2. «Оформить документ» → в списке «Существующий документ» выбрать файл (или ввести путь как на диске) → «Оформить».
3. В просмотре прочитать блоки «было» и «стало», при нужде развернуть «без изменений» и прочитать предупреждения сверху.
4. «Записать» — файл заменён целиком; «Доработать» — назад в обсуждение, следующее оформление предложит тот же путь; «Отказаться» — ничего не меняется.
5. Если файл успел измениться, запись отказывает «файл изменился после оформления — оформите заново».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| «Оформить документ» | только путь нового `.md`; существующий файл — отказ «файл уже есть» | список существующих `.md` и путь; существующий файл переписывается |
| Просмотр | новый документ целиком | новый — целиком, существующий — дифф «было / стало» |
| Запись | отказ, если файл появился | отказ, если файл появился, изменён, удалён или назван в другом регистре |
| Сноски ответа | из текста убирались все `[n]` прозы | убираются только номера источников блокнота |

### Ограничения

- Файл пишется в LF; в репо без `core.autocrlf` git покажет изменёнными все строки.
- PDF-двойник не обновляется — только предупреждение.
- Предел запроса `MAX_QUESTION_CHARS = 100_000` — заглушка до 046; текст файла входит в него.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Команда `draftable_documents` — — → `.md` из «Файлов проекта» по правилам пути 043, без согласия
- [изменено] `DocumentDraft` — path, text, base_hash, warnings → + `diff: Vec<DiffBlock>`; у существующего файла `base_hash` задан
- [изменено] `discussion::draft_document` — только новый файл → новый или существующий: текст с диска, задача «перепиши целиком»
- [удалено] `draft_path::checked_new` — отказ «файл уже есть» → существующий путь — обновление

**Код**

- [изменено] `write_draft` — хеш через `hash_on_disk` → через `current_document`: ссылки, регистр имени, UTF-8
- [новое] `citing::without_footnotes_to` — `without_footnotes` резал все `[n]` → режет только номера 1..=последний источник
- [новое] `DiffView` и список в форме — `<pre>` целиком → блоки «было / стало», `<details>` для неизменённых, `<select>` существующих
- [новое] Зависимость `similar` 2.7 — — → построчный дифф в ядре

### Как это работает

`draft_document` проверяет путь правилами 043 и читает файл через `current_document`: без следования ссылкам, с проверкой имени по регистру, BOM срезается, хеш берётся от байтов. Есть файл — запрос заканчивается задачей «перепиши целиком» и его текстом без старых «Источников» и строк-секретов; нет — прежняя задача нового документа.

Ответ блокнота теряет свой раздел «Источники», затем `with_sources` убирает сноски с номерами его источников и собирает раздел заново. `line_diff` сравнивает текущий текст и итоговый по `str::lines()` и склеивает подряд идущие изменения одного вида в блоки.

`write_draft` повторяет проверку пути и читает файл тем же `current_document`: хеш не совпал с `base_hash` — отказ. Существующий файл заменяется `rename` временного файла, новый — `hard_link`, как в 043.

Список для формы — `project_files` (компоновщик, как «Файлы проекта»), пропущенный через `draft_path::checked`: правило «куда можно оформить» одно на черновик, запись и список.

#### функция `line_diff` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn line_diff(before: &str, after: &str) -> Vec<DiffBlock>
```

Строки берутся `str::lines()`, то есть без `\n` и `\r\n`: файл из git в CRLF и ответ блокнота в LF различаются только словами. `similar` при замене отдаёт сначала удаления, потом вставки, поэтому достаточно склеивать соседние изменения одного вида.

```rust
for change in TextDiff::from_slices(&before, &after).iter_all_changes() {
    let kind = match change.tag() {
        ChangeTag::Equal => DiffKind::Unchanged,
        ChangeTag::Delete => DiffKind::Removed,
        ChangeTag::Insert => DiffKind::Added,
    };
    let line = change.value().to_string();
    match blocks.last_mut() {
        Some(last) if last.kind == kind => last.lines.push(line),
        _ => blocks.push(DiffBlock {
            kind,
            lines: vec![line],
        }),
    }
}
```

#### функция `current_document` — `crates/livingdocs-core/src/discussion.rs`

```
fn current_document(target: &Path, typed: &str) -> Result<Option<CurrentDocument>, SyncError>
```

Одна точка чтения файла для черновика и записи: `symlink_metadata` без следования ссылкам, отказ для папки и не-UTF-8, проверка имени по регистру, BOM срезается, хеш — от исходных байтов. Запись раньше читала файл своим `hash_on_disk` и проверку регистра не прошла бы.

#### функция `same_name_on_disk` — `crates/livingdocs-core/src/discussion.rs`

```rust
fn same_name_on_disk(target: &Path, typed: &str) -> Result<(), SyncError>
```

NTFS находит `store.md` по пути `Store.md`, и `rename` временного файла переименовал бы файл заказчика. Функция ищет запись папки с тем же именем без учёта регистра и отказывает, если байты имени расходятся, называя настоящее имя. Находка ревью.

```rust
match on_disk {
    Some(real) if real != name => Err(draft_path::refusal(
        typed,
        &format!(
            "на диске файл называется `{}` — введите имя так же",
            real.to_string_lossy()
        ),
    )),
    _ => Ok(()),
}
```

#### функция `without_sources` — `crates/livingdocs-core/src/discussion.rs`

```
fn without_sources(text: &str) -> String
```

Срезает хвостовой раздел `## Источники`, если после него нет другого заголовка. Применяется дважды: к тексту файла в запросе и к ответу блокнота до `with_sources`. Иначе документ, оформленный в 043, получал второй раздел, а строки старого теряли номера. Находка ревью.

#### функция `without_footnotes_to` — `crates/livingdocs-core/src/citing.rs`

```rust
pub(crate) fn without_footnotes_to(text: &str, last: u32) -> String
```

При переписывании ответ — почти весь текст заказчика, и прежний `without_footnotes` вырезал бы его собственные `[2]` или `[1-3]`. Теперь режутся только метки с номерами из `1..=last`, где `last` — наибольший номер источника ответа. Совпадение номеров остаётся возможным, поэтому при `[n]` в документе есть предупреждение.

```rust
let cited = prose_marks(text).into_iter().filter(|mark| {
    numbers_of(std::iter::once(mark.numbers), last)
        .iter()
        .any(|&number| number >= 1)
});
without_marks(text, cited.collect())
```

#### функция `pdf_twin` — `crates/livingdocs-core/src/discussion.rs`

```
fn pdf_twin(root: &Path, path: &str) -> Option<String>
```

Двойник ищется перебором папки, как у компоновщика: `is_pdf` по расширению в любом регистре и точное совпадение основы имени. Путь называется как на диске (`F-001.PDF`). `DirEntry::file_type` не следует ссылкам.

#### функция `draftable_documents` — `crates/livingdocs-core/src/discussion.rs`

```rust
pub fn draftable_documents(root: &Path, manifests: &FileManifestStore) -> Result<Vec<String>, SyncError>
```

Список строится из `project_files`, а не своим обходом `docs/`: в нём ровно то, что видно в «Файлах проекта», и ничего, что запрещают правила пути. Путь берётся нормализованным из `checked`, `BTreeSet` сортирует и убирает повторы.

```rust
let listed: BTreeSet<String> = project_files(root, manifests)?
    .into_iter()
    .flat_map(|package| package.files)
    .filter_map(|file| draft_path::checked(root, &file).ok())
    .collect();
Ok(listed.into_iter().collect())
```

#### компонент `DiffView` — `src/DraftModal.tsx`

```
function DiffView({ blocks }: { blocks: DiffBlock[] })
```

Рисует готовые блоки ядра: неизменённые — `<details>` с числом строк, «было» и «стало» — `<section aria-label>`, по которым их находят тесты. `<select>` в форме своего состояния не хранит: значение выводится из введённого пути, поэтому выбор и ручной ввод не расходятся.

### Оформление и запись существующего документа

```mermaid
sequenceDiagram
  participant W as ChatPanel / DraftModal
  participant C as commands.rs
  participant D as discussion.rs
  participant N as Блокнот
  W->>C: draftable_documents(root)
  C->>D: project_files + draft_path::checked
  D-->>W: пути .md
  W->>C: draft_document(root, path)
  C->>D: current_document (диск, регистр, хеш)
  D->>N: реплики + «перепиши целиком» + текст без «Источников»
  N-->>D: ответ со сносками
  D-->>W: text, diff, base_hash, warnings
  W->>C: write_draft(draft)
  C->>D: current_document: хеш == base_hash?
  D-->>W: записано или «файл изменился — оформите заново»
```

### Затронутые модули

```mermaid
flowchart LR
  UI[ChatPanel + DraftModal]:::touched --> API[api.ts]:::touched
  API --> CMD[commands.rs]:::touched
  CMD --> DISC[discussion.rs]:::touched
  DISC --> PATH[draft_path.rs]:::touched
  DISC --> CIT[citing.rs]:::touched
  DISC --> SEC[secrets.rs]:::touched
  DISC --> PF[project_files.rs]
  DISC --> SIM[similar]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +7 −0 | `similar` 2.7.0 |
| `Cargo.toml` | +1 −0 | зависимость `similar` в workspace |
| `crates/livingdocs-core/Cargo.toml` | +1 −0 | `similar.workspace = true` |
| `crates/livingdocs-core/src/citing.rs` | +16 −1 | `without_footnotes_to` — только сноски с номерами источников |
| `crates/livingdocs-core/src/discussion.rs` | +235 −31 | черновик существующего файла, `DiffBlock`/`DiffKind`, `line_diff`, `current_document`, `same_name_on_disk`, `without_sources`, `pdf_twin`, `draftable_documents`, предупреждения, запись через `current_document` |
| `crates/livingdocs-core/src/draft_path.rs` | +4 −16 | убран `checked_new` с отказом «файл уже есть» |
| `crates/livingdocs-core/src/secrets.rs` | +1 −1 | `REDACTED_LINE` открыт крейту для предупреждения о пометке |
| `crates/livingdocs-core/tests/discussion_draft.rs` | +435 −7 | тесты запроса с диска, диффа, CRLF, BOM, двойника, записи, списка и шесть регрессий ревью |
| `docs/architecture.md` | +2 −2 | `discussion` и команда `draftable_documents` |
| `docs/issues/045-update-document-from-discussion.md` | +53 −8 | «План», решения тикета, итоги ревью, критерии `[x]`, `Status: done` |
| `docs/specs/summary-and-discussion.md` | +3 −2 | решения 045: существующий файл, список, поле `diff` |
| `docs/user-guide.md` | +4 −2 | обновление существующего документа, PDF-двойник, предупреждения |
| `src-tauri/src/commands.rs` | +74 −1 | команда `draftable_documents`, JSON черновика с `diff` |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация команды |
| `src/App.css` | +51 −0 | стили блоков диффа и `<select>` |
| `src/ChatPanel.test.tsx` | +92 −2 | тесты списка, просмотра диффа, статуса и ошибки списка |
| `src/ChatPanel.tsx` | +53 −4 | список «Существующий документ», статус загрузки, ошибка списка, подпись «Путь документа» |
| `src/DraftModal.tsx` | +39 −4 | `DiffView`, бейдж «обновление документа», склонение «строка/строки/строк» |
| `src/api.ts` | +17 −3 | `DiffBlock`, поле `diff`, `draftableDocuments` |

### Решения

#### Дифф на `similar` по строкам без окончаний
- **Почему:** CRLF с диска и LF блокнота не дают ложных изменений; библиотека, как требует spec.
- **Отвергли:** `TextDiff::from_lines` с окончаниями строк; своё сравнение.
- **Риск:** Смена окончаний при записи в диффе не видна.

#### Список — `project_files` через правила пути 043
- **Почему:** Одно правило на черновик, запись и список; в списке то же, что в «Файлах проекта».
- **Отвергли:** Свой обход `docs/`.
- **Риск:** Полная компоновка при каждом открытии формы.

#### Без поля «текущий текст» в черновике
- **Почему:** Его несут блоки `unchanged` и `removed`; черновик целиком уходит обратно в `write_draft`.
- **Отвергли:** Отдельное поле `current`, как в spec.
- **Риск:** —

#### Из ответа режутся только номера источников блокнота
- **Почему:** При переписывании ответ — текст заказчика; его собственные `[n]` не должны пропадать.
- **Отвергли:** Резать все `[n]`, как в 043.
- **Риск:** Номер документа, совпавший со сноской, пропадёт — закрыто предупреждением.

#### Имя файла — как на диске, иначе отказ
- **Почему:** На NTFS запись под другим регистром переименовала бы файл заказчика.
- **Отвергли:** Молча подставить настоящее имя.
- **Риск:** —

#### Запись в LF
- **Почему:** Так ответил блокнот; `core.autocrlf` нормализует в git.
- **Отвергли:** Сохранять окончания строк файла.
- **Риск:** Без `autocrlf` git покажет изменёнными все строки.

### Ошибки и разборы

#### Прогон тестов снят за нехваткой памяти
- **Симптом:** process didn't exit successfully: `…discussion_draft-….exe` (exit code: 0xc0000142, STATUS_DLL_INIT_FAILED)
- **Причина:** `rust-analyzer` этой сессии держал 1.3 ГБ из 6 ГБ; тестовый exe не смог стартовать, затем фоновую оболочку сняла система.
- **Исправление:** Погашено дерево `rust-analyzer` по PID (родитель — этот `claude.exe`), прогон перезапущен с согласия пользователя.
- **Урок:** `STATUS_DLL_INIT_FAILED` у тестового exe — симптом памяти, а не кода; гасить `rust-analyzer` до первого тяжёлого прогона.

### Проверка

- cargo test --workspace -j 1 (после ревью): 482 passed, 0 failed
- npm test (после ревью): 150 / 150
- cargo clippy -D warnings (после ревью): exit 0
- cargo fmt --check, tsc --noEmit (после ревью): exit 0
- /code-review high (Opus 5.5): 10 находок: 7 исправлены, 3 записаны в тикет
- /verify (фейковый провайдер, D:\LivingDocs-045): PASS: демо 1–5 и 5 проб

Дерево merge-коммита PR #60 совпадает с `553353c`; прогоны выше относятся к нему.

### Коммиты

- `553353c` ✨ [#update-document-from-discussion] Rewrite an existing document from the discussion
- `02cd131` 🔀 Merge pull request #60 from NichitaReznicenco/feat/update-document-from-discussion

### Ход сессии

1. **План.** «План» в тикете: 15 шагов, восемь решений согласованы; baseline зелёный (cargo, 146 vitest).
2. **Ядро.** TDD: запрос с диска, дифф, PDF-двойник, запись существующего, список — каждый шаг RED → GREEN; тесты записи прошли сразу, сверку хеша построил 043.
3. **Tauri и окно.** Команда `draftable_documents`, форма со списком, `DiffView`; vitest 146 → 149.
4. **Полный прогон.** 476 Rust, 149 vitest, fmt/clippy/tsc чистые.
5. **Ревью.** `/code-review high`: 10 находок; 6 регрессионных тестов RED → GREEN плюс статус загрузки списка; итог 482 Rust, 150 vitest.
6. **/verify.** Живое окно через CDP: список из 66 путей, дифф F-002 с двойником, отказ после правки на диске, запись, пробы регистра, повторных «Источников», Esc.
7. **Завершение.** Коммит `553353c` со `Status: done`, PR #60 слит, worktree убран.

## Дальше

### Открытые вопросы

- **Тикет 046.** Живая проверка: дифф настоящей правки, просьба не писать «Источники», предел `MAX_QUESTION_CHARS`.
- **Замечания демо 045.** Одиночные пустые строки сворачиваются в плашки «без изменений · 1 строка»; список из 66 путей без поиска и групп.
- **Находки ревью 045 без исправления.** Гонка «проверка ссылки → чтение» в `current_document`; полная компоновка при открытии формы; запись в LF.

### Закрыто

- **Тикет 045** (2026-11-27)
- **PDF-двойник при новом документе** (2026-11-27)

### Ссылки

- Тикет: `docs/issues/045-update-document-from-discussion.md`
- Spec: `docs/specs/summary-and-discussion.md`
- Руководство: `docs/user-guide.md`
