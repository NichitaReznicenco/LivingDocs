# Правка файла на месте: редактор, «Оформить», версии писем

**Дата:** 2026-12-24 · **Проект:** LivingDocs-edit-in-place · feat/ask-before-closing · F-013 — ждёт приёмки · тикет 101 · вопрос при закрытии — отдельный PR в develop

- **Коммиты:** 38 (с 1965562 · без 5 чужих)
- **Файлы:** 67
- **Строки:** +7865 −410
- **Тесты окна:** 634 → 737 (vitest)
- **Тесты ядра:** 839 (cargo test -p livingdocs-core)
- **Готовая программа:** 28 из 28 («Оформить», версии и закрытие в собранной программе)
- **Находки ревью:** 11 (все исправлены)

## Итог

- Файл проекта правится прямо в «Исходнике» его окна: набор, отмена, поиск, полоска у изменённых строк, Ctrl+S.
- Ошибки ищутся в набранном тексте, без сохранения; недостающий символ вставляется кнопкой.
- «Оформить» выравнивает Markdown, TypeScript, JavaScript, JSON, CSS и Vue одним шагом отмены.
- Письма заказчика правятся с версиями: справа «Сейчас», прежние правки и «Как пришло», любую можно вернуть.
- Версии лежат в проекте, в `.versions` рядом с письмом; в блокнот и «Файлы проекта» они не уходят.
- При закрытии всей программы крестиком или через «Выйти» в трее — один вопрос обо всём несохранённом.

## Гайд

### Запуск

```bash
npm run tauri dev
```

### Проверить по шагам

1. Открой `src/discount.ts`, поменяй `0.15` на `0.10`, нажми Ctrl+S.
2. Сотри закрывающую скобку: она подчёркнута через мгновение, на карточке есть «Вставить `)`».
3. Закрой окно с несохранённым: вопрос «Сохранить правки?».
4. Нажми «Оформить» или Shift+Alt+F, затем Ctrl+Z.
5. Открой `docs/client/originals/brief.md` → «Исходник», поправь и сохрани: справа появился список версий.
6. Выбери «Как пришло» → «Вернуть эту версию»: письмо прежнее, правки остались в списке.
7. Набери что-нибудь и закрой программу крестиком: «Сохранить», «Не сохранять», «Вернуться».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Окно файла, «Исходник» | только чтение | редактор с сохранением |
| Проблемы файла | по сохранённому файлу | по набранному тексту |
| Оригиналы заказчика | не правятся | правит человек, каждая правка — версия; «Документ» и модель правок по-прежнему не трогают |
| Окно файла и «Сверка» на узком экране | исчезали вместе с панелью | остаются на месте |

### Ограничения

- Между последним чтением и записью остаётся доля секунды, в которую чужая запись потеряется.
- Настройки Prettier читаются только в JSON; `.editorconfig` и `.prettierignore` не учитываются.
- Переименовали письмо — папку версий нужно переименовать вслед.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Редактор CodeMirror 6 в shadow root (ADR-0013) — показ подсвеченного текста → `CodeEditor` с ручкой `EditorHandle`
- [новое] Модуль ядра `original_versions` (ADR-0014) — версия пишется раньше письма
- [изменено] Правило пути для человека отделено от правил черновика и модели — `check_edit` на всех → `check_by_hand` для человека, `check` и `check_edit` прежние
- [новое] Окно файла открывается одним путём — три копии в чате, файлах и «Сверке» → хук `useFileWindow`

**Код**

- [новое] `format_settings` в ядре и `align.ts` в окне — Prettier без сети, настройки проекта как данные
- [изменено] `file_problems` принимает набранный текст — читал диск → `Catalog::listed` вместо полного каталога
- [изменено] Слежение за файлами пропускает скрытые папки — любой `.md` под `docs/client/` → запись версии синхронизацию не запускает

### Как это работает

Окно открывает файл дважды: `open_file` даёт текст для чтения с вырезанными секретами, `document_source` — настоящий текст и хеш для правки. Сохранение уходит в `save_document` с этим хешем; ядро решает, правится ли файл, перечитывает его и пишет, только если хеш прежний.

