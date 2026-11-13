# 018: Видеообзор по кнопке

Status: done (main @ 985a858, запушено 2026-11-10)
Blocked by: issues/015-podcast-button.md

**Что сделать:** рядом с «Инфографика» и «Подкаст» кнопка «Видео» запускает генерацию видеообзора блокнота на русском, показывает прогресс, сохраняет mp4 локально и показывает плеер в окне. Последнее видео видно после перезапуска окна. Пока идёт одна генерация медиа, вторая не запускается. Фейковый провайдер отдаёт заготовленное короткое видео.

Запрос пользователя (2026-11-10): справа «создание картинки и видео».

## Критерии приёмки

- [ ] Кнопка запускает генерацию, во время генерации повторный запуск недоступен.
- [ ] Готовое видео сохраняется локально и воспроизводится в окне.
- [ ] Последнее видео видно после перезапуска окна.
- [ ] Ошибка, лимит и таймаут показываются понятным текстом.
- [ ] Фейковый провайдер отдаёт заготовленное видео без сети.

## Решения (`/grill-me`, 2026-11-10)

- Формат `brief`, стиль `whiteboard`, `--language ru`.
- Бриф: «Покажи проект зрителю, который видит его впервые: какую задачу он решает, как он устроен — модули и путь данных от документации до блокнота — и какие решения в нём приняты и почему».
- Бюджет `artifact wait` — 1800 с (30 мин); подсказка «Видео генерируется — обычно 5–15 минут».
- Первым коммитом ♻️ — `MediaKind::ALL` под проверкой исчерпывающего `match` (хвост ревью из 019).
- Заготовка фейка: WinRT `MediaComposition` — `fake-infographic.png` 3 с + дорожка `fake-podcast.m4a` → H.264 MP4. Нет энкодера — сгенерированные кадры.
- Показ: `<video controls>` под кнопками, 16:9 на ширину колонки; результаты в порядке кнопок.

### Проба на живом блокноте (2026-11-10, до кода)

- `generate video … --format brief --style whiteboard --language ru -n 91854499-… --json` → `{"task_id": …, "status": "pending"}`.
- `artifact wait --timeout 3600` → `completed` за 447 с (≈9 мин от старта); по пути HTTP 502 на `LIST_ARTIFACTS`, CLI повторил сам, предупреждения в stderr, код 0.
- `download video … --force` → `download_single`, `downloaded`, 23 с. Файл MP4 (`ftyp mp42`), 13,1 МБ, 1280×720, 2:22, название «Архитектура LivingDocs».

## План
- **Base:** `feat/018-video` от `main` @ `5aebe99`, worktree `D:\LivingDocs-018`
- **Seams:**
  - core: `MediaGenerator::generate(MediaKind::Video, …)` — через `NotebookLmProvider<&ScriptedRunner>` (фикстуры 25–27 с живого CLI) и `FakeProvider`; `media::project_media(Video)`, `MediaStore::kept(key, Video)`;
  - Tauri: `AppState::video(root)`, `AppState::media_state(root)` (юнит-тесты в `commands.rs`);
  - UI: `MediaPanel` через `mockIPC` + `mockConvertFileSrc("windows")`.

### Коммит 1 — ♻️ (поведение не меняется)

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| R1 | Рядом с `MediaKind::ALL` — `const _: fn(MediaKind)` с исчерпывающим `match`: новый вариант не компилируется, пока его не внесли и в `ALL` | `crates/livingdocs-core/src/provider.rs` | `cargo test -p livingdocs-core` → PASS |
| R2 | `PodcastAudio` → `MediaFile { path, made_at }` (Rust и TS): им же будет отдаваться видео | `src-tauri/src/commands.rs`, `src/api.ts`, `src/MediaPanel.tsx`, `src/MediaPanel.test.tsx` | `cargo test -p livingdocs --lib` → PASS; `npx vitest run` → 68 PASS; `npx tsc --noEmit` → 0 |

