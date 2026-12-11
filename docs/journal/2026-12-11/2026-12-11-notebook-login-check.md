# Проверка и восстановление входа в Gemini Notebook при запуске

**Дата:** 2026-12-11 · **Проект:** LivingDocs-login · feat/notebook-login-check · ветка feat/notebook-login-check — не закоммичено · тикет 065-notebook-login-check — критерии 9/9

- **Коммиты:** 0 (с d2667d2)
- **Файлы:** 28
- **Строки:** +2000 −23
- **Тесты Rust:** 700 → 719 (cargo test --workspace)
- **Тесты окна:** 281 → 300 (vitest, 1 нестабильный и в baseline)
- **Проверка входа:** ≈4 с (auth check --test --passive)
- **Перезаход:** 20 с (живое окно, debug-сборка)

## Итог

- При запуске окно показывает экран загрузки и проверяет вход в Gemini Notebook у сервера, а не по сохранённым cookies.
- Истёкшую сессию окно восстанавливает само через сохранённый браузерный профиль; вживую — за 20 с.
- Если перезаход не удался, экран называет причину и даёт «Войти в браузере» или «Продолжить без блокнота».
- Без входа проект не синхронизируется; шапка и профиль говорят «вход истёк» или «нужен вход».
- Без `notebooklm` кнопки входа нет, а клик по шапке открывает настройки блокнота.
- Окно, закрытое во время входа, не оставляет процессов `notebooklm`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
playwright install chromium-headless-shell
npm run tauri dev
notebooklm auth check --test --passive --json
```

### Проверить по шагам

1. Запустите окно: «Загружаю приложение…», затем «Проверяю вход в Gemini Notebook…» и окно с «аккаунты подключены».
2. Если сессия истекла, экран пишет «Сессия истекла — переподключаюсь…» и через несколько секунд открывает окно.
3. Если перезаход не удался, нажмите «Войти в браузере» — откроется Chrome; после входа окно откроется само и запустит синхронизацию.
4. «Продолжить без блокнота» открывает окно без синхронизации; клик по статусу знаний в шапке возвращает к входу.

### Шаги экрана загрузки

```mermaid
stateDiagram-v2
  [*] --> Загрузка
  Загрузка --> Окно: фейковый провайдер
  Загрузка --> Проверка: Gemini Notebook
  Проверка --> Окно: вход жив
  Проверка --> НетСвязи: нет связи
  НетСвязи --> Окно: через 1,5 с
  Проверка --> Перезаход: сессия истекла
  Проверка --> Неудача: не удалось / нет notebooklm
  Перезаход --> Окно: verified true
  Перезаход --> Неудача: Google тоже истёк / нет браузера
  Неудача --> ВходВБраузере: Войти в браузере
  ВходВБраузере --> Окно: проверка подтвердила
  ВходВБраузере --> Неудача: вход не выполнен
  Неудача --> ОкноБезБлокнота: Продолжить без блокнота
  ОкноБезБлокнота --> Неудача: клик по шапке
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Запуск окна | окно сразу, профиль по cookies | экран загрузки с проверкой входа у сервера |
| Истёкшая сессия | «Знания не обновились», вход только из терминала | перезаход сам или вход в браузере в один клик |
| Синхронизация | стартует при любом входе | стартует только после подтверждённого входа |
| Профиль | «аккаунты подключены» при истёкшей сессии | «вход истёк» или «нужен вход» |

### Ограничения

- Проверка добавляет около 4 с к каждому запуску окна (около 10 с в debug-сборке).
- Смена провайдера в настройках проверку не повторяет: она идёт только при запуске.
- Stop-хук `livingdocs.exe sync` вход не проверяет и падает с прежней ошибкой входа.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Модуль ядра `notebook_login` — вход судился по `auth check` без сети → проверка, перезаход и вход через браузер со своими лимитами
- [новое] Команды `check_login`, `restore_login`, `log_in_notebook` — нет → для фейкового провайдера — `not_needed` без запуска процессов
- [новое] Экран `Startup` — `App` сразу рисовал окно → автомат шагов до окна; итог — причина работы без блокнота
- [изменено] Глоссарий: «Вход в блокнот» — термина нет → жив, истёк, не проверен; у фейкового провайдера входа нет

