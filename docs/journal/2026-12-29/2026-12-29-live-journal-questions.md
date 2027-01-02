# Пароли не уходят в блокнот, папка и ответы не теряются

**Дата:** 2026-12-29 · **Проект:** LivingDocs · main · PR #174 — слит в develop · PR #175 — выпуск в main · Тикет 119 — закрыт

- **Коммиты:** 13 (с c6f9e0e · без 3 чужих)
- **Файлы:** 45
- **Строки:** +2718 −351
- **Rust:** 1150 → 1162 (nextest)
- **Окно:** 775 → 781 (vitest, уже на Vite 8.4)
- **Живая проверка:** 79 из 79 (релизная сборка, шесть сценариев)
- **Фильтр на трёх чужих проектах:** +11, −38 строк (вырезано дополнительно и возвращено; замер до последней правки)

## Итог

- Пароль из одних букв больше не уходит в блокнот: `password: qwerty`, `password = hunter2`, `db_pass=qwerty` вырезаются.
- В обычном режиме программа открывает папку, с которой работали в прошлый раз.
- Ответ блокнота виден, даже если чат не записался на диск; ошибка медиа видна и после перезагрузки окна.
- «Инфо», «Подкаст» и «Видео» предупреждают, что расходуют дневной лимит Gemini Notebook.
- Сценарии живой проверки лежат в репозитории и запускаются одной командой: `npm run test:live`.
- Всё это вышло в `main`; программа пересобрана из `develop` и проверена вживую.

## Гайд

### Запуск

```bash
npm run tauri build -- --no-bundle
npm run test:live
```

### Проверить по шагам

1. Открыть свою папку в обычном режиме, закрыть программу и запустить её из проводника: откроется та же папка.
2. Навести курсор на «Подкаст»: подсказка говорит, что он расходует дневной лимит Gemini Notebook.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Запуск из проводника, обычный режим | папку выбирают заново | открыта последняя |
| Чат не записался | только ошибка | ответ с пометкой и причиной |
| Медиа упало после F5 | карточка исчезает | лента говорит, что не получилось и почему |

### Ограничения

- Имя `auth` фильтр паролем не считает: слишком общее.
- Пароль с пробелом без кавычек не отличить от обычного текста, он останется.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `ChatAnswer::not_kept` — сбой записи чата — ошибка вопроса → ответ с причиной
- [новое] `scripts/live/`: драйвер окна, подставные программы, шесть сценариев

**Код**

- [изменено] `secrets.rs`: один проход по кандидатам, точная проверка только для них — один шаблон на всё → пароль, длинное значение и вызов судятся отдельно
- [новое] `last-project.json` и `remember_project`
- [новое] `media_failure`: последний сбой медиа проекта до следующей генерации
- [изменено] Vite 8.4, `font-src data:` в CSP — 6 встроенных шрифтов блокировались → загружаются все 36
- [удалено] `open_report_citation`: приложение её не вызывало

### Как это работает

Фильтр работает построчно. Исключение для вызовов функций закрыто по умолчанию: строка остаётся, только если после `key` или `token` стоит целый вызов с именами в скобках. После имени пароля поблажки нет.

Последняя папка хранится отдельно от настроек: окно пишет настройки целиком и вернуло бы старую. Запоминает её само окно, а не открытие проекта, потому что открытие ждёт входа в блокнот.

Сценарии идут одновременно: у каждого своё окно, порт и папка данных.

#### функция `is_secret` — `crates/livingdocs-core/src/secrets.rs`

```rust
fn is_secret(line: &str) -> bool
```

`SUSPECT` собирает все шаблоны в один, поэтому почти каждая строка проекта отсеивается одним проходом. Точные проверки идут только по подозрительным строкам: замер на LivingDocs — 1,7 с прежним фильтром и 1,9 с новым, отладочная сборка.

