# Отчёты о несоответствиях в проекте и шаги анализа

**Дата:** 2026-11-16 · **Проект:** LivingDocs · feat/mismatch-analysis · PR #11 — draft, запушен 42b18f3 · NNN-mismatch-report-files-and-progress — done

- **Коммиты:** 3 (с 4c2d360)
- **Файлы:** 18
- **Строки:** +1281 −98
- **cargo test --workspace:** 258 → 273 (baseline на 4c2d360 и после ♻️)
- **npm test:** 99 (vitest, 4 файла)
- **Тесты ядра analysis:** 13 → 25
- **Тесты Tauri:** 53 → 56

## Итог

- Каждый анализ сохраняет отчёт в проекте: `docs/mismatches/ГГГГ-ММ-ДД-ЧЧММ.md` для людей и `.json` с тем же именем для окна; вторая и третья запись в ту же минуту получают `-2`, `-3`.
- Сбой на любом шаге не оставляет нового отчёта и не трогает прежние: оба файла пишутся во временные и переименовываются, только когда записаны оба.
- Пока идёт анализ, на месте кнопки виден шаг словами: синхронизация, «вопрос k из n: <слой> ↔ <слой>», точные строки, запись отчёта; шаг виден и после перезагрузки окна.
- Ошибка анализа называет шаг: «Анализ остановился на шаге «вопрос 2 из 3: документация заказчика ↔ код»: …».
- При открытии проекта последний отчёт показывается карточкой «Последний отчёт» с путём к файлу; повреждённый `.json` даёт ошибку с именем файла.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
cargo test -p livingdocs-core --test analysis
npx vitest run src/ChatPanel.test.tsx
```

### Проверить по шагам

1. Открыть папку проекта: в чате появляется «Последний отчёт», если в `docs/mismatches/` уже есть отчёты.
2. Нажать «Найти несоответствия»: на месте кнопки сменяются шаги «Анализ: …».
3. По окончании в ленте появляется карточка с путём к новому `.md`; файл читается без приложения.
4. Перезагрузить окно во время анализа: шаг по-прежнему виден, по окончании показывается новый отчёт.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Результат анализа | отчёт живёт только в окне | `.md` и `.json` в `docs/mismatches/`, приложение их не коммитит |
| Пока идёт анализ | кнопка неактивна, в ленте «Идёт анализ…» | на месте кнопки шаг словами, виден после перезагрузки окна |
| Ошибка анализа | только причина | шаг и причина |
| Открытие проекта | пустой чат | карточка последнего отчёта или ошибка с именем файла |

### Ограничения

- Исход анализа, упавшего после перезагрузки окна, не хранится: окно перечитывает последний сохранённый отчёт.
- Карточка «Последний отчёт» не обновляется после своего анализа: новый отчёт виден ниже в ленте.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль ядра `report_files` — отчёт только в памяти → запись пары `.md`/`.json` и `latest_report`
- [изменено] `analyze_project` — возвращает `MismatchReport`, ошибка `SyncError` → колбэк шага, `SavedReport { path, report }`, ошибка `AnalysisError { step, error }`
- [новое] Команды Tauri `analysis_state` и `latest_report` — шаг идущего анализа и последний отчёт для окна
- [изменено] IPC `analyze` — `MismatchReport` → `{ path, report }`

**Код**

- [изменено] Порядок шагов анализа — места считаются после каждого ответа → все ответы, затем точные строки, затем запись
- [новое] `SyncError::ReportNotSaved` и `ReportUnreadable` — вид `internal` в окне
- [изменено] `ChatPanel` — шаг на месте кнопки, опрос раз в секунду, «Последний отчёт»
- [рефакторинг] По ревью — `RunningAnalysis`, `ask_pairs`, `Layer::missing`, `FIRST_SUFFIX`; слова шагов только в ядре

### Как это работает

`analyze_project` ведёт шаги через `Progress`: колбэк узнаёт о шаге до того, как он начался, а любая ошибка оборачивается в `AnalysisError` с текущим шагом. Слова шагов задаёт `Display` у `AnalysisStep`, поэтому прогресс в окне, текст ошибки и `.md` не расходятся в формулировках.

Запись — последний шаг анализа: `report_files::save` выбирает свободное имя по минуте запуска, пишет `.json.tmp` и `.md.tmp` через `create_new` и переименовывает их, только когда оба записаны. Папка, ведущая по ссылке за пределы проекта, отвергается тем же `stays_inside`, что у компоновщика.

Tauri держит `RunningAnalysis { project, step }` в `AppState` под меткой `AnalysisMark`, которая снимается в `Drop`. `analysis_state` отдаёт шаг только для своего проекта. Окно опрашивает его, пока идёт свой анализ или найденный после перезагрузки; когда найденный анализ заканчивается, окно перечитывает `latest_report`.

`latest_report` выбирает новейший `.json` по разобранной паре (минута, суффикс): при сортировке имён `-2` встаёт раньше `.json`. Файлы с другими именами не считаются отчётами, повреждённый новейший — ошибка, а не откат к более старому.

#### функция `write_pair` — `crates/livingdocs-core/src/report_files.rs`

```rust
fn write_pair(root: &Path, report: &MismatchReport, started_at: DateTime<FixedOffset>) -> io::Result<String>
```

Два `rename` вместе не атомарны, поэтому оба файла сначала пишутся во временные, а переименование `.md` идёт последним: если оно не удалось, уже переименованный `.json` удаляется.

Откат после второго `rename` тестом не покрыт: такой сбой не воспроизводится без поломки файловой системы.

```rust
write_new(&json_temp, json.as_bytes())
    .and_then(|()| write_new(&md_temp, markdown.as_bytes()))
    .and_then(|()| fs::rename(&json_temp, &json_path))
    .inspect_err(|_| forget_temps())?;
