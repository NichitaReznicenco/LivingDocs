# Инфографика по кнопке (тикет 008)

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · issues/008-infographic.md — done · main @ 6b8333f — запушен в origin · feat/008-infographic — ветка оставлена, worktree удалён

- **Коммиты:** 2 (с 70af34d)
- **Файлы:** 26
- **Строки:** +1087 −24
- **Rust-тесты:** 124 → 142 (cargo test --workspace)
- **UI-тесты:** 25 → 33 (vitest)
- **Живая генерация:** 2 / 2 (фейк и Gemini Notebook)

## Итог

- В окне появился блок «Медиа» с кнопкой **«Инфографика»**: генерация по источникам блокнота проекта, только по нажатию.
- Пока идёт генерация, кнопка неактивна, а статус показывает прошедшее время; второй запуск отклоняется и на стороне приложения (`kind: busy`).
- Готовая картинка сохраняется в `%APPDATA%\dev.livingdocs.desktop\media\<провайдер>\<проект>\infographic.png` и показывается в окне с путём.
- Ошибка лимита и прочие сбои показываются текстом; несинхронизированный проект получает подсказку «Синхронизировать».
- Провайдер без медиа скрывает кнопку; фейковый отдаёт заготовленную картинку без сети.
- Реальная инфографика по LivingDocs сгенерирована через `notebooklm-py` и показана в окне.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
notebooklm login --browser chrome
```

### Проверить по шагам

1. Выбрать провайдер, указать папку проекта и нажать «Синхронизировать».
2. В блоке «Медиа» нажать «Инфографика»: на реальном провайдере генерация идёт 2–3 минуты и стоит около 9% пятичасового окна квоты.
3. Картинка появляется в окне; под ней — путь к файлу. Смена папки прячет картинку чужого проекта, возврат показывает её снова.
4. Неудачный повтор показывает ошибку, прежняя картинка остаётся.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Окно | синхронизация и чат | плюс блок «Медиа» с кнопкой «Инфографика» |
| Ошибка `RATE_LIMITED` от CLI | общий текст CLI на английском | «Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов» — и для медиа, и для чата |

### Ограничения

- После перезапуска приложения прежняя картинка не показывается, хотя файл лежит на диске.
- Квота до генерации не проверяется (`usage` не вызывается).
- Перезагрузка окна посреди генерации забывает статус; повторное нажатие получит «Инфографика уже генерируется».

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Способность шва `NotebookProvider::media() -> Option<&dyn MediaGenerator>` — провайдер умел только источники и вопросы → медиа — необязательная способность, по умолчанию `None`
- [новое] Модуль `media.rs`: `MediaStore`, `project_infographic` — последняя картинка на провайдер и проект, запись через `.part` + rename
- [перенесено] `synced_notebook`, `lost_notebook_is_not_synced` в `sync.rs` — логика внутри `chat.rs` → общая для чата и медиа

**Код**

- [новое] `NotebookLmProvider` как `MediaGenerator` — `generate infographic` → `artifact wait` → `download infographic`
- [изменено] `classify`: `RATE_LIMITED` → `ProviderError::RateLimited`
- [новое] Команды `infographic`, `media_supported`; `ErrorKind::Busy`; `media_lock`
- [изменено] `with_provider` передаёт замыканию `ProviderChoice` — папка медиа выбирается по тому же провайдеру, что и манифест
- [новое] `InfographicPanel` в `SyncPanel`, стили блока
- [новое] Фикстуры 13, 18–21 и PNG-заготовка фейка
- [рефакторинг] `infographic` разбит на шаги, `clock` → `formatElapsed`

### Как это работает

Кнопка вызывает команду `infographic`. `AppState` берёт `media_lock` через `try_lock`, выбирает провайдера по настройкам и зовёт `media::project_infographic` с манифестами и `MediaStore` того же провайдера. Готовый PNG читается с диска и уходит в окно как `data:image/png;base64,…` — CSP уже разрешает `img-src data:`.

Ядро находит блокнот в манифесте (`synced_notebook`), спрашивает у провайдера `media()` и пишет картинку в `infographic.png.part`. Только при успехе файл переименовывается поверх прежнего; при любой ошибке `.part` удаляется. Пропавший блокнот (фейк после перезапуска) превращается в `NotSynced`, как в чате.

Реальный провайдер не держит один процесс минутами: `generate` без `--wait` сразу отдаёт `task_id`, `artifact wait` ждёт с собственным бюджетом 900 с, `download` пишет PNG. `task_id` служит и id артефакта. Отказ по лимиту приходит кодом `RATE_LIMITED`, неуспешное ожидание — строкой в `error` и exit 1.

Окно хранит последнюю картинку вместе с папкой, для которой она сделана (`Kept`), отдельно от состояния запуска. Поэтому смена папки прячет чужую картинку, а неудачный повтор её не стирает — тот же приём, что у итога синхронизации в `SyncPanel`.

#### тип `MediaGenerator` — `crates/livingdocs-core/src/provider.rs`

```rust
pub trait MediaGenerator { fn infographic(&self, notebook: &NotebookId, destination: &Path) -> Result<(), ProviderError>; }
```

Медиа — отдельный трейт, а `NotebookProvider` получил метод `media()` с реализацией по умолчанию `None`. Провайдер с медиа возвращает `Some(self)`; провайдер без медиа ничего не переопределяет, и команда `media_supported` отдаёт `false`, а UI прячет кнопку.

Так нельзя объявить поддержку медиа и забыть реализацию: флаг и метод не живут порознь.

```rust
fn media(&self) -> Option<&dyn MediaGenerator> {
    None
}
```

#### функция `project_infographic` — `crates/livingdocs-core/src/media.rs`

```rust
pub fn project_infographic(root: &Path, provider: &dyn NotebookProvider, manifests: &FileManifestStore, media: &MediaStore) -> Result<PathBuf, SyncError>
```

Генерация идёт в `.part`, rename поверх прежней картинки — только при успехе. Ошибка и генерации, и rename удаляет `.part`: второе добавлено после ревью, тест ставит на место `infographic.png` непустую папку.

Файловые ошибки оборачиваются явно в `SyncError::MediaStore`; общий `#[from] io::Error` убран, чтобы будущие `?` в `sync.rs` не становились «Файл медиа не сохранён».

