# 034: Отчёт о несоответствиях — коммит в шапке говорит о незакоммиченных правках

Status: in progress
Claimed by: fix/report-commit-uncommitted-edits
Spec: ../specs/mismatch-analysis.md
Blocked by: —
Touches: core/analysis, core/report_files, ui/ChatPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** `/code-review medium` 2026-11-21 (первый запуск на ветке `032-analysis-state-per-project.md`), находка 3. Причина установлена при триаже и отличается от названной в ревью.

## Бриф для агента

**Категория:** bug

**Кратко:** если блокнот получил на синхронизации анализа незакоммиченные правки, шапка отчёта говорит об этом рядом с коммитом — так же, как метка коммита у пакетов.

### Сейчас

Шапка отчёта (`MismatchReport.commit`) — sha HEAD папки проекта. Анализ сам синхронизирует проект перед вопросами, а пакеты собираются из рабочего дерева, с незакоммиченными правками. Метка коммита у пакетов (`git::commit_label`) это помечает — «<sha> + незакоммиченные правки», — а отчёт нет: он называет коммит, которого блокнот не видел.

Живой отчёт `docs/mismatches/2026-11-21-1106` (не коммитится): в шапке `a6bf4ae`, а пункты цитируют README со словами «и видеообзор», которых в README на `a6bf4ae` нет.

### Должно быть

- Если хоть один файл, ушедший в пакеты синхронизации этого анализа, отличается от своей версии в HEAD, отчёт помечает коммит «+ незакоммиченные правки»: в Markdown-отчёте и в карточке отчёта в окне — теми же словами, что метка пакетов.
- Анализ чистого дерева — коммит без пометки, как сейчас.
- Отчёт, сохранённый до правки, загружается окном без ошибок и показывается без пометки.

### Ключевые интерфейсы

- `MismatchReport` — признак незакоммиченных правок рядом с `commit`; у старых JSON без него — «правок нет».
- `git::commit_label` / сравнение файла с HEAD — то же правило, что у пакетов (CRLF и LF не различаются).
- Тип отчёта в `api.ts` и карточка отчёта в `ChatPanel` («коммит <sha>»).
- Швы для тестов: `analyze_project` со скриптованным провайдером, сохранение и чтение отчётов, `ChatPanel` через `mockIPC`.

## Критерии приёмки

- [ ] Анализ проекта, где файл пакета изменён после коммита, сохраняет отчёт, в Markdown которого коммит помечен «+ незакоммиченные правки».
- [ ] Карточка такого отчёта в окне показывает коммит с той же пометкой (vitest).
- [ ] Анализ чистого дерева — коммит без пометки.
- [ ] JSON отчёта без нового поля загружается, пометки нет.
- [ ] `cargo test --workspace` и `npm test` зелёные.

## Вне рамок

- Список изменённых файлов в отчёте.
- Коммит не по HEAD (например, по манифесту прошлой синхронизации).

## План
- **Base:** `main`, `5f41acb`; ветка `fix/report-commit-uncommitted-edits` в worktree `D:\LivingDocs-034`. Тяжёлые прогоны — через очередь машины.
- **Seams:** `analyze_project` со скриптованным провайдером и `latest_report` (`crates/livingdocs-core/tests/analysis.rs`); `ChatPanel` через `mockIPC` (`src/ChatPanel.test.tsx`).
- **Правило:** «правки есть», если метка коммита хоть одного пакета, собранного этой синхронизацией, помечена — то есть ровно то, что `git::commit_label` уже решает по файлам пакета (CRLF и LF не различаются). Метки из манифеста не годятся: у пакета `Unchanged` там метка прошлой сборки. Поэтому синхронизация анализа отмечает пометку на лету, в замыкании `commit_label`; `SyncSummary` и `sync_project` для окна и хука не меняются. В отчёте — `uncommitted: bool`, в JSON только когда `true`; старый JSON без поля — `false`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Захват тикета: `Status: in progress`, `Claimed by`, draft PR | этот тикет | `git push -u`, draft PR по ссылке |
| 1 | Тест: проект закоммичен, потом `CONTEXT.md` изменён → в Markdown отчёта строка `- Коммит: <sha> + незакоммиченные правки` | `crates/livingdocs-core/tests/analysis.rs` | `cargo test -p livingdocs-core --test analysis uncommitted` → FAIL: строка `- Коммит: <sha>` без пометки |
| 2 | Пометка: `sync_project_noting_edits` (крейт-внутренняя, `sync_project` через неё), `git::is_uncommitted(label)` и общий `UNCOMMITTED_SUFFIX`, поле `MismatchReport.uncommitted`, строка «Коммит» в Markdown | `crates/livingdocs-core/src/{sync,git,analysis,report_files}.rs` | `… --test analysis uncommitted` → PASS |
| 3 | Стражи: в тесте шага 1 `report.uncommitted == true`; чистое дерево — `report_names_its_start_and_the_head_commit` дополняется `!report.uncommitted` (Markdown без пометки уже проверяет `markdown_report_names_the_head_commit_…`); старый JSON — `report_saved_before_sync_warnings_…` дополняется `!latest.report.uncommitted` | `crates/livingdocs-core/tests/analysis.rs` | `… --test analysis` → PASS; страж старого JSON без `#[serde(default)]` → FAIL `missing field` (проверяю и возвращаю) |
| 4 | Тест: карточка отчёта с `uncommitted: true` показывает «коммит 7f1da4b + незакоммиченные правки»; карточка отчёта без поля — без пометки | `src/ChatPanel.test.tsx` | `npx vitest run src/ChatPanel.test.tsx` → FAIL: нет текста «+ незакоммиченные правки» |
| 5 | `uncommitted?: boolean` в `MismatchReport`, пометка в `ReportCard` | `src/api.ts`, `src/ChatPanel.tsx` | `npx vitest run src/ChatPanel.test.tsx` → PASS; `npx tsc --noEmit` → 0 ошибок |
| 6 | Описание записи отчёта: коммит в шапке помечен, как у пакетов | `docs/how-it-works.md` | — |

**Итоговая проверка:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 1` (очередь) → 0 failures; `npx tsc --noEmit`; `npm test` → 0 failures (тип IPC в `api.ts` меняется — полный прогон уже на тикете).

## Comments

> *Сгенерировано ИИ при триаже.*

**Триаж 2026-11-21.** Ревью предположило, что синхронизация шла из одного checkout, а анализ — из другого. Это не так: анализ синхронизирует ту же папку, которую анализирует, перед первым вопросом. Причина — в шапке `git::head_sha`, тогда как пакеты собраны из рабочего дерева. README со словами «и видеообзор» есть в `8689d78`, но не в `a6bf4ae` и не в его предках.
