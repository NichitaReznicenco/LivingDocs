# Все пакеты документации (тикет 004)

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · issues/004-doc-packages.md — done · main @ 5a8ef53 — запушен в origin · feat/004-doc-packages · worktree D:\LivingDocs-004 — удалены после слияния

- **Коммиты:** 2 (с f27ae44 · без 2 чужих)
- **Файлы:** 16
- **Строки:** +1699 −198
- **Тесты Rust:** 28 → 85 (cargo test --workspace, вместе с 005)
- **Тесты UI:** 12 / 12 (vitest, UI не менялся)
- **Пакетов в каталоге:** 1 → 5 (плюс помесячные журналы и части)
- **Находки ревью:** 16 (Standards 10, Spec 6; 3 бага исправлены через TDD)

## Итог

- Компоновщик собирает пять пакетов: «Обзор проекта», «Глоссарий домена», «Архитектурные решения» (новые сверху), «История разработки ГГГГ-ММ» помесячно, «Спеки и тикеты».
- Второй корень — хранилище артефактов `~/.claude-workspace/<закодированный путь проекта>`; его нет — пакеты из него пропущены с причиной.
- Строки, похожие на токены и ключи, и блоки приватных ключей заменяются маркером `[строка вырезана: похожа на секрет]` до упаковки.
- Читаются только обычные видимые `*.md` по allowlist; символические ссылки и junction на любом уровне пути не читаются.
- Пакет больше 1 000 000 байт делится на «<пакет> (часть i из n)» по границам документов, затем строк; у каждой части свой хеш тела.
- Сессия 005 шла параллельно; 004 перенесён в worktree, после слияния 005 переложен поверх `7baf4f5`.

## Гайд

### Запуск

```bash
npm run tauri dev
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace
npx vitest run
```

### Проверить по шагам

1. Ввести путь проекта и нажать «Синхронизировать»: в итоге пять строк в порядке каталога.
2. Для D:\LivingDocs: «Обзор проекта — пропущен: нет README.md», остальные четыре — добавлены.
3. Повторная синхронизация без правок: четыре пакета «без изменений».
4. Пустая папка: все пакеты пропущены с причинами, окно не падает.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Каталог пакетов | один пакет «Глоссарий домена» | пять пакетов из репозитория и хранилища артефактов |
| Секреты | текст документа как есть | строки-секреты и PEM-блоки заменены маркером |
| Большой пакет | один источник любого размера | части «(часть i из n)», каждая — свой источник |

### Ограничения

- Строка длиннее лимита не режется: часть с ней превышает `max_package_bytes`.
- Шаблоны секретов эвристические: плейсхолдеры `user:pass@` и код вида `let registry_key = project_registry_key(...)` тоже вырезаются.
- Незакрытый `BEGIN … PRIVATE KEY` скрывает остаток документа.
- Топология «корень — не репозиторий» (`<корень>/docs/`) не поддерживается.

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] `composer::compose` и `BuildContext` — `root`, один пакет → `repo`, `artifacts: Option<&Path>`, `max_package_bytes`; каталог из пяти пакетов
- [изменено] `sync::sync_project` — `(root, provider, store, built_at)` → `(root, artifacts, provider, store, built_at)`
- [новое] Модуль `secrets` со швом `redact`
- [новое] Модуль `artifact_store` с `locate(home, repo)`
- [изменено] `CONTEXT.md` — термины «Хранилище артефактов», «Часть пакета»

**Код**

- [новое] Разбиение пакета на части и `content_hash` для каждой части
- [новое] Проверка ссылок `stays_inside` на каждом компоненте пути
- [изменено] Tauri `AppState::sync` — вычисляет хранилище от `home_dir()`
- [рефакторинг] `Draft` → `PackagePlan`, общий обход папки `entry_names`, приватный `REDACTED_LINE`

### Как это работает

