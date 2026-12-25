# 103: Суть несоответствия начинается с «» —»

- **Status:** in progress
- **Claimed by:** fix/mismatch-text-closing-quote
- **Type:** AFK
- **Spec:** ../specs/decide-mismatches.md
- **Blocked by:** —
- **Touches:** core/analysis
- **Triage:** ready-for-agent

**Откуда:** живая проверка 25.12.2026 (`100-decide-mismatches-live-check.md`). Заголовок каждого несоответствия в «Сверке» выглядит так: `» — В архитектурном решении ADR-0003 описаны…`. То же попадает в договорённость, которую читают блокнот и модель правок.

**Почему так:** пункт приходит как `«Требование без реализации» — …` или `**«…»** — …`. `MismatchKind::without_label` (`crates/livingdocs-core/src/analysis.rs`) убирает название вида, а среди знаков, которые срезаются после него, нет закрывающей кавычки.

**Критерии готовности:**

- [ ] `«Вид» — Суть` и `**«Вид»** — Суть` дают `Суть` с заглавной буквы
- [ ] Кавычки внутри самой сути не тронуты, в том числе когда суть начинается с «

## План
- **Base:** `develop` @ `f04a983`
- **Seams:** `mismatches_of` — публичная функция ядра, ею пользуются «Сверка» и карточки

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тест: «Вид» в кавычках, с разметкой и без, перед сутью с кавычкой и без неё | `crates/livingdocs-core/tests/mismatches.rs` | `cargo test -p livingdocs-core --test mismatches` → FAIL: суть начинается с `» —` |
| 2 | Закрывающая кавычка снимается, только если название вида открыто кавычкой | `crates/livingdocs-core/src/analysis.rs` | та же команда → PASS |

**Ticket-гейт:** `cargo test -p livingdocs-core --test mismatches --test file_problems --test analysis`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` → 0 failures
