# Видеообзор по кнопке: тикет 018

**Дата:** 2026-11-10 · **Проект:** LivingDocs · main · 018 Видеообзор — done · Видео в окне (фейк) — проверено · main @ 985a858 — запушено

- **Коммиты:** 1 (с 5aebe99)
- **Файлы:** 23
- **Строки:** +534 −47
- **Rust-тесты:** 179 → 189 (core 141 → 147, src-tauri 38 → 42)
- **UI-тесты:** 68 → 73 (vitest)
- **Живая проба CLI:** ≈9 мин (brief, 2:22, 13,1 МБ)
- **Заготовка фейка:** 90 КБ (H.264 640×360, 3 с)

## Итог

- Кнопка «Видео» генерирует короткий видеообзор блокнота на русском в стиле рисунков на доске, сохраняет `video.mp4` и играет его в окне.
- Пока идёт генерация любого медиа, все три кнопки неактивны; видео видно после перезагрузки окна.
- Тестовые ответы CLI для видео записаны с живой пробы до кода; бюджет ожидания 30 минут взят из замера.
- Фейковый провайдер отдаёт 3-секундный ролик из готовой инфографики со звоном.
- Новый вид медиа не компилируется, пока его не внесли в `MediaKind::ALL`.

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Справа «Видео» — «Видео генерируется — обычно 5–15 минут · 0:00», все кнопки медиа неактивны.
2. Готово — плеер 16:9 под подкастом, «Сохранено: video.mp4 · сделано …».
3. F5 — плеер на месте; во весь экран — кнопкой плеера.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Медиа | инфографика и подкаст | инфографика, подкаст и видео |
| Таймаут видео | — | «Gemini Notebook не успел сгенерировать видео за 30 минут. Попробуйте позже» |

### Ограничения

- Видео из окна на Gemini Notebook не проверено: лимит генерации видео на аккаунте исчерпан. Генерация на Gemini проверена пробой из CLI.
- Префикс «Блокнот недоступен» у таймаута и лимита остаётся (тикет 019).

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] `MediaKind::Video` — два вида медиа → три; файл `video.mp4`, «видео» в текстах ошибок
- [изменено] Проверка `MediaKind::ALL` — список вручную, компилятор молчит → исчерпывающий `match` рядом с `ALL`
- [рефакторинг] `PodcastAudio` → `MediaFile` — тип только для подкаста → общий для подкаста и видео в Rust и TS
- [новое] Команда `video`, поле `MediaState.video` — — → по образцу подкаста

**Код**

- [новое] Рецепт видео в `MediaRecipe` — — → `--format brief --style whiteboard`, ожидание 1800 с
- [новое] Фикстуры 25–27 и `with_stderr` — — → ответы живого CLI; ожидание с 502 в stderr и кодом 0 — успех
- [новое] `fake-video.mp4` — — → WinRT `MediaComposition`: картинка + звон
- [изменено] `MediaPanel` — кнопки и показ для двух видов → `KINDS.video`, `<video controls>` 16:9

### Как это работает

Видео прошло по рецепту из `docs/development.md` без правок вне его пяти шагов: вариант `MediaKind`, рецепт CLI, заготовка фейка, команда Tauri, кнопка и показ в `MediaPanel`. Это проверка префакторинга «медиа по виду» из тикета 015.

До кода прошла живая проба из CLI: старт генерации запустил пользователь (квота), ожидание и скачивание — фоновыми командами сессии. Из неё взяты фикстуры, бюджет ожидания и текст подсказки; по пути CLI сам повторил HTTP 502 и вышел с кодом 0, это закреплено тестом.

Видео идёт в окно тем же путём, что подкаст: путь файла и `made_at` через IPC, файл — через asset protocol, `?v=made_at` против кэша. Scope и CSP из 015 уже покрывали `video.mp4`.

#### конфиг `проверка MediaKind::ALL` — `crates/livingdocs-core/src/provider.rs`

```rust
const _: fn(MediaKind) = |kind| match kind { … };
```

Безымянная константа-замыкание с исчерпывающим `match` стоит рядом с `ALL`. Новый вариант сначала ломает компиляцию именно здесь — так и вышло при добавлении `Video`: первая ошибка `provider.rs:99`. Неиспользуемой функции нет, поэтому clippy не ругается на мёртвый код.

