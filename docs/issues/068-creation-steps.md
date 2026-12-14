# 068: Этапы создания

Status: done — ветка feat/creation-steps
Spec: ../specs/new-interface.md
Blocked by: 067-feed-actions-model.md
Touches: core/provider, core/media, tauri/commands, ui/api, ui/FeedPanel, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** F-004, REQ-013 («идущая генерация видна сверху ленты»). Сценарий spec С5з; решение Р9 (голосование 11.12.2026, вариант Б).

**Что сделать:** идущее создание показывается карточкой с тремя этапами — «отправка», «генерация», «сохранение» — вместо строки текста.

- **Ядро.** Создание медиа проходит три вызова блокнота — запуск, ожидание, скачивание; ядро сообщает, на каком из них оно сейчас, и состояние медиа проекта отдаёт текущий этап. Фейковый провайдер проходит те же три этапа.
- **Чат.** У сводки и документа этапы — вопрос отправлен, ответ получен, файл записан; у сверки нынешние шаги анализа сводятся к тем же трём.
- **Лента.** Вверху группы «Сегодня» (группа появляется, даже если в ней ещё ничего нет) — карточка с пунктирной рамкой цвета вида: иконка, «шаг N из 3 · <этап>», три сегмента, текущий пульсирует, справа прошедшее время. При `prefers-reduced-motion` пульсации нет.
- Окно, открытое во время чужой генерации (продолжение после перезапуска окна), показывает этап, который отдаёт ядро.

**Критерии готовности:**

- [x] Фейковый провайдер: создание видео проходит этапы 1 → 2 → 3, состояние медиа отдаёт каждый по порядку, после конца — ничего (С5з)
- [x] Ошибка на втором этапе → создание завершается ошибкой, как сейчас, этап не «зависает» (С5з)
- [x] Создаётся подкаст → вверху «Сегодня» карточка «шаг 2 из 3 · генерация», три сегмента, время (С5з)
- [x] Сводка и сверка показывают ту же карточку со своими этапами (С5з)
- [x] Окно открыто во время идущей генерации → карточка с текущим этапом (С5з)
- [x] Приёмка в браузере: карточка на каждом из трёх этапов — проверена вручную, скриншоты не сохранены (см. «Итоги»)

## План

- **Base:** `main` @ `eb73c9e`, ветка `feat/creation-steps`, worktree `D:\LivingDocs-068`.
- **Этап** — новый тип ядра `CreationStage { Sending, Generating, Saving }` в `provider.rs`, в IPC — `"sending" | "generating" | "saving"`. Им пользуются медиа и сверка. Подписи «отправка», «генерация», «сохранение» есть только в окне.
- **Seams:**
  - ядро: `MediaGenerator::generate(kind, notebook, destination, on_stage: &mut dyn FnMut(CreationStage))` — у `FakeProvider` и `NotebookLmProvider`, `Recovering` передаёт его дальше; `media::project_media(…, on_stage)`; `AnalysisStep::stage()`; шаг сводки `DiscussionStep::Saving` в `summarize_project`;
  - команды: `AppState::media_state(root).generating` становится `Option<{ kind, stage }>`, `GeneratingMark::stage`; `AnalysisState::Running { step, stage }`;
  - окно: пропсы `FeedPanel` (`chatActions.creating = { kind, stage, startedAt }`) и `onActions` у `ChatPanel` в Vitest с подменённым IPC (`mockWindow`).