**Код**

- [изменено] `Shell`: синхронизация после входа — `open_project` сразу после настроек → только при итоге входа, отличном от работы без блокнота
- [изменено] `KnowledgeStatus` — клик вёл в панель или к согласию → состояния `login_expired`, `login_needed`, клик ведёт к входу или настройкам
- [изменено] `BoundedRunner::with_env` — только удаление переменных → добавление `PYTHONUTF8`, `PYTHONIOENCODING` для CLI
- [новое] Фикстуры 32–37 — нет → живые ответы CLI: вход жив, истёк, без сети, refresh ok, Google истёк, нет браузера

### Как это работает

Окно до своей оболочки показывает `Startup`. Он вызывает `check_login`; команда строит `NotebookLogin` над `BoundedRunner` с лимитом 30 с и запускает `notebooklm auth check --test --passive --json`. Флаг `--passive` не трогает сохранённые cookies.

При истёкшей сессии `Startup` вызывает `restore_login`: `-vv auth refresh --allow-headless --verify --json` открывает сохранённый браузерный профиль без окна. Успех — только `verified: true`; причины неудачи (Google тоже истёк, нет браузера Playwright) видны лишь в подробном stderr.

Итог `Startup` — `signed_in`, `offline`, `not_needed` или причина работы без блокнота (`expired`, `unchecked`, `not_installed`). `Shell` передаёт `useKnowledge` флаг готовности только при подтверждённом входе, поэтому без входа нет ни `open_project`, ни автосинхронизации.

Каждый шаг входа запускается в Windows job с `KILL_ON_JOB_CLOSE`: окно, закрытое во время входа, уносит с собой `notebooklm` и его браузер.

#### функция `NotebookLogin::restore` — `crates/livingdocs-core/src/notebook_login.rs`

```rust
pub fn restore(&self) -> Restore
```

Код выхода 0 ещё не значит, что вход восстановлен: требуется `verified: true` из ответа `--verify`, иначе `Failed`. Так ядро не зависит от того, сохранит ли новая версия CLI смысл кода выхода.

Причину неудачи CLI пишет только в лог `-vv`, общий JSON-ответ одинаков для всех случаев. Поэтому `GoogleSignedOut` и `NoBrowser` различаются по фразам stderr; лог только просматривается и нигде не хранится.

```rust
if output.exit_code == Some(0) {
    let verified = serde_json::from_str::<Value>(&output.stdout)
        .is_ok_and(|reply| reply["verified"] == Value::Bool(true));
    return if verified {
        Restore::Restored
    } else {
        Restore::Failed {
            reason: UNVERIFIED.to_string(),
        }
    };
}
if output.stderr.contains(GOOGLE_SIGNED_OUT) {
    return Restore::GoogleSignedOut;
}
if output.stderr.contains(NO_BROWSER) {
    return Restore::NoBrowser;
}
```

#### функция `NotebookLogin::check` — `crates/livingdocs-core/src/notebook_login.rs`

```
pub fn check(&self) -> LoginCheck
```

Ответ `auth check --test` не в общей обёртке ошибок CLI: статус, `checks.token_fetch` и `details.error`. Истёкшая сессия узнаётся по «signed-out page», отсутствие связи — по фразам httpx («All connection attempts failed»), а не по коду `NETWORK_ERROR`, которого в этом ответе нет.

Незапустившийся процесс (`RunStop::NotFound`) — отдельный итог `NotInstalled`: окну нужно знать, что вход здесь не поможет.

#### функция `AppState::with_login` — `src-tauri/src/commands.rs`

```rust
fn with_login<T>(&self, limit: Duration, step: impl FnOnce(&NotebookLogin<BoundedRunner>) -> T) -> Login<T>
```

Общая точка трёх команд: читает настройки на каждый вызов, для фейкового провайдера отвечает `not_needed` без запуска процессов, для настоящего — строит runner со своим лимитом (30, 60 или 320 с).

