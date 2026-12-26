# Подготовка пакетов: 5 секунд вместо 100

**Дата:** 2026-12-26 · **Проект:** LivingDocs-specs · Тикет 110 — done · fix/slow-package-building — ветка

- **Коммиты:** 0 (с 387dd2b)
- **Файлы:** 17
- **Строки:** +204 −27
- **Подготовка пакетов:** 87–111 с → 4–6 с
- **Хук без изменений:** 103 с → 5–7 с
- **Тесты Rust:** 1102 / 1102

## Итог

- Синхронизация без изменений занимает 5–7 секунд вместо ста.
- HEAD и список его файлов читаются одним запуском git, а не по запуску на файл.
- Библиотеки поиска собираются с оптимизацией и в профиле `dev`: вырезание секретов — около 2 секунд вместо 35.
- Девять готовых spec отмечены `done`; правило, когда это делать, — в `docs/agents/issue-tracker.md`.

## Техника

### Что поменялось в коде

**Код**

- [изменено] `git::CommitLabels` — `commit_label` запускал `git cat-file` на каждый файл → хеш файла сверяется со списком HEAD; git — только для несовпавшего
- [изменено] Профиль `dev` — `regex` и зависимости с `opt-level = 3`

### Как это работает

Несовпавший по хешу файл проверяется прежним способом: хеш не видит, что файл в коммите лежит с CRLF, а на диске с LF.

Процессор был занят на треть, потому что программа ждала запуска процессов: один `git` на Windows стоит около 0,1 с.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `Cargo.toml` | +13 −0 | оптимизация поиска в `dev` |
| `crates/livingdocs-core/src/git.rs` | +51 −14 | `CommitLabels` |
| `crates/livingdocs-core/src/sync.rs` | +2 −1 | одно чтение HEAD на подготовку |
| `crates/livingdocs-core/tests/git.rs` | +19 −1 | CRLF в коммите, LF на диске |
| `docs/agents/issue-tracker.md` | +3 −1 | когда spec `done` |
| `docs/development.md` | +1 −1 | зачем оптимизация |
| `docs/specs/agent-layers.md` | +1 −1 |  |
| `docs/specs/decide-mismatches.md` | +1 −1 |  |
| `docs/specs/edit-model.md` | +1 −1 |  |
| `docs/specs/login-always-ready.md` | +1 −1 |  |
| `docs/specs/mismatch-analysis.md` | +1 −1 |  |
| `docs/specs/new-interface.md` | +1 −1 |  |
| `docs/specs/notebook-login-check.md` | +1 −1 |  |
| `docs/specs/summary-and-discussion.md` | +1 −1 |  |
| `docs/specs/test-mode.md` | +1 −1 |  |
| `crates/livingdocs-core/tests/git_processes.rs` (новый) | +58 −0 | число запусков git |
| `docs/issues/110-slow-package-building.md` (новый) | +48 −0 | замеры, план, итог |

### Решения

#### Тест считает запуски git, а не секунды
- **Почему:** Время зависит от машины и нагрузки.
- **Отвергли:** Предел по времени в тесте.
- **Риск:** —

### Проверка

- cargo test --workspace, частями: 1102 / 1102
- clippy, fmt: чисто

## Дальше

### Закрыто

- **Сборка пакетов идёт около 100 секунд** (2026-12-26)

### Ссылки

- Тикет: `docs/issues/110-slow-package-building.md`
