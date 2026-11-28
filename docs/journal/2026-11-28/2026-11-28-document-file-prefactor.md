# Общий модуль файлов документа (047)

**Дата:** 2026-11-28 · **Проект:** LivingDocs · docs/journal-document-file-prefactor · PR #66 — слит · Тикет 047 — done

- **Коммиты:** 2 (с a50c8bc)
- **Файлы:** 4
- **Строки:** +165 −130
- **Тесты:** 482 → 482 (cargo test --workspace)
- **discussion.rs:** −126 строк (ушли в document_file.rs)

## Итог

- Чтение документа с диска, атомарная запись и построчный дифф живут в отдельном модуле ядра `document_file`, а не внутри модуля обсуждения.
- Модуль правок F-003 (тикеты 048–053) получит эти операции и правила пути черновика без копирования кода.
- Поведение черновика, сводки и обсуждения не изменилось: тесты прошли без правок ожиданий и импортов.

## Гайд

### Запуск

```bash
cargo test --workspace -j 1
cargo clippy --workspace --all-targets -- -D warnings
```

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль `document_file` — — → приватный модуль ядра: `read`, `write`, `line_diff`, `DiffBlock`, `DiffKind`

**Код**

- [перенесено] `current_document` + `same_name_on_disk` — `discussion.rs` → `document_file::read`
- [перенесено] `write_document` — `discussion.rs` → `document_file::write`
- [перенесено] `line_diff`, `DiffBlock`, `DiffKind` — `discussion.rs` → `document_file`; `discussion` реэкспортирует типы через `pub use`

### Как это работает

`discussion::draft_document` читает текущий файл через `document_file::read` и строит дифф через `document_file::line_diff`; `discussion::write_draft` сверяет хеш тем же `read` и пишет через `document_file::write`. Путь по-прежнему проверяет `draft_path::checked`, отказы собирает `draft_path::refusal`.

Модуль приватный (`mod document_file;`), операции — `pub(crate)`. Типы диффа объявлены `pub` и выставлены наружу реэкспортом из `discussion`, поэтому путь `discussion::DiffBlock` в тестах и в Tauri остался прежним, а сериализация для `src/api.ts` — одна.

#### функция `read` — `crates/livingdocs-core/src/document_file.rs`

```rust
pub(crate) fn read(target: &Path, typed: &str) -> Result<Option<DocumentFile>, SyncError>
```

Смотрит на файл через `symlink_metadata`, не следуя ссылке: нет файла — `None`, папка — отказ. Затем проверяет, что имя совпадает с диском по регистру, хеширует байты и срезает BOM после проверки UTF-8.

Хеш берётся от байтов до срезания BOM, поэтому `write_draft` узнаёт любую правку файла, включая появление или пропажу отметки.

```rust
match fs::symlink_metadata(target) {
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
    Err(error) => return Err(unreadable(error)),
    Ok(metadata) if !metadata.is_file() => {
        return Err(draft_path::refusal(typed, "это не файл"));
    }
    Ok(_) => {}
}
same_name_on_disk(target, typed)?;
let bytes = fs::read(target).map_err(unreadable)?;
let hash = hex_sha256(&bytes);
```

#### функция `write` — `crates/livingdocs-core/src/document_file.rs`

```rust
pub(crate) fn write(target: &Path, bytes: &[u8], new: bool) -> io::Result<()>
```

Пишет во временный `.<name>.livingdocs.tmp` рядом. Новый файл ставится жёсткой ссылкой: если файл успел появиться, `hard_link` падает с `AlreadyExists` и ничего не затирает. Существующий заменяется `rename`. Временный файл убирается при любой ошибке.

```rust
let placed = if new {
    match fs::hard_link(&temp, target) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => fs::rename(&temp, target),
        linked => linked.and_then(|()| fs::remove_file(&temp)),
    }
} else {
    fs::rename(&temp, target)
};
```

### Затронутые модули

