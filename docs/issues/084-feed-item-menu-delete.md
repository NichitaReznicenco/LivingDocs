# 084: Меню карточки ленты и удаление с размером файла

Status: done
Spec: ../specs/new-interface.md
Blocked by: —
Touches: core/feed, tauri/commands, ui/FeedPanel
Type: AFK
Triage: ready-for-agent

**Откуда:** F-004, REQ-013. Выбор владельца в артефакте «Лента „Создать“ — общий выбор» — вариант A шага «Удаление»: «Правый клик → „Удалить“; перед удалением видно, какой файл и сколько он весит — случайно не удалить». Сверка с кодом 12.12.2026: удаление с подтверждением есть, но через значок корзины на карточке, без меню и без размера файла в подтверждении.

**Что сделать:** действия с карточкой ленты — в её контекстном меню, как в макете; подтверждение удаления показывает файл и его размер.

- Левый клик по карточке открывает созданное, как сейчас. Правый клик (и `Shift+F10` / `ContextMenu` на карточке в фокусе) открывает меню у курсора: «Показать в папке», «Удалить». «Переименовать» добавит 083.
- «Показать в папке» — окошко рядом с карточкой: путь папки и её файлы с размерами, текущий файл выделен; Esc и клик мимо закрывают.
- «Удалить» → окно подтверждения по центру: «Удалить «<название>»?», «Файл <путь> (<размер>) удалится с диска. Отменить нельзя.», «Отмена» и «Удалить». У документа проекта — ещё строка «Документ — часть проекта: Claude Code и git увидят удаление.»
- Esc и клик мимо закрывают меню и подтверждение; фокус возвращается на карточку.
- Значок корзины на карточке убирается: удаление — через меню.
- Ядро отдаёт размер каждого пункта ленты (`size` в байтах); файл, который не читается, — без размера, подтверждение тогда без скобок с размером.

**Решения по умолчанию** (поменять до старта, если не так):

- Документ проекта удаляется из меню с предупреждением, как в макете (сценарий «документ проекта»). Сейчас документы удалять нельзя (`deletable: false`); ядро разрешает удаление документа только внутри проекта и только того, что лента показывает.
- Размер — в двоичных единицах с русскими подписями (Б, КБ, МБ, ГБ): до 10 единиц — с одной цифрой после запятой, от 10 — целым числом: «1,4 МБ», «26 МБ», «980 КБ».
- Меню и окошко папки — свои, в окне (как «⋯» у чата в `ChatList`), а не системные: они должны работать и в браузерном режиме для приёмки.

**Критерии готовности:**

- [x] Левый клик открывает созданное; правый клик → меню «Показать в папке», «Удалить»
- [x] `Shift+F10` и `ContextMenu` на карточке в фокусе открывают то же меню; стрелки ходят по пунктам, Esc закрывает, фокус на карточке
- [x] «Показать в папке» → путь и файлы папки с размерами, текущий выделен
- [x] «Удалить» → «Удалить «…»?» с путём и размером; «Удалить» удаляет, карточка пропадает; «Отмена» ничего не меняет; у документа — строка про Claude Code и git
- [x] `project_feed` отдаёт `size`; файл без доступа — без `size`; удаление документа вне проекта или не из ленты — отказ — тесты ядра
- [x] Корзины на карточке нет; удаление подкаста, который играет, по-прежнему останавливает его (080)
- [x] Приёмка в браузере: меню, окошко папки, подтверждение с размером для подкаста и документа, светлая и тёмная темы — скриншоты

## План

- **Base:** `main` @ `637854b`, ветка `feat/feed-item-menu-delete`, worktree `D:\LivingDocs-084`
- **Seams:** ядро — `feed::project_feed`, `feed::delete_feed_item`, новая `feed::feed_folder` (`crates/livingdocs-core/tests/feed.rs`); Tauri — `AppState::project_feed`, `delete_feed_item`, новая `feed_folder` (тесты в `src-tauri/src/commands.rs`); окно — `formatSize` (`src/fileSize.test.ts`), `FeedPanel` через mock IPC (`src/FeedPanel.test.tsx`), удаление играющего подкаста — `Shell` (`src/Shell.test.tsx`)

**Решения внутри тикета:**

