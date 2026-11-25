# 019: Хвосты ревью веток 015 и 017 — ошибки медиа, файлы пакетов, scope протокола asset

Status: done
Spec: —
Blocked by: 017-chat-layout.md
Touches: core/composer, core/sync, core/media, tauri/commands, tauri/config, ui/MediaPanel, ui/ProjectFiles
Type: AFK
Triage: ready-for-agent

**Откуда:** `/review ed556a0` (оси Standards и Spec, 2026-11-10). До слияния исправлены: чужой список файлов при смене папки или провайдера, строка про перезагрузку окна в `user-guide.md`, `MediaKind::ALL` в рецепте `development.md`. Остальное разобрано на триаже 2026-11-25 (см. Comments): поведение и безопасность — здесь, запахи кода — в `039-review-cleanups-015-017.md`.

## Бриф для агента

> *Сгенерировано ИИ при триаже.*

**Категория:** bug

**Кратко:** ошибки таймаута и лимита генерации медиа не называют доступный блокнот «недоступным»; у упавшего пакета в «Файлах проекта» видны его файлы; длинная причина пропуска переносится в узком окне; протокол `asset` открывает окну только готовые подкаст и видео.

### Сейчас

1. **Ошибки медиа.** `SyncError::Provider` оборачивает любую `ProviderError` текстом «Блокнот недоступен: {0}». Поэтому таймаут генерации (`ProviderError::MediaTimedOut`) и лимит (`ProviderError::RateLimited`) приходят в «Студию» как «Блокнот недоступен: Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже», хотя блокнот доступен. Тесты `MediaPanel` закрепляют этот текст.
2. **Файлы пакета.** `project_files` для `PackageOutcome::Skipped` и `PackageOutcome::Failed` отдаёт пустой список файлов: у этих вариантов `PackageOutcome` есть только `name` и `reason`. Чаще всего пропуск значит «файлов нет» («нет ADR в docs/adr», «нет docs/client»), и показывать нечего. Но когда пакет упал на нечитаемом файле или пакет документации заказчика пропущен из-за отказа всех PDF, компоновщик уже знает файлы пакета, а окно их не показывает.
3. **Перенос в узком окне.** У `.file-package-state` (состояние и причина пакета в «Файлах проекта») нет `overflow-wrap: anywhere`, у соседнего `.files-note` он есть. Длинная причина без пробелов (путь, имя файла) может дать горизонтальную прокрутку при ширине окна 480 px.
4. **Scope протокола `asset`.** `app.security.assetProtocol.scope` — `["$APPDATA/media/**"]`. Через протокол окно читает только `podcast.m4a` и `video.mp4` (`convertFileSrc`), инфографика идёт `data:` URL. Сейчас окну открыты и PNG, и недокачанные `*.part`.

### Должно быть

1. Генерация медиа, упавшая по таймауту или лимиту, показывает текст `ProviderError` без префикса: «Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже», «Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов». Остальные ошибки провайдера при генерации медиа (вход, сеть, `Failed`) сохраняют «Блокнот недоступен: …»: для них это правда. `ErrorKind` в IPC не меняется (`provider`).
2. У пакета `Failed` или `Skipped`, для которого компоновщик уже собрал список файлов, «Файлы проекта» показывают эти файлы так же, как у готового пакета; у пропуска «файлов нет» список по-прежнему пуст. Синхронизация и итог синхронизации не меняются.
3. Причина пропуска или сбоя без пробелов переносится внутри карточки пакета; при ширине окна 480 px в колонке «Проект» нет горизонтальной прокрутки.
4. Scope протокола `asset` — только готовые файлы медиа, которые окно реально читает: `$APPDATA/media/**/podcast.m4a` и `$APPDATA/media/**/video.mp4`. Плеер подкаста и видео работает как раньше; `docs/architecture.md` описывает новый scope.

### Ключевые интерфейсы

- `SyncError` и его `Display` (или маппинг ошибок медиа-команд в `CommandError`): таймаут и лимит медиа — без префикса «Блокнот недоступен».
- `PackageOutcome::Skipped` / `PackageOutcome::Failed` в компоновщике: при необходимости — список файлов пакета, известных к моменту отказа; `PackageFiles.files` его отдаёт. Сериализация `PackageFiles` для окна не меняет формы (поле `files` уже есть).
- `app.security.assetProtocol.scope` в конфиге Tauri.
- Стиль состояния пакета в «Файлах проекта» (`.file-package-state`).