```rust
fn is_secret(line: &str) -> bool {
    SUSPECT.is_match(line)
        && (SURE.is_match(line) || holds_password_word(line) || holds_long_value(line))
}
```

#### функция `holds_password_word` — `crates/livingdocs-core/src/secrets.rs`

```rust
fn holds_password_word(line: &str) -> bool
```

Судит одно значение без пробелов после имени пароля. После `:` это слово из букв: остальное ловит прежний шаблон. После `=` — что угодно, а исключения перечислены: тип или заглушка, ссылка на другое место, та же переменная, число у правила про пароль.

`;` и `,` в конце снимаются до проверки, иначе `password = hunter2;` сошло бы за код. Значение с пробелом сюда не попадает: без кавычек его не отличить от текста.

```rust
fn holds_password_word(line: &str) -> bool {
    WORD.captures(line).is_some_and(|found| {
        let name = found.get(1).expect("a match has its name");
        match (found.get(2), found.get(3)) {
            (Some(word), _) => !stands_in(word.as_str()) && !PASSWORD_TYPE.is_match(word.as_str()),
            (_, Some(value)) => {
                let before = &line[..value.start()];
                let value = value.as_str().trim_end_matches(['`', ';', ',']);
                /* `==` and `=>` are signs of code, a password that begins so stands apart. */
                !(before.ends_with('=') && value.starts_with(['=', '>']))
                    && !stands_in(value)
                    && !is_reference_or_code(value)
                    && !same_variable(path_at_the_end(&line[..name.end()]), value)
                    && !(MEASURES.is_match(name.as_str()) && is_number(value))
            }
            _ => false,
        }
    })
}
```

#### функция `is_plain_call` — `crates/livingdocs-core/src/secrets.rs`

```
fn is_plain_call(after: &str) -> bool
```

Отвечает «да», только если за именем идёт целый вызов: скобки сошлись, внутри имена, числа и другие вызовы, дальше продолжается код. Кавычка или лишний знак — «нет»: там может быть сам секрет.

Вызов, оборванный концом строки, остаётся: аргументы на следующих строках проверяются отдельно.

#### функция `AppState::remember_project` — `src-tauri/src/commands.rs`

```rust
pub fn remember_project(&self, root: &Path)
```

Окно зовёт её, как только показало свою папку. Открытие проекта для этого не подходит: оно ждёт входа в блокнот, и без входа папка бы не запомнилась.

Команда не `async`, поэтому две папки подряд запоминаются в том порядке, в каком их показали. Тестовый проект отсеивается по пути: сразу после смены режима окно ещё мгновение показывает его.

```rust
pub fn remember_project(&self, root: &Path) {
    let test = fs::canonicalize(&self.test_project).ok();
    let own = fs::canonicalize(root).is_ok_and(|root| root.is_dir() && Some(root) != test);
    if own && self.settings().mode == Mode::Normal {
        let _ = self.last_project.keep(root);
    }
}
```

#### функция `AppState::keep_media_failure` — `src-tauri/src/commands.rs`

```rust
fn keep_media_failure(&self, of: FailureKey, media: MediaKind, error: &CommandError)
```

Сбой записывается, пока генерация ещё числится идущей. Окно опрашивает её раз в 3 с и, увидев конец, сразу спрашивает о сбое; запиши его позже — окно успело бы не найти.

```rust
fn keep_media_failure(&self, of: FailureKey, media: MediaKind, error: &CommandError) {
    if error.kind == ErrorKind::Cancelled {
        return;
    }
    let error = error.clone();
    lock(&self.media_failures).insert(of, MediaFailure { media, error });
}
```

#### функция `isKept` — `src/ChatPanel.tsx`

```ts
function isKept(turn: Turn): boolean
```

Чат перечитывается с диска и заменяет реплики, которые там есть. Ответ с `not_kept` на диске не записан, поэтому считается несохранённым и остаётся на экране.

```ts
function isKept(turn: Turn): boolean {
  return turn.kind !== "question" || (turn.state === "answered" && turn.answer.not_kept === undefined);
}
```

#### модуль `scripts/live` — `scripts/live/run.mjs`

```
npm run test:live -- [consent files versions settings reset failures]
```

`run.mjs` собирает запускатель подставных программ через `rustc` и запускает сценарии одновременно, каждый на своём порту и со своей папкой данных. `notebooklm` и `claude` отвечают из `stand-in.mjs`, вызовы пишутся в `calls.jsonl`.

Текст выделяется настоящими событиями мыши: о выделении из скрипта CodeMirror узнаёт позже, и ввод попадает не туда.

### Как фильтр решает о строке

```mermaid
flowchart TD
  line["Строка файла"] --> suspect{"Похожа хоть на что-то?"}
  suspect -- нет --> keep["Остаётся"]
  suspect -- да --> sure{"Токен или пароль известного вида?"}
  sure -- да --> cut["Вырезается"]
  sure -- нет --> word{"После имени пароля одно значение?"}
  word -- "да, и не исключение" --> cut
  word -- "нет или исключение" --> long{"После key или token длинное значение?"}
  long -- нет --> keep
  long -- да --> call{"Целый вызов с именами в скобках?"}
  call -- да --> keep
  call -- нет --> cut