- Размер — `fs::symlink_metadata`: только обычный файл; ссылка или ошибка чтения — без `size` (цель ссылки не трогаем: UNC-ссылка отдала бы NTLM-хэш при каждой синхронизации Stop-хука).
- `feed_folder` отдаёт абсолютный путь папки и её обычные файлы по имени, с размерами; подпапки и ссылки не показываются; папку пункта, которого нет в ленте, — отказ.
- У сверки размер и путь — файла `.md`; удаление по-прежнему убирает и `.json`.
- `deletable` остаётся в типе: ядро отдаёт `true` всем пунктам, окно прячет «Удалить», если `false`.
- Меню — классы `chat-menu`/`chat-menu-item` из `ChatList`, окошко папки — новые `feed-folder*`; `.feed-card-delete` удаляется.
- `ConfirmDialog` получает `title` (по умолчанию «Вы точно уверены?») и `message: ReactNode` — для второй строки у документа.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Префакторинг: `delete_feed_item` принимает `&FileDiscussionStore` (пока не использует), вызовы обновлены | `crates/livingdocs-core/src/feed.rs`, `tests/feed.rs`, `src-tauri/src/commands.rs` | `cargo test -p livingdocs-core --test feed` → PASS (как baseline) |
| 2 | Тест `every_item_of_the_feed_carries_its_size_in_bytes`: `serde_json::to_value(item)["size"]` = длина записанного файла для видео, подкаста, сверки, сводки, документа | `tests/feed.rs` | `cargo test -p livingdocs-core --test feed every_item` → FAIL: `left: Null, right: 5` |
| 3 | `FeedItem.size: Option<u64>` (`skip_serializing_if`), минимально через `fs::metadata` | `feed.rs` | тот же → PASS |
| 4 | Тест `a_document_linked_into_the_project_is_listed_without_a_size` (ссылка на файл проекта; пропуск, если ОС не даёт создать ссылку) | `tests/feed.rs` | `… --test feed linked` → FAIL: `size` = длина цели |
| 5 | Размер через `fs::symlink_metadata` + `is_file()` | `feed.rs` | тот же и шаг 2 → PASS |
| 6 | Тест `a_document_of_the_feed_is_deleted_from_the_project` (заменяет `a_document_is_not_deleted_from_the_feed`) + в `shown()` документ `deletable: true` | `tests/feed.rs` | `… --test feed document` → FAIL: `Refused("Документ из ленты не удаляется …")` |
| 7 | Удаление документа: только `stays_inside` и только если `project_feed` держит этот путь как документ; `deletable: true` | `feed.rs` | `cargo test -p livingdocs-core --test feed` → PASS |
| 8 | Тест-страж `a_document_the_feed_does_not_hold_is_refused` (CONTEXT.md, `docs/../CONTEXT.md`, путь из ремарки вне проекта) — зелёный до и после шага 7 | `tests/feed.rs` | → PASS (страж; RED не ожидается — доказываю, временно убрав проверку ленты: FAIL) |
| 9 | Заглушка `feed_folder` → `Err(Refused("…"))`; тесты `the_folder_of_an_item_lists_its_files_with_sizes` (сводка в `docs/summaries` + соседний файл и подпапка; медиа — папка данных) и `the_folder_of_what_the_feed_does_not_hold_is_refused` | `feed.rs`, `tests/feed.rs` | `… --test feed folder` → FAIL: `Err(Refused)` на первом, PASS на втором |
| 10 | `feed_folder`: проверка по ленте, `read_dir`, `entry.file_type().is_file()`, размер из `entry.metadata()`, сортировка по имени | `feed.rs` | `cargo test -p livingdocs-core --test feed` → PASS |
| 11 | Tauri: тест `the_folder_of_a_summary_is_listed` и правка `a_document_is_refused_by_the_feed_delete_command` → `a_document_outside_the_feed_is_refused…`; JSON-тест сводки с `size` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib feed` → FAIL: нет метода (компиляция) — исключение: новая команда |
| 12 | `AppState::feed_folder` + `#[tauri::command] feed_folder`, регистрация | `commands.rs`, `src-tauri/src/lib.rs` | тот же → PASS |
| 13 | Тест `formatSize`: 0 → «0 Б», 512 → «512 Б», 1024 → «1,0 КБ», 1 003 520 → «980 КБ», 1 468 006 → «1,4 МБ», 27 262 976 → «26 МБ», 1 048 575 → «1,0 МБ», 5 368 709 120 → «5,0 ГБ» | `src/fileSize.test.ts` | `npx vitest run src/fileSize.test.ts` → FAIL: модуль не найден |
| 14 | `formatSize` | `src/fileSize.ts` | тот же → PASS |
| 15 | Тесты `FeedPanel` «меню»: правый клик → меню «Показать в папке», «Удалить»; корзины на карточке нет; `Shift+F10` и `ContextMenu` открывают; стрелки ходят; Esc закрывает, фокус на карточке; клик мимо закрывает | `src/FeedPanel.test.tsx` | `npx vitest run src/FeedPanel.test.tsx` → FAIL: нет `menu` |
| 16 | `FeedCardMenu` в `FeedPanel`, у курсора (клавиатура — у карточки); корзина убрана; `api.ts`: `size?`, `FeedFolder`, `feedFolder` | `src/FeedPanel.tsx`, `src/api.ts`, `src/App.css` | тот же → PASS |
| 17 | Тесты «удаление» переписаны через меню: заголовок «Удалить «…»?», «Файл <путь> (<размер>) удалится с диска. Отменить нельзя.»; без `size` — без скобок; документ — строка про Claude Code и git, удаляется; «Отмена» ничего не меняет; отказ — alert | `src/FeedPanel.test.tsx` | → FAIL: имя диалога «Вы точно уверены?» |
| 18 | `ConfirmDialog` с `title` и `ReactNode`; текст подтверждения в `FeedPanel` | `src/ConfirmDialog.tsx`, `src/FeedPanel.tsx` | `npx vitest run src/FeedPanel.test.tsx src/ConfirmDialog.test.tsx` → PASS |
| 19 | Тест «Показать в папке»: `feed_folder` вызван с `kind`/`path`; окошко с путём и файлами с размерами, текущий — `aria-current`; Esc и клик мимо закрывают, фокус на карточке | `src/FeedPanel.test.tsx` | → FAIL: нет `dialog` «Папка» |
| 20 | `FolderPeek` рядом с карточкой | `src/FeedPanel.tsx`, `src/App.css` | → PASS |
| 21 | `Shell.test.tsx`: удаления из ленты — через меню и новый заголовок; удаление играющего подкаста по-прежнему его останавливает | `src/Shell.test.tsx` | `npx vitest run src/Shell.test.tsx` → FAIL до правки тестов, PASS после |
| 22 | Браузерный бэкенд: `size` у засеянных пунктов, `feed_folder`, удаление документа | `src/dev/browserBackend.ts` | `npx tsc --noEmit` → 0 ошибок |