### Критерии приёмки

- [x] Таймаут генерации подкаста, видео и инфографики → в окне текст без «Блокнот недоступен:»; тест на команду медиа или на `CommandError::from`, а тесты `MediaPanel` обновлены под новый текст. — `not_generated_in_time_names_the_wait_and_not_an_unavailable_notebook` (все три вида), `media_not_generated_reaches_the_window_as_a_provider_error_without_unavailable`; фикстуры `MediaPanel.test.tsx` без префикса.
- [x] Лимит генерации (`RateLimited`) при генерации медиа → текст без префикса; `AuthRequired` или `Network` при генерации медиа → прежний текст с «Блокнот недоступен:». — `not_generated_for_the_rate_limit_says_so_and_not_an_unavailable_notebook`, `not_generated_without_login_is_still_an_unavailable_notebook`.
- [x] Вопрос блокноту, анализ несоответствий и синхронизация показывают `RateLimited` как раньше (тесты `ChatPanel` и `SyncPanel` с «Блокнот недоступен: …» не меняются). — `NotGenerated` создаёт только `project_media`; `ChatPanel.test.tsx` и `SyncPanel.test.tsx` не тронуты.
- [x] Пакет, упавший на нечитаемом файле, приходит из `project_files` со списком своих файлов; пропуск «нет ADR в docs/adr» — с пустым списком (тест в `livingdocs-core`). — `package_that_fails_on_a_file_is_listed_with_its_files`, `decision_that_is_not_utf8_fails_the_package_with_all_its_files`, `client_folder_of_refused_pdfs_skips_the_package_with_those_pdfs`; пропуски «нет …» сверяются с `files: []` прежними тестами.
- [x] Причина без пробелов длиной больше ширины колонки переносится: живая проверка окна на ширине 480 px, горизонтальной прокрутки нет. — 2026-11-25, `tauri dev` + CDP, проект с ADR `0002-очень_длинное_имя…` (≈190 символов без пробелов, не UTF-8): до правки страница `scrollWidth` 1303 при `clientWidth` 465 — распирала карточка пакета в итоге синхронизации (`.package` без переноса); после `overflow-wrap: anywhere` у `.package` — 465 = 465. Строка причины под деревом (`.files-left`) переносилась и до правки (417 px из 433). Файлы упавшего пакета видны в дереве с красной отметкой «ошибка».
- [x] Scope `asset` — два шаблона выше; живая проверка: сгенерированный фейковым провайдером подкаст и видео играют в окне; запрос `asset:` к `infographic.png` из той же папки отклоняется. — 2026-11-25, `tauri dev` + CDP: `podcast.m4a` и `video.mp4` — `readyState` 4, `currentTime` растёт; побайтные копии подкаста `podcast.m4a.part` и `copy.m4a` в той же папке — `MediaError` code 4. Вместо `infographic.png` проверены копии того же аудио: PNG медиа-элемент не играет и при открытом scope, а `fetch` к `asset:` запрещает CSP (`connect-src` без `asset:`), так что отказ на PNG ничего бы не доказал.
- [x] `docs/architecture.md` описывает новый scope.

### Вне рамок

- Префикс «Блокнот недоступен» у ошибок чата, анализа и синхронизации.
- Таймаут инфографики (решено на триаже: общий `MediaTimedOut` для всех видов — так задумано).
- Запахи кода из исходного списка — тикет `039-review-cleanups-015-017.md`.
- Слово «Студия» — внесено в `CONTEXT.md` на триаже.

