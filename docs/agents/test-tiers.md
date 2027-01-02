# Уровни тестов

Читают `/implement`, `/implement-spec` и `dev-flow`. Правила уровней — в `dev-flow` (`test-tiers.md`): утверждение о зелёных тестах называет уровень («ticket-гейт зелёный»), красный integration-гейт после пачки — бисекция, флейк — перепрогон в тишине.

Тяжёлые прогоны (`cargo test`, `cargo build`, `npm run build`) — только через общую очередь машины: `bash ~/.claude/scripts/test-slot.sh -- <команда>` в фоне. `cargo clippy` очередь не принимает (`refusing: only single-line heavy test/build commands`) — его запускать напрямую, в фоне.

## Команды проекта

`<file>` — файл тестов ядра из `crates/livingdocs-core/tests/` (по одному на модуль: `composer`, `sync`, `reconcile`, `chat`, `media` …), `<test>` — имя теста, `<files>` — изменённые файлы окна.

- **inner:** `cargo test -p livingdocs-core --test <file> <test>`; `cargo check --workspace --tests`; `npx vitest run src/<Component>.test.tsx`
- **ticket:** `cargo test -p livingdocs-core --test <file>` для каждого модуля из Touches; `cargo test -p livingdocs --lib`, если Touches задевает `src-tauri`; `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `npx vitest related <files> --run`; `npx tsc --noEmit`
- **integration:** `cargo test --workspace` (≈5 минут; `sync::drive_root_is_named_as_typed` один идёт ≈85 с); `npm test`
- **scripts:** изменения в `scripts/` — `npm run test:scripts` (встроенный раннер Node, без `npm install`) на любом уровне; `node scripts/renumber.mjs --check` — перед PR
- **ticket → integration:** изменились команды Tauri (`src-tauri/src/commands.rs`) или типы IPC (`src/api.ts`) — полный `cargo test --workspace` и `npm test` уже на тикете

Те же проверки гоняет CI (`.github/workflows/ci.yml`), но только на PR в `main`: fmt, clippy `-D warnings`, `cargo test --workspace`, `tsc --noEmit`, `npm test`; нумерацию — `.github/workflows/docs.yml`. End-to-end — `npm run test:live` (`scripts/live/`, см. [docs/development.md](../development.md)): ему нужна собранная программа под Windows, CI его не гоняет.
