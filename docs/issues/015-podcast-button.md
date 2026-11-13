# 015: Подкаст по кнопке

Status: done (слито в main @ 5aebe99 вместе с 017, запушено 2026-11-10)
Blocked by: issues/013-infographic-survives-restart.md

**Что сделать:** рядом с «Инфографика» кнопка «Подкаст» запускает генерацию аудиообзора блокнота на русском, показывает, что генерация идёт (это десятки минут), сохраняет аудио локально и даёт прослушать его в окне. Последний подкаст проекта виден после перезапуска окна так же, как инфографика (тикет 013). Генерация только по кнопке: она расходует квоту. Пока идёт одна генерация медиа, вторая не запускается. Провайдер без медиа скрывает кнопку; фейковый провайдер отдаёт заготовленный короткий аудиофайл.

**На демо:** «Подкаст» → прогресс → плеер с подкастом по проекту LivingDocs.

## Критерии приёмки

- [x] Кнопка запускает генерацию, во время генерации повторный запуск недоступен.
- [x] Готовый подкаст сохраняется локально и воспроизводится в окне.
- [x] Последний подкаст виден после перезапуска окна.
- [x] Ошибка, превышение лимита и таймаут показываются понятным текстом.
- [x] Фейковый провайдер отдаёт заготовленное аудио без сети.

## Решения (раунд перед планом, 2026-11-10)

- Аудио в окно — через asset protocol (`convertFileSrc`), scope только `$APPDATA/media/**`; инфографика остаётся на `data:` URL.
- Одна панель «Медиа»: обе кнопки неактивны, пока идёт любая генерация; бэкенд отдаёт `media_state` с обоими медиа и видом идущей генерации.
- Фейковое аудио — короткий AAC m4a, сгенерированный локально (тон 2–3 с через Windows Media Foundation), в `crates/livingdocs-core/assets/`.
- Параметры: `generate audio <бриф> --format deep-dive --length default --language ru`, ожидание `artifact wait --timeout 2700` (45 мин); таймаут — отдельная ошибка с понятным текстом.

## План
- **Base:** `feat/015-podcast-button` от `main` @ `ed556a0`, worktree `D:\LivingDocs-015`
- **Seams:**
  - core: `MediaGenerator::generate(kind, notebook, destination)` — через `NotebookLmProvider<&ScriptedRunner>` (фикстуры CLI) и `FakeProvider`;
  - core: `media::project_media(root, kind, provider, manifests, media)` и `MediaStore::kept(key, kind)`;
  - Tauri: `AppState::podcast(root)`, `AppState::media_state(root)` (юнит-тесты в `commands.rs`);
  - UI: `MediaPanel` через `mockIPC` + `mockConvertFileSrc("windows")`.

### Коммит 1 — ♻️ префакторинг «медиа по виду» (поведение не меняется)

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| R1 | `MediaKind { Infographic }`; `MediaGenerator::infographic` → `generate(kind, …)`; `MediaStore::infographic_path/kept_infographic` → `path/kept(key, kind)`; `KeptInfographic` → `KeptMedia`; `project_infographic` → `project_media(kind)`; тесты переименованы | `crates/livingdocs-core/src/{media,provider,fake_provider,notebooklm_provider}.rs`, `tests/{media,fake_provider,notebooklm_provider}.rs` | `cargo test -p livingdocs-core` → PASS, число тестов как в baseline |
| R2 | `infographic_state` → `media_state` (`{ infographic, generating: "infographic" \| null }`); `MEDIA_BUSY` → «Медиа уже генерируется — дождитесь результата» | `src-tauri/src/{commands,lib}.rs` | `cargo test -p livingdocs` → PASS |
| R3 | `InfographicPanel` → `MediaPanel` на `media_state`; тесты переименованы, сценарии прежние | `src/MediaPanel.tsx`, `src/MediaPanel.test.tsx`, `src/api.ts`, `src/SyncPanel.tsx` | `npx vitest run` → 53 PASS; `npx tsc --noEmit` → 0 |

