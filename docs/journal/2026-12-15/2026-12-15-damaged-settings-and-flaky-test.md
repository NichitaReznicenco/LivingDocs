# Вопрос перед заменой повреждённых настроек и нестабильный тест источников

**Дата:** 2026-12-15 · **Проект:** LivingDocs · main · PR #119 — слит — журналы 10, 11, 14 декабря · PR #120 — слит — тикет 090 · PR #121 — слит — тикет 088

- **Коммиты:** 8 (с 8593e41 · без 8 чужих)
- **Файлы:** 16
- **Строки:** +1639 −80
- **Rust-тесты:** 932 / 932 (cargo test --workspace)
- **UI-тесты:** 507 / 507 (npm test)
- **Тикеты:** 2 закрыто (088, 090)

## Итог

- Разрешение поверх повреждённого `.livingdocs.json` больше не заменяет файл молча: окно спрашивает «Заменить повреждённый файл настроек?» и называет `.livingdocs.damaged.json`.
- «Оставить как есть» ничего не меняет и не отправляет; «Заменить файл» откладывает прежний файл рядом и включает разрешение. Запрет записывается без вопроса.
- Защита стоит в ядре: без явного согласия (`write_over_damaged`) повреждённый файл не трогается, даже если он сломался после того, как окно его прочитало.
- Тест источников ответа в `ChatPanel.test.tsx` больше не падает под нагрузкой: проверка вызова ждёт эффект, а не только текст.
- Журналы 10, 11 и 14 декабря влиты в `main` (PR #119).

### Было → стало

Макеты — в HTML-версии журнала.

### Скриншоты

![Вопрос в светлой теме](../../../../.playwright-mcp/088-light-question.png)
![Вопрос в тёмной теме](../../../../.playwright-mcp/088-dark-question.png)
![После «Заменить файл»: разрешение включено, синхронизация пошла](../../../../.playwright-mcp/088-dark-replaced.png)

## Гайд

### Запуск

```bash
npx vite --port 1431
```

### Проверить по шагам

1. Открыть проект, у которого `.livingdocs.json` не читается (например, остались метки конфликта слияния).
2. Профиль → «Разрешения» → включить Gemini Notebook или Claude Code.
3. Появится вопрос «Заменить повреждённый файл настроек?».
4. «Оставить как есть» — файл и разрешение не меняются, отправки нет; исправить файл можно руками.
5. «Заменить файл» — прежний файл сохранится как `.livingdocs.damaged.json`, разрешение включится, слои придётся поставить заново.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Включение разрешения, файл повреждён | файл молча заменялся, ручные слои пропадали | сначала вопрос; без согласия файл не меняется |
| Запрет, файл повреждён | записывался, файл откладывался рядом | так же, без вопроса |
| Смена проекта при открытом вопросе | — | вопрос закрывается как «оставить», прежний проект не трогается |

### Ограничения

- Ручные слои из повреждённого файла в новый не переносятся — их ставят заново или достают из `.livingdocs.damaged.json`.
- Если `.livingdocs.damaged.json` уже лежит рядом, повторная замена молча затирает его: `write_new` удаляет файл перед записью (уточнено и исправлено в тот же день веткой `fix/damaged-settings-free-name`, см. «Дальше»).

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] Контракт `consent::write` / `write_edit_model` — `io::Result`, повреждённый файл заменялся всегда → `Result<(), WriteError>`; разрешение поверх повреждённого — `WriteError::Damaged`
- [новое] `consent::write_over_damaged` / `write_edit_model_over_damaged` — единственный путь заменить повреждённый файл — после согласия человека
- [новое] `ErrorKind::SettingsDamaged` и параметр `replace_damaged` у `set_consent` / `set_edit_model_consent` — IPC передаёт ответ человека; окно отличает этот отказ от прочих

**Код**