fs::rename(&md_temp, &md_path).inspect_err(|_| {
    let _ = fs::remove_file(&json_path);
    forget_temps();
})?;
Ok(format!("{REPORTS_DIR}/{name}.md"))
```

#### функция `report_order` — `crates/livingdocs-core/src/report_files.rs`

```rust
fn report_order(stem: &str) -> Option<(NaiveDateTime, u32)>
```

Ключ новизны отчёта: имя без суффикса — первая запись минуты, `-N` — N-я. Суффикс принимается только из цифр и не меньше `FIRST_SUFFIX`, поэтому `-01` или `-+2` не считаются отчётами.

```rust
let minute = stem.get(..MINUTE_NAME_LEN)?;
let started = NaiveDateTime::parse_from_str(minute, MINUTE_NAME).ok()?;
let suffix = match &stem[MINUTE_NAME_LEN..] {
    "" => FIRST_SUFFIX - 1,
    rest => {
        let digits = rest.strip_prefix('-')?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits
            .parse()
            .ok()
            .filter(|&suffix| suffix >= FIRST_SUFFIX)?
    }
};
Some((started, suffix))
```

#### класс `Progress` — `crates/livingdocs-core/src/analysis.rs`

```rust
struct Progress<'a> { current: AnalysisStep, on_step: &'a mut dyn FnMut(&AnalysisStep) }
```

Держит текущий шаг, чтобы `fail` мог назвать его в ошибке. `enter` сообщает шаг до его начала: тест сверяет, сколько вопросов было задано к моменту каждого шага.

```rust
fn enter(&mut self, step: AnalysisStep) {
    (self.on_step)(&step);
    self.current = step;
}

fn fail(&self, error: SyncError) -> AnalysisError {
    AnalysisError {
        step: self.current.clone(),
        error,
    }
}
```

#### компонент `ChatPanel (pollStep)` — `src/ChatPanel.tsx`

```ts
function pollStep()
```

Опрос начинается сразу и повторяется раз в секунду. Пустой ответ для своего анализа ничего не значит (метка может ещё не стоять), а для найденного после перезагрузки означает конец: окно снимает шаг и перечитывает последний отчёт.

```ts
analysisState(project)
  .then((found) => {
    if (cancelled) return;
    if (found !== null) {
      setRunning((current) => current && { ...current, step: found.step });
    } else if (resumed) {
      setRunning(null);
      showLatest(project);
      return;
    }
    poll = setTimeout(pollStep, ANALYSIS_POLL_MS);
  })
```

### Шаги анализа и где они видны

```mermaid
sequenceDiagram
  participant W as Окно ChatPanel
  participant T as Tauri AppState
  participant C as analyze_project
  participant F as report_files
  W->>T: analyze(root)
  T->>C: on_step → AnalysisMark
  C-->>T: синхронизация
  C-->>T: вопрос k из n
  W->>T: analysis_state(root) раз в секунду
  T-->>W: шаг словами
  C-->>T: точные строки
  C-->>T: запись отчёта
  C->>F: save(root, report)
  F-->>C: docs/mismatches/…md
  T-->>W: { path, report }