```
Исключения: тип, заглушка, ссылка, та же переменная, число у правила про пароль.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/chat.rs` | +5 −1 | поле `not_kept` |
| `crates/livingdocs-core/src/discussion.rs` | +5 −1 | ответ возвращается и при сбое записи чата |
| `crates/livingdocs-core/src/document.rs` | +0 −21 | убран `report_view` |
| `crates/livingdocs-core/src/report_files.rs` | +2 −16 | убрана `open_report_citation` |
| `crates/livingdocs-core/src/secrets.rs` | +230 −17 | новые правила для паролей и вызовов |
| `crates/livingdocs-core/tests/discussion.rs` | +64 −0 | чат не записался, чат записался |
| `crates/livingdocs-core/tests/open_document.rs` | +1 −95 | убраны тесты удалённой функции |
| `crates/livingdocs-core/tests/report_comparison.rs` | +52 −2 | чужое имя отчёта и папка-ссылка проверяются через `compare_report` |
| `crates/livingdocs-core/tests/secrets.rs` | +144 −0 | что вырезается, что остаётся, обходы из ревью |
| `docs/architecture.md` | +5 −3 | новые команды и файлы, CSP |
| `docs/client/_template/client.css` | +2 −0 | незатронутый слой и отмеченный критерий |
| `docs/development.md` | +21 −2 | раздел о живых сценариях |
| `docs/faq.md` | +1 −1 | без обещания полной безопасности |
| `docs/how-it-works.md` | +1 −1 | что вырезает фильтр |
| `docs/issues/116-requests-check-on-real-notebook.md` | +1 −1 | поправка к проверке ACC-22 и ACC-23 |
| `docs/issues/119-live-journal-questions.md` (новый) | +106 −0 | тикет, план, проверка |
| `docs/journal/2026-12-29/2026-12-29-live-journal-questions.md` (новый) | +126 −0 | этот журнал |
| `docs/journal/2026-12-29/2026-12-29-open-questions-review.md` (новый) | +234 −0 | разбор 173 открытых вопросов |
| `docs/journal/2026-12-29/2026-12-29-test-project-reset-and-release.md` (новый) | +139 −0 | журнал тикета 118 и выпуска #173 |
| `docs/user-guide.md` | +3 −3 | папка при запуске, несохранённый ответ, лимит |
| `package-lock.json` | +107 −165 | Vite 8.4 и его зависимости |
| `package.json` | +2 −1 | `test:live`, Vite 8.4 |
| `scripts/live/consent.mjs` (новый) | +195 −0 | отзыв разрешения посреди работы |
| `scripts/live/failures.mjs` (новый) | +68 −0 | несохранённый ответ, упавшее медиа, шрифты |
| `scripts/live/files.mjs` (новый) | +110 −0 | чтение и правка файлов |
| `scripts/live/lib.mjs` (новый) | +287 −0 | драйвер окна по CDP |
| `scripts/live/reset.mjs` (новый) | +54 −0 | сброс при занятых файлах |
| `scripts/live/run.mjs` (новый) | +58 −0 | запуск всех сценариев |
| `scripts/live/settings.mjs` (новый) | +116 −0 | папка, тема, последняя папка |
| `scripts/live/stand-in.mjs` (новый) | +93 −0 | ответы вместо `notebooklm` и `claude` |
| `scripts/live/stand-in.rs` (новый) | +16 −0 | запускатель подставных программ |
| `scripts/live/versions.mjs` (новый) | +51 −0 | версии письма, закрытие с правкой |
| `src-tauri/src/commands.rs` | +199 −7 | `remember_project`, `media_failure`, `default_project_root` |
| `src-tauri/src/lib.rs` | +2 −0 | две новые команды |
| `src-tauri/src/settings.rs` | +41 −1 | `LastProjectStore` |
| `src-tauri/tauri.conf.json` | +2 −2 | `font-src data:` |
| `src/ChatPanel.test.tsx` | +33 −0 | ответ переживает перечитывание чата |
| `src/ChatPanel.tsx` | +11 −5 | пометка у несохранённого ответа |
| `src/FeedPanel.test.tsx` | +76 −2 | четыре теста на то же |
| `src/FeedPanel.tsx` | +19 −2 | ошибка медиа после перезагрузки, расход лимита |
| `src/Shell.test.tsx` | +11 −0 | папка запоминается без входа в блокнот |
| `src/Shell.tsx` | +6 −1 | окно запоминает показанную папку |
| `src/api.ts` | +15 −1 | типы и обёртки новых команд |
| `src/dev/browserBackend.ts` | +2 −0 | новые команды для окна в браузере |
| `src/test-backend.ts` | +2 −0 | новые команды в подставном бэкенде тестов |