- [изменено] `project_settings::change` с `OnMalformed::Refuse` — `io::Error::other(reason)` → `InvalidData` с полезной нагрузкой `Malformed`, которую читает `malformed_reason`
- [изменено] `useConsent` в `Shell.tsx` — ловит `settings_damaged`, ждёт ответа на вопрос, повторяет запись с `replaceDamaged: true`
- [новое] Сценарии `consent=damaged` / `claude=damaged` в `browserBackend.ts` — живая проверка вопроса без Tauri
- [изменено] Тест источников в `ChatPanel.test.tsx` — `expect(...).toHaveBeenLastCalledWith(SOURCES)` сразу после `findByText` → та же проверка в `vi.waitFor`

### Как это работает

`.livingdocs.json` хранит и разрешения, и разметку слоёв. Раньше `consent::write_mark` звал `project_settings::change` с `OnMalformed::Replace` для любого ответа, поэтому включение разрешения поверх битого файла откладывало его в `.livingdocs.damaged.json` и писало новый — вместе с файлом пропадали ручные слои.

Теперь режим выбирает ответ: разрешение идёт с `OnMalformed::Refuse`, запрет — с `Replace`. Отказ `change` несёт `Malformed` внутри `io::Error`; `consent` различает его через `malformed_reason` и возвращает `WriteError::Damaged`. Tauri переводит его в `SettingsDamaged`, остальные ошибки остаются `Internal`.

В окне все три места, где даётся согласие (переключатели в настройках и два вопроса о разрешении), идут через `useConsent.change`. Хук ловит `settings_damaged`, ставит `damaged` и ждёт промис, который выполняет `answerDamaged`; `Shell` показывает один `ConfirmDialog` для обоих разрешений. Ожидание закрывается ответом «оставить» при смене `root`, новом вопросе или размонтировании, а повторная запись идёт, только если запрос всё ещё последний.

#### функция `write / write_over_damaged` — `crates/livingdocs-core/src/consent.rs`

```rust
pub fn write(root: &Path, allowed: bool) -> Result<(), WriteError>
```

Запрет не ждёт вопроса: он ничего не отправляет, поэтому `on_damaged(false)` — `Replace`. Разрешение — `Refuse`, и только `write_over_damaged` идёт с `Replace`.

Прежние сигнатуры `write(root, allowed)` сохранены, поменялся тип ошибки — 19 вызовов в тестах ядра остались без правок.

```rust
pub fn write(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, UPLOAD_KEY, allowed, on_damaged(allowed))
}

pub fn write_over_damaged(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, UPLOAD_KEY, allowed, OnMalformed::Replace)
}

fn on_damaged(allowed: bool) -> OnMalformed {
    if allowed {
        OnMalformed::Refuse
    } else {
        OnMalformed::Replace
    }
}
```

#### функция `malformed_reason` — `crates/livingdocs-core/src/project_settings.rs`

```rust
pub(crate) fn malformed_reason(error: &io::Error) -> Option<String>
```

`change` и его замыкание `alter` работают с `io::Result`, и ими пользуется ещё `layers`. Вместо смены типа ошибки у общего модуля отказ кладётся в `io::Error` как `Malformed`, а `consent` достаёт его через `downcast_ref`. Для `layers` текст ошибки прежний: `Display` у `Malformed` — та же причина.

```rust
pub(crate) fn malformed_reason(error: &io::Error) -> Option<String> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Malformed>())
        .map(|malformed| malformed.0.clone())
}
```

#### хук `useConsent` — `src/Shell.tsx`

```ts
function useConsent(root: string, provider: Provider | null, { read, write }: ConsentApi)
```

`change` возвращает `true`, только если ответ записан, — на это опирается вопрос о Claude Code (`answerEditModelConsent`). Поэтому вопрос о повреждённом файле встроен внутрь `change` как ожидание промиса, а не отдельным шагом окна.

Резолвер лежит в ref, а не в состоянии: эффект на `[root]` закрывает его ответом «оставить», иначе «Заменить файл» после смены проекта записал бы прежний проект (находка ревью).

```ts
const replace = await new Promise<boolean>((resolve) => {
  answerDamaged(false);
  pending.current = resolve;
  setDamaged(true);
});
if (!replace || id !== latest.current) return false;
setSaving(true);
state = await write(root, allowed, true);
```

### Разрешение поверх повреждённого файла

