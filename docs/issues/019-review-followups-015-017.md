# 019: Хвосты ревью веток 015 и 017

Status: todo
Spec: —
Blocked by: 017-chat-layout.md
Touches: tauri/commands, tauri/capabilities, core/sync, core/provider, ui/MediaPanel, ui/ProjectFiles
Type: HITL — часть пунктов требует решения человека («вопрос суждения»)
Triage: needs-triage

**Откуда:** `/review ed556a0` (оси Standards и Spec, 2026-11-10). До слияния исправлены: чужой список файлов при смене папки или провайдера, строка про перезагрузку окна в `user-guide.md`, `MediaKind::ALL` в рецепте `development.md`. Остальное — здесь.

## Поведение

- [ ] Таймаут и лимит медиа приходят в окно с префиксом «Блокнот недоступен: …», хотя блокнот доступен (`src-tauri/src/commands.rs` ~415–424, `crates/livingdocs-core/src/sync.rs:84`; закреплено в `src/MediaPanel.test.tsx` ~437). Нужен свой текст без «недоступен».
- [ ] Длинная причина пропуска без пробелов может дать горизонтальную прокрутку при ширине 480 px: у `.file-package-state` нет `overflow-wrap: anywhere` (`src/App.css` ~266–271). Проверить живьём на 480 px.
- [ ] У пропущенного или упавшего пакета в «Файлах проекта» не показаны его файлы (`sync.rs` ~229–237, `files: Vec::new()`): у `PackageOutcome` нет списка файлов.
- [ ] `MediaTimedOut` теперь срабатывает и для инфографики («…за 15 минут»). Подтвердить, что так и задумано.

## Безопасность (вопрос суждения)

- [ ] Scope asset protocol `$APPDATA/media/**` открывает и PNG, и `*.part`. Сузить до аудио (`$APPDATA/media/**/podcast.m4a`) или оставить, как описано в `docs/architecture.md`.

## Чистота кода (запахи, вопрос суждения)

- [x] `MediaKind::ALL` перечислен вручную — рядом исчерпывающий `match`, новый вид не компилируется без `ALL` (сделано в 018, `985a858`).
- [ ] `formatElapsed` в `MediaPanel.tsx`: голое `60`.
- [ ] `FilesState` (`sync.rs` ~189) → имя про положение пакета относительно блокнота.
- [ ] `project_files` живёт в `sync.rs`, `minutes_ru` — в `provider.rs` (русский текст в модуле шва).
- [ ] Ветвление по `MediaKind` в `MediaPanel.tsx` (`generate`, два `<figure>`) обходит таблицу `KINDS`.
- [ ] Слово «Студия» (правая колонка) — внести в `CONTEXT.md` или переименовать.