Редактор живёт в shadow root, потому что политика релиза режет теги `<style>`. Отсюда главное неочевидное: React узнаёт о наборе с задержкой, поэтому Ctrl+S, Esc и «Оформить» берут текст у самого редактора.

Для письма заказчика запись идёт через `original_versions::keep`: сначала `as-came`, затем чужая правка, если она была, затем новая версия и только потом письмо. Не записалось письмо — убирается последняя версия.

#### хук `useClosing` — `src/closing.tsx`

```
export function useClosing(documents: Unsaved[])
```

Собирает несохранённое из вкладок и окна файла и спрашивает один раз. Закрытие слушается, только пока есть что сохранять: при слушателе Tauri сам окно не закрывает, и зависшее окно осталось бы на экране.

#### функция `write_over` — `crates/livingdocs-core/src/document_edit.rs`

```
fn write_over(root: &Path, path: &str, base: &str, next: impl Fn(&DocumentFile) -> String) -> Result<SaveOutcome, SyncError>
```

Общая запись для сохранения и возврата версии. Право на правку решается до чтения файла: обход проекта длится, и хеш, снятый до него, пропускал бы чужую запись. После записи версий письмо читается ещё раз по той же причине.

#### функция `keep` — `crates/livingdocs-core/src/original_versions.rs`

```
pub(crate) fn keep(root: &Path, path: &str, current: &str, next: &str) -> Result<Option<PathBuf>, SyncError>
```

Пишет версии перед письмом. Имя — время UTC до миллисекунды, но всегда позже последнего: часы могли перевести назад. Тексты сравниваются без переводов строк и BOM, потому что их меняет git.

#### функция `with_line_ends_of` — `crates/livingdocs-core/src/document_file.rs`

```
pub(crate) fn with_line_ends_of(before: &str, text: &str) -> String
```

Возвращает каждой строке её перевод по диффу с прежним текстом. Раньше файл со смешанными переводами приводился к одному виду, и правка слова меняла полфайла.

#### хук `useFileEdit` — `src/fileEdit.ts`

```
export function useFileEdit(root: string | null, view: DocumentView | null, held: boolean, laidOut: boolean | null, onSaved: () => void)
```

Прочитанное привязано к своему файлу, поэтому текст одного не запишется под именем другого. `typed` хранит текст последней клавиши, `replacing` запирает набор, пока на место текста идёт другой.

#### хук `useFileWindow` — `src/fileWindow.tsx`

```
export function useFileWindow()
```

Новое окно на каждое открытие. Другой файл встаёт на место несохранённого только после вопроса.

#### функция `align` — `src/align.ts`

```
export async function align(path: string, text: string, settings: Record<string, unknown>): Promise<string>
```

Prettier с модулями одного языка. Ошибку внутри блока Vue он обходит молча, поэтому такой файл проверяется под флагом `PRETTIER_DEBUG` и по блокам.

### Сохранение письма заказчика

