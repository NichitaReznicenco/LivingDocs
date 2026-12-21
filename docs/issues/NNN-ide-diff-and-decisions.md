# NNN: Правки, черновик и вкладка документа как в IDE

- **Status:** in progress
- **Claimed by:** feat/ide-diff-and-decisions
- **Type:** AFK
- **Spec:** ../specs/ide-style-view.md
- **Blocked by:** NNN-ide-file-view.md
- **Touches:** core/document_file, core/edits, core/discussion_draft, tauri/commands, ui/api, ui/diff-view (новый), ui/EditsModal, ui/DraftModal, ui/DocumentTab, ui/SummaryDrawer, ui/documentSections, ui/MarkdownText (удаляется)
- **Triage:** ready-for-agent

**What to build:** предложенные правки и черновик документа показаны сравнением в одну колонку, как в IDE, а решение по правке — полосой с кнопками «Принять / Отклонить». Вкладка документа и сводка переходят на тот же отрисовщик Markdown и тот же вид сравнения, что и окно файла. Бэкенд отдаёт номера первой строки в каждом блоке разницы — это изменение типа IPC. Закрывает сценарии **С4, С4а, С4б, С5, С8, С9** spec'а (F-007: REQ-032, ACC-21).

- [x] **С4.** Сравнение в одну колонку: номер строки до и после, знак `−`/`+`, подсветка по языку файла, изменённые слова выделены ярче, неизменённые строки свёрнуты
- [x] **С4.** Под годной правкой — полоса: обоснование и метка «реплика N», кнопки-пилюли одинаковой ширины «✓ Принять» и «✕ Отклонить»; нажатая заливается и меняет подпись на «Принята» / «Отклонена»; цвет полосы слева у правки — по решению, отклонённая бледнеет; в шапке — «Принято N из M · отклонено K» и «Принять все»
- [x] **С4а.** Черновик нового файла — весь текст добавлен, с номерами строк с 1
- [x] **С4б.** Правка, пересекающаяся с принятой, — кнопки недоступны, «Пересекается с правкой N»
- [x] **С5.** Вкладка документа и сводка рисуют Markdown новым отрисовщиком; оглавление, разделы и «Правка» раздела работают, как раньше; «Изменения» — тем же видом сравнения
- [x] **С8.** Повторное нажатие снимает решение; «Принять все» принимает годные правки по порядку и пропускает пересекающуюся с уже принятой
- [x] **С9.** После записи вместо полос — итог по каждой правке; в `onWrite` уходят номера принятых и отклонённых
- [x] Ядро: правка и черновик несут `old_start`/`new_start` своего фрагмента после обрезки контекста; полный `cargo test --workspace` и `npm test` на тикете (изменён тип IPC)
- [x] Живая приёмка окна правок и вкладки документа в тестовом режиме со скриншотами

## План

- **Base:** `feat/ide-diff-and-decisions` от `f7da7ba` (поверх `feat/ide-file-view`)
- **Seams:** ядро — `DiffBlock` в `tests/edits.rs` и `tests/discussion_draft.rs` (seam 3); окно — `EditsModal` с `EditProposal` в новом `src/EditsModal.test.tsx` (seam 2), `DraftModal` в новом `src/DraftModal.test.tsx`, `DocumentTab` (регрессия + один новый тест С5); регрессия — `ChatPanel.test.tsx`, `Shell.test.tsx`

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Поля `old_start`/`new_start` в `DiffBlock` пока нулями (чтобы тесты компилировались); тесты: правка `store.md` несёт `2/2, 4/4, 5/4, 5/5`, правка кода `1/1, 2/1`, черновик `store.md` — `1/1, 4/4, 5/4, 5/6`, новый файл — всё добавлено с `1` | `src/document_file.rs`, `tests/edits.rs`, `tests/discussion_draft.rs` | `cargo test -p livingdocs-core --test edits a_fit_edit_carries` и `--test discussion_draft diff` → FAIL: `left: … old_start: 0` |
| 2 | `line_diff` считает номера первой строки блока (с 1; у удалённого `new_start` — место в новом тексте, у добавленного `old_start` — в старом); `small_diff` сдвигает начало первого блока на обрезанные строки | `src/document_file.rs`, `src/edits.rs` | те же → PASS |
| 3 | Тип IPC `DiffBlock` с номерами; поля в демо-бэкенде и фикстурах тестов | `src/api.ts`, `src/dev/browserBackend.ts`, `src/ChatPanel.test.tsx`, `src/DocumentTab.test.tsx` | `npx tsc --noEmit` → OK |
| 4 | Тесты окна правок: строки сравнения с номерами до/после и знаками `−`/`+`, изменённые слова в `<del>`/`<ins>` (С4); кнопки «Принять»/«Отклонить» `aria-pressed`, подписи «Принята»/«Отклонена», повторное нажатие снимает (С8); счётчик «Принято N из M · отклонено K»; «Принять все» пропускает пересекающуюся с принятой (С8, С4б); в `onWrite` — номера принятых и отклонённых, после записи вместо кнопок итог (С9); у устаревшей правки номеров нет | `src/EditsModal.test.tsx` | `npx vitest run src/EditsModal.test.tsx` → FAIL: нет кнопки «Принять» / номеров строк |
| 5 | Тест черновика нового файла: все строки добавлены, номера с 1 (С4а) | `src/DraftModal.test.tsx` | `npx vitest run src/DraftModal.test.tsx` → FAIL: нет строк сравнения |
| 6 | Модуль вида сравнения: строки с номерами, знак, подсветка Shiki по языку файла (старый и новый текст фрагмента подсвечиваются целиком), пословная разница для пар строк при равном числе удалённых и добавленных, неизменённое свёрнуто; окно правок — полоса решения, счётчик, «Принять все», цвет полосы; черновик — тот же вид и для нового файла | `src/diffView.tsx`, `src/sourceView.tsx` (общая нарезка токенов по отметкам), `src/EditsModal.tsx`, `src/DraftModal.tsx`, `src/App.css` | `npx vitest run src/EditsModal.test.tsx src/DraftModal.test.tsx` → PASS |
| 7 | Тесты окон правок и черновика в чате переходят с радиокнопок и регионов «было/стало» на кнопки и регионы «Удалено/Добавлено» | `src/ChatPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx` → PASS |
| 8 | Тест вкладки документа: чекбоксы, ссылка и вложенный список показаны как в окне файла (С5); «Изменения» — строки с номерами | `src/DocumentTab.test.tsx` | `npx vitest run src/DocumentTab.test.tsx` → FAIL: нет `checkbox` |
| 9 | `MarkdownView` получает `headingId`; `headingsOf` — по разбору remark (заголовки верхнего уровня, текст без разметки); `sectionsOf` берёт его; вкладка документа и сводка — на `MarkdownView`, «Изменения» — на `DiffView`; `MarkdownText.tsx` удалён | `src/markdown.tsx`, `src/documentSections.ts`, `src/DocumentTab.tsx`, `src/SummaryDrawer.tsx`, `src/MarkdownText.tsx` | `npx vitest run src/DocumentTab.test.tsx src/documentSections.test.ts src/Shell.test.tsx` → PASS |

**Ticket-гейт (тип IPC изменён → integration):** `cargo test --workspace` и `npm test` через очередь; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npx tsc --noEmit` → 0 failures. Живая проверка: `tauri dev` в тестовом режиме (или браузерный демо-режим), CDP — окно правок (номера, слова, кнопки, «Принять все», счётчик), черновик, вкладка документа (оформление, «Изменения»), светлая и тёмная тема; скриншоты.