### Решения

#### Сомнительная строка вырезается
- **Почему:** NFR-003: пароли не уходят никогда. Лишняя вырезанная строка стоит дешевле.
- **Отвергли:** Пропускать всё, что похоже на код.
- **Риск:** Блокнот не видит часть строк с `key` и `token`.

#### Выход из тестового режима папку не открывает
- **Почему:** Так решено в spec тестового режима.
- **Отвергли:** Открывать последнюю папку и там.
- **Риск:** —

#### Последняя папка — в своём файле
- **Почему:** Окно пишет настройки целиком, как прочитало при запуске, и вернуло бы старую папку.
- **Отвергли:** Поле в `settings.json`.
- **Риск:** —

#### Слияние в `main` до живой проверки финальной сборки
- **Почему:** После проверенной сборки менялся только фильтр, его целиком проверяют тесты CI. Сборка стояла в очереди.
- **Отвергли:** Ждать очередь машины.
- **Риск (закрыт):** Срыв вживую нашёлся бы после выпуска.

### Ошибки и разборы

#### Исключения из фильтра четыре раза открывали дыру
- **Симптом:** остаются `GetBytes("my-signing-key")`, `password = SuperLongPassword2024(!)`, `password = %Secr3t!%`, `secret_message = 90210`
- **Причина:** Каждое исключение описывало то, что похоже на код, а не то, что точно не секрет.
- **Исправление:** Правило закрыто по умолчанию, исключения перечислены поимённо, на каждый обход есть тест.
- **Урок:** Исключение из фильтра секретов описывает то, что точно не секрет, а не то, что похоже на код.

