# 095: «Повторить» в «Слоях» без входа в блокнот молчит

Status: done — ветка `fix/retry-marking-without-notebook`
Spec: ../specs/agent-layers.md
Blocked by: —
Touches: ui/LayersSettings, ui/SettingsPopover, ui/Shell, ui/dev
Type: AFK
Triage: ready-for-agent

**Откуда:** живая проверка 18.12.2026 (журнал `2026-12-18-open-items-and-accepted-requests`): окно в обычном режиме без `notebooklm`, «Продолжить без блокнота», в «Слоях» «не размечено: 11» и «Повторить». Через 5 минут счётчик тот же, окно ничего не сообщает.

**Почему так:** `mark_layers_again` (`src-tauri/src/commands.rs`) только перезапускает шаг автосинхронизации (`auto.start_over`). Разметка новых файлов идёт перед синхронизацией окна (spec С6), а без входа в блокнот синхронизации нет — значит, нет и разметки. По spec это верно; неверно, что человек об этом не узнаёт.

**Развилка:**
- **А.** Без входа «Повторить» недоступна, рядом причина. Spec не меняется. *Выбран 18.12.2026.*
- **Б.** «Повторить» размечает сразу, без синхронизации. Меняет С6: разметка отрывается от синхронизации, лимит Claude тратится и без блокнота.

**Критерии готовности:**

- [x] Без входа в блокнот «Повторить» в «Слоях» нет, причина видна рядом: «…или войдите в Gemini Notebook: Claude Code размечает новые файлы перед синхронизацией»
- [x] После входа «Повторить» работает как сейчас
- [x] Текст про ожидание разметки в «Слоях» не обещает того, что без входа не случится

## План

- **Seams:** `SettingsPopover` → `LayersSettings` (`MarkingNotice`) через `invoke` (`project_layers`, `mark_layers_again`); признак «без блокнота» — `isWithoutNotebook(login)` в `Shell`, тот же, что ведёт шапку к «нужен вход». Отдельной кнопки входа нет: в шапку уже ведёт «Знания не обновляются — нужен вход», а для `not_installed` она открывает путь к `notebooklm` в настройках.

| # | Шаг | Где | Проверка |
|---|---|---|---|
| 1 | Тесты: без блокнота — причина и нет «Повторить», `mark_layers_again` не зовётся; со входом — «Повторить» есть | `src/SettingsPopover.test.tsx` | `npx vitest run src/SettingsPopover.test.tsx -t Повторить` → FAIL: нет «войдите в Gemini Notebook» |
| 2 | `withoutNotebook` из `Shell` через `SettingsPopover` в `LayersSettings` | `Shell.tsx`, `SettingsPopover.tsx`, `LayersSettings.tsx` | `npx vitest related … --run` → PASS |
| 3 | Сценарий `login=missing` в браузерном фейке, живая проверка | `src/dev/browserBackend.ts` | `?mode=normal&layers=waiting&login=missing`: причина, без «Повторить»; `…&claude=given` без `login`: «Повторить» размечает |