```mermaid
sequenceDiagram
  participant О as Окно
  participant П as document_edit
  participant В as original_versions
  participant Д as Диск
  О->>П: save_document(текст, хеш)
  П->>П: правится ли файл
  П->>Д: прочитать, сверить хеш
  П->>В: keep(было, станет)
  В->>Д: as-came, чужая правка, новая версия
  П->>Д: перечитать, сверить хеш
  П->>Д: записать письмо
  П-->>О: saved, changed или missing
```
Любой отказ до последнего шага оставляет письмо нетронутым.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +9 −1 | «Правка на месте» и «Версия оригинала» |
| `crates/livingdocs-core/src/auto_sync.rs` | +3 −0 | скрытые папки вне слежения |
| `crates/livingdocs-core/src/composer.rs` | +61 −5 | страницы PDF хранятся до смены файла |
| `crates/livingdocs-core/src/document.rs` | +113 −21 | `Catalog::listed`, подмена текста одного файла |
| `crates/livingdocs-core/src/document_edit.rs` | +111 −18 | правка любого текстового файла, возврат версии |
| `crates/livingdocs-core/src/document_file.rs` | +53 −8 | переводы строк по диффу |
| `crates/livingdocs-core/src/draft_path.rs` | +32 −1 | правило для человека, короткие имена Windows |
| `crates/livingdocs-core/src/format_settings.rs` (новый) | +165 −0 | настройки Prettier проекта |
| `crates/livingdocs-core/src/lib.rs` | +2 −0 | два новых модуля |
| `crates/livingdocs-core/src/original_versions.rs` (новый) | +324 −0 | версии писем: запись, список, сравнение |
| `crates/livingdocs-core/src/problems.rs` | +65 −24 | проблемы набранного текста |
| `crates/livingdocs-core/src/secrets.rs` | +37 −1 | какие строки вырезаны |
| `crates/livingdocs-core/tests/document_edit.rs` | +303 −12 | правка, конфликт, переводы строк, короткие имена |
| `crates/livingdocs-core/tests/file_problems.rs` | +167 −6 | проблемы переданного текста |
| `crates/livingdocs-core/tests/format_settings.rs` (новый) | +146 −0 | поиск настроек и `overrides` |
| `crates/livingdocs-core/tests/original_versions.rs` (новый) | +565 −0 | версии: байты, часы, отказы, секреты |
| `crates/livingdocs-core/tests/typed_pdf_reads.rs` (новый) | +83 −0 | PDF читается один раз |
| `docs/adr/0013-editor-in-shadow-root.md` (новый) | +24 −0 | почему редактор изолирован |
| `docs/adr/0014-original-versions-in-project.md` (новый) | +26 −0 | почему версии в проекте |
| `docs/architecture.md` | +10 −0 | новые модули ядра и окна |
| `docs/client/README.md` | +1 −0 | строка F-013 |
| `docs/client/features/F-013-edit-in-place.md` (новый) | +45 −0 | заявка |
| `docs/client/features/F-013-edit-in-place.pdf` (новый) | +0 −0 | PDF заявки |
| `docs/client/project.md` | +2 −1 | OUT-02: оригиналы правит заказчик |
| `docs/client/project.pdf` | +0 −0 | пересобран |
| `docs/issues/101-edit-in-place.md` (новый) | +132 −0 | тикет, планы, уроки |
| `docs/journal/2026-12-24/2026-12-24-edit-in-place.md` (новый) | +333 −0 |  |
| `docs/specs/edit-in-place.md` (новый) | +151 −0 | бриф и spec |
| `docs/user-guide.md` | +26 −0 | правка, «Оформить», версии |
| `package-lock.json` | +420 −0 | зависимости |
| `package.json` | +19 −0 | CodeMirror 6 и Prettier, всё MIT |
| `src-tauri/capabilities/default.json` | +1 −1 | право окну закрыть себя |
| `src-tauri/src/commands.rs` | +195 −4 | команды правки, версий и настроек |
| `src-tauri/src/lib.rs` | +7 −1 | регистрация команд |
| `src-tauri/src/tray.rs` | +16 −1 | «Выйти» закрывает окно, а не гасит программу |
| `src/App.css` | +267 −19 | редактор, список версий |
| `src/ChatPanel.tsx` | +5 −27 | окно файла через `useFileWindow` |
| `src/CodeEditor.test.tsx` (новый) | +116 −0 | место под карточку |
| `src/CodeEditor.tsx` (новый) | +414 −0 | редактор |
| `src/ConfirmDialog.test.tsx` | +13 −0 | Esc и Tab не слышит окно под вопросом |
| `src/ConfirmDialog.tsx` | +19 −4 | третий, безопасный ответ |
| `src/DocumentEditing.test.tsx` (новый) | +1022 −0 | правка и «Оформить» в окне |
| `src/DocumentModal.tsx` | +314 −44 | окно файла: правка, вопрос, версии |
| `src/DocumentVersions.test.tsx` (новый) | +323 −0 | список и возврат версий |
| `src/ProjectFiles.tsx` | +5 −19 | окно файла через `useFileWindow` |
| `src/ReportDiffView.tsx` | +59 −69 | «Сверка» вне панели |
| `src/SettingsPopover.tsx` | +2 −22 | удержание фокуса вынесено |
| `src/Shell.test.tsx` | +231 −0 | вкладка и окно одного файла, узкий экран |
| `src/Shell.tsx` | +27 −0 | окно знает о правках во вкладках |
| `src/align.ts` (новый) | +140 −0 | Prettier |
| `src/api.ts` | +79 −6 | типы и команды |
| `src/closing.tsx` (новый) | +87 −0 | вопрос перед закрытием программы |
| `src/dev/browserBackend.ts` | +160 −41 | правка и версии в браузерном режиме |
| `src/diffView.tsx` | +13 −3 | сравнение без свёрнутого |
| `src/editorLanguages.ts` (новый) | +55 −0 | языки и цвета редактора |
| `src/fileEdit.ts` (новый) | +240 −0 | чтение, набор и запись файла |
| `src/fileWindow.test.tsx` (новый) | +111 −0 | вопрос перед другим файлом |
| `src/fileWindow.tsx` (новый) | +49 −0 | одно окно файла на всех |
| `src/focus.ts` (новый) | +34 −0 | фокус внутри окна |
| `src/highlight.ts` | +1 −1 | предел размера доступен окну |
| `src/marks.tsx` | +30 −6 | сдвиг мест вместе с набором |
| `src/problems.tsx` | +167 −43 | проверка после паузы, «Вставить» |
| `src/test-backend.ts` | +2 −1 | подмена окна Tauri |
| `src/test-editor.ts` (новый) | +45 −0 | набор в тестах |
| `src/test-setup.ts` | +4 −0 | то, чего нет в jsdom |
| `src/useAlign.ts` (новый) | +65 −0 | кнопка «Оформить» и её ответы |
| `src/versions.tsx` (новый) | +119 −0 | список версий и «Изменения» |