```mermaid
flowchart LR
  tauri[src-tauri commands] --> discussion
  discussion:::touched --> document_file:::touched
  discussion --> draft_path
  document_file --> draft_path
  document_file --> store_file
  edits[edits — 048+] -.-> document_file
  edits -.-> draft_path
  classDef touched stroke-width:2px
```
Пунктир — будущий модуль правок F-003.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/discussion.rs` | +8 −126 | свои копии операций удалены, вызовы через `document_file`, `pub use` типов диффа |
| `crates/livingdocs-core/src/document_file.rs` (новый) | +133 −0 | новый модуль: чтение, атомарная запись, построчный дифф и его типы |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | `mod document_file;` |
| `docs/issues/047-document-file-prefactor.md` | +23 −4 | раздел «План», критерии отмечены, `Status: done` |

### Решения

#### Типы диффа реэкспортируются из `discussion`
- **Почему:** Путь `discussion::DiffBlock` в тестах и Tauri не меняется; критерий тикета — тесты без правок.
- **Отвергли:** Сделать `document_file` публичным и поправить импорты в тестах и `src-tauri`.
- **Риск:** Тип видно под двумя путями внутри крейта.

#### `draft_path` не переносится и не переименовывается
- **Почему:** Правила уже `pub(crate)`; тикет 053 расширит их под срез кода, имя выбирать тогда.
- **Отвергли:** Влить правила пути в `document_file` сейчас.
- **Риск:** `document_file` зависит от `draft_path::refusal` — правила черновика и общий модуль связаны.

#### Новых тестов нет
- **Почему:** Поведение не меняется, RED не получить; spec запрещает тесты на внутренние функции модуля — модуль правок проверит их через свои две операции.
- **Отвергли:** Юнит-тесты `document_file::read` и `write`.
- **Риск:** —

### Ошибки и разборы

#### Отложить exe Stop-хука не вышло
- **Симптом:** mv: 'target/debug/livingdocs.exe' and 'target/debug/livingdocs.old.exe' are the same file
- **Причина:** Cargo кладёт `livingdocs.exe` жёсткой ссылкой на файл из `deps/`; прошлый `livingdocs.old.exe` оказался ссылкой на тот же файл.
- **Исправление:** Переименование в уникальное имя `livingdocs.old-<время>.exe`.
- **Урок:** Отложенный exe называть с меткой времени, а не постоянным `livingdocs.old.exe`.

### Проверка

- baseline discussion* (main a50c8bc): 59 / 59
- cargo check --workspace --tests: ok
- cargo fmt --check: ok
- cargo clippy -D warnings: ok
- cargo test --workspace -j 1 (#66): 482 / 482
- renumber.mjs --check: ok

Ревью не проводилось: перенос кода без изменения логики под зелёными тестами.

### Коммиты

- `bfbfeee` ♻️ [#document-file-prefactor] Move document file operations out of discussion
- `f008f9e` 🔀 Merge pull request #66 from NichitaReznicenco/refactor/document-file

### Ход сессии

1. **План.** Worktree `D:\LivingDocs-047` от `main` `a50c8bc`, «План» в тикете, согласован.
2. **Baseline.** Тесты обсуждения, черновика и сводки на `main` — 59 passed.
3. **Перенос.** `document_file.rs` написан, `discussion.rs` переключён на него; check, fmt, clippy чистые.
4. **Проверка.** `cargo test --workspace -j 1` — 482 passed, 0 failed.
5. **Завершение.** Коммит `bfbfeee`, PR #66 слит, `main` перемотан, worktree удалён, exe Stop-хука пересобран.

## Дальше

### Открытые вопросы

- **Тикет 048.** Предложение правок и просмотр — блокер 047 снят.
- **BOM и CRLF при записи правок.** `document_file::read` срезает BOM; тикету 050 нужно сохранить отметку и окончания строк — понадобится признак вроде `had_bom` в `DocumentFile`.
- **`refusal` в `draft_path`.** Общий модуль собирает отказы через правила черновика; при своих правилах пути у правок кода (053) — перенести `refusal` в `document_file`.

### Ссылки

- Тикет: `docs/issues/047-document-file-prefactor.md`
- Spec: `docs/specs/edit-model.md`