`compose` проходит каталог по порядку. Пакеты из одного файла (`README.md`, `CONTEXT.md`) идут в раскладке `Verbatim` — тело как есть. Пакеты из нескольких документов идут в раскладке `Marked`: перед каждым документом строка `=== файл: <путь> ===`. Оба пути сходятся в `assemble`, который рендерит шапку и при превышении лимита делит тело на части.

Документы читаются только через `read_document`: проверка ссылок, UTF-8 без BOM, затем `redact`. Поэтому ни один пакет не обходит вырезание секретов. Списки файлов строит `entry_names` — без рекурсии, без перехода по ссылкам; фильтр `*.md` и отказ от скрытых имён отсекают `.env*`, ключи и код.

У документов хранилища нет истории в git, поэтому для них `commit_label` вызывается с пустым списком: в шапке HEAD репозитория без пометки о правках. Это якорь времени для цитат.

`artifact_store::locate` кодирует канонический путь проекта так же, как сессии Claude Code: каждый символ вне `[A-Za-z0-9-]` становится `-`, префикс `\\?\` снимается.

#### функция `stays_inside` — `crates/livingdocs-core/src/composer.rs`

```rust
fn stays_inside(root: &Path, relative: &str) -> bool
```

Проверяет `symlink_metadata` у каждого префикса относительного пути: ссылкой может оказаться не файл, а папка каталога (`docs/adr`, `journal`). На Windows `is_symlink()` истинно и для junction — оба reparse point помечены битом name surrogate.

Первая версия проверяла только тип записи внутри папки; ревью показало утечку через ссылку на `README.md` и на `docs/adr`, тест подтвердил её до исправления.

```rust
fn stays_inside(root: &Path, relative: &str) -> bool {
    let mut path = root.to_path_buf();
    Path::new(relative).components().all(|component| {
        path.push(component);
        !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}
```

#### функция `journal_day` — `crates/livingdocs-core/src/composer.rs`

```rust
fn journal_day(name: &str) -> Option<NaiveDate>
```

`NaiveDate::parse_from_str` с `%Y-%m-%d` принимает неполные числа (`2026-1-5`). Имя папки считается днём журнала, только если обратное форматирование даты совпадает с ним.

Раньше месяц брался срезом `day[..7]`, и папка `1-1-1` роняла `compose` паникой; теперь месяц — `format("%Y-%m")`.

```rust
fn journal_day(name: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(name, JOURNAL_DAY_FORMAT)
        .ok()
        .filter(|day| day.format(JOURNAL_DAY_FORMAT).to_string() == name)
}
```

#### функция `split_into_parts` — `crates/livingdocs-core/src/composer.rs`

```
fn split_into_parts(documents: &[Document], layout: Layout, limit: usize) -> Vec<Part>
```

Жадно упаковывает секции в части до `limit` байт тела. Документ, который сам больше лимита, `sections` режет по строкам и повторяет маркер файла в каждой части; две части одного большого документа в одну часть не попадают по построению.

Строка длиннее лимита остаётся целой — часть с ней превышает лимит; это зафиксированный пробел.

#### функция `redact` — `crates/livingdocs-core/src/secrets.rs`

```
pub fn redact(text: &str) -> String
```

Работает построчно и сохраняет окончания строк (`\n` и `\r\n`). Строка с совпадением заменяется целиком, чтобы частичное совпадение не оставило хвост токена. PEM-блок от `BEGIN` до `END … PRIVATE KEY` схлопывается в один маркер; без `END` скрывается остаток документа.

Шаблоны собраны в один `Regex` через `LazyLock`: GitHub, AWS, Slack, `sk-`, Google, JWT, Bearer, URL с паролем и присваивание `*key*/*secret*/*token*/*password*` значению из 16+ символов.

#### функция `locate` — `crates/livingdocs-core/src/artifact_store.rs`

```
pub fn locate(home: &Path, repo: &Path) -> PathBuf
```

Канонизирует путь, если папка существует (настоящий регистр, без `\\?\` и `\\?\UNC\`), иначе берёт путь как введён; убирает завершающий разделитель, кроме корня диска. Тест на разный регистр подтверждён временным удалением `canonicalize`.

#### тест `secret_lines` — `crates/livingdocs-core/tests/secrets.rs`

```
fn secret_lines() -> Vec<String>
```

Значения, похожие на токены, собираются в рантайме (`"A1b2".repeat(9)`), поэтому в репозитории нет литералов, которые сканеры секретов приняли бы за настоящие.

### Путь документа до пакета

```mermaid
flowchart LR
  repo[Репозиторий] --> list[entry_names / markdown_files]
  art[Хранилище артефактов] --> list
  locate[artifact_store::locate]:::touched --> art
  list --> read[read_document]:::touched
  read --> links[stays_inside]:::touched
  read --> redact[secrets::redact]:::touched
  read --> assemble[assemble]:::touched
  assemble --> split[split_into_parts]:::touched
  split --> outcome[PackageOutcome]
  outcome --> sync[sync_project]:::touched
  sync --> reconcile[Reconciler · 005]
  classDef touched stroke-width:2px
```

### Ветки

```mermaid
gitGraph
  commit id: "f27ae44"
  branch feat/005-hash-manifest
  commit id: "15dd33a"
  commit id: "7baf4f5"
  checkout main
  merge feat/005-hash-manifest
  branch feat/004-doc-packages
  commit id: "e6c1937"
  commit id: "5a8ef53"
  checkout main
  merge feat/004-doc-packages
```
005 — параллельная сессия; 004 переложен на 7baf4f5 через stash и влит fast-forward.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CONTEXT.md` | +14 −2 | термины «Хранилище артефактов», «Часть пакета» |
| `Cargo.lock` | +3 −0 | `regex` у livingdocs-core |
| `Cargo.toml` | +3 −0 | зависимость `regex` |
| `crates/livingdocs-core/Cargo.toml` | +3 −0 | `regex.workspace = true` |
| `crates/livingdocs-core/src/artifact_store.rs` (новый) | +51 −0 | путь хранилища артефактов от home и пути проекта |
| `crates/livingdocs-core/src/composer.rs` | +390 −36 | каталог из пяти пакетов, раскладки Verbatim/Marked, разбиение на части, проверка ссылок, строгая дата журнала |
| `crates/livingdocs-core/src/lib.rs` | +4 −0 | модули `artifact_store`, `secrets` |
| `crates/livingdocs-core/src/secrets.rs` (новый) | +59 −0 | построчное вырезание секретов и PEM-блоков |
| `crates/livingdocs-core/src/sync.rs` | +90 −55 | параметр `artifacts: Option<&Path>` в `sync_project` |
| `crates/livingdocs-core/tests/artifact_store.rs` (новый) | +46 −0 | тесты кодирования пути и регистра |
| `crates/livingdocs-core/tests/composer.rs` | +652 −48 | тесты каталога, allowlist, ссылок, дат журнала, секретов, разбиения, хешей |
| `crates/livingdocs-core/tests/secrets.rs` (новый) | +81 −0 | тесты шаблонов, PEM, CRLF и обычного текста |
| `crates/livingdocs-core/tests/sync.rs` | +230 −48 | тесты 005 под каталог из пяти пакетов и сквозной тест с хранилищем |
| `src-tauri/src/commands.rs` | +73 −9 | хранилище артефактов от `home_dir()` в `AppState::sync` |
| `crates/livingdocs-core/src/store.rs` | +0 −0 | переименован в artifact_store.rs |
| `crates/livingdocs-core/tests/store.rs` | +0 −0 | переименован в artifact_store.rs |

### Решения

#### Allowlist по форме, а не denylist секретных файлов
- **Почему:** читаются только обычные видимые `*.md` из перечисленных папок: `.env*`, ключи и код не открываются вообще
- **Отвергли:** список запрещённых имён (`.env`, `*.pem`) поверх рекурсивного обхода
- **Риск:** новый тип документа требует правки каталога

#### Строка с секретом заменяется маркером целиком
- **Почему:** частичная замена оставляет хвосты токенов; маркер показывает, что текст был вырезан
- **Отвергли:** удаление строки без следа или замена только совпавшего фрагмента
- **Риск:** ложные срабатывания теряют строку документации

#### Коммит в шапке пакетов хранилища — HEAD без пометки о правках
- **Почему:** файлы хранилища вне git, `cat-file HEAD:./…` для них всегда «правки»
- **Отвергли:** `вне git` или пометка «+ незакоммиченные правки»
- **Риск:** sha не говорит о версии самого документа

#### Части пакета — отдельные пакеты со своими именами и хешами
- **Почему:** часть = один источник в блокноте; манифест 005 сравнивает части независимо
- **Отвергли:** один пакет с несколькими источниками
- **Риск:** смещение границы меняет хеш соседней части

#### 004 в отдельном worktree
- **Почему:** две сессии в одном checkout делят HEAD: `git switch` переносил чужие правки на чужую ветку
- **Отвергли:** ждать завершения 005
- **Риск (закрыт):** ручное разрешение конфликтов при переносе; два `target/` на 6 ГБ RAM

### Проверка

- cargo test --workspace (5a8ef53): 85 / 85
- vitest: 12 / 12
- tsc --noEmit: 0 ошибок
- cargo clippy --workspace --all-targets -D warnings: 0 предупреждений
- cargo fmt --check: файлы 004 чистые; 5 файлов 005 в main — нет
- /review 7baf4f5 (Standards + Spec, opus): 16 находок; Important исправлены
- Ручная проверка окна: пять пакетов, повтор — без изменений

Первый полный прогон был остановлен Claude Code из-за нехватки памяти во время параллельной сборки 005; повторён после её завершения.

### Коммиты

- `15dd33a` Add hash manifest and notebook freshness — влито из main
- `7baf4f5` Extract reconciler into its own module — влито из main
- `e6c1937` Compose all documentation packages from repo and artifact store
- `5a8ef53` Tidy composer after review of documentation packages

### Ход сессии

1. **План.** Решения Р1–Р9 и «План» из 21 шага записаны в тикет и подтверждены; baseline 28/28 и 6/6.
2. **Изоляция.** В checkout обнаружена незакоммиченная работа сессии 005; свои следы откачены, 004 вынесен в worktree `D:\LivingDocs-004`.
3. **TDD.** Каталог, ADR, журналы, спеки, allowlist, секреты, разбиение, путь хранилища — по циклу RED → GREEN; тесты, прошедшие сразу, подтверждены временной поломкой кода.
4. **Перенос.** После слияния 005 работа сохранена в stash, ветка перемотана на `7baf4f5`, конфликты в пяти файлах разрешены; параметр назван `artifacts`, так как `store` у 005 — хранилище манифестов.
5. **Ревью.** `/review` на opus: ссылки на уровне папок, узкий шаблон `*key*` и паника на `1-1-1` исправлены через падающие тесты.
6. **Завершение.** Коммиты фичи и рефакторинга, fast-forward в `main`, push в `origin`.

## Дальше

### Открытые вопросы

- **Отозвать старый PAT.** fine-grained PAT, вставленный в чат в предыдущей сессии, не подтверждён как отозванный.
- **Форматирование файлов 005.** `cargo fmt --check` на `main` не чистый: `fake_provider.rs`, `reconcile.rs` и три теста; отдельный коммит.
- **Ложные срабатывания `*key*`.** код вида `let registry_key = project_registry_key(...)` в журнале вырезается; кандидат — исключать значение, за которым идёт `(`.
- **Строка длиннее лимита.** часть с такой строкой превышает `max_package_bytes`; при необходимости резать по символам.
- **Следующий тикет.** 006 — настоящий провайдер `notebooklm-py`, в своём worktree.

### Ссылки

- Тикет: `~/.claude-workspace/D--LivingDocs/issues/004-doc-packages.md`
- ADR: `docs/adr/0001-rust-core-notebooklm-cli.md`
- Глоссарий: `CONTEXT.md`