#### Сценарий печатал не туда
- **Симптом:** `+0.12// Discount for regular guests.`
- **Причина:** Выделение через DOM доходит до CodeMirror отдельным событием. Сначала причиной посчитана нагрузка; отметки времени это опровергли.
- **Исправление:** Выделение настоящими событиями мыши и проверка, что текст встал на место.

#### Проверка на несуществующей папке
- **Симптом:** на диске `РЎРІРѕСЏ РєРѕС„РµР№РЅСЏ` вместо «Своя кофейня»
- **Причина:** `cpSync` в Node портит кириллицу в имени папки, а окно показывало выбранный путь. Утренняя проверка ACC-22 и ACC-23 была на таких же папках.
- **Исправление:** Своё копирование в драйвере; критерии проверены заново с синхронизацией.

### Проверка

- CI: Rust (#175): 1162 / 1162, 8 мин 53 с
- CI: окно (#175): 28 файлов тестов, 1 мин 33 с
- vitest (#174): 781 / 781
- tsc, clippy, fmt, test:scripts (#174): чисто
- npm run test:live (сборка `e671a17`): 79 / 79
- Настоящий блокнот и Claude Code (#175): не проверялись

Дерево `main` после слияния совпадает с `develop`. Программы в `target/release` собраны из него же в 17:43.

### Коммиты

- `5d48421` 🔀 Merge pull request #154 from NichitaReznicenco/develop — влито из main
- `8b899d6` 🔀 Merge pull request #167 from NichitaReznicenco/develop — влито из main
- `84b309c` 🔀 Merge pull request #173 from NichitaReznicenco/develop — влито из main
- `a7f9eed` 📝 [#live-journal-questions] Add the ticket and two journals
- `7611c8b` 🐛 [#live-journal-questions] Keep plain passwords from the notebook
- `424a94c` 🐛 [#live-journal-questions] Open the folder worked with last
- `c4b5b02` 🐛 [#live-journal-questions] Show answers and failures once lost
- `02f43ee` ✅ [#live-journal-questions] Bring the live checks into the repository
- `f35c6ca` 🔥 [#live-journal-questions] Clear out small leftovers
- `3e7e7fe` ⬆️ [#live-journal-questions] Upgrade Vite to 8.4
- `ab3e2ee` 🔒️ [#live-journal-questions] Let only a plain call keep its line
- `010f04e` 🔒️ [#live-journal-questions] Judge what follows a password's name
- `ede2081` 📝 [#live-journal-questions] Close the ticket and add its journal
- `1757374` 🔒️ [#live-journal-questions] Measure passwords by whole words only
- `e671a17` 🔀 Merge pull request #174 from NichitaReznicenco/fix/live-journal-questions
- `59a7567` 🔀 Merge pull request #175 from NichitaReznicenco/develop

### Ход сессии

1. **Тикет.** Шесть тем разбора собраны в один тикет, по решению Димы.
2. **Реализация.** Каждая часть с падающего теста; части — отдельными коммитами.
3. **Ревью.** Шесть находок `/code-review medium` и пять проверки безопасности коммитов, все исправлены.
4. **Живая проверка.** Сценарии перенесены в репозиторий, драйвер исправлен по двум срывам.
5. **Выпуск.** PR #174 влит в `develop`, #175 — в `main`; финальная сборка проверена вживую.

## Дальше

### Открытые вопросы

- **Сводка, упавшая после перезагрузки окна.** Окно считает её готовой и просто перечитывает ленту: причина не видна. То же, что было у медиа.

### Закрыто

- **Фильтр секретов пропускает простые пароли** (2026-12-29)
- **Программа не помнит последнюю папку** (2026-12-29)
- **Результат теряется при сбое** (2026-12-29)
- **Медиа не предупреждают о квоте** (2026-12-29)
- **Сценарии живой проверки лежат во временной папке** (2026-12-29)
- **Мелкая чистка** (2026-12-29)

### Ссылки

- Тикет: `docs/issues/119-live-journal-questions.md`
