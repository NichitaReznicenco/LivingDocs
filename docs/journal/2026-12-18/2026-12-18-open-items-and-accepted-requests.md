# Закрытие хвостов: неразмеченные файлы в дереве, «Что дальше» до сверки, приёмка F-001…F-006

**Дата:** 2026-12-18 · **Проект:** LivingDocs · fix/retry-marking-without-notebook · PR #127 — слит — 4da50ab · PR #128 — слит — 99d2d7e · PR #129 — слит — f5d12b2 · Тикет 092 — done · Тикет 093 — done · PR #130 — слит — 850c04a, тикеты 094 и 095 · Тикет 094 — todo, ready-for-human · Тикет 095 — done

- **Коммиты:** 12 (с 4de478f)
- **Файлы:** 31
- **Строки:** +3657 −3236
- **Тесты Rust:** 956 / 956 (cargo test --workspace)
- **ProjectFiles:** 24 → 27 (vitest)
- **Влито PR:** 3
- **Удалено веток:** 11 (локально и на GitHub)

## Итог

- Дерево «Файлы проекта» показывает файлы, которые ждут слоя от Claude Code: на своём месте, с полой точкой и пометкой «не размечен»; Markdown из них открывается.
- Сводка до первой сверки в «Что дальше» советует запустить «Сверка», а не чинить скидку и оплату; настоящий блокнот просим о том же.
- Заявки F-001…F-006 приняты: «✅ готова» в реестре и в каждой заявке, отмечены критерии ACC, PDF пересобраны.
- Медиа в окне Tauri проверены вживую: подкаст и видео грузятся через `asset.localhost` и играют.
- Без входа в блокнот «Слои» не предлагают «Повторить», а говорят, что разметка ждёт входа в Gemini Notebook; живая проверка на настоящем блокноте передана тикетом 094.
- Убраны 8 влитых веток, черновики `docs/research/ui-redesign/` и неиспользуемый `KIND_MARKS`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npx vite
npm run tauri dev
```

### Проверить по шагам

1. Открываю «Файлы»: новый документ, ещё без слоя, виден в своей папке с пометкой «не размечен».
2. Клик по такому `.md` открывает его; код и PDF без слоя не открываются, как пропущенные.
3. Меню «Слои» неразмеченные не прячет: слоя у них ещё нет.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Дерево «Файлы проекта» | файл без слоя не показан | показан серым, «не размечен» |
| Сводка до сверки, «Что дальше» | согласовать скидку, добавить оплату картой | первым делом запустить «Сверка» |
| «Слои» без входа в блокнот | «Повторить», которая ничего не делает | причина: нужен вход в Gemini Notebook; «Повторить» нет |
| Реестр заявок | F-001…F-003, F-006 — «новая», F-004, F-005 — «в работе» | все шесть — «готова» |

### Ограничения

- Без входа в блокнот новые файлы не размечаются: разметка идёт только вместе с синхронизацией окна. Слой можно поставить вручную.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `PreparedAnswers::summary_without_report` — один раздел → список разделов, каждый подменяет раздел с тем же заголовком
- [изменено] Промпт `NO_ANALYSIS` — только про «Что расходится» → и «Что дальше»: начать со «Сверка»
- [изменено] Заявки F-001…F-006 — новая / в работе → готова, PDF пересобраны

**Код**

- [изменено] `ProjectFiles` читает `project_layers` — листья только из пакетов `project_files` → плюс файлы с `layer: null` как листья `unmarked`
- [удалено] `KIND_MARKS` в `src/kinds.ts`
- [изменено] `LayersSettings` знает, что окно без блокнота — «Повторить» всегда, кроме случая без разрешения → без входа — причина вместо «Повторить»

### Как это работает

Дерево берёт три ответа разом: `project_files` (пакеты), `changed_files` (git) и `project_layers` (слои). Из слоёв в дерево идут только файлы с `layer: null` — после листьев пакетов, так что файл из пакета не двоится. Ошибка `project_layers` (тестовый режим с чужой папкой) даёт пустой список, и дерево остаётся прежним.

Новой команды Tauri не понадобилось: пока Claude Code ничего не разметил, `layers::files` подставляет слой по папкам, поэтому `layer: null` означает ровно «ждёт разметки» — то же множество, что `layers::unmarked`. Неразмеченный `.md` уже открывался через `open_file` → `waits_for_mark`.

Фейковый блокнот узнаёт задание сводки без отчёта по вхождению `NO_ANALYSIS` в вопрос и подменяет разделы из `summary_without_report` по заголовку.

#### функция `opens` — `src/ProjectFiles.tsx`

```ts
function opens(file: FileLeaf): boolean
```

Решает, будет ли у строки дерева кнопка. Неразмеченный файл открывается, только если это Markdown: ядро отдаёт такой файл как техническую документацию, а код и PDF без пакета каталог не найдёт.

```ts
function opens(file: FileLeaf): boolean {
  if (file.state === "unmarked") return file.path.endsWith(".md");
  return file.state !== "skipped" && file.state !== "failed";
}
```

#### функция `summary_answer` — `crates/livingdocs-core/src/fake_provider.rs`

```rust
fn summary_answer(&self, asked: &[&Source], no_report: bool) -> Answer
```

Собирает сводку из заготовленных разделов; без отчёта каждый раздел ищется по заголовку в `summary_without_report` и подменяется найденным.

```rust
let instead = self
    .summary_without_report
    .iter()
    .find(|instead| no_report && instead.heading == section.heading);
