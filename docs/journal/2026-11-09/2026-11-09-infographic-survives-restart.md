# Инфографика переживает перезапуск окна

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · Тикет 013 — done · PR feat/013-infographic-survives-restart — CI зелёный, fast-forward в main

- **Коммиты:** 2 (с a656ddd)
- **Файлы:** 8
- **Строки:** +631 −51
- **Rust-тесты:** 163 (cargo test --workspace, 0 failures; +10 новых)
- **UI-тесты:** 42 → 53 (vitest)
- **Находки ревью:** 10 (6 исправлено, 2 отклонено, 1 отложено, 1 ♻️)

## Итог

- При открытии окна, смене папки проекта и провайдера медиа-панель показывает последнюю сохранённую инфографику проекта у текущего провайдера с подписью «сделана ДД.ММ.ГГГГ ЧЧ:ММ».
- Состояние читается с диска без вызова провайдера: квота не тратится, генерация по-прежнему только по кнопке.
- Перезагрузка окна (F5) посреди генерации показывает «Инфографика генерируется…» и затем готовую картинку — проверено на Gemini Notebook.
- Пропавшая папка, нечитаемый или испорченный файл картинки оставляют панель пустой с доступной кнопкой «Инфографика».
- Статус «генерируется» привязан к своему проекту и провайдеру, а не к любой идущей генерации.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
cargo test --workspace
npx vitest run
```

### Проверить по шагам

1. Сгенерировать инфографику, закрыть и открыть окно — картинка и дата на месте.
2. Сменить папку или провайдера — видна их последняя инфографика или пустая панель.
3. Запустить генерацию на Gemini Notebook, через 10–20 с нажать F5 и вписать ту же папку — статус «генерируется…», затем картинка.
4. Испортить файл infographic.png — картинка убирается, кнопка доступна.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Открытие окна | панель пустая до новой генерации | последняя инфографика проекта у текущего провайдера с датой |
| F5 во время генерации | повторный клик → ошибка «уже генерируется» | статус «Инфографика генерируется…», затем картинка |
| Подпись картинки | Сохранено: <путь> | Сохранено: <путь> · сделана <дата время> |

### Ограничения

- После F5 поле папки возвращается к папке по умолчанию; статус «генерируется» виден только для папки, которая сейчас генерируется.
- Если прерванная перезагрузкой генерация упала, окно об этом не узнаёт: панель возвращается к последней картинке.
- Закрытие окна завершает процесс вместе с генерацией.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Команда `infographic_state(root) -> { image, generating }` — окно узнавало о картинке только из ответа `infographic` → окно спрашивает состояние при открытии, смене папки и провайдера
- [изменено] `AppState::media_lock: Mutex<()>` → `generating: Mutex<Option<PathBuf>>` — голый замок: «идёт какая-то генерация» → путь картинки, которая генерируется; сброс в `Drop` у `GeneratingMark`
- [изменено] `InfographicImage.made_at` — путь и `data_url` → плюс время создания в RFC 3339, местное время

**Код**

- [новое] `MediaStore::kept_infographic` и `KeptInfographic` — — → последняя картинка проекта и её mtime, только если это файл
- [изменено] `InfographicPanel`: состояние `resumed`, опрос, привязка картинки к папке и провайдеру — картинка жила только в памяти окна → перечитывается с бэкенда; запоздавшие ответы отбрасываются
- [рефакторинг] `infographic()` читает свежую картинку через `kept_infographic` — ручная сборка `KeptInfographic` из `fs::metadata` → один путь чтения для запуска и состояния

### Как это работает

Генерация идёт в `spawn_blocking` процесса Rust и переживает перезагрузку WebView. Поэтому знать, идёт ли она, должен бэкенд: `AppState.generating` хранит путь картинки, которую сейчас пишет генерация. Путь уже включает провайдера и sha256 ключа проекта, так что сравнение с `media_for(provider).infographic_path(key)` даёт «генерируется именно этот проект у этого провайдера».

`infographic_state` не вызывает провайдера: канонизирует папку, берёт `kept_infographic` текущего провайдера, читает PNG и кодирует в `data:` URL. Пропавшая папка или нечитаемый файл дают `image: null`; содержимое на PNG не проверяется — испорченную картинку отсекает `onError` у `<img>` в окне.

Панель запрашивает состояние при появлении (`supported`), смене папки и провайдера. При `generating: true` она переходит в `resumed` (без счётчика) и опрашивает раз в 3 с. Ответ, начатый до нажатия кнопки, отбрасывается по счётчику `runsStarted`; результат своего запуска применяется, только если папка и провайдер не сменились.

#### функция `AppState::infographic_state` — `src-tauri/src/commands.rs`

```rust
fn infographic_state(&self, root: &Path) -> InfographicState
```

Отвечает окну, что показать: последнюю картинку и идёт ли генерация для этой папки у текущего провайдера. Замок `generating` берётся блокирующим `lock` на одно сравнение — без `try_lock`, который в первой версии мог на миг сделать настоящий запуск `busy`.

```rust
let media = self.media_for(self.settings().provider);
let target = media.infographic_path(&key);
let generating = lock(&self.generating).as_deref() == Some(target.as_path());
let image = media
    .kept_infographic(&key)
    .and_then(|kept| infographic_image(&kept).ok());