```mermaid
sequenceDiagram
  participant W as Окно (useConsent)
  participant T as Tauri set_consent
  participant C as consent::write
  W->>T: allowed=true, replaceDamaged=false
  T->>C: write
  C-->>T: WriteError::Damaged
  T-->>W: settings_damaged
  W->>W: вопрос «Заменить повреждённый файл настроек?»
  alt Заменить файл
    W->>T: allowed=true, replaceDamaged=true
    T->>C: write_over_damaged
    C-->>T: Ok, прежний → .livingdocs.damaged.json
    T-->>W: allowed
  else Оставить как есть / другой проект
    W->>W: файл не тронут
  end
```

### Затронутые модули

```mermaid
flowchart LR
  PS[project_settings]:::touched --> C[consent]:::touched
  L[layers] --> PS
  C --> CMD[commands.rs]:::touched
  CMD --> API[api.ts]:::touched
  API --> SH[Shell useConsent]:::touched
  SH --> CD[ConfirmDialog]
  BB[browserBackend]:::touched --> SH
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/consent.rs` | +45 −7 | `WriteError`, `write_over_damaged`, `write_edit_model_over_damaged`, режим по ответу |
| `crates/livingdocs-core/src/project_settings.rs` | +27 −1 | `Malformed` в отказе `Refuse`, `malformed_reason` |
| `crates/livingdocs-core/tests/consent.rs` | +57 −2 | разрешение поверх повреждённого — отказ; после согласия — замена; запрет без вопроса |
| `crates/livingdocs-core/tests/layers.rs` | +1 −1 | тест откладывания файла идёт через `write_over_damaged` |
| `docs/issues/088-damaged-settings-replaced-knowingly.md` | +32 −6 | «План», итог, `Status: done` |
| `docs/issues/090-flaky-chat-sources-test.md` (новый) | +20 −0 | тикет: причина, воспроизведение, критерии |
| `docs/journal/2026-12-10/2026-12-10-ui-followups-focus-trap.md` (новый) | +167 −0 | журнал сессии, влит PR #119 |
| `docs/journal/2026-12-11/2026-12-11-test-mode-prepared-answers.md` (новый) | +319 −0 | журнал сессии, влит PR #119 |
| `docs/journal/2026-12-14/2026-12-14-layers-settings-and-new-files.md` (новый) | +280 −0 | журнал сессии, влит PR #119 |
| `docs/user-guide.md` | +1 −1 | строка «Файл .livingdocs.json не читается» описывает вопрос |
| `src-tauri/src/commands.rs` | +268 −18 | `SettingsDamaged`, `set_consent_with` / `set_edit_model_consent_with`, `replace_damaged` в командах, три теста |
| `src/ChatPanel.test.tsx` | +1 −1 | проверка источников в `vi.waitFor` |
| `src/Shell.test.tsx` | +232 −13 | вопрос, «Оставить как есть», «Заменить файл», Claude Code, смена проекта; `replaceDamaged` в ожиданиях |
| `src/Shell.tsx` | +72 −7 | вопрос в `useConsent`, `ConfirmDialog` для обоих разрешений, сброс при смене проекта |
| `src/api.ts` | +32 −6 | вид ошибки `settings_damaged`, параметр `replaceDamaged` |
| `src/dev/browserBackend.ts` | +85 −17 | сценарии `consent=damaged` / `claude=damaged` |

### Решения

#### Запрет замены — в ядре, а не в окне
- **Почему:** Файл не заменится без согласия, даже если сломался после того, как окно его прочитало, и при любом будущем вызове `consent::write`.
- **Отвергли:** Спрашивать в окне по `consent.problem` до записи: проблема бывает и у неповреждённого файла (ссылка, размер, не-bool), и гонка чтение → запись остаётся.
- **Риск:** —

#### Новые функции `…_over_damaged` вместо параметра у `write`
- **Почему:** Прежний `write(root, allowed)` остался — вызовы в тестах и `layers` не трогаются; замена видна по имени в месте вызова.
- **Отвергли:** Третий параметр `OnDamaged` у `write`: правка ~20 вызовов, и для запрета он бы игнорировался.
- **Риск:** —