### Решения

#### Версии писем — в проекте (ADR-0014)
- **Почему:** их видит Никита, и они переживают переустановку
- **Отвергли:** данные приложения, история git
- **Риск:** папка растёт и сама не чистится

#### Редактор в shadow root (ADR-0013)
- **Почему:** политика релиза режет `<style>`
- **Отвергли:** ослабить политику
- **Риск (закрыт):** поломка видна только в собранной программе

#### Сравнение — третий вид «Изменения»
- **Почему:** письмо нужно и читать, и править в том же окне
- **Отвергли:** сравнение вместо текста, как на прототипе
- **Риск:** —

#### «Как пришло» без даты
- **Почему:** время файла после `git clone` — время выгрузки
- **Отвергли:** дата файла
- **Риск:** —

### Ошибки и разборы

#### Зелёные тесты не увидели потерю текста
- **Симптом:** 671 из 671, а текст файла А записывался под именем Б
- **Причина:** тесты проверяли то, о чём думал автор; два файла подряд в одном окне никто не открывал
- **Исправление:** ревью с вопросом «где пропадёт текст», на каждую находку красный тест
- **Урок:** для записи файлов ревью ставить вопрос о потере данных, а не о качестве кода

#### Пропадала последняя буква
- **Симптом:** Ctrl+S сразу после набора сохранял текст без последней буквы; «Оформить» отвечало «Текст изменился»
- **Причина:** в shadow root React считает набор несрочным и рисует его позже
- **Исправление:** всё, что срабатывает по клавише, берёт текст у редактора
- **Урок:** после правки одного такого места искать остальные: `useAlign` повторил ошибку `useFileEdit`

### Проверка

- cargo test -p livingdocs-core: 839 / 839
- cargo test -p livingdocs --lib: 212 / 212
- vitest: 737 / 737
- tsc, fmt, clippy: чисто
- Готовая программа: «Оформить» и версии (`2293c7b`): 21 / 21
- Готовая программа: закрытие (`2293c7b`): 7 / 7

### Коммиты

