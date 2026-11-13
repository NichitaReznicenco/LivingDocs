# Первая синхронизация сквозь все слои (тикет 003)

**Дата:** 2026-11-08 · **Проект:** LivingDocs · issues/003-first-sync-tracer.md — done · 2660a50 docs-коммит в main — base · feat/003-first-sync-tracer — не слита

- **Коммиты:** 1 (с 2660a50)
- **Файлы:** 55
- **Строки:** +8433 −0
- **Тесты Rust:** 0 → 28 (cargo test --workspace)
- **Тесты UI:** 0 → 6 (vitest + mockIPC)
- **Уязвимости git:** 2 найдено, 2 закрыто (fsmonitor, clean-фильтр)

## Итог

- Есть десктоп-окно LivingDocs на Tauri 2 + React: поле «Папка проекта», кнопка «Синхронизировать», список пакетов со статусами.
- Компоновщик собирает пакет «Глоссарий домена» из `CONTEXT.md` с шапкой: проект, содержимое, коммит, дата сборки.
- Появился шов `NotebookProvider` и фейковый провайдер в памяти; блокнот создаётся лениво, один на проект.
- Итог синхронизации по пакету: синхронизирован, пропущен (нет `CONTEXT.md`) или ошибка (не UTF-8); опечатка в пути — понятная ошибка, а не падение.
- Коммит в шапке честен для грязного дерева: `<sha> + незакоммиченные правки`, `нет коммитов`, `вне git`.
- Чтение git в папке пользователя не исполняет код из её `.git/config`.

### Было → стало

Макеты — в HTML-версии журнала.

## Гайд

### Запуск

```bash
npm run tauri dev
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace
npx vitest run
```

### Проверить по шагам

1. Открыть окно: поле «Папка проекта» уже содержит корень git-репозитория, из которого запущено приложение.
2. Нажать «Синхронизировать»: пока идёт синхронизация, кнопка неактивна и подписана «Синхронизация…».
3. Под формой появляется «Проект <имя>» и строка «Глоссарий домена — синхронизирован».
4. Указать папку без `CONTEXT.md`: строка «пропущен: нет CONTEXT.md».
5. Указать несуществующую папку: красное сообщение «Папка проекта не найдена: …».

### Ограничения

- Провайдер фейковый: источники живут в памяти до перезапуска.
- Повторная синхронизация добавляет второй источник — дубли закрывает тикет 005 (манифест).
- В собранном приложении путь по умолчанию чаще всего пуст: подстановка берёт git toplevel от cwd.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Cargo workspace: `crates/livingdocs-core` без Tauri и тонкий `src-tauri` — ядро тестируется обычным `cargo test` и пригодно для запуска без окна (009)
- [новое] Шов `NotebookProvider` (синхронный, `Send + Sync`) и `FakeProvider` — `create_notebook`, `add_source`, `list_sources` с явным `NotebookId`
- [новое] Компоновщик `compose(&BuildContext) -> Vec<PackageOutcome>` — коммит внедряется замыканием `commit_label`; шапка проверяется литералом без git
- [новое] Синхронизация `sync_project` и `SyncSummary` с `PackageStatus` (serde tag `status`) — ошибка провайдера останавливает всё, сбой пакета — только его строку
- [изменено] Глоссарий `CONTEXT.md` — без «Проекта» → добавлены «Проект» и «Итог синхронизации»

**Код**

- [новое] `git.rs`: `commit_label`, `toplevel` через `rev-parse` и `cat-file` — индекс не обновляется, хуки и фильтры репозитория не запускаются
- [новое] Tauri-команды `default_project_root`, `sync` через `spawn_blocking` — `CommandError { kind, message }`, текст ошибки формирует Rust
- [новое] `SyncPanel` + `api.ts` — 6 тестов через `mockIPC` на границе IPC
- [изменено] Конфиг Tauri — `csp: null`, плагин opener → строгий `csp`, послабления Vite в `devCsp`, только `core:default`

### Как это работает

Поток: `SyncPanel` вызывает `invoke("sync", { root })` → команда `sync` в `src-tauri` переносит работу в `spawn_blocking` → `AppState::sync` берёт реестр «корень → блокнот» под мьютексом и вызывает `sync_project` из ядра → компоновщик читает `CONTEXT.md` и рендерит пакет → для готового пакета реестр лениво создаёт блокнот, провайдер получает источник → `SyncSummary` сериализуется обратно в UI.