### Коммит 2 — ✨ видео по кнопке

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Заготовка `fake-video.mp4` (H.264, 3 с, картинка + звон); `MediaKind::Video` с файлом `video.mp4`, `accusative` = «видео»; фейк и `MediaRecipe` пока отвечают `MediaUnsupported` | `crates/livingdocs-core/assets/fake-video.mp4`, `src/{provider,media,fake_provider,notebooklm_provider}.rs` | `cargo check -p livingdocs-core` → OK |
| 1 | Тест: `project_media(Video)` с фейком кладёт `video.mp4` (байты 4..8 = `ftyp`), `kept(Video)` его находит | `tests/media.rs` | `cargo test -p livingdocs-core --test media` → FAIL: `MediaUnsupported` |
| 2 | Фейк отдаёт заготовку (`include_bytes!`), «видео не сохранено» | `src/fake_provider.rs` | тот же тест → PASS |
| 3 | Тесты CLI: `generate video <бриф> --format brief --style whiteboard --language ru -n <id> --json` → `artifact wait <id> -n <id> --timeout 1800 --json` → `download video <dest> -a <id> --force -n <id> --json`; лимит → `RateLimited`; провал на сервере → «видео не сгенерировано: …»; таймаут → «Gemini Notebook не успел сгенерировать видео за 30 минут. Попробуйте позже»; ожидание с предупреждениями 502 в stderr и кодом 0 — успех. Фикстуры `25-generate-video-started`, `26-artifact-wait-video-completed`, `27-download-video` — с живого CLI (url и путь обезличены) | `tests/notebooklm_provider.rs`, `tests/common/scripted_cli.rs`, `tests/fixtures/notebooklm/25..27-*.json` | `cargo test -p livingdocs-core --test notebooklm_provider` → FAIL: `MediaUnsupported` |
| 4 | `MediaRecipe` для видео: `command: "video"`, опции формата и стиля, `VIDEO_READY_TIMEOUT_SECS = 1800`, `VIDEO_BRIEF` | `src/notebooklm_provider.rs` | тот же тест → PASS |
| 5 | Тесты команд: `video` после синхронизации → `{ path, made_at }` под `media/fake/…/video.mp4`; до синхронизации — `not_synced`; при идущей генерации подкаста — `busy`; `media_state` отдаёт `video` и `generating: "video"` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib` → FAIL: `no method named video` |
| 6 | `AppState::video`, команда `video`, `MediaState.video`, регистрация | `src-tauri/src/{commands,lib}.rs` | → PASS |
| 7 | UI-тесты: «Видео» → «Видео генерируется — обычно 5–15 минут · 0:00», все кнопки неактивны → `<video>` с `src` от `convertFileSrc` и «Сохранено: video.mp4»; хранимое видео после открытия окна; идущая генерация после открытия — «Видео генерируется…», затем плеер; таймаут — текстом | `src/MediaPanel.test.tsx` | `npx vitest run src/MediaPanel.test.tsx` → FAIL: `Unable to find role "button" name "Видео"` |
| 8 | `KINDS.video`, `generateVideo`, плеер `<video controls>`, стиль 16:9 | `src/MediaPanel.tsx`, `src/api.ts`, `src/App.css` | → PASS; `npx tsc --noEmit` → 0 |
| 9 | Документация: видео в user-guide и how-it-works, заготовка в development | `docs/*.md` | — |

## Ход реализации (2026-11-10)

- По просьбе пользователя ♻️ и ✨ — одним коммитом.
- R1 подтверждён компилятором: после добавления `Video` первой ошибкой стала `provider.rs:99` — `match` рядом с `ALL`.
- RED → GREEN: core `media` (`MediaUnsupported` → PASS), CLI 5 тестов (`MediaUnsupported` → PASS; тест про 502 в stderr — фиксирующий: поведение уже было верным), Tauri 4 теста (заглушка `Internal` → PASS, 42/42), UI 5 тестов (`Unable to find role "button" name "Видео"` → PASS, 73/73).
- Мок `media_state` в `SyncPanel.test.tsx` дополнен `video: null`: без поля панель падала на `mediaSource(undefined)`.
- Заготовка `fake-video.mp4` (90 КБ, 3 с, 640×360) собрана `MediaComposition`; H.264-энкодер на машине есть.
- Итог: `cargo test --workspace -j 2` exit 0 (core 147, `src-tauri` 42), vitest 73/73, tsc 0, clippy и fmt чисто. Ревью не проводилось (по рекомендации: каркас утром прошёл `/review`). Коммит `985a858`, fast-forward в `main`, push.
- **Живая проверка в окне (фейк) пройдена** 11:21: «Видео» → плеер, заготовка 3 с играет (подтвердил пользователь); `media\fake\…\video.mp4` 91 687 байт.
- **Не проверено:** видео из окна на Gemini Notebook — лимит генерации видео на аккаунте исчерпан. Сама генерация на Gemini проверена пробой из CLI.

**Итоговая проверка:** `test-slot.sh -- cargo test --workspace -j 2` → 0 failures; `npx vitest run` → 0 failures; `npx tsc --noEmit`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` → чисто. Живая: `tauri dev` из worktree, фейк → «Видео» → плеер играет заготовку; F5 → плеер на месте. На Gemini — повторная генерация не обязательна (проба уже прошла), по желанию пользователя.