```
После перезагрузки окно находит идущий анализ через `analysis_state` и по его окончании читает `latest_report`.

### Затронутые модули

```mermaid
flowchart LR
  ChatPanel:::touched --> api:::touched
  api --> commands:::touched
  commands --> analysis:::touched
  commands --> report_files:::touched
  analysis --> report_files
  report_files --> composer
  report_files --> store_file
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +184 −30 | `AnalysisStep`, `AnalysisError`, `SavedReport`, `Progress`, `ask_pairs`, `Layer::name`/`missing`, `Deserialize` у типов отчёта |
| `crates/livingdocs-core/src/composer.rs` | +1 −1 | `stays_inside` стал `pub(crate)` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `report_files` |
| `crates/livingdocs-core/src/report_files.rs` (новый) | +208 −0 | запись пары `.md`/`.json`, свободное имя с суффиксом, рендер `.md`, `latest_report` |
| `crates/livingdocs-core/src/store_file.rs` | +1 −1 | `write_new` стал `pub(crate)` |
| `crates/livingdocs-core/src/sync.rs` | +4 −0 | варианты `ReportNotSaved`, `ReportUnreadable` |
| `crates/livingdocs-core/tests/analysis.rs` | +347 −6 | шаги, ошибка с шагом, файлы отчёта и литерал `.md`, суффикс, сбой без файлов, отчёты не в блокноте, `latest_report` |
| `docs/architecture.md` | +4 −2 | модуль `report_files`, новые команды, инвариант шага в `AppState` |
| `docs/how-it-works.md` | +6 −1 | запись отчёта, шаги, последний отчёт |
| `docs/issues/NNN-mismatch-report-files-and-progress.md` | +52 −9 | план, критерии отмечены, статус done |
| `docs/user-guide.md` | +4 −2 | файлы отчёта, шаги, ошибка с шагом |
| `src-tauri/src/commands.rs` | +189 −8 | `RunningAnalysis`, `AnalysisMark`, команды `analysis_state` и `latest_report`, `From<AnalysisError>`, тесты |
| `src-tauri/src/lib.rs` | +2 −0 | регистрация новых команд |
| `src/App.css` | +17 −0 | стили шага и блока последнего отчёта |
| `src/ChatPanel.test.tsx` | +121 −14 | шаги на фейковых таймерах, анализ после перезагрузки, последний и повреждённый отчёт |
| `src/ChatPanel.tsx` | +120 −21 | шаг на месте кнопки, опрос, «Последний отчёт», путь в карточке |
| `src/SyncPanel.test.tsx` | +1 −0 | заглушки новых команд |
| `src/api.ts` | +19 −3 | `SavedReport`, `AnalysisProgress`, `analysisState`, `latestReport` |

### Решения

#### Слова шагов — в ядре
- **Почему:** одна формулировка для прогресса, ошибки и `.md`
- **Отвергли:** окно собирает слова из структурного шага по своим таблицам слоёв
- **Риск:** —

#### Новизна отчёта по (минута, суффикс)
- **Почему:** при сортировке имён `2026-11-08-0346-2.json` встаёт раньше `2026-11-08-0346.json`
- **Отвергли:** лексикографический максимум имени
- **Риск:** —

#### «вопрос k из n», где n — реально спрашиваемые пары
- **Почему:** без документации заказчика спрашивается одна пара, «1 из 3» вводил бы в заблуждение
- **Отвергли:** n всегда 3
- **Риск:** —

#### Ошибки отчёта — варианты `SyncError`
- **Почему:** `SyncError` в ядре уже общий (`MediaStore`, `NotInNotebook`)
- **Отвергли:** отдельный `ReportError` (предложение ревью Standards)
- **Риск:** имя `SyncError` всё меньше отвечает содержимому

#### Исход анализа после перезагрузки окна не хранится
- **Почему:** тот же долг, что у генерации медиа; шаг виден, отчёт перечитывается
- **Отвергли:** хранить итог в `AppState` до прочтения окном
- **Риск:** ошибка анализа, упавшего после F5, не видна