### Коммит 2 — ✨ подкаст по кнопке

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Заготовка: `fake-podcast.m4a` (AAC, 2–3 с); `MediaKind::Podcast` с файлом `podcast.m4a`, провайдеры пока отвечают `MediaUnsupported` | `crates/livingdocs-core/assets/fake-podcast.m4a`, `src/{media,provider}.rs` | `cargo check` → OK |
| 1 | Тест: `project_media(Podcast)` с фейком кладёт `podcast.m4a` (MP4: байты 4..8 = `ftyp`), `kept(Podcast)` его находит; упавшая генерация оставляет прежний файл | `tests/media.rs` | `cargo test -p livingdocs-core --test media` → FAIL: `MediaUnsupported` |
| 2 | Фейк отдаёт заготовленное аудио (`include_bytes!`) | `src/fake_provider.rs` | тот же тест → PASS |
| 3 | Тесты CLI: подкаст = `generate audio <бриф> --format deep-dive --length default --language ru -n <id> --json` → `artifact wait <id> --timeout 2700` → `download audio <dest> -a <id> --force`; лимит → `RateLimited` без ожидания; провал на сервере → «подкаст не сгенерирован: …», без скачивания. Фикстуры `22-generate-audio-started.json`, `23-download-audio.json` — по форме общего кода notebooklm-py 0.8.6 (`_run_generate`, `download_single`), не записаны вживую | `tests/notebooklm_provider.rs`, `tests/fixtures/notebooklm/22-*.json`, `23-*.json` | `cargo test -p livingdocs-core --test notebooklm_provider` → FAIL: `MediaUnsupported` |
| 4 | Реализация подкаста в `NotebookLmProvider`: аргументы и бюджет ожидания по виду, `not_generated(kind)` | `src/notebooklm_provider.rs` | тот же тест → PASS |
| 5 | Тест: `artifact wait` отвечает `{"status":"timeout"}` с кодом 1 → `ProviderError::MediaTimedOut { kind: Podcast, minutes: 45 }` с текстом «Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже»; фикстура `24-artifact-wait-timeout.json` по payload из `artifact_cmd.py` | `tests/notebooklm_provider.rs`, фикстура | → FAIL: `Failed("подкаст не сгенерирован: Timed out after 2700 seconds")` |
| 6 | `call` делится на `run` + `read_reply`; `wait_for_artifact` распознаёт таймаут | `src/{provider,notebooklm_provider}.rs` | → PASS; тест таймаута источника (`04-wait-timeout`) по-прежнему PASS |
| 7 | Тесты команд: `podcast` после синхронизации отдаёт `{ path, made_at }` под `media/<provider>/…/podcast.m4a`; до синхронизации — `not_synced`; во время генерации инфографики — `busy`; `media_state` отдаёт хранимый подкаст и `generating: "podcast"` только для своего проекта и провайдера | `src-tauri/src/commands.rs` | `cargo test -p livingdocs` → FAIL: заглушка `podcast` возвращает ошибку |
| 8 | `AppState::podcast`, команда `podcast`, `PodcastAudio`, `media_state.podcast` | `src-tauri/src/{commands,lib}.rs` | → PASS |
| 9 | UI-тесты: «Подкаст» → «Подкаст генерируется — обычно 10–30 минут · 0:00» → плеер `<audio>` с `src` от `convertFileSrc(path)` и подписью «Сохранено: … · сделан …»; пока идёт любая генерация, обе кнопки неактивны; хранимый подкаст виден после открытия окна; идущая генерация подкаста после открытия — «Подкаст генерируется…», затем плеер; ошибка/лимит/таймаут — текстом; без медиа — кнопок нет | `src/MediaPanel.test.tsx` | `npx vitest run src/MediaPanel.test.tsx` → FAIL: `Unable to find role "button" name "Подкаст"` |
| 10 | Кнопка, прогресс, плеер в `MediaPanel`; `generatePodcast`, `PodcastAudio` в `api.ts` | `src/MediaPanel.tsx`, `src/api.ts`, `src/App.css` | → PASS; `npx tsc --noEmit` → 0 |
| 11 | Asset protocol: `app.security.assetProtocol { enable, scope: ["$APPDATA/media/**"] }`, CSP `media-src 'self' asset: http://asset.localhost` (и в `devCsp`), фича `protocol-asset` | `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` | `cargo build -p livingdocs` (очередь) → OK; живая проверка ниже |

**Итоговая проверка:** `test-slot.sh -- cargo test --workspace -j 2` → 0 failures; `npx vitest run` → 0 failures; `npx tsc --noEmit`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` → чисто. Живая: `tauri dev` из worktree, фейковый провайдер → «Подкаст» → плеер играет заготовку; перезапуск окна → плеер на месте. На Gemini Notebook (≈20 мин, тратит квоту) — запускаешь ты: подкаст по `D:\LivingDocs` играет в окне.

## Итог реализации (2026-11-10, ночь)

- Коммиты на `feat/015-podcast-button`: ♻️ `99d398b` (медиа по виду), ✨ подкаст — следующим коммитом. Не слито в `main`, не запушено.
- Живая проверка в окне (`tauri dev` из worktree, фейковый провайдер, WebView2 CDP): «Подкаст» → плеер, `src` = `http://asset.localhost/…podcast.m4a?v=…`, `readyState 4`, длительность 3,02 с, воспроизведение идёт; после перезагрузки окна плеер на месте.
- **Не проверено:** генерация на настоящем Gemini Notebook (≈20 мин, тратит квоту) — за пользователем: провайдер «Gemini Notebook», папка `D:\LivingDocs`, «Подкаст».
- Фикстуры `22-generate-audio-started`, `23-download-audio`, `24-artifact-wait-timeout` выведены из исходников notebooklm-py 0.8.6, вживую не записаны.
- Ревью не проводилось (пользователь спал). Рекомендация: `/review ed556a0` с путём к этому тикету — меняется провайдер, команды и UI в 3 слоях.

## Утро 2026-11-10

- Полный `cargo test --workspace -j 2` через очередь — exit 0 (core 141, `src-tauri` 38).
- `/review ed556a0` (Standards + Spec, Opus) по 015 и 017 — блокеров нет; хвосты в `issues/019-review-followups-015-017.md`.
- **Живая проверка на Gemini Notebook пройдена:** после повторного `notebooklm login --browser chrome` «Подкаст» по `D:\LivingDocs` сгенерировался и играет в окне; `podcast.m4a` 20,8 МБ, 09:21. Фикстуры 22–23 совпали с живым CLI.