InfographicState { image, generating }
```

#### функция `AppState::start_generating` — `src-tauri/src/commands.rs`

```rust
fn start_generating(&self, target: PathBuf) -> Result<GeneratingMark<'_>, CommandError>
```

Одна генерация на приложение: занятый слот → `busy` «Инфографика уже генерируется». `GeneratingMark` сбрасывает слот в `Drop`, поэтому он освобождается и при ошибке провайдера, и при панике.

```rust
let mut generating = lock(&self.generating);
if generating.is_some() {
    return Err(CommandError::busy(MEDIA_BUSY));
}
*generating = Some(target);
Ok(GeneratingMark(&self.generating))
```

#### функция `MediaStore::kept_infographic` — `crates/livingdocs-core/src/media.rs`

```rust
pub fn kept_infographic(&self, project_key: &Path) -> Option<KeptInfographic>
```

Время создания — mtime файла: генерация пишет `.part` и переименовывает его поверх, так что mtime совпадает с моментом успешной генерации. Каталог на месте файла не считается картинкой.

```rust
let path = self.infographic_path(project_key);
let metadata = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
let made_at = metadata.modified().ok()?;
Some(KeptInfographic { path, made_at })
```

#### компонент `InfographicPanel` — `src/InfographicPanel.tsx`

```
export function InfographicPanel({ root, provider, blocked = false }: { root: string; provider: Settings["provider"] | null; blocked?: boolean })
```

Эффект на `[supported, provider, requestedRoot]` запрашивает `infographicState`; при `generating` ставит `resumed`, если своего запуска нет, и планирует опрос; сбой IPC во время опроса — повтор. Пустая папка снимает `resumed`.

Дата подписи режется из строки RFC 3339 регулярным выражением, без `Date`: вывод не зависит от часового пояса машины, тесты детерминированы.

### Перезагрузка окна посреди генерации

```mermaid
sequenceDiagram
  participant W as Окно
  participant A as AppState
  participant P as Провайдер
  W->>A: infographic(root)
  A->>A: start_generating(path)
  A->>P: generate / wait / download
  Note over W: F5 — окно перезагружено
  W->>A: infographic_state(root)
  A-->>W: generating: true
  W->>W: «Инфографика генерируется…»
  loop раз в 3 с
    W->>A: infographic_state(root)
  end
  P-->>A: PNG → rename
  A->>A: GeneratingMark drop
  W->>A: infographic_state(root)
  A-->>W: image, generating: false