### Ошибки и разборы

#### Пустые места на первом живом запуске
- **Симптом:** во всех пунктах «Без точных строк»
- **Причина:** фейковый блокнот цитирует строку с наибольшим числом слов вопроса; в демо-файлах их не было, и цитировалась шапка пакета, которой нет в файлах
- **Исправление:** в демо-файлы добавлены строки со словами вопроса — места `CONTEXT.md:5-5`, `src/report.rs:4-4` совпали с файлами
- **Урок:** живую проверку мест на фейке готовить на файлах со словами вопросов анализа

#### Heredoc с кириллицей и экранированием
- **Симптом:** unexpected EOF while looking for matching `''
- **Причина:** многострочный python в heredoc внутри Bash
- **Исправление:** скрипты правок кладутся файлом в scratchpad и запускаются с аргументами

#### Clippy на сложный тип
- **Симптом:** very complex type used. Consider factoring parts into `type` definitions
- **Причина:** возврат `Vec<(&'static Pair, Result<Answer, Layer>)>` из `ask_pairs`
- **Исправление:** псевдоним `PairAnswer`

### Проверка

- cargo test --workspace (baseline 4c2d360): 258 passed
- cargo test --workspace (76c0bd9 и b02cd98): 273 passed
- npm test: 99 / 99
- cargo fmt --check: чисто
- cargo clippy -D warnings: чисто
- tsc --noEmit: чисто
- /review Standards + Spec (sonnet): 0 жёстких нарушений, 0 блокеров
- Живое окно (CDP, фейк): файлы, суффиксы -2/-3, последний отчёт после F5, ошибка повреждённого файла
- Настоящий блокнот: не проверялось

Каждый RED падал на assert с ожидаемым сообщением. Тест «сбой не оставляет файлов» был зелёным до появления записи — он страхует от регрессии.

### Коммиты

- `76c0bd9` ✨ [#mismatch-report-files-and-progress] Save mismatch reports in the project and show the analysis step
- `b02cd98` ♻️ [#mismatch-report-files-and-progress] Tidy the analysis step and report files after review
- `42b18f3` 📝 [#mismatch-report-files-and-progress] Mark the report files and progress ticket done

### Ход сессии

1. **План.** «План» в тикете: швы ядра, Tauri и окна, 12 шагов; baseline 258 зелёный.
2. **Ядро: шаги.** Префакторинг сигнатуры, RED на порядок шагов и ошибку с шагом, GREEN через `Progress`.
3. **Ядро: файлы.** RED с литералом `.md`, суффиксом, сбоем записи и отчётами вне блокнота; GREEN — модуль `report_files`.
4. **Ядро: последний отчёт.** RED на выбор по суффиксу и повреждённый файл; GREEN `latest_report`.
5. **Tauri и окно.** Метка шага, команды `analysis_state` и `latest_report`; окно на фейковых таймерах.
6. **Проверка.** Полный прогон 273, живое окно по CDP на демо-проекте в scratchpad, настройки приложения восстановлены.
7. **Ревью.** /review на sonnet: багов нет; часть запахов отклонена с причинами, остальное — ♻️ b02cd98.
8. **Завершение.** Тикет done (42b18f3), ветка запушена в PR #11.

## Дальше

### Открытые вопросы

- **Следующий тикет.** `NNN-client-pdf.md` — PDF документации заказчика; сначала выбрать Rust-библиотеку, читающую кириллицу брифа.
- **Статус CI.** Прогон GitHub Actions на `42b18f3` не проверен.
- **Пересобрать `livingdocs.exe`.** Stop-хук работает старой сборкой; после слияния ветки в `main` — пересборка.
- **Исход анализа после F5.** Ошибка анализа, упавшего после перезагрузки окна, не видна — окно перечитывает прежний отчёт.
- **«Блокнот устарел» вне git.** На папке вне git после перезагрузки окно писало «в репозитории есть коммиты новее»; не разобрано.
- **Откат пары файлов.** Удаление `.json`, если не удалось переименовать `.md`, тестом не покрыто.

### Закрыто

- **Следующий тикет** (2026-11-16)

### Ссылки

- Тикет: `docs/issues/NNN-mismatch-report-files-and-progress.md`
- Spec: `docs/specs/mismatch-analysis.md`
- ADR: `docs/adr/NNNN-mismatch-report-from-citations.md`