```rust
match settings.provider {
    ProviderChoice::Fake => Login::NotNeeded(NoLogin::NotNeeded),
    ProviderChoice::NotebookLm => {
        let program = settings.notebooklm_program();
        let runner = login_runner(program, limit, Cancel::new());
        Login::Needed(step(&NotebookLogin::new(runner, program, limit)))
    }
}
```

#### компонент `Startup` — `src/Startup.tsx`

```
export function Startup({ provider, reopened, onDone }: { provider: Settings["provider"] | null; reopened: Reopened; onDone: (outcome: LoginOutcome) => void })
```

Шаги — один `useEffect` с асинхронной цепочкой «проверка → перезаход»; отменённый эффект не показывает шаги и не вызывает `onDone`. Каждый вызов IPC проходит через `settle`, так что отказ команды становится обычным состоянием и обрабатывается тем же `switch`.

Экран неудачи помнит причину работы без блокнота (`without`): «Войти в браузере» скрыта только для `not_installed`, а «Продолжить без блокнота» отдаёт эту причину оболочке.

#### компонент `Shell (вход при запуске)` — `src/Shell.tsx`

```tsx
export function Shell()
```

Для фейкового провайдера итог `not_needed` выставляется прямо в рендере (`setLogin` во время рендера — приём производного состояния React): без этого окно появлялось на кадр позже, и это поймал тест темы.

Профиль и шапка выводятся из тегов (`Profile`, `ShownStatus`), а не из сравнения русских строк; клик по шапке при `not_installed` открывает настройки блокнота, иначе возвращает `Startup` с причиной.

```tsx
const [login, setLogin] = useState<LoginOutcome | null>(null);
const [loginAgain, setLoginAgain] = useState<Reopened>(null);
if (login === null && provider === "fake") setLogin("not_needed");
const loginPassed = login !== null && !isWithoutNotebook(login);
const knowledge = useKnowledge(root, settings !== null && notebookKnown && loginPassed, provider, sendAllowed);
```

### Затронутые модули

