# 090: Тест источников ответа не падает под нагрузкой

Status: done — ветка `fix/flaky-chat-sources-test`
Spec: —
Blocked by: —
Touches: ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** CI на PR #119 (только журналы, без кода): упал `ChatPanel answer sources › selected answer › reports no sources until there is an answer, then the last answer's, read from the kept chat`, перезапуск прошёл.

**Проблема:** тест дожидается текста ответа (`findByText`) и сразу проверяет последний вызов `onSourcesChange`. Панель сообщает источники из эффекта, а `findByText` срабатывает, как только React записал изменения в DOM, — эффект может ещё не выполниться. На занятой машине последним вызовом остаётся `null` первого рендера: `expected last "vi.fn()" call to have been called with [SOURCES]`, получено `null`.

**Что сделать:** проверку вызова ждать так же, как текст. Поведение панели не меняется.

**Критерии готовности:**

- [x] Падение воспроизведено: тест с `repeats: 300` в четырёх параллельных процессах — 4 из 4 красные с `+ null`
- [x] С ожиданием вызова (`vi.waitFor`) тот же прогон — 4 из 4 зелёные
- [x] Соседние тесты блока («selects another answer…», «selects the answer that has just come») тем же прогоном зелёные: перед проверкой у них `user.click` или вопрос, которые выполняют эффекты, — их не трогаем