let section = instead.unwrap_or(section);
```

### Откуда дерево берёт файлы

```mermaid
flowchart LR
  PF[ProjectFiles]:::touched --> A[project_files]
  PF --> B[changed_files]
  PF --> C[project_layers]:::touched
  A --> L[listLeaves]:::touched
  C -- layer: null --> L
  L --> T[дерево]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/discussion.rs` | +2 −1 | `NO_ANALYSIS` просит «Что дальше» начать со «Сверка» |
| `crates/livingdocs-core/src/fake_provider.rs` | +9 −9 | `summary_without_report` — список разделов, подмена по заголовку |
| `crates/livingdocs-core/src/test_project.rs` | +18 −9 | «Что дальше» без отчёта в `NO_ANALYSIS_YET` |
| `crates/livingdocs-core/tests/test_project.rs` | +8 −0 | проверка «Что дальше» в сводке до сверки |
| `docs/client/README.md` | +6 −6 | все шесть заявок — «✅ готова» |
| `docs/client/features/F-001-mismatch-analysis.md` | +3 −2 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-001-mismatch-analysis.pdf` | +0 −0 | пересобран |
| `docs/client/features/F-002-summary-and-discussion.md` | +4 −3 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-002-summary-and-discussion.pdf` | +0 −0 | пересобран |
| `docs/client/features/F-003-edit-model.md` | +3 −2 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-003-edit-model.pdf` | +0 −0 | пересобран |
| `docs/client/features/F-004-new-interface.md` | +9 −8 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-004-new-interface.pdf` | +0 −0 | пересобран |
| `docs/client/features/F-005-test-mode.md` | +5 −4 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-005-test-mode.pdf` | +1817 −1928 | пересобран |
| `docs/client/features/F-006-agent-layers.md` | +5 −4 | статус, ACC, строка истории 18.12 |
| `docs/client/features/F-006-agent-layers.pdf` | +1321 −1234 | пересобран |
| `docs/issues/092-unmarked-files-in-tree.md` (новый) | +31 −0 | тикет 092 |
| `docs/issues/093-summary-next-before-analysis.md` (новый) | +28 −0 | тикет 093 |
| `docs/issues/094-real-notebook-live-check.md` (новый) | +39 −0 | тикет 094: живая проверка на настоящем блокноте |
| `docs/issues/095-retry-marking-without-notebook.md` (новый) | +32 −0 | тикет 095 |
| `docs/journal/2026-12-15/2026-12-15-damaged-settings-free-name.md` (новый) | +156 −0 | журнал 15.12, ушёл с PR #128 |
| `src/App.css` | +8 −0 | полая точка `tree-dot--unmarked`, серый текст строки |
| `src/LayersSettings.tsx` | +20 −4 | `withoutNotebook`: причина вместо «Повторить» |
| `src/ProjectFiles.test.tsx` | +62 −1 | мок `project_layers`, три теста на неразмеченные файлы |
| `src/ProjectFiles.tsx` | +44 −16 | листья `unmarked` из `project_layers`, `opens`, подсказки, слои их не прячут |
| `src/SettingsPopover.test.tsx` | +14 −0 | без блокнота нет «Повторить»; со входом — есть |
| `src/SettingsPopover.tsx` | +4 −0 | пробрасывает `withoutNotebook` в «Слои» |
| `src/Shell.tsx` | +1 −0 | `withoutNotebook={isWithoutNotebook(login)}` для настроек |
| `src/dev/browserBackend.ts` | +8 −2 | сценарий `login=missing` |
| `src/kinds.ts` | +0 −3 | удалён `KIND_MARKS` |