- **Соответствие этапам.** Медиа: `generate` → 1, `artifact wait` → 2, `download` → 3. Сверка: `Syncing` → 1, `Asking` → 2, `Placing` и `Writing` → 3. Сводка: `Materials` (и время до первого ответа опроса) → 1, `Asking` → 2, `Saving` → 3. Документ: `Materials` → 1, `Planning`, `Intro`, `Section` → 2, запись одобренного черновика (`write_draft`) → 3.
- **Карточка** (`src/CreatingCard.tsx`) стоит вверху группы «Сегодня», группа появляется и без карточек ленты. Внутри: рамка пунктиром цвета вида (`feed-creating--<вид>`), иконка, скрытое имя вида для чтения с экрана, «шаг N из 3 · <этап>», три сегмента (`is-done` / `is-current`), время справа. Время идёт от `startedAt`; если начало неизвестно (окно перезагружено), времени нет. Подсказка «обычно 5–15 минут» у медиа уходит в `title` карточки. `creatingLine` и строка `.feed-running` удаляются.
- **Опрос медиа.** Генерацию, запущенную самим окном, лента тоже опрашивает раз в секунду через `media_state`, чтобы узнать этап. Найденная после перезагрузки опрашивается, как раньше.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Префакторинг: `CreationStage`, параметр `on_stage` в `MediaGenerator::generate` и `project_media` у всех реализаций, включая тестовые; этапы пока не сообщаются, `media.rs` в командах передаёт пустое замыкание | `provider.rs`, `media.rs`, `fake_provider.rs`, `notebooklm_provider.rs`, `recovering.rs`, `tests/common/*.rs`, `tests/media.rs`, `tests/recovering.rs`, `tests/notebooklm_provider.rs`, `src-tauri/src/commands.rs` | `cargo check --workspace --tests` → 0 ошибок |
| 2 | Тест: фейковое видео через `project_media` проходит этапы `[Sending, Generating, Saving]` | `tests/media.rs` | `cargo test -p livingdocs-core --test media stages` → FAIL: `left: []` |
| 3 | Тест: настоящий провайдер сообщает этап перед каждым вызовом CLI — `Sending` при 0 вызовов, `Generating` при 1, `Saving` при 2. Тест: ошибка `artifact wait` → `Err`, этапы `[Sending, Generating]`, скачивания нет | `tests/notebooklm_provider.rs` | `cargo test -p livingdocs-core --test notebooklm_provider stage` → FAIL: `left: []` |
| 4 | Тест: генератор, падающий на втором этапе, — `project_media` возвращает ошибку, этапы `[Sending, Generating]`, файла нет | `tests/media.rs` | → FAIL: `left: []` |
| 5 | Реализация: фейк и настоящий провайдер вызывают `on_stage`, `project_media` передаёт его дальше | `fake_provider.rs`, `notebooklm_provider.rs`, `recovering.rs` | шаги 2–4 → PASS; `cargo test -p livingdocs-core --test media --test notebooklm_provider --test recovering` → PASS |
| 6 | Тест: `AnalysisStep::stage()` — `Syncing` → `Sending`, `Asking` → `Generating`, `Placing` и `Writing` → `Saving` | `tests/analysis.rs` | `cargo test -p livingdocs-core --test analysis stage` → FAIL: нет метода, затем `todo!()` → panic |
| 7 | Реализация `AnalysisStep::stage()` | `analysis.rs` | шаг 6 → PASS |
| 8 | Тест: шаги сводки — `[Materials, Asking, Saving]` с отчётом и `[Asking, Saving]` без него (правка двух ожиданий теста шагов) | `tests/discussion_summary.rs` | `cargo test -p livingdocs-core --test discussion_summary steps` → FAIL: нет `Saving` |
| 9 | `DiscussionStep::Saving` перед `summary_files::save` | `discussion.rs` | шаг 8 → PASS |
| 10 | Тесты команд: (а) `mark.stage(Sending → Generating → Saving)` — `media_state(root).generating` отдаёт `{"kind":"video","stage":…}` по порядку, после сброса метки `null` (С5з, критерии 1–2); (б) `analysis_state` при идущем анализе отдаёт `stage` рядом со `step`; (в) `generate` с фейком завершается, и `generating` — `null` | `src-tauri/src/commands.rs` (tests) | `cargo test -p livingdocs --lib media_state` → FAIL: нет `stage` |
| 11 | Команды: `Generating { folder, kind, stage }`, `GeneratingMark::stage`, `generate` передаёт `on_stage`; `RunningAnalysis.stage`, `AnalysisState::Running.stage` | `src-tauri/src/commands.rs` | шаг 10 → PASS; `cargo test -p livingdocs --lib` → PASS |
| 12 | Типы IPC: `CreationStage`, `MediaState.generating`, `AnalysisState.running.stage`, `DiscussionStep` + `"saving"`; модель `Creating = { kind, stage, startedAt }`, подписи этапов, `discussionStage(step)` | `src/api.ts`, `src/feedActions.ts` | `npx tsc --noEmit` → ошибки только в `FeedPanel`, `ChatPanel` и их тестах |
| 13 | Тесты ленты: (а) своё видео — в «Сегодня» (лента пуста) карточка «шаг 2 из 3 · генерация», 3 сегмента, второй `is-current`, «0:42»; конец → карточки нет, лента перечитана; (б) после перезагрузки — подкаст на `saving`: «шаг 3 из 3 · сохранение», без времени; (в) сводка, сверка и документ из `chatActions` — карточка своего вида и этапа первой в «Сегодня»; (г) ошибка генерации → карточки нет, есть alert. Заменяют тесты строки | `src/FeedPanel.test.tsx` | `npx vitest run src/FeedPanel.test.tsx` → FAIL: нет текста «шаг 2 из 3» |
| 14 | `CreatingCard`, `useSecondsSince(startedAt)` в `elapsed.ts`, опрос этапа своей генерации, группа «Сегодня» при идущем создании; CSS карточки, пульсация и `prefers-reduced-motion` | `src/CreatingCard.tsx`, `src/elapsed.ts`, `src/FeedPanel.tsx`, `src/App.css` | шаг 13 → PASS |
| 15 | Тесты чата: `onActions` сообщает `creating.stage` — сводка `sending` → `generating` → `saving` по ответам `discussion_step`; найденный анализ на `saving`; документ `generating` во время оформления и `saving` во время записи черновика | `src/ChatPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx` → FAIL: `stage` undefined |
| 16 | `ChatPanel`: этап у ожидающей сводки, у идущего анализа и у документа | `src/ChatPanel.tsx` | шаг 15 → PASS; `npx tsc --noEmit` → 0 |
| 17 | Браузерный бэкенд: медиа проходит три этапа по 4 с, сводка отдаёт шаги через `discussion_step` | `src/dev/browserBackend.ts` | `npx tsc --noEmit` → 0 |
| 18 | Приёмка: `vite dev` с браузерным бэкендом, Playwright, скриншоты видео на этапах 1, 2 и 3, сводки; тема светлая и тёмная; `prefers-reduced-motion` через эмуляцию — анимации нет (`getComputedStyle(...).animationName === "none"`) | scratchpad | скриншоты в отчёте |

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (через очередь) → 0 failures; `npx tsc --noEmit`; `npm test -- --maxWorkers=2` → 0 failures; скриншоты шага 18. Без автоматики остаётся настоящее окно Tauri с Gemini: три этапа живой генерации заняли бы минуты квоты, поэтому их проверяет тест с записанными ответами CLI (шаг 3).