```

### Состояния запуска в панели

```mermaid
stateDiagram-v2
  [*] --> idle
  idle --> generating: кнопка
  idle --> resumed: state.generating
  generating --> idle: картинка
  generating --> failed: ошибка
  failed --> generating: кнопка
  resumed --> idle: state.generating = false
  resumed --> idle: папка очищена
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/media.rs` | +15 −0 | `KeptInfographic`, `MediaStore::kept_infographic` |
| `crates/livingdocs-core/tests/media.rs` | +59 −1 | 4 теста: нет до генерации, найдено со временем, чужой проект, каталог вместо файла |
| `src-tauri/src/commands.rs` | +210 −28 | `infographic_state`, слот `generating` с `GeneratingMark`, `made_at`, общий `lock`; 6 тестов; ♻️ `infographic()` через `kept_infographic` |
| `src-tauri/src/lib.rs` | +1 −0 | регистрация `infographic_state` |
| `src/InfographicPanel.test.tsx` | +231 −6 | мок `infographic_state`; 11 новых тестов, включая 4 регрессии по ревью |
| `src/InfographicPanel.tsx` | +102 −15 | запрос состояния, `resumed` и опрос, привязка к папке и провайдеру, `onError`, подпись с датой |
| `src/SyncPanel.test.tsx` | +1 −0 | мок `infographic_state` |
| `src/api.ts` | +12 −1 | `InfographicState`, `infographicState`, `made_at` |

### Решения

#### «Генерируется» знает бэкенд, а не окно
- **Почему:** Генерация живёт в процессе Rust и переживает F5; окно после перезагрузки ничего о ней не помнит.
- **Отвергли:** Хранить флаг в `localStorage` окна — он не узнает, что генерация закончилась или упала.
- **Риск (закрыт):** После закрытия окна процесс и генерация завершаются — «генерируется» после перезапуска невозможно, остаётся последняя картинка.

#### Слот генерации хранит путь картинки
- **Почему:** Путь уже кодирует провайдера и проект, поэтому одно сравнение отвечает «генерируется ли этот проект у этого провайдера».
- **Отвергли:** Пара (провайдер, ключ проекта) отдельными полями; голый `Mutex<()>` с `try_lock` — давал ложное «генерируется» и мог сделать запуск `busy`.
- **Риск:** Одна генерация на приложение: запуск для другой папки получает `busy`.

#### Содержимое PNG не проверяется на бэкенде
- **Почему:** Окно всё равно отрисовывает картинку; `onError` у `<img>` надёжно отсекает испорченный файл.
- **Отвергли:** Проверка сигнатуры PNG в `infographic_state` — частичная проверка, дублирующая браузер.
- **Риск:** Испорченный файл передаётся по IPC целиком перед тем, как окно его отбросит.

#### Дата подписи — из строки RFC 3339, без `Date`
- **Почему:** Бэкенд уже отдаёт местное время; разбор строки не зависит от часового пояса WebView и тестовой машины.
- **Отвергли:** `toLocaleString("ru-RU")` — результат зависит от TZ окружения, тесты нестабильны.
- **Риск (закрыт):** Нестандартная строка показывается как есть.

### Проверка

- cargo test --workspace (после фиксов ревью): 163 / 163
- cargo clippy -D warnings: чисто
- cargo fmt --check: чисто по изменённым файлам
- vitest: 53 / 53
- tsc --noEmit: 0
- /code-review medium (6 исправлено, 1 отложено): 10 находок
- CI (rust + ui) (ed556a0): success
- Окно tauri dev (CDP на фейке и Gemini; F5 посреди генерации — пользователем): 4 критерия

Первый baseline Rust захватил заготовку шага 1, созданную посреди холодной сборки, и остановился на её RED; зелёный baseline main подтверждал CI PR №3.

### Коммиты

- `5551f19` Show the kept infographic after the window restarts
- `ed556a0` Read a fresh infographic through MediaStore::kept_infographic

### Ход сессии

1. **План.** Тир M: три seam — `kept_infographic`, `infographic_state`, `InfographicPanel`; «План» дописан в тикет, worktree `D:\LivingDocs-013`.
2. **UI.** 7 тестов RED по «Unable to find role=img/status», затем реализация: 15/15.
3. **Rust.** `kept_infographic` RED → GREEN 11/11; `infographic_state` RED на трёх тестах → GREEN 32/32.
4. **Ревью.** `/code-review medium` (Opus 5.5): 10 находок; замок переведён на `Option<PathBuf>` с прежней семантикой, затем регрессии упали и прошли после фикса.
5. **Окно.** CDP: инфографика Gemini видна сразу после запуска; фейк → F5 → картинка с датой; испорченный файл → панель пустая, кнопка доступна. Вход в Gemini истёк — пользователь перелогинился и проверил F5 посреди генерации.
6. **Завершение.** Коммиты 5551f19 и ♻️ ed556a0, PR через веб, CI зелёный, fast-forward в main, exe хука пересобран, worktree удалён.

## Дальше

### Открытые вопросы

- **Полное чтение PNG на каждое изменение поля папки и каждый опрос.** Отложенная Minor-находка ревью: картинка Gemini ≈6 МБ в `data:` URL уходит по IPC на каждое нажатие клавиши и раз в 3 с во время генерации. Варианты: дебаунс поля, дешёвый опрос `{ generating, made_at }` без картинки.
- **Ошибка генерации, прерванной F5, теряется.** Бэкенд не хранит исход генерации; окно после перезагрузки видит только «закончилась» и прежнюю картинку.
- **Нет `gh` на машине.** PR открывается вручную по ссылке, статус CI проверяется через публичный API.
- **План тикета предполагал проверку F5 на фейке.** Фейк генерирует мгновенно, поэтому сценарий «посреди генерации» проверяется только на Gemini Notebook (~9% квоты).

### Ссылки

- Тикет: `~\.claude-workspace\D--LivingDocs\issues\013-infographic-survives-restart.md`
- Предыдущий тикет медиа: `~\.claude-workspace\D--LivingDocs\issues\008-infographic.md`