#### `set_consent_with` рядом с `set_consent` в Tauri
- **Почему:** У `AppState::set_consent` 42 вызова в тестах; старые обёртки остались под `#[cfg(test)]`, команда зовёт `…_with`.
- **Отвергли:** Сменить сигнатуру и поправить 42 теста.
- **Риск:** Две функции на одно действие; прод-код зовёт только `…_with`.

#### Вопрос внутри `useConsent.change`
- **Почему:** Все места, где даётся согласие, проходят через `change`, а вопрос о Claude Code ждёт от него `true`/`false` — встроенное ожидание сохраняет этот контракт.
- **Отвергли:** Отдельный диалог в `SettingsPopover`: не покрыл бы вопросы о разрешении поверх окна.
- **Риск:** —

#### Ручные слои не переносятся
- **Почему:** Неясно, какой части повреждённого файла можно верить; тикет просит предупреждение.
- **Отвергли:** Разбирать повреждённый файл и переносить читаемые слои.
- **Риск:** —

### Ошибки и разборы

#### Красный CI на PR только с журналами
- **Симптом:** expected last "vi.fn()" call to have been called with [ [ { number: 1, …(5) }, …(2) ] ] — получено `null`
- **Причина:** `findByText` срабатывает после записи DOM, а `onSourcesChange` зовётся из `useEffect` позже; Testing Library ждёт вне `act`, на занятой машине тест видит вызов первого рендера.
- **Исправление:** Воспроизведено `repeats: 300` в четырёх процессах (4/4 красные), проверка обёрнута в `vi.waitFor` (4/4 зелёные) — тикет 090.
- **Урок:** Проверку побочного эффекта React после `findBy*` — в `vi.waitFor`; флейк воспроизводить `repeats` и параллельными процессами до фикса.

#### Вопрос переживал смену проекта
- **Симптом:** Ревью: «Заменить файл» после смены папки записал бы `.livingdocs.json` прежнего проекта; второй `change` оставлял первый промис висеть.
- **Причина:** Резолвер ожидания жил в состоянии и закрывался только кнопками; `change` держал старые `root` и `write` в замыкании.
- **Исправление:** Резолвер в ref, эффект на `[root]` закрывает его как «оставить», повторная запись — только при `id === latest.current`; регрессионный тест без фикса падал.

#### Фоновые прогоны сняты из-за памяти
- **Симптом:** Background command "Run full Rust test suite via queue" was stopped because the system is running low on memory
- **Причина:** Пока сессия ждала очередь за чужим эксклюзивным `cargo nextest`, Claude Code снял простаивающие фоновые оболочки (Vite и `test-slot.sh`); прогон не успел начаться.
- **Исправление:** Перезапуск по просьбе Димы и ожидание внутри хода через `test-slot.sh --wait <token>`.

#### Монитор очереди остановился на имени теста
- **Симптом:** Monitor stream ended: test refusing_over_a_damaged_file_is_written_without_asking ... ok
- **Причина:** Шаблон окончания `refusing` (отказ очереди) совпал с именем нового теста.
- **Исправление:** Дождался прогона через `test-slot.sh --wait <token>`.

### Проверка

- cargo test --workspace (088): 932 passed, 0 failed
- cargo clippy --workspace --all-targets -- -D warnings (088): exit 0
- cargo fmt --all -- --check (088): чисто
- npm test (088): 507 / 507
- npx tsc --noEmit (088, 090): чисто
- ChatPanel.test.tsx (090): 136 / 136
- CI PR #120 (090): Docs, Rust, UI — pass
- CI PR #121 (088): Docs, Rust, UI — pass
- Живая проверка (088): вопрос, отказ, замена; светлая и тёмная

CI каждого PR проверял ветку на прежнем `main`; результат `main` после обоих слияний (`ba6fa5b`) не проверялся.

### Коммиты