## Итоги

- **Тесты (2026-12-12).** `cargo fmt --check` и `cargo clippy -D warnings` чистые. После правок по ревью: `cargo test --workspace -j 1` → 802/802. На baseline было 794, добавлено 8: два в `media`, два в `notebooklm_provider`, по одному в `recovering` и `analysis`, два в тестах команд. `npx tsc --noEmit` → 0; `npm test -- --maxWorkers=2` → 10 файлов, 328/328.
- **Отступления от плана.**
  - Шаг 1 уже передавал `on_stage` из `project_media` в генератор, поэтому тест шага 4 прошёл сразу. Что он ловит потерю этапов, проверено временным отключением передачи: `left: []`. Так же проверен тест передачи через `Recovering`, написанный после реализации.
  - `Recovering::call` принимает `FnMut` вместо `Fn`: колбэк этапов изменяемый. При повторе после восстановления входа этапы идут заново с «отправки».
  - `RunningAnalysis` хранит сам `AnalysisStep`, а текст и этап вычисляются при чтении, так они не расходятся.
  - Существующие тесты с точной формой IPC обновлены под новый контракт: `generating` в командах и фикстуры `analysis_state` в `ChatPanel.test.tsx`.
  - В браузерном бэкенде медиа держит каждый этап 4 с, а не 2: так карточку удобнее разглядеть.
- **Приёмка в браузере.** Playwright в `node_modules` нет, MCP playwright и расширение Chrome не подключились, а запуск headless Edge с отладочным портом отклонил классификатор. Поэтому приёмку провёл пользователь вручную на `vite dev` с браузерным бэкендом (`localhost:1431`): видео на трёх этапах и сводка — «всё выглядит согласно требованиям». Скриншоты не сохранены. Отключение пульсации при `prefers-reduced-motion` автоматически не проверялось: правило есть в `App.css`, а jsdom медиазапросы не вычисляет.
- **Документ, этап 3.** По решению пользователя «сохранение» у документа — это запись одобренного черновика (`write_draft`). Пока черновик открыт на просмотр, карточки нет.
- **Ревью** (`/code-review medium`, Opus 5.5) нашло две проблемы, обе исправлены в этом изменении с тестами, которые сначала падали:
  - лента опрашивала `media_state` раз в секунду, а эта команда каждый раз читает и кодирует инфографику в base64. Теперь оба опроса используют новую команду `media_generating`: она отдаёт только `{ kind, stage }` из памяти. `media_state` берёт поле `generating` из неё же;
  - карточка сводки или документа на мгновение откатывалась на «шаг 1 из 3»: шаг в ядре сбрасывается раньше, чем результат доходит до окна. Теперь `discussionStage(null, current)` оставляет этап прежним, и этапы идут только вперёд.
- **Не проверено вживую.** Окно Tauri с настоящим Gemini не запускалось. Этапы настоящего провайдера доказаны тестом на записанных ответах CLI.