```rust
let partial = path.with_extension(PARTIAL_EXTENSION);
let kept = generator
    .infographic(notebook, &partial)
    .map_err(lost_notebook_is_not_synced)
    .and_then(|()| fs::rename(&partial, &path).map_err(SyncError::MediaStore));
if kept.is_err() {
    let _ = fs::remove_file(&partial);
}
kept.map(|()| path)
```

#### функция `NotebookLmProvider::infographic` — `crates/livingdocs-core/src/notebooklm_provider.rs`

```rust
fn infographic(&self, notebook: &NotebookId, destination: &Path) -> Result<(), ProviderError>
```

Три шага в отдельном `impl`-блоке; `media_step` — общий вызов, который игнорирует ответ и подписывает сбой «инфографика не сгенерирована». «Блокнот не найден» распознаётся только на первом шаге.

Живьём подтверждено, что `artifact wait` находит только что запущенный артефакт по `task_id`.

```rust
let artifact = self.start_infographic(notebook)?;
self.wait_for_artifact(&notebook.0, &artifact)?;
self.download_infographic(&notebook.0, &artifact, destination)
```

#### функция `AppState::infographic` — `src-tauri/src/commands.rs`

```rust
fn infographic(&self, root: &Path) -> Result<InfographicImage, CommandError>
```

`try_lock` вместо `lock`: вторая генерация не встаёт в очередь, а сразу получает `kind: busy` — каждая стоит квоты. Отравленный мьютекс снимается `into_inner`, иначе одна паника навсегда выключила бы кнопку.

```rust
let _generating = match self.media_lock.try_lock() {
    Ok(guard) => guard,
    Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
    Err(TryLockError::WouldBlock) => {
        return Err(CommandError::busy(
            "Инфографика уже генерируется — дождитесь результата",
        ));
    }
};
```

#### компонент `InfographicPanel` — `src/InfographicPanel.tsx`

```ts
export function InfographicPanel({ root, provider }: { root: string; provider: Settings["provider"] | null })
```

Состояние запуска (`Run`) и последняя картинка (`Kept`) хранятся раздельно. Картинка показывается, только пока в поле стоит её папка. `useMediaSupported` спрашивает бэкенд при каждой смене провайдера; пока ответа нет, кнопка скрыта.

```ts
type Kept = { root: string; project: string; image: InfographicImage };

const shown = kept !== null && kept.root === root.trim() ? kept : null;
```

### Путь нажатия «Инфографика»

```mermaid
sequenceDiagram
  participant UI as InfographicPanel
  participant App as AppState
  participant Core as media::project_infographic
  participant CLI as notebooklm CLI
  UI->>App: infographic(root)
  App->>App: media_lock.try_lock()
  App->>Core: provider, manifests, MediaStore
  Core->>Core: synced_notebook(manifest)
  Core->>CLI: generate infographic (без --wait)
  CLI-->>Core: task_id
  Core->>CLI: artifact wait task_id --timeout 900
  Core->>CLI: download infographic .part
  Core->>Core: rename .part → infographic.png
  Core-->>App: путь
  App-->>UI: path + data:image/png;base64
```