```mermaid
flowchart LR
  Startup:::touched --> api[api.ts]:::touched
  Shell:::touched --> Startup
  Shell --> KnowledgeStatus:::touched
  api --> commands[commands.rs]:::touched
  commands --> login[notebook_login]:::touched
  login --> bounded[bounded_process]:::touched
  bounded --> cli[notebooklm CLI]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +4 −0 | термин «Вход в блокнот» |
| `README.md` | +3 −0 | установка `chromium-headless-shell` и поведение при запуске |
| `crates/livingdocs-core/src/bounded_process.rs` | +11 −1 | `with_env` для переменных дочернего процесса |
| `crates/livingdocs-core/src/lib.rs` | +1 −0 | модуль `notebook_login` |
| `src-tauri/src/commands.rs` | +117 −0 | три команды входа, `with_login`, ответ `Login<T>`; два теста |
| `src-tauri/src/lib.rs` | +3 −0 | регистрация команд входа |
| `src/App.css` | +72 −2 | стили экрана загрузки и предупреждающие состояния шапки |
| `src/KnowledgeStatus.test.tsx` | +1 −1 | `onLogin` в помощнике рендера |
| `src/KnowledgeStatus.tsx` | +25 −7 | состояния `login_expired`, `login_needed`; один выбор, куда ведёт клик |
| `src/Shell.test.tsx` | +66 −0 | 5 тестов входа при запуске |
| `src/Shell.tsx` | +55 −12 | экран до окна, синхронизация после входа, профиль и шапка по тегам |
| `src/api.ts` | +36 −0 | типы и вызовы `checkLogin`, `restoreLogin`, `logInNotebook` |
| `src/dev/browserBackend.ts` | +4 −0 | ответы команд входа для `vite dev` без Tauri |
| `src/test-backend.ts` | +1 −0 | `check_login` по умолчанию — вход жив |
| `crates/livingdocs-core/src/notebook_login.rs` (новый) | +308 −0 | проверка, перезаход и вход через браузер; разбор ответов CLI; лимиты 30/60/320 с |
| `crates/livingdocs-core/tests/fixtures/notebooklm/32-auth-check-test-ok.json` (новый) | +126 −0 | живой ответ: вход жив |
| `crates/livingdocs-core/tests/fixtures/notebooklm/33-auth-check-test-expired.json` (новый) | +124 −0 | истёкшая сессия: структура ответа 34, текст ошибки — из утренней живой пробы |
| `crates/livingdocs-core/tests/fixtures/notebooklm/34-auth-check-test-offline.json` (новый) | +124 −0 | живой ответ с отрезанной через HTTPS_PROXY сетью |
| `crates/livingdocs-core/tests/fixtures/notebooklm/35-auth-refresh-ok.json` (новый) | +5 −0 | живой ответ: refresh с `verified: true` |
| `crates/livingdocs-core/tests/fixtures/notebooklm/36-auth-refresh-google-signed-out.json` (новый) | +5 −0 | ответ refresh, когда браузерный профиль тоже вышел из Google |
| `crates/livingdocs-core/tests/fixtures/notebooklm/36-auth-refresh-google-signed-out.stderr.txt` (новый) | +6 −0 | строки лога `-vv` этого случая |
| `crates/livingdocs-core/tests/fixtures/notebooklm/37-auth-refresh-no-browser.json` (новый) | +5 −0 | ответ refresh без браузера Playwright |
| `crates/livingdocs-core/tests/fixtures/notebooklm/37-auth-refresh-no-browser.stderr.txt` (новый) | +8 −0 | строки лога `-vv` этого случая |
| `crates/livingdocs-core/tests/notebook_login.rs` (новый) | +303 −0 | 17 тестов: 16 на подменённом запуске процесса и один на настоящем `cmd` |
| `docs/issues/065-notebook-login-check.md` (новый) | +87 −0 | тикет с планом, приёмкой и итогами ревью |
| `docs/specs/notebook-login-check.md` (новый) | +151 −0 | бриф и spec, С1–С10 |
| `src/Startup.test.tsx` (новый) | +172 −0 | 14 тестов шагов экрана |
| `src/Startup.tsx` (новый) | +177 −0 | экран загрузки: шаги, неудача, вход в браузере |

### Решения

#### Перезаход через сохранённый браузерный профиль (Р2-А)
- **Почему:** Штатный путь CLI на тех же cookies, без новых долгоживущих ключей.
- **Отвергли:** Мастер-токен Google: ключ ко всему аккаунту без срока жизни, обходит 2FA, лежит на диске открытым.
- **Риск (закрыт):** Утром профиль истёк вместе с cookies, и перезаход был невозможен; после входа в браузере сработал вживую.

#### Вход в один клик и «Продолжить без блокнота» (Р1-Б)
- **Почему:** Вход без терминала, а окно доступно в любом случае.
- **Отвергли:** Сразу открывать окно с командой для терминала.
- **Риск:** —

#### Модуль входа рядом с провайдером, а не в его трейте
- **Почему:** У каждого шага свой лимит и своя отмена, как у модели правок Claude Code; у запуска CLI провайдера их нет.
- **Отвергли:** Необязательный доступ внутри `NotebookProvider`, как `media()`.
- **Риск:** —

#### Без связи — «Нет связи — вход не проверен» и окно (Р3-Б)
- **Почему:** Честно и ничего не блокирует.
- **Отвергли:** «Нужен вход» без связи: ложная тревога и лишний вход.
- **Риск:** —

#### Причина работы без блокнота — тегом
- **Почему:** Окно должно отличать «нет notebooklm» от сбоя проверки: от этого зависят кнопка входа, профиль и куда ведёт шапка.
- **Отвергли:** Общее `failed` с текстом причины: различать пришлось бы разбором русской фразы.
- **Риск:** —

#### Приёмка из worktree с cwd основного checkout
- **Почему:** Согласие на отправку лежит в репозитории; окно на worktree создало бы в Gemini лишний блокнот.
- **Отвергли:** `tauri dev` прямо из worktree.
- **Риск:** —

### Ошибки и разборы

#### Перезаход без окна падал до Google
- **Симптом:** BrowserType.launch_persistent_context: Executable doesn't exist at …\chromium_headless_shell-1248\chrome-headless-shell.exe
- **Причина:** Вход делался через системный Chrome, браузер Playwright для режима без окна не скачивался.
- **Исправление:** `playwright install chromium-headless-shell` в окружении notebooklm; строка в README; в окне — отдельная причина «нет браузера».
- **Урок:** Без `-vv` CLI на эту неудачу пишет только «Layer-3 re-auth errored: Error».

#### Первый RED не скомпилировался
- **Симптом:** error[E0061]: this method takes 3 arguments but 1 argument was supplied
- **Причина:** Собственный `BoundedRunner::run` с тремя аргументами перекрывает метод трейта `LoginRunner::run`.
- **Исправление:** Вызов `LoginRunner::run(&runner, …)` в тесте.

#### Регрессия в тесте темы
- **Симптом:** Unable to find an accessible element with the role "button" and name "Светлая тема"
- **Причина:** Для фейкового провайдера `Startup` отдавал итог из эффекта, и окно появлялось на кадр позже применения темы.
- **Исправление:** Итог `not_needed` выставляется в рендере `Shell`.
- **Урок:** Полный `npm test` ловит то, чего не видно в тестах изменённых файлов.

#### Ревью: С7 и таймаут проверки
- **Симптом:** профиль «вход истёк» при ненайденном notebooklm; нет «Войти в браузере» после таймаута проверки
- **Причина:** Все неудачи проверки шли одним `failed`, окно не различало их.
- **Исправление:** `LoginCheck::NotInstalled`, причина работы без блокнота — тегом; перезаход требует `verified: true`.

### Проверка

- cargo test --workspace (после правок ревью): 719 / 719
- npm test (1 нестабильный тест Shell, падает и на main): 299 / 300
- cargo clippy -D warnings: чисто
- cargo fmt --check, tsc --noEmit: чисто
- Приёмка в живом окне (CDP): С1, С2, С3а, С3в, С6, С8, С9, С10
- /review (Standards + Spec) (sonnet): без критичных; 2 находки исправлены
- renumber --check (npm run renumber): 065, в порядке

Тест Shell «puts chats and files on the left…» падает только в полном прогоне и на main, отдельно проходит.

### Ход сессии

1. **Запуск.** Окно запущено; живая проба показала, что `auth check` говорит «ok» при истёкшей на сервере сессии.
2. **Бриф.** Решения: перезаход через браузерный профиль, вход в один клик, без связи — окно; мастер-токен отклонён после разбора рисков.
3. **Spec и тикет.** Швы: модуль ядра с подменённым процессом, Vitest с mockWindow, приёмка через CDP; один тикет.
4. **Пробы и фикстуры.** Установлен `chromium-headless-shell`; после входа сняты живые ответы проверки, refresh и ответа без сети.
5. **TDD.** Ядро 16 тестов, команды 2, экран 12, оболочка 4 — каждый слой RED → GREEN.
6. **Приёмка.** Окно из кода ветки на `D:\LivingDocs`: перезаход вживую за 20 с, вход в браузере за 27 с, закрытие без хвостов.
7. **Ревью.** Standards и Spec параллельно; исправлены С7 и таймаут проверки через `NotInstalled`, `verified: true`, теги профиля.

## Дальше

### Открытые вопросы

- **Периодический `auth refresh`.** Пока окно открыто, раз в 15–20 минут — единственное, что не даёт сессии протухать; кандидат в следующую задачу.
- **Нестабильный тест Shell.** «puts chats and files on the left…» падает в полном `npm test` и на main, отдельно проходит.
- **Номер тикета и PR.** `npm run renumber` перед PR; после слияния — пересобрать `livingdocs.exe` для Stop-хука.

### Ссылки

- Spec: `docs/specs/notebook-login-check.md`
- Тикет: `docs/issues/065-notebook-login-check.md`
