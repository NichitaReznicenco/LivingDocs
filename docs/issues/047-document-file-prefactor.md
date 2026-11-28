# 047: Общий модуль файлов документа

Status: done — исправление в том же коммите, что и тикет
Spec: ../specs/edit-model.md
Blocked by: —
Touches: core/discussion, core/draft_path
Type: AFK
Triage: ready-for-agent

**Откуда:** F-003. Модели правок нужны те же операции с файлом проекта, что и черновику документа (F-002): прочитать файл с диска, проверить путь, посчитать дифф, записать атомарно. Сейчас всё это живёт внутри модуля обсуждения. «Сделать изменение лёгким, затем сделать лёгкое изменение»: сначала выносим, потом строим правки.

**Что сделать:**
- Вынести из модуля обсуждения в общий модуль ядра:
  - чтение документа с диска: без следования ссылкам, папка и не-UTF-8 — отказ, отметка порядка байтов, хеш байтов, имя в том же регистре, что на диске;
  - атомарную запись через временный файл рядом и переименование, со связыванием нового файла, которое не затирает появившийся;
  - построчный дифф блоками «было / стало / без изменений» без окончаний строк.
- Правила пути черновика остаются там, где они есть, но становятся доступны модулю правок.
- Поведение черновика и сводки не меняется.

## Критерии приёмки

- [x] Тесты черновика, сводки и обсуждения зелёные без правок ожиданий.
- [x] Модуль обсуждения пользуется общим модулем, а не своими копиями этих операций.
- [x] `cargo clippy --workspace --all-targets -- -D warnings` — чисто.

## План

- **Base:** `main` @ `a50c8bc`, ветка `refactor/document-file`, worktree `D:\LivingDocs-047`.
- **Seams:** публичные `discussion::draft_document` и `discussion::write_draft` — их уже держат `tests/discussion_draft.rs`, `tests/discussion_summary.rs`, `tests/discussion.rs`. Префактор без нового поведения: новых тестов нет, страховка — существующие тесты без правок ожиданий и импортов. Тесты на внутренние функции нового модуля не пишутся (spec, «Решения по тестированию»): модуль правок проверит их через свои две операции.
- **Новый модуль** `crates/livingdocs-core/src/document_file.rs`, приватный (`mod document_file;`), с `pub(crate)`-операциями:
  - `read(target, typed) -> Result<Option<DocumentFile>, SyncError>` — бывший `current_document` вместе с `same_name_on_disk`; `DocumentFile { text, hash }` — бывший `CurrentDocument`;
  - `write(target, bytes, new) -> io::Result<()>` — бывший `write_document`;
  - `line_diff(before, after) -> Vec<DiffBlock>` и публичные типы `DiffBlock`, `DiffKind`. Модуль обсуждения реэкспортирует их (`pub use`), поэтому путь `discussion::DiffBlock` для тестов и Tauri не меняется.
- **Правила пути:** `draft_path::checked` и `draft_path::refusal` уже `pub(crate)`, так что модуль правок получит их как есть. Файл не переносится: тикет 053 расширит правила под срез кода, а переименование сейчас — преждевременное.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Baseline на `main` | — | `test-slot.sh -- cargo test -p livingdocs-core --test discussion --test discussion_draft --test discussion_summary` → PASS |
| 2 | Перенести `DiffBlock`, `DiffKind`, `line_diff` в `document_file.rs`, в `discussion.rs` добавить `pub use` | `src/document_file.rs`, `src/discussion.rs`, `src/lib.rs` | `cargo check --workspace --tests` → OK |
| 3 | Перенести `current_document` + `same_name_on_disk` + `BYTE_ORDER_MARK` как `document_file::read` | `src/document_file.rs`, `src/discussion.rs` | `cargo check --workspace --tests` → OK |
| 4 | Перенести `write_document` как `document_file::write`; убрать неиспользуемые импорты из `discussion.rs` | `src/document_file.rs`, `src/discussion.rs` | `cargo check --workspace --tests` → OK; три тестовых файла из шага 1 → PASS без правок |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings` → чисто; `test-slot.sh -- cargo test --workspace -j 1` → 0 failures (перед ним `livingdocs.exe` → `livingdocs.old.exe`: Stop-хук держит exe общего `target`). Фронтенд и `src/api.ts` не меняются, поэтому `npm test` не нужен.