## План
- **Base:** `fix/review-followups-015-017` от `main` @ `507400b`, worktree `D:\LivingDocs-019`
- **Уточнение к брифу (2026-11-25, при чтении кода):** «Файлы проекта» с 2026-11-10 стали деревом папок. Причины пропуска и сбоя выводятся списком `.files-left`, у которого `overflow-wrap: anywhere` уже есть; `.file-package*` в `App.css` нигде не используется. Поэтому п. 3 брифа сводится к удалению мёртвого CSS и живой проверке на 480 px. В п. 2 брифа «так же, как у готового пакета» значит: в дереве, с отметкой «ошибка» или «пропущен» вместо «в блокноте»; строка с причиной под деревом остаётся. `buildTree` сейчас пропускает такие пакеты целиком.
- **Seams:** `media::project_media` (core, `tests/media.rs`); `CommandError::from(SyncError)` (unit в `src-tauri`); `composer::compose` и `sync::project_files` (`tests/composer.rs`, `tests/project_files.rs`); компонент `ProjectFiles` (`src/ProjectFiles.test.tsx`); живое окно через CDP — 480 px и scope `asset`.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Каркас без поведения: `SyncError::NotGenerated(ProviderError)` с текстом `{0}`, в `CommandError::from` → `ErrorKind::Provider` (match исчерпывающий); поле `files: Vec<String>` у `PackageOutcome::Skipped` и `::Failed`, все конструкторы и тестовые хелперы — `Vec::new()` | `core/src/sync.rs`, `core/src/composer.rs`, `core/src/reconcile.rs`, `src-tauri/src/commands.rs`, `core/tests/composer.rs`, `core/tests/reconcile.rs` | `cargo check --workspace --tests` → OK |
| 1 | Тесты медиа: генератор отвечает `MediaTimedOut { Podcast, 45 }` → текст ошибки ровно «Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже»; `RateLimited` → «Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов»; `AuthRequired` → начинается с «Блокнот недоступен: » | `core/tests/media.rs` | `cargo test -p livingdocs-core --test media not_generated` → FAIL: `left: "Блокнот недоступен: Gemini Notebook не успел…"` (тест про `AuthRequired` проходит сразу — держит неизменность) |
| 2 | `project_media`: `MediaTimedOut` и `RateLimited` генератора → `SyncError::NotGenerated` до `lost_notebook` | `core/src/media.rs` | та же команда → PASS; `--test media` целиком → PASS |
| 3 | Unit `CommandError::from(SyncError::NotGenerated(MediaTimedOut))` → `kind: provider`, текст без префикса. Проходит сразу (маппинг из шага 0), держит от регрессии | `src-tauri/src/commands.rs` (tests) | `cargo test -p livingdocs --lib not_generated` → PASS |
| 4 | Тесты компоновщика: нечитаемый `CONTEXT.md` → `Failed` с `files: ["CONTEXT.md"]` (правка ожидания существующего теста); ADR-пакет с одним файлом не в UTF-8 → `Failed` со всеми файлами ADR; `docs/client` только с отказавшими PDF → `Skipped` с этими PDF; «нет docs/client» → `files` пуст. `project_files`: упавший пакет приходит со своими файлами | `core/tests/composer.rs`, `core/tests/project_files.rs` | `cargo test -p livingdocs-core --test composer --test project_files --no-fail-fast` → FAIL: `files: []` вместо списка |
| 5 | Компоновщик заполняет `files` там, где файлы уже известны (`single_file`, `read_and_assemble`, `client`); `project_files` передаёт их в `PackageFiles` | `core/src/composer.rs`, `core/src/sync.rs` | та же команда → PASS; `--test reconcile --test sync` → PASS |
| 6 | Тест окна: упавший пакет с файлом `docs/adr/0002-bad.md` → в дереве `treeitem` с этим путём и отметкой «ошибка»; пропущенный с файлом — «пропущен»; строка «… — ошибка: …» под деревом остаётся; пропуск без файлов в дерево не попадает | `src/ProjectFiles.test.tsx` | `npx vitest run src/ProjectFiles.test.tsx` → FAIL: `Unable to find role="treeitem"` с этим путём |
| 7 | `buildTree` берёт файлы пакетов `skipped` и `failed`; `stateText` — «пропущен», «ошибка»; цвет `.tree-file--failed` и `--skipped`. Мёртвые `.file-package*` из `App.css` удалены | `src/ProjectFiles.tsx`, `src/App.css` | та же команда → PASS; `npx tsc --noEmit` → чисто |
| 8 | Тексты ошибок таймаута и лимита в фикстурах `MediaPanel.test.tsx` — как их теперь шлёт бэкенд (без префикса) | `src/MediaPanel.test.tsx` | `npx vitest run src/MediaPanel.test.tsx` → PASS |
| 9 | Scope `asset`: `["$APPDATA/media/**/podcast.m4a", "$APPDATA/media/**/video.mp4"]`; `docs/architecture.md` — новый scope | `src-tauri/tauri.conf.json`, `docs/architecture.md` | живая проверка, шаг 10 |
| 10 | Живая проверка (`tauri dev` из worktree, CDP, фейковый провайдер; бэкап `%APPDATA%\dev.livingdocs.desktop` до и сверка после): ширина 480 px, проект с длинным именем файла не в UTF-8 → строка причины переносится, `scrollWidth` колонки «Проект» = `clientWidth`, файл виден в дереве с «ошибка»; подкаст и видео играют (`readyState`, `currentTime` растёт); `fetch` по `convertFileSrc` к `infographic.png` той же папки отклоняется | — | вручную через CDP |
| 11 | Тикет: критерии, `Status: done` | этот тикет | — |