Канонический путь (`\\?\C:\…` на Windows) используется только как ключ реестра и источник имени папки с правильным регистром; компоновщику и git уходит путь в том виде, как его ввёл пользователь, потому что Git for Windows с `\\?\` работает ненадёжно.

Коммит в шапке зависит от файлов конкретного пакета, поэтому компоновщик получает функцию `commit_label(&[файлы])`, а не готовую строку: в тестах это литерал, в бою — `git::commit_label`.

#### функция `sync_project` — `crates/livingdocs-core/src/sync.rs`

```rust
pub fn sync_project(root: &Path, provider: &dyn NotebookProvider, registry: &mut NotebookRegistry, built_at: DateTime<FixedOffset>) -> Result<SyncSummary, SyncError>
```

Проверяет корень (`RootNotFound`, если папки нет), собирает пакеты и превращает каждый `PackageOutcome` в строку итога. Блокнот создаётся только для первого готового пакета: если `CONTEXT.md` нет, провайдер не трогается вовсе.

Дата сборки приходит аргументом — тесты не зависят от часов; в приложении это `chrono::Local::now().fixed_offset()`.

```rust
let registry_key = project_registry_key(root)?;
let project = project_name(&registry_key, root);
let commit_label = |files: &[String]| git::commit_label(root, files);
let outcomes = compose(&BuildContext {
    root,
    project: &project,
    built_at,
    commit_label: &commit_label,
});
```

#### тип `NotebookProvider` — `crates/livingdocs-core/src/provider.rs`

```rust
pub trait NotebookProvider: Send + Sync
```

Синхронный намеренно: реальный провайдер (006) вызывает CLI `notebooklm` как процесс и ждёт его 7–23 с, асинхронность внутри ничего не даёт, а трейт остаётся `dyn`-совместимым без `async-trait`.

Id блокнота передаётся явно с первого дня, чтобы в 006 не менять сигнатуры всех вызовов.

```rust
fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError>;

fn add_source(
    &self,
    notebook: &NotebookId,
    title: &str,
    content: &str,
) -> Result<SourceId, ProviderError>;

fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError>;
```

#### функция `matches_head` — `crates/livingdocs-core/src/git.rs`

```rust
fn matches_head(root: &Path, file: &str) -> bool
```

Заменяет `git status`: читает объект из HEAD через `cat-file blob` и сравнивает с рабочим файлом в Rust. `git status` обновляет индекс и при этом исполняет `core.fsmonitor` и clean-фильтры из `.git/config` выбранной папки — оба вектора подтверждены падающими тестами.

CRLF перед LF выбрасывается с обеих сторон, иначе checkout с `core.autocrlf=true` на Windows считался бы правкой. Любая невозможность подтвердить совпадение (файла нет в HEAD, не читается) даёт пометку «незакоммиченные правки».

```rust
let head_object = format!("HEAD:./{file}");
let Some(committed) = git_output(root, &["cat-file", "blob", &head_object]) else {
    return false;
};
let Ok(working) = fs::read(root.join(file)) else {
    return false;
};
without_carriage_returns(&committed) == without_carriage_returns(&working)
```

#### функция `render` — `crates/livingdocs-core/src/package.rs`

```rust
pub fn render(header: &Header, body: &str) -> String
```

Front matter с русскими ключами — тот же формат, который NotebookLM принял и цитировал в прототипе 002. Тело `CONTEXT.md` идёт как есть, только без BOM: преобразование могло бы исказить формулировки, которые потом цитируются.

```rust
format!(
    "---\nпроект: {}\nсодержимое: {}\nкоммит: {}\nдата сборки: {}\n---\n\n{}",
    header.project,
    header.contents,
    header.commit,
    header.built_at.format(BUILT_AT_FORMAT),
    body
)
```

### Модули и поток синхронизации

```mermaid
flowchart LR
  UI[SyncPanel]:::touched -->|invoke sync| CMD[src-tauri commands]:::touched
  CMD -->|spawn_blocking| SYNC[sync_project]:::touched
  SYNC --> COMP[compose]:::touched
  COMP --> PKG[package::render]:::touched
  SYNC --> GIT[git::commit_label]:::touched
  GIT -->|rev-parse, cat-file| GITCLI[(git CLI)]
  SYNC --> PROV{{NotebookProvider}}:::touched
  PROV --> FAKE[FakeProvider]:::touched
  classDef touched stroke-width:2px