- `ab29d2b` 🔧 [#agent-layers] Mark the layers of LivingDocs itself — влито из main
- `637854b` 🔀 Merge pull request #116 from NichitaReznicenco/chore/livingdocs-layers — влито из main
- `b7fc0f3` ✨ [#feed-item-menu-delete] Add the feed card menu and delete with file size — влито из main
- `7374213` ✅ [#feed-item-menu-delete] Wait for the delayed file reread in the deleted-document test — влито из main
- `6b54f5c` 🔀 Merge pull request #117 from NichitaReznicenco/feat/feed-item-menu-delete — влито из main
- `fcaea12` ✨ [#feed-card-by-mockup] Show file names, a stage ring and renaming in the feed — влито из main
- `7f00084` ✅ [#feed-card-by-mockup] Write the renamed summary's time in the machine's own zone — влито из main
- `84dfa1c` 🔀 Merge pull request #118 from NichitaReznicenco/feat/feed-card-by-mockup — влито из main
- `cf04cee` 📝 [#journals-december] Add session journals for December 10, 11 and 14
- `e5e0fcb` 🔀 Merge pull request #119 from NichitaReznicenco/docs/journals-december
- `67440b0` ✅ [#flaky-chat-sources-test] Wait for the reported sources in the test
- `2669fdb` 📝 [#flaky-chat-sources-test] Number the ticket
- `60422a6` ✨ [#damaged-settings-replaced-knowingly] Ask before replacing settings
- `ef2a820` 📝 [#damaged-settings-replaced-knowingly] Close the ticket
- `990780f` 🔀 Merge pull request #120 from NichitaReznicenco/fix/flaky-chat-sources-test
- `ba6fa5b` 🔀 Merge pull request #121 from NichitaReznicenco/feat/damaged-settings-replaced-knowingly

### Ход сессии

1. **Разбор.** Handoff: F-006 влита, журналы не закоммичены, тикет 088 ждёт. `main` отставал на 8 коммитов Никиты (#116–#118).
2. **Журналы.** PR #119; UI-тест упал на PR без кода, перезапуск прошёл; влит.
3. **090.** Причина флейка найдена по логу CI (`null`), воспроизведена `repeats` под нагрузкой, исправлена `vi.waitFor`; номер 090 — 089 уже занят Никитой.
4. **088 ядро и Tauri.** RED → GREEN: `WriteError::Damaged`, `…_over_damaged`, `SettingsDamaged`, `replace_damaged`.
5. **088 окно.** Вопрос в `useConsent`, тесты окна, сценарий `damaged` в dev-бэкенде, живая проверка в обеих темах.
6. **Ревью.** `/code-review medium`: вопрос переживал смену проекта — исправлено с регрессионным тестом.
7. **Гейт.** Полный прогон снят из-за памяти, перезапущен; Rust 932, UI 507, clippy и fmt чистые.
8. **Слияние.** PR #120 и #121 влиты после зелёного CI.

## Дальше

### Открытые вопросы

- **Нехватка памяти снимает фоновые прогоны.** 14 и 15 декабря полный `cargo test` и Vite сняты, пока сессия ждала очередь; предложен `/retro`.
- **`main` после #120 и #121.** Общий результат двух слияний не прогонялся — смотреть CI `main` на `ba6fa5b`.
- **Ветки 088 и 090.** `fix/flaky-chat-sources-test` и `feat/damaged-settings-replaced-knowingly` влиты, не удалены ни локально, ни на GitHub.
- **Повторная замена повреждённого файла.** Сначала записано как «`write_new` откажет», но код `store_file::write_new` удаляет прежний файл — первая копия со слоями молча терялась. Исправлено в `fix/damaged-settings-free-name`: копия ложится под первое свободное имя `.livingdocs.damaged-N.json`, прежние не трогаются; тест `replacing_a_damaged_file_again_keeps_the_earlier_copy_and_takes_a_free_name` до фикса падал (`left: "{ third"`, `right: "{ first"`).

### Закрыто

- **Тикет 088** (2026-12-14)

### Ссылки

- Тикет 088: `docs/issues/088-damaged-settings-replaced-knowingly.md`
- Тикет 090: `docs/issues/090-flaky-chat-sources-test.md`
- Spec: `docs/specs/agent-layers.md`
