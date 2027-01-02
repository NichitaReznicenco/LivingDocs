# Разработка

## Сборка и запуск

```powershell
npm install
npm run tauri dev          # окно с горячей перезагрузкой UI
cargo build -p livingdocs  # exe для хука Stop: target\debug\livingdocs.exe; рядом консольный livingdocs-cli.exe
```

Холодная сборка свежего checkout занимает около 10 минут. На машине с 6 ГБ памяти собирайте и тестируйте с `-j 2`. Библиотеки поиска по шаблонам (`regex` и её зависимости) собираются с оптимизацией и в профиле `dev`: без неё вырезание секретов при каждой синхронизации занимало около 35 секунд вместо двух.

## Тесты

```powershell
cargo test --workspace      # ядро и Tauri-слой
npx tsc --noEmit            # типы UI
npm test                    # vitest + Testing Library
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

CI (`.github/workflows/ci.yml`) гоняет то же самое только на PR в `main`, то есть перед выпуском, на `windows-latest`: задача Rust (fmt, clippy, test) и задача UI (tsc, vitest). На PR в `develop` тесты в CI не идут: прогони их локально. Номера тикетов и ADR (`docs.yml`) проверяются на каждом PR и после слияния в обе ветки.

### Где какие тесты

| Что | Где | Как |
|---|---|---|
| Компоновщик, манифест, синхронизация, сверка, чат, медиа | `crates/livingdocs-core/tests/*.rs` | Через публичный API с `FakeProvider` и временными папками |
| CLI-адаптер | `tests/notebooklm_provider.rs` | `ScriptedRunner` отдаёт заранее записанные ответы CLI из `tests/fixtures/notebooklm/*.json` и проверяет аргументы вызовов |
| Команды окна | `src-tauri/src/commands.rs` (`mod tests`) | `AppState` на временной папке данных |
| Окно | `src/*.test.tsx` | `mockIPC` и `mockConvertFileSrc` из `@tauri-apps/api/mocks`, запросы по ролям и подписям |

Фикстуры CLI в основном записаны с живого `notebooklm-py` 0.8.6. `22-generate-audio-started`, `23-download-audio` и `24-artifact-wait-timeout` выведены из исходников библиотеки (`_run_generate`, `download_single`, `artifact wait`); первые две совпали с живым подкастом 2026-11-10, ответ таймаута вживую не встречался. `25`–`27` (видео) записаны с живой пробы 2026-11-10; ссылка на видео в `26` обезличена.
При переходе на 0.8.7 фразы и коды ошибок сверены по исходникам, а `41-ask-rate-limited` и `42-ask-unresolved-citations` составлены по ним (`error_handler.py`, `_app/views.py`): живьём они не встречались.

### Заготовленные медиа фейкового провайдера

- `crates/livingdocs-core/assets/fake-infographic.png`;
- `crates/livingdocs-core/assets/fake-podcast.m4a` — трёхнотный звон 3 с, AAC в MPEG-4, ~33 КБ. Сделан из сгенерированного WAV через Windows Media Foundation (`MediaTranscoder`, профиль `CreateM4a`), потому что ffmpeg на машине разработки нет.
- `crates/livingdocs-core/assets/fake-video.mp4` — `fake-infographic.png` на 3 с под звон `fake-podcast.m4a`, H.264 640×360 в MPEG-4, ~90 КБ. Собран WinRT `MediaComposition` (`MediaClip.CreateFromImageFileAsync`, `BackgroundAudioTrack`, `RenderToFileAsync` с профилем `CreateMp4`) из Windows PowerShell 5.1: в PowerShell 7 нет проекции WinRT. Коллекции `Clips` и `BackgroundAudioTracks` пополняются через `ICollection[T].Add`.

## Живая проверка окна

Playwright и Chrome MCP до окна Tauri не достают, поэтому окно WebView2 проверяется через Chrome DevTools Protocol. Готовые сценарии лежат в `scripts/live/` и работают с собранной программой:

```powershell
npm run tauri build -- --no-bundle
npm run test:live                    # все сценарии сразу, около трёх минут
npm run test:live -- files settings  # только эти
```

| Сценарий | Что проверяет |
|---|---|
| `consent` | разрешение снимают посреди синхронизации, хука, «Сводки», «Сверки» и черновика |
| `files` | подсветка, цитата, ошибка синтаксиса, правка и несохранённое |
| `versions` | версии письма заказчика, закрытие программы с несохранённой правкой |
| `settings` | сброс, тема, выбор папки, слой целой папки, последняя папка после перезапуска |
| `reset` | сброс тестового проекта, пока его файлы заняты |
| `failures` | чат не записался; медиа, сводка и документ упали после перезагрузки окна, в том числе при свёрнутой ленте; шрифты и CSP |
| `questions` | вопрос в чате, пока блокнот отвечает и после отказа: один раз и на месте после F5 и другого чата; после F5 открыт тот же чат; сводка после «Стоп» и F5 |

Каждый сценарий открывает своё окно со своей папкой данных; вместо `notebooklm` и `claude` отвечает `stand-in.mjs`, наружу ничего не уходит. Его запускатель `run.mjs` собирает из `stand-in.rs` через `rustc`. Снимки и данные остаются во временной папке, её путь печатается первым. Системное окно выбора папки не открывается, его ответ подставлен. Новый сценарий — файл рядом и строка в списке `run.mjs`; что умеет драйвер, описано в `lib.mjs`.

Посмотреть окно вручную:

```powershell
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
npm run tauri dev
```

Дальше Node-скрипт открывает `http://127.0.0.1:9222/json/list` и вызывает `Runtime.evaluate` или `Page.captureScreenshot`. Для управляемых полей React значение ставится через нативный setter (`HTMLInputElement.prototype.value`), а затем отправляется событие `input`.

### Отдельная папка данных

Окно пишет настоящие данные в `%APPDATA%\dev.livingdocs.desktop`. Чтобы проверка их не тронула, задайте другую папку на один запуск — переменной `LIVINGDOCS_DATA_DIR`:

```powershell
npm run tauri build -- --no-bundle
$env:LIVINGDOCS_DATA_DIR = "D:\livingdocs-check"   # полный путь; нет папки — программа её создаст
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222"
.\target\release\livingdocs.exe
Remove-Item Env:LIVINGDOCS_DATA_DIR                # дальше в этой консоли — снова обычные данные
```

Сборка с другим идентификатором для проверки не нужна: проверенный `livingdocs.exe` и остаётся человеку.

- В заданной папке лежит всё: настройки, чаты, манифесты, медиа, тестовый проект и профиль окна (`EBWebView`, в нём `localStorage`). Обычная программа может работать рядом; порт отладки у каждой свой.
- Новая папка — это первый запуск, то есть тестовый режим. Если переключить её на обычный режим, синхронизация создаст в аккаунте **новый** блокнот: манифеста с прежним в этой папке нет. Пока такой блокнот не удалён, не удаляйте и папку: где он, записано только в её манифесте.
- Не всё лежит в папке данных. Вход в Google общий, его хранит `notebooklm-py`; согласия на отправку и отчёты лежат в самом проекте.
- Ту же переменную читают `livingdocs-cli` и хук `Stop`, если она есть в их окружении. У Claude Code, запущенного раньше или из другой консоли, её нет, и его хук пишет в обычную папку.
- Пустое значение, неполный путь или папка, которую нельзя создать, — отказ при запуске: окно показывает сообщение, `sync` пишет причину в stderr и завершается с кодом 1. На обычную папку программа молча не переходит.

## Как добавить вид медиа

1. Вариант в `MediaKind` (ядро) и в `MediaKind::ALL` в `provider.rs`, имя файла в `media.rs`. Новый вариант сначала ломает `match` рядом с `ALL`: без `ALL` `media_state` не увидит идущую генерацию нового вида после перезагрузки окна.
2. `MediaRecipe` в `notebooklm_provider.rs`: слово CLI, бриф, опции, бюджет ожидания.
3. Заготовка в `fake_provider.rs`.
4. Поле в `MediaState` и команда в `commands.rs`, регистрация в `lib.rs`.
5. Типы `MediaKind` и `MediaState` и функция команды в `src/api.ts`; кнопка в `KINDS` и показ результата в `MediaPanel.tsx`.

Тесты на каждый шаг — по образцу видео. Перед кодом стоит один раз запустить генерацию из CLI на живом блокноте: так фикстуры и бюджет ожидания берутся из живого ответа.