```

### Ветки

```mermaid
gitGraph
  commit id: "2660a50 docs"
  branch feat/003-first-sync-tracer
  commit id: "f27ae44 feature"
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `.vscode/extensions.json` (новый) | +3 −0 | из шаблона |
| `Cargo.lock` (новый) | +4324 −0 | lockfile Cargo |
| `Cargo.toml` (новый) | +21 −0 | workspace: core + src-tauri, общие зависимости, release-профиль из шаблона |
| `crates/livingdocs-core/Cargo.toml` (новый) | +13 −0 | крейт ядра: chrono, serde, thiserror; tempfile для тестов |
| `crates/livingdocs-core/src/composer.rs` (новый) | +82 −0 | компоновщик: пакет «Глоссарий домена», пропуск и ошибка документа |
| `crates/livingdocs-core/src/fake_provider.rs` (новый) | +118 −0 | провайдер в памяти, `notebooks()` и `source_content()` для проверок |
| `crates/livingdocs-core/src/git.rs` (новый) | +86 −0 | метка коммита и toplevel через безопасный plumbing |
| `crates/livingdocs-core/src/lib.rs` (новый) | +6 −0 | модули ядра |
| `crates/livingdocs-core/src/package.rs` (новый) | +32 −0 | `Package`, `Header`, рендер шапки |
| `crates/livingdocs-core/src/provider.rs` (новый) | +47 −0 | шов `NotebookProvider`, id и ошибка провайдера |
| `crates/livingdocs-core/src/sync.rs` (новый) | +121 −0 | синхронизация, реестр блокнотов, итог и ошибки |
| `crates/livingdocs-core/tests/common/mod.rs` (новый) | +5 −0 | общая фиксированная дата сборки |
| `crates/livingdocs-core/tests/composer.rs` (новый) | +105 −0 | шапка литералом, BOM, пропуск, не UTF-8 |
| `crates/livingdocs-core/tests/fake_provider.rs` (новый) | +66 −0 | память источников, уникальные id, неизвестный блокнот |
| `crates/livingdocs-core/tests/git.rs` (новый) | +184 −0 | 12 случаев: чистый, грязный, CRLF, вне HEAD, вложенный корень, fsmonitor, clean-фильтр |
| `crates/livingdocs-core/tests/sync.rs` (новый) | +180 −0 | синхронизирован, пропущен, нет корня, блокнот на проект, дубли, корень диска, сбой провайдера |
| `index.html` (новый) | +13 −0 | заголовок LivingDocs, `lang=ru` |
| `package-lock.json` (новый) | +2337 −0 | lockfile npm |
| `package.json` (новый) | +31 −0 | без plugin-opener; vitest, jsdom, Testing Library с точными версиями старше двух недель |
| `src-tauri/.gitignore` (новый) | +7 −0 | из шаблона |
| `src-tauri/Cargo.toml` (новый) | +22 −0 | приложение поверх ядра, без плагина opener |
| `src-tauri/build.rs` (новый) | +3 −0 | tauri-build из шаблона |
| `src-tauri/capabilities/default.json` (новый) | +7 −0 | только `core:default` |
| `src-tauri/icons/128x128.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/128x128@2x.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/32x32.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square107x107Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square142x142Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square150x150Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square284x284Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square30x30Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square310x310Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square44x44Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square71x71Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/Square89x89Logo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/StoreLogo.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/icon.icns` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/icon.ico` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/icons/icon.png` (новый) | +0 −0 | иконка из шаблона create-tauri-app |
| `src-tauri/src/commands.rs` (новый) | +113 −0 | команды `sync`, `default_project_root`, `CommandError` с тестами сериализации |
| `src-tauri/src/lib.rs` (новый) | +17 −0 | регистрация состояния и команд |
| `src-tauri/src/main.rs` (новый) | +6 −0 | точка входа из шаблона |
| `src-tauri/tauri.conf.json` (новый) | +36 −0 | имя LivingDocs, строгий `csp` и `devCsp` |
| `src/App.css` (новый) | +122 −0 | стили панели, светлая и тёмная тема |
| `src/App.tsx` (новый) | +6 −0 | корень приложения |
| `src/SyncPanel.test.tsx` (новый) | +102 −0 | 6 сценариев UI через `mockIPC` |
| `src/SyncPanel.tsx` (новый) | +87 −0 | форма, статусы пакетов, ошибка, блокировка кнопки |
| `src/api.ts` (новый) | +34 −0 | типы итога и обёртки `invoke` |
| `src/main.tsx` (новый) | +9 −0 | из шаблона |
| `src/test-setup.ts` (новый) | +9 −0 | jest-dom, cleanup, clearMocks |
| `src/vite-env.d.ts` (новый) | +1 −0 | из шаблона |
| `tsconfig.json` (новый) | +25 −0 | из шаблона |
| `tsconfig.node.json` (новый) | +10 −0 | добавлен `vitest.config.ts` |
| `vite.config.ts` (новый) | +32 −0 | из шаблона |
| `vitest.config.ts` (новый) | +11 −0 | jsdom и setup-файл |