- `c059332` 📝 [#edit-in-place] Draft the spec for editing a file in its window
- `348b924` 📝 [#edit-in-place] Record client request F-013 and cut its ticket
- `b42999e` 📝 [#edit-in-place] Plan the editor and what the probes taught
- `1004225` ✨ [#edit-in-place] Add a source editor in a shadow root
- `df37fff` ✨ [#edit-in-place] Find problems in the text as it is typed
- `64a7c51` ✨ [#edit-in-place] Let a person edit any text file of the project
- `648b69b` ✨ [#edit-in-place] Type and save a file right in its window
- `6332488` 🐛 [#edit-in-place] Leave Ctrl+S alone under the question
- `ea66ecf` 📝 [#edit-in-place] Record the editor and how a file is edited
- `f3c8f7a` 🐛 [#edit-in-place] Read a file last, right before it is saved over
- `7d8ba49` 🐛 [#edit-in-place] Tell any deleted file as not found on a save
- `b8e69d8` 🐛 [#edit-in-place] Keep the line end of every line that was not edited
- `3d88cb1` 🐛 [#edit-in-place] Know the originals by their short Windows name
- `495fae5` 🐛 [#edit-in-place] Read a PDF once while the file against it is typed
- `5e4ca47` ♻️ [#edit-in-place] Open the file window the same way everywhere
- `52e454b` 🐛 [#edit-in-place] Move problems only over the text they are counted in
- `cd29bbc` 🐛 [#edit-in-place] Keep an open file in sight when its panel folds
- `070caae` 🐛 [#edit-in-place] Let the app cut the secrets out of the read text
- `270905a` ♻️ [#edit-in-place] Share how a modal window keeps the focus inside
- `2a26743` 🐛 [#edit-in-place] Never save one file's text under another's name
- `30f7ef5` 🐛 [#edit-in-place] Save again what is typed while a save goes
- `a26e5fd` 📝 [#edit-in-place] Tell what the review of the editor changed
- `b82dc16` 📝 [#edit-in-place] Plan formatting and the versions of originals
- `3b5c259` ✨ [#edit-in-place] Align a file on request, in one step of undo
- `81db31e` ✨ [#edit-in-place] Align a file by the project's Prettier settings
- `b99abf0` 🐛 [#edit-in-place] Save the last key typed right before Ctrl+S
- `f5c0d60` ✨ [#edit-in-place] Keep every version of an edited client's original
- `60a780f` ✨ [#edit-in-place] Show the versions of an original beside its text
- `c06606f` 📝 [#edit-in-place] Tell how the versions of originals are kept
- `03fead6` 🐛 [#edit-in-place] Align the text of the editor, not of the last drawing
- `9cdce1a` 🐛 [#edit-in-place] Compare a letter only with what the client wrote
- `fcda714` 🐛 [#edit-in-place] Take no typing while another text is on its way
- `e356edd` 📝 [#edit-in-place] Tell what the review of the versions changed
- `26f7e1e` 📝 [#edit-in-place] Number the ticket and the decisions
- `e70e0c6` 📝 [#edit-in-place] Record the session in the journal
- `4b7037f` 🔧 [#protected-main-and-develop] Run tests only on pull requests into main — влито из main
- `b5110b5` 🔀 Merge pull request #143 from NichitaReznicenco/chore/protected-main-and-develop — влито из main
- `df03b1b` 📝 [#protected-main-and-develop] Renumber the ticket and record the branch rules — влито из main
- `172795b` 🔀 Merge pull request #144 from NichitaReznicenco/docs/protected-branches-ticket — влито из main
- `9b91fd5` 🔀 Merge pull request #142 from NichitaReznicenco/feat/edit-in-place — влито из main
- `2293c7b` ✨ [#edit-in-place] Ask about unsaved edits before the app closes
- `8385925` 📝 [#edit-in-place] Ask for the question when the whole app closes
- `e7ca058` 📝 [#edit-in-place] Record the question at the closing in the journal

### Ход сессии

1. **Замысел.** бриф, прототип списка версий, решения заказчика
2. **Пробы.** CodeMirror и Prettier под политикой релиза, место под карточку
3. **Часть 1.** правка и сохранение; ревью нашло 8 мест
4. **Части 2 и 3.** «Оформить» и версии; ревью нашло 3 места, исправлены
5. **Проверка.** собранная программа с отдельными данными
6. **Закрытие программы.** решение заказчика, вопрос обо всём несохранённом

## Дальше

### Открытые вопросы

- **Приёмка F-013.** ACC-45…51 проверяет заказчик.
- **Перезагрузка окна по F5.** WebView2 по умолчанию перезагружает страницу по F5; с несохранённым это та же потеря текста. В собранной программе не проверено.

### Ссылки

- Заявка: `docs/client/features/F-013-edit-in-place.md`
- Spec: `docs/specs/edit-in-place.md`
- Тикет: `docs/issues/101-edit-in-place.md`