### Затронутые модули

```mermaid
flowchart LR
  UI[InfographicPanel]:::touched --> API[api.ts]:::touched --> CMD[commands.rs]:::touched
  CMD --> MEDIA[media.rs]:::touched
  MEDIA --> SYNC[sync.rs]:::touched
  CHAT[chat.rs]:::touched --> SYNC
  MEDIA --> PROV[provider.rs]:::touched
  PROV --> FAKE[fake_provider.rs]:::touched
  PROV --> REAL[notebooklm_provider.rs]:::touched
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.lock` | +1 −0 | зависимость `base64` у приложения |
| `crates/livingdocs-core/assets/fake-infographic.png` (новый) | +0 −0 | заготовка фейкового провайдера, 640×360 |
| `crates/livingdocs-core/src/chat.rs` | +4 −10 | переход на общие `synced_notebook` и `lost_notebook_is_not_synced` |
| `crates/livingdocs-core/src/fake_provider.rs` | +17 −1 | `media()` → `Some(self)`, `infographic` пишет заготовку, чужой блокнот → `NotebookNotFound` |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `media` |
| `crates/livingdocs-core/src/media.rs` (новый) | +56 −0 | `MediaStore`, `project_infographic` |
| `crates/livingdocs-core/src/notebooklm_provider.rs` | +100 −2 | `MediaGenerator` через три вызова CLI, `RATE_LIMITED` в `classify`, константы бюджета и описания |
| `crates/livingdocs-core/src/provider.rs` | +16 −0 | трейт `MediaGenerator`, `media()`, ошибки `RateLimited` и `MediaUnsupported` |
| `crates/livingdocs-core/src/sync.rs` | +20 −2 | `SyncError::MediaStore`, общие хелперы блокнота |
| `crates/livingdocs-core/tests/fake_provider.rs` | +38 −0 | тесты заготовки и чужого блокнота |
| `crates/livingdocs-core/tests/fixtures/notebooklm/13-download-infographic.json` (новый) | +10 −0 | ответ `download` из живого образца 13 |
| `crates/livingdocs-core/tests/fixtures/notebooklm/18-generate-infographic-started.json` (новый) | +4 −0 | ответ `generate` без `--wait`, по исходнику |
| `crates/livingdocs-core/tests/fixtures/notebooklm/19-artifact-wait-completed.json` (новый) | +6 −0 | успешный `artifact wait`, по исходнику |
| `crates/livingdocs-core/tests/fixtures/notebooklm/20-artifact-wait-failed.json` (новый) | +6 −0 | неуспешный `artifact wait`, по исходнику |
| `crates/livingdocs-core/tests/fixtures/notebooklm/21-generate-rate-limited.json` (новый) | +6 −0 | отказ `RATE_LIMITED`, по исходнику |
| `crates/livingdocs-core/tests/media.rs` (новый) | +237 −0 | 7 тестов: хранение, проекты, несинхронизирован, сбой генерации и rename, без медиа, пропавший блокнот |
| `crates/livingdocs-core/tests/notebooklm_provider.rs` | +99 −0 | 5 тестов: argv трёх вызовов, лимит, сбой ожидания, вход, пропавший блокнот |
| `src-tauri/Cargo.toml` | +1 −0 | `base64 = "0.23"` |
| `src-tauri/src/commands.rs` | +151 −8 | `AppState::infographic`, `media_supported`, `media_lock`, `ErrorKind::Busy`, `with_provider` с `ProviderChoice`, 4 теста |
| `src-tauri/src/lib.rs` | +2 −0 | регистрация команд |
| `src/App.css` | +33 −0 | стили блока «Медиа» |
| `src/InfographicPanel.test.tsx` (новый) | +148 −0 | 8 тестов панели |
| `src/InfographicPanel.tsx` (новый) | +112 −0 | панель: скрытие без медиа, статус со временем, картинка своей папки |
| `src/SyncPanel.test.tsx` | +1 −0 | мок `media_supported` |
| `src/SyncPanel.tsx` | +3 −0 | встраивание `InfographicPanel` |
| `src/api.ts` | +15 −1 | `InfographicImage`, `generateInfographic`, `mediaSupported`, `kind: busy` |

### Решения