```rust
const _: fn(MediaKind) = |kind| match kind {
    MediaKind::Infographic | MediaKind::Podcast | MediaKind::Video => {}
};

impl MediaKind {
    pub const ALL: [MediaKind; 3] = [MediaKind::Infographic, MediaKind::Podcast, MediaKind::Video];
```

#### тип `MediaRecipe (видео)` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
MediaKind::Video => Self { … }
```

Вся специфика видео для CLI — одна ветка рецепта: слово `video` для `generate` и `download`, формат и стиль, бюджет 1800 с. Общие шаги генерации не менялись.

```rust
MediaKind::Video => Self {
    kind,
    command: "video",
    brief: VIDEO_BRIEF,
    options: &["--format", "brief", "--style", "whiteboard"],
    ready_timeout_secs: VIDEO_READY_TIMEOUT_SECS,
    not_generated: "видео не сгенерировано",
},
```

#### тест `video_wait_that_retried_server_errors_on_stderr_still_succeeds` — `crates/livingdocs-core/tests/notebooklm_provider.rs`

```
fn video_wait_that_retried_server_errors_on_stderr_still_succeeds()
```

Фиксирующий тест: провайдер судит по коду выхода и JSON в stdout, а не по наличию stderr. Текст предупреждений — дословно из живой пробы. До реализации он падал только из-за заглушки `MediaUnsupported`, поведение разбора stderr уже было верным.

#### конфиг `make-fake-video.ps1` — `scratchpad (описан в docs/development.md)`

```powershell
powershell.exe -File make-fake-video.ps1 -Image … -Audio … -Out …
```

WinRT `MediaComposition` доступен только из Windows PowerShell 5.1. Коллекции `Clips` и `BackgroundAudioTracks` приходят как `__ComObject` без `Add`, поэтому метод вызывается через `ICollection[T]`. Рендер — `RenderToFileAsync` с профилем `CreateMp4`, 640×360, 150 кбит/с.

```powershell
[System.Collections.Generic.ICollection[Windows.Media.Editing.MediaClip]].GetMethod('Add').Invoke($composition.Clips, @($clip))
```

### Проба до кода

```mermaid
sequenceDiagram
  participant U as Пользователь
  participant S as Сессия
  participant C as notebooklm CLI
  U->>C: generate video … --format brief --style whiteboard
  C-->>U: task_id, pending
  S->>C: artifact wait --timeout 3600 (фон)
  C-->>S: completed за 447 с, 502 повторён в stderr
  S->>C: download video --force
  C-->>S: video.mp4 13,1 МБ
  S->>S: фикстуры 25–27, бюджет 1800 с
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/assets/fake-video.mp4` (новый) | +0 −0 | заготовка фейка: картинка 3 с под звон, H.264 |
| `crates/livingdocs-core/src/fake_provider.rs` | +4 −0 | видео из заготовки |
| `crates/livingdocs-core/src/media.rs` | +1 −0 | имя файла video.mp4 |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +16 −0 | рецепт видео, бриф, бюджет 1800 с |
| `crates/livingdocs-core/src/provider.rs` | +9 −1 | MediaKind::Video, проверка ALL, «видео» |
| `crates/livingdocs-core/tests/common/scripted_cli.rs` | +8 −0 | with_stderr для ответов с диагностикой |
| `crates/livingdocs-core/tests/fixtures/notebooklm/25-generate-video-started.json` (новый) | +4 −0 | живой ответ старта видео |
| `crates/livingdocs-core/tests/fixtures/notebooklm/26-artifact-wait-video-completed.json` (новый) | +6 −0 | живой ответ ожидания, ссылка обезличена |
| `crates/livingdocs-core/tests/fixtures/notebooklm/27-download-video.json` (новый) | +10 −0 | живой ответ скачивания |
| `crates/livingdocs-core/tests/media.rs` | +35 −0 | видео рядом с подкастом, ftyp, kept |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +132 −1 | аргументы, 502 в stderr, лимит, сбой, таймаут видео |
| `docs/architecture.md` | +3 −3 | команда video, файл video.mp4 |
| `docs/development.md` | +4 −3 | заготовка видео, фикстуры, рецепт вида с пробой до кода |
| `docs/how-it-works.md` | +4 −3 | видео в таблице медиа |
| `docs/user-guide.md` | +4 −3 | кнопка «Видео», сообщения |
| `src-tauri/src/commands.rs` | +104 −11 | MediaFile, video, MediaState.video |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация video |
| `src/App.css` | +9 −0 | плеер видео 16:9 |
| `src/MediaPanel.test.tsx` | +112 −9 | сценарии видео, мок video |
| `src/MediaPanel.tsx` | +27 −6 | KINDS.video, generateVideo, <video> |
| `src/SyncPanel.test.tsx` | +1 −1 | мок media_state с video: null |
| `src/api.ts` | +11 −6 | MediaKind video, MediaFile, generateVideo |
| `bash.exe.stackdump` (новый) | +29 −0 |  |

### Решения

#### Формат brief, стиль whiteboard
- **Почему:** короткий ролик по проекту; доска подходит под модули и путь данных
- **Отвергли:** explainer (длиннее), cinematic (нужна AI Ultra, 30–40 мин), short (вертикальный)
- **Риск:** —

#### Проба из CLI до кода
- **Почему:** фикстуры и бюджет из живого ответа; тариф проверен до работы
- **Отвергли:** фикстуры по исходникам, как у подкаста
- **Риск:** —

#### Бюджет ожидания 1800 с
- **Почему:** ≈3× от замера в 9 минут, совпадает с умолчанием CLI
- **Отвергли:** 2700 с как у подкаста; 1200 с
- **Риск:** замер один

#### Заготовка через MediaComposition
- **Почему:** из готовых картинки и звона, без генерации кадров
- **Отвергли:** кадры скриптом + MediaTranscoder; без заготовки
- **Риск:** —

#### Проверка ALL рядом с ним
- **Почему:** забытый вид не компилируется
- **Отвергли:** только строка в рецепте документации
- **Риск:** —

#### ♻️ и ✨ одним коммитом
- **Почему:** решение пользователя
- **Отвергли:** отдельный ♻️-коммит
- **Риск:** —

### Проверка

- cargo test --workspace -j 2: exit 0 · core 147, src-tauri 42
- vitest: 73 / 73
- tsc --noEmit: 0
- cargo clippy -D warnings: exit 0
- cargo fmt --check: exit 0
- Живое видео в окне, фейк: заготовка 3 с играет
- Видео из окна на Gemini (лимит аккаунта; генерация проверена пробой CLI): не проверено

Ревью не проводилось: видео добавлено по рецепту поверх каркаса, прошедшего /review утром. Статус CI на push не проверен.

### Коммиты

- `985a858` Generate a video overview of the project's notebook on request

### Ход сессии

1. **Допрос.** `/grill-me` в два раунда: формат, бриф, префакторинг, проба, стиль, заготовка, показ, бюджет.
2. **Проба.** Старт генерации из CLI запустил пользователь; ожидание 447 с и скачивание — фоновыми командами. Видео 2:22, 13,1 МБ.
3. **Префакторинг.** Проверка `ALL` и `MediaFile`; core 141, Tauri 38, UI 68 — зелёные. Прогон в новом worktree шёл 28 минут: сборка с нуля.
4. **Заготовка.** `MediaComposition` из PowerShell 5.1; первый запуск упал на `Clips.Add`, обход через `ICollection[T]`.
5. **TDD.** RED → GREEN по слоям: core `MediaUnsupported`, CLI 5 тестов, Tauri заглушка `Internal`, UI «нет кнопки Видео».
6. **Контракт IPC.** 22 теста `SyncPanel` упали: мок `media_state` без `video` ронял панель. Мок обновлён.
7. **Выпуск.** Коммит `985a858`, fast-forward в `main`, push, пересборка exe, worktree удалён. Видео на фейке в живом окне играет; на Gemini из окна — после восстановления лимита.

## Дальше

### Открытые вопросы

- **Видео из окна на Gemini.** После восстановления лимита: провайдер «Gemini Notebook» → «Видео» → плеер.
- **019 Хвосты ревью.** Префикс «Блокнот недоступен» у таймаута и лимита, `overflow-wrap` на 480 px, файлы у пропущенного пакета, scope asset protocol, запахи.
- **Статус CI.** Прогон GitHub Actions на `985a858` не проверен.

### Ссылки

- Тикет 018: `issues/018-video-media.md`
- Тикет 019: `issues/019-review-followups-015-017.md`
- Рецепт вида медиа: `docs/development.md`