### Решения

#### Ядро отдельным крейтом
- **Почему:** тесты не компилируют WebView, цикл TDD — секунды; 009 переиспользует ядро без окна
- **Отвергли:** всё в `src-tauri` по шаблону
- **Риск:** —

#### Синхронный `NotebookProvider` с `NotebookId` в методах
- **Почему:** внутри блокирующий процесс CLI; id блокнота понадобится в 006
- **Отвергли:** `#[async_trait]` и провайдер, «знающий» свой блокнот
- **Риск:** —

#### Отсутствующий `CONTEXT.md` — пропуск пакета, а не ошибка
- **Почему:** сразу поведение тикета 004, где часть из 5–7 пакетов может отсутствовать
- **Отвергли:** ошибка всей синхронизации `ContextMissing`
- **Риск:** —

#### Текст ошибки формирует Rust
- **Почему:** одна формулировка для окна и будущего CLI (009)
- **Отвергли:** только `kind` в IPC и тексты в UI
- **Риск:** —

#### Грязность через `cat-file` и сравнение в Rust
- **Почему:** `git status` исполняет fsmonitor и clean-фильтры из конфига чужого репозитория
- **Отвергли:** `git status` с `-c core.fsmonitor=false` — фильтры всё равно запускаются
- **Риск (закрыт):** partial clone без объекта — подкачка запрещена, файл помечается как изменённый

#### `PackageOutcome` и `PackageStatus` не объединены
- **Почему:** разные слои: в 005 у статуса появятся «без изменений», «заменён», «удалён»
- **Отвергли:** общий enum по совету ревью Standards
- **Риск:** —

### Проверка

- cargo test --workspace (f27ae44): 28 / 28
- npx vitest run (f27ae44): 6 / 6
- cargo clippy --workspace --all-targets -D warnings (f27ae44): 0 предупреждений
- tsc --noEmit (f27ae44): exit 0
- /review Standards + Spec (opus) (до коммита): исправлено или обосновано
- ручная проверка окна (tauri dev): подтверждено пользователем

Боевой `csp` проверен только конфигурацией: `tauri build` не запускался.

### Коммиты

- `f27ae44` ✨ [#first-sync-tracer] Add first sync through all layers

### Ход сессии

1. **Подготовка.** Прочитаны тикет 003, ADR-0001, выводы прототипа 002; согласованы поле пути, workspace, docs-коммит и UI-тесты.
2. **Допрос.** `/grill-with-docs`: 3 раунда, 16 решений; черновик из другой сессии сверен — расходился по 5 пунктам.
3. **Каркас.** `create-tauri-app@4.7.5` в scratchpad, перенос в workspace, без плагина opener.
4. **TDD ядра.** Компоновщик, фейковый провайдер, git, синхронизация: каждый шаг — RED на утверждении, затем GREEN.
5. **TDD UI и Tauri.** `SyncPanel` через `mockIPC`, тонкие команды поверх ядра, clippy чистый.
6. **Ревью.** `/review` нашёл нарушение глоссария (`PackageReport`) и fsmonitor; исправлено с регрессионными тестами.
7. **Безопасность.** Автоматическое ревью указало на clean-фильтры; `git status` заменён на `cat-file` и сравнение в Rust.
8. **Завершение.** Docs-коммит `2660a50` в main, фича `f27ae44` на ветке, тикет закрыт.

## Дальше

### Открытые вопросы

- **Слить ветку.** `feat/003-first-sync-tracer` не слита в main; remote не настроен.
- **Doc-комментарий `BuildContext.commit_label`.** упоминает «package source files» — после переименования должно быть «document files».
- **Путь по умолчанию в сборке.** git toplevel от cwd пуст при запуске из проводника; кандидат — запоминать последний путь.
- **Проверка боевого CSP.** нужен прогон `tauri build` через очередь и осмотр окна.
- **Следующий тикет.** 005 (манифест хешей) — закрывает дубли и разблокирует 006 и 009; 004 расширяет компоновщик.

### Ссылки

- Тикет: `~/.claude-workspace/D--LivingDocs/issues/003-first-sync-tracer.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
- Выводы прототипа: `~/.claude-workspace/D--LivingDocs/research/002-notebook-link.md`