#### Медиа — способность через `Option<&dyn MediaGenerator>`
- **Почему:** поддержка и реализация связаны типом; провайдер без медиа ничего не пишет
- **Отвергли:** пара `supports_media()` + метод, падающий у неподдерживающих
- **Риск:** —

#### Генерация без `--wait`, затем `artifact wait`
- **Почему:** у ожидания свой бюджет 900 с; вывод прототипа 002
- **Отвергли:** `generate --wait` одним процессом на минуты
- **Риск (закрыт):** `artifact wait` ищет артефакт по префиксу в списке

#### Картинка в окно как `data:` URL
- **Почему:** CSP уже разрешает `img-src data:`, конфиг не трогается
- **Отвергли:** asset-протокол (scope и CSP) и сырые байты с `blob:`
- **Риск (закрыт):** 4,2 МБ PNG через IPC

#### Второй запуск — сразу `busy`
- **Почему:** каждая генерация стоит ~9% окна квоты; перезагрузка окна не должна запускать вторую
- **Отвергли:** очередь через `lock`, как у синхронизации
- **Риск:** —

#### Запись через `.part` и rename
- **Почему:** сбой на скачивании не портит прежнюю картинку
- **Отвергли:** прямая запись в `infographic.png`
- **Риск:** —

#### `RATE_LIMITED` в общем `classify`, нейтральный текст
- **Почему:** код может прийти и на вопрос чата
- **Отвергли:** распознавание только в шаге генерации с текстом про медиа
- **Риск:** —

### Проверка

- cargo test --workspace (main @ 6b8333f): 142 / 142
- cargo clippy -D warnings (worktree 008): чисто
- rustfmt --check (свои файлы) (4 старых расхождения `fake_provider.rs` на main не тронуты): чисто
- vitest (main @ 6b8333f): 33 / 33
- tsc --noEmit (main @ 6b8333f): 0
- /review 70af34d (Standards + Spec, sonnet): 4 правки приняты, 3 отклонены
- Окно, фейк (WebView2 CDP): картинка 640×360, путь, блокировка кнопки
- Окно, Gemini Notebook (пользователь): инфографика сгенерирована и показана

Ответы `RATE_LIMITED` и неуспешного `artifact wait` живьём не снимались — фикстуры 20 и 21 построены по исходнику `notebooklm-py 0.8.6`.

### Коммиты

- `59ce5ef` Add infographic button generated from the project notebook
- `6b8333f` Split infographic generation into named steps after review

### Ход сессии

1. **Выбор.** Из 008 и 009 взят 008; изучены шов провайдера, CLI-раннер, команды, UI и исходник `notebooklm-py` (`generate`, `artifact wait`, `RATE_LIMITED`).
2. **План.** «План» на 12 шагов дописан в тикет; согласованы `data:` URL и `media_lock`; worktree `D:\LivingDocs-008`, baseline зелёный.
3. **Ядро.** TDD по швам: фейк (2 теста), реальный провайдер (5), `media.rs` (6); хелперы блокнота вынесены из чата.
4. **Приложение и UI.** Команды и `media_lock` (4 теста), `InfographicPanel` (6 тестов), встраивание в `SyncPanel`.
5. **Ревью.** `/review` на sonnet: исправлены картинка чужой папки, пропадание картинки после сбоя, `.part` при сбое rename, общий `From<io::Error>`.
6. **Проверка окна.** Фейк через WebView2 CDP, кнопка переведена на общий стиль `.row`; реальную генерацию запустил пользователь.
7. **Завершение.** Коммиты `59ce5ef` и ♻️ `6b8333f`, fast-forward `main`, тесты на результате, push, worktree удалён.

## Дальше

### Открытые вопросы

- **Живые образцы отказов.** Снять `RATE_LIMITED` и неуспешный `artifact wait` и сверить с фикстурами 20 и 21.
- **Прежняя картинка после перезапуска.** Файл лежит в `media\<провайдер>\<проект>`, но окно его не показывает; кандидат — команда чтения последней инфографики.
- **Квота до генерации.** `usage --json` даёт `estimated_cost_percent` по видам медиа; не показывается.
- **Перезагрузка окна посреди генерации.** UI забывает статус, повтор получает `busy`; кандидат — команда «идёт ли генерация».
- **Ветка 008.** `feat/008-infographic` слита fast-forward и оставлена; удалить — по решению пользователя.
- **Следующий тикет.** 009 — автосинхронизация по хуку `Stop`.

### Ссылки

- Тикет: `issues/008-infographic.md`
- Выводы прототипа: `research/002-notebook-link.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
