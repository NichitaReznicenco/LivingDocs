# 055: Предел вопроса в чате

Status: done
Spec: ../specs/summary-and-discussion.md
Blocked by: —
Touches: core/discussion, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** Gemini Notebook отклоняет вопрос длиннее ≈4500 знаков (живая проверка 046). Сводка и оформление проверяют предел `MAX_QUESTION_CHARS` до вызова блокнота, а обычный вопрос в чате — нет: человек, вставивший в чат длинный текст (кусок лога, документа), получает сырую ошибку сервера `status 3`.

**Что сделать:** вопрос в обсуждении длиннее предела отклоняется до вызова блокнота с понятным текстом: сколько знаков, сколько можно и что делать — сократить вопрос. Предел тот же, что у сводки и оформления. Вопрос в запись обсуждения не попадает, как любой вопрос без ответа.

## Критерии приёмки

- [x] Вопрос длиннее предела — отказ без вызова провайдера; текст называет длину вопроса и предел и советует сократить.
- [x] Отклонённый вопрос не попадает в запись обсуждения.
- [x] Вопрос ровно в предел уходит в блокнот.
- [x] Окно показывает отказ текстом ошибки, поле ввода сохраняет вопрос, чтобы его можно было сократить.

## Вне рамок

- Сводка и оформление — их вопросы станут короткими в следующих тикетах.

## План
- **Base:** `feat/chat-question-limit` от `main` `ebd7652`, worktree `D:\LivingDocs-055`
- **Seams:** `discussion::ask_in_discussion` (ядро, через `NotebookProvider`-фейк `Notebook` из `tests/discussion.rs`); `ChatPanel` через `mockIPC` (`ask_in_discussion` бросает `CommandError` вида `refused`). Команда Tauri и `api.ts` не меняются: `SyncError::Refused` уже доходит до окна как `kind: "refused"`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест: вопрос в 3501 знак (кириллица, знаки ≠ байты) → `SyncError::Refused`, текст содержит `3501`, `3500` и «сократите»; блокнот не спрошен; запись обсуждения не изменилась (прежняя пара вопрос–ответ на месте) | `crates/livingdocs-core/tests/discussion.rs` | `cargo test -p livingdocs-core --test discussion over_the_limit` → FAIL: `called Result::unwrap_err() on an Ok value` |
| 2 | Тест: вопрос ровно в 3500 знаков уходит в блокнот как есть | `crates/livingdocs-core/tests/discussion.rs` | `cargo test -p livingdocs-core --test discussion at_the_limit` → PASS сразу (страж границы от off-by-one) |
| 3 | Проверка длины первой в `ask_in_discussion`, до ключа проекта, записи и блокнота: «Вопрос слишком длинный для блокнота: {n} знаков из {MAX_QUESTION_CHARS} — сократите его» | `crates/livingdocs-core/src/discussion.rs` | `cargo test -p livingdocs-core --test discussion` → PASS |
| 4 | Тест окна: отказ `refused` показан алертом с текстом ошибки, поле «Вопрос» снова содержит отправленный вопрос | `src/ChatPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx -t "refused question"` → FAIL: `Expected the element to have value: <вопрос>, Received: ""` |
| 5 | В `handleSubmit`: при отказе `refused` вернуть вопрос в поле, если человек не начал там новый | `src/ChatPanel.tsx` | `npx vitest run src/ChatPanel.test.tsx` → PASS |
| 6 | Документация: строка о длинном вопросе в разделе чата и в таблице сообщений; критерии приёмки отмечены | `docs/user-guide.md`, этот тикет | `node scripts/renumber.mjs --check` → чисто |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npx tsc --noEmit`; `cargo test --workspace -j 1` (очередь) → 0 failures; `npm test` → 0 failures. Живая проверка не нужна: блокнот не спрашивается — отказ доказывает тест окна.