### Решения

#### Неразмеченные файлы — из `project_layers`, без новой команды
- **Почему:** `layer: null` у `layers::files` бывает только у файла, ждущего разметки; команда уже есть и уже открывается окном настроек.
- **Отвергли:** Новая команда `unmarked_files` или псевдопакет «Не размечены» в ответе `project_files`.
- **Риск:** Лишний обход кандидатов при каждом обновлении дерева.

#### Правило «Что дальше» — и в настоящий промпт
- **Почему:** Заготовка фейка описана как ответ на то, о чём просят настоящий блокнот; без правки промпта они бы разошлись.
- **Отвергли:** Править только заготовку тестового режима.
- **Риск:** Живой ответ блокнота на новый промпт не проверен: нет входа в Gemini Notebook.

#### PDF заявок — генератором из MD, вне репо
- **Почему:** Скрипта сборки не было, шесть HTML по шаблону руками долго; генератор и HTML — в scratchpad.
- **Отвергли:** Оставить старые PDF со статусом «новая» / «в работе».
- **Риск:** Галочки ACC и уплотнённая вёрстка — только в копии `client.css` для этой сборки.

### Ошибки и разборы

#### «Повторить» без блокнота ничего не размечает
- **Симптом:** через 5 минут после «Повторить»: «Заказчик: 12, техдок: 122, код: 167, вне слоёв: 1, не размечено: 11»
- **Причина:** `mark_layers_again` только перезапускает шаг автосинхронизации; разметка новых файлов идёт перед синхронизацией, а без входа в блокнот её нет.
- **Исправление:** Живая проверка слоёв отложена до установки `notebooklm` и входа; находка записана в открытые вопросы.

### Проверка