**Отклонения от плана (по ходу):**

- Шаги 4–5: ссылки в ленту не попадают вовсе — `stays_inside` отбрасывает путь со ссылкой, `saved_in` и `MediaStore::list` смотрят тип записи без перехода по ссылке. Поэтому тест «документ-ссылка без `size`» заменён двумя: страж `a_document_reached_through_a_link_is_left_out_of_the_feed` и `an_item_of_unknown_size_is_sent_without_one` (доказан мутацией: без `skip_serializing_if` → `Some(Null)`). `size` по-прежнему читается через `symlink_metadata`.
- Шаги 7 и 10: `stays_inside` пропускает `..`, а лента показала бы документ `../x.md` из подправленного файла чатов. Удаление документа и `feed_folder` требуют пути из одних имён (`plain_relative`); тесты `…_or_outside_the_project_is_refused` и `the_folder_of_a_document_named_out_of_the_project_is_refused`. Обе проверки стража шага 8 доказаны мутацией: без `plain_relative` падают оба теста про `../outside.md`, без проверки по ленте — удаляется `CONTEXT.md`.
- Шаг 13: RED через заглушку `formatSize` (9 падений на значениях), а не через отсутствующий модуль.
- Шаг 18: `ConfirmDialog` получил `title` и `note` (вторая строка), а не `message: ReactNode` — `<p>` у остальных вызовов не меняется.
- Шаг 16: меню и окошко папки — в отдельном `src/FeedCardMenu.tsx`.

**Ревью** (`/code-review high`, Opus 5.5) — 6 находок, все подтверждены по коду и исправлены в этом же изменении:

1. Удалённый документ оставался открытой вкладкой и в дереве файлов → `Shell` закрывает вкладку и перечитывает файлы (тест `closes the tab of a document deleted in the feed…`).
2. Escape в меню или окошке папки закрывал и шторку сводки, и сложенную панель → Escape ловится на `window` в фазе захвата и дальше не идёт (два теста `…Escape…`).
3. Клавиша Menu на Windows шлёт `contextmenu` при отпускании — над меню открылось бы системное меню → у меню и окошка `contextmenu` отменяется (тест `turns away the window's own menu…`).
4. Отказ уже закрытого запроса папки всплывал в ленте → номер запроса, устаревший ответ отбрасывается (тест `drops a failure of a folder already closed`).
5. Окошко папки укладывалось в окно до загрузки списка и потом уходило за нижний край → пересчёт по содержимому; проверено в браузере (низ 416 при окне 420).
6. Длинный путь медиа без точек переноса вылезал из подтверждения → `overflow-wrap: anywhere`; проверено в браузере.

**Итоговая проверка:** `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace -j 1` (через очередь, частями при нехватке памяти) → 0 failures; `npx tsc --noEmit`; `npm test -- --maxWorkers=2` → 0 failures; приёмка в браузере (vite 1431 + Playwright): меню, окошко папки, подтверждение подкаста и документа, светлая и тёмная темы — скриншоты.