**Отклонения от плана (2026-11-25):** шаг 7 — кроме `.file-package*` удалён и мёртвый `.file-list`; шаг 10 нашёл, что горизонтальную прокрутку на 480 px давала карточка `.package` итога синхронизации, а не «Файлы проекта» — ей добавлен `overflow-wrap: anywhere` (критерий «в колонке «Проект» нет горизонтальной прокрутки»); вместо `fetch` к `infographic.png` (его запрещает CSP при любом scope) отказ scope показан на побайтных копиях подкаста под другими именами. Существующий тест `client_folder_with_only_a_pdf_without_text_skips_the_package_naming_the_file` закреплял `files: []` для пакета заказчика из одних отклонённых PDF — ожидание обновлено под новое поведение (п. 2 брифа).

**Итоговая проверка:** `commands.rs` затронут → integration: `cargo test --workspace -j 1` (через очередь) → 0 failures и `npm test` → 0 failures; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `npx tsc --noEmit` → чисто; шаг 10.

## Исходный список ревью

### Поведение

- [x] Таймаут и лимит медиа приходят в окно с префиксом «Блокнот недоступен: …» → бриф, п. 1.
- [x] Длинная причина пропуска без пробелов при ширине 480 px → бриф, п. 3.
- [x] У пропущенного или упавшего пакета в «Файлах проекта» не показаны его файлы → бриф, п. 2.
- [x] `MediaTimedOut` срабатывает и для инфографики — так задумано (триаж 2026-11-25).

### Безопасность

- [x] Scope asset protocol `$APPDATA/media/**` открывает и PNG, и `*.part` → бриф, п. 4: сузить до подкаста и видео.

### Чистота кода

- [x] `MediaKind::ALL` перечислен вручную — рядом исчерпывающий `match`, новый вид не компилируется без `ALL` (сделано в 018, `985a858`).
- [x] `formatElapsed`: голое `60`; имя `FilesState`; места `project_files` и `minutes_ru`; ветвление по `MediaKind` в обход `KINDS` → перенесены в `039-review-cleanups-015-017.md`.
- [x] Слово «Студия» (правая колонка) — внесено в `CONTEXT.md` (триаж 2026-11-25).

## Comments

**Триаж 2026-11-25.** Все пункты сверены с `main` @ `2969f13`: пункты 1–3 и scope в силе. Решения мейнтейнера: разрезать тикет — поведение и безопасность здесь (bug, AFK, `ready-for-agent`), запахи кода — в отдельный тикет; `MediaTimedOut` для инфографики — задумано, пункт закрыт; scope `asset` — сузить до `podcast.m4a` и `video.mp4`; текст таймаута и лимита медиа — без префикса. «Студия» — термин `CONTEXT.md`. `Type` сменён с HITL на AFK: вопросы суждения решены.

**Ревью 2026-11-25** (`/code-review medium`, незакоммиченное дерево `D:\LivingDocs-019`). Принято и исправлено в этом же изменении: файлы пакета, не попавшего в блокнот, были кнопками в дереве, а открыть их нельзя — `Catalog` знает только готовые пакеты («Файл не входит в блокнот»); теперь такие файлы видны без кнопки, приглушённо, с подсказкой «пакет … не попал в блокнот». К ♻️-коммиту: лишний `clone` путей в цикле пакета заказчика; doc-комментарий `files` только у `Skipped`. Отклонено: отметка «ошибка» у здоровых файлов упавшего пакета — состояние в дереве по пакету, сломанный файл называет строка причины. Вне тикета: отклонённые PDF готового пакета заказчика в дереве не видны (видны только предупреждением), а у пакета из одних отклонённых PDF — видны; код-пакеты молча пропускают нечитаемые файлы (так было и описано в `code()`).