- vitest ProjectFiles (#128): 27 / 27, до фикса 3 красных
- vitest related (#128): 153 / 153
- cargo test --workspace (#128): 956 / 956
- cargo test test_project (#129): до фикса красный, строка 419
- cargo test -p livingdocs-core (#129): 736 / 736
- cargo test --workspace (#129): 956 / 956
- clippy, fmt, tsc (#129): чисто
- CI (#127, #128, #129): Docs, Rust, UI — pass
- Живое окно Tauri: 092, 093, подкаст, видео
- vitest related (095): 170 / 170, до фикса 1 красный
- Браузерный фейк (095): без блокнота — причина; со входом — «Повторить» размечает

Живая проверка через CDP на `127.0.0.1:9222`; `settings.json` окна возвращён из копии.

### Коммиты

- `fb33146` 📝 [#client-requests-accepted] Accept client requests F-001 to F-006
- `f9c73bd` 📝 [#client-requests-accepted] Rebuild request PDFs with accepted status
- `859a037` ✨ [#unmarked-files-in-tree] Show files waiting for a layer in the tree
- `0294596` 📝 [#unmarked-files-in-tree] Add the December 15 journal on damaged settings
- `ae82427` 🐛 [#summary-next-before-analysis] Advise analysis first before any report
- `023ce41` 🔥 [#summary-next-before-analysis] Drop the unused KIND_MARKS
- `4da50ab` 🔀 Merge pull request #127 from NichitaReznicenco/docs/client-requests-accepted
- `99d2d7e` 🔀 Merge pull request #128 from NichitaReznicenco/feat/unmarked-files-in-tree
- `f5d12b2` 🔀 Merge pull request #129 from NichitaReznicenco/fix/summary-next-before-analysis
- `7c5f5fe` 📝 [#live-check-and-retry-tickets] Add tickets 094 and 095
- `850c04a` 🔀 Merge pull request #130 from NichitaReznicenco/docs/live-check-and-retry-tickets
- `32e0b1d` 🐛 [#retry-marking-without-notebook] Ask for the sign-in, not «Повторить»

### Ход сессии

1. **Обзор.** Все 91 тикет — `done`, открытых PR нет; выбраны шесть хвостов из открытых вопросов журнала.
2. **Уборка.** 8 влитых веток удалены; `docs/research/ui-redesign/` — в `~/.claude/backups/`.
3. **Заявки.** Статусы и ACC в MD; PDF пересобрал субагент в отдельном worktree. PR #127.
4. **Тикет 092.** TDD в `ProjectFiles`, живая проверка в браузерном фейке. PR #128 с журналом 15.12.
5. **Тикет 093.** Во втором worktree, пока первый собирал `cargo test`: фейк, промпт, `KIND_MARKS`. PR #129.
6. **Живое окно.** `tauri dev` с CDP: 093 и 092 на настоящих данных, подкаст и видео играют; `notebooklm` на машине нет — проверки на Gemini Notebook отложены.
7. **notebooklm-py.** Разбор пакета: неофициальный клиент, cookie сессии Google в `~/.notebooklm`; Дима удалил пакет, проверку на настоящем блокноте передал тикетом 094 (PR #130).
8. **Тикет 095.** Вариант А: без входа «Слои» просят войти вместо «Повторить»; признак — `isWithoutNotebook(login)` из `Shell`.

## Дальше

### Открытые вопросы

- **Слои и правки на настоящем Gemini Notebook.** Передано тикетом 094 (ready-for-human) разработчику со входом в блокнот; на машине Димы `notebooklm` не ставим.
- **Новый промпт `NO_ANALYSIS` на живом блокноте.** Правило для «Что дальше» до сверки проверено только на фейке.
- **Галочка ACC в шаблоне заявок.** В `docs/client/_template/client.css` нет стиля отмеченного критерия; PDF 18.12 собраны с добавкой в копии CSS, генератор — в scratchpad сессии.
- **Журнал этой сессии.** Не закоммичен — уйдёт в PR следующей реализации.

### Закрыто

- **Влитые ветки** (2026-12-15)
- **`docs/research/ui-redesign/`** (2026-12-15)
- **Журнал этой сессии** (2026-12-15)
- **Неразмеченные файлы в «Файлах проекта»** (2026-12-14)
- **Ветка `feat/layers-marked-on-opening`** (2026-12-14)
- **Ветка `feat/test-mode` на GitHub** (2026-12-11)
- **«Что дальше» в сводке до сверки** (2026-12-11)
- **Медиа в окне Tauri** (2026-12-09)
- **`KIND_MARKS` в `src/kinds.ts`** (2026-12-09)
- **Черновики `docs/research/ui-redesign/`** (2026-12-09)
- **♻️ по ревью 053** (2026-12-01)
- **Рефакторинг по ревью 057** (2026-12-02)

### Ссылки

- Тикет 092: `docs/issues/092-unmarked-files-in-tree.md`
- Тикет 093: `docs/issues/093-summary-next-before-analysis.md`
- Живая проверка на блокноте: `docs/issues/094-real-notebook-live-check.md`
- «Повторить» без входа: `docs/issues/095-retry-marking-without-notebook.md`
- Spec: `docs/specs/agent-layers.md, docs/specs/test-mode.md`
- Живая проверка: `docs/development.md — окно по CDP`
