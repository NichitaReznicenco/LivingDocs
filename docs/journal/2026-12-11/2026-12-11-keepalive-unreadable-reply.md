# Нечитаемый ответ продления входа — сбой, а не истёкший вход

**Дата:** 2026-12-11 · **Проект:** LivingDocs-078 · fix/login-question-not-lost · Тикет 076 — выполнен · Общий PR 076–078 — собирает сессия тикета 077

- **Коммиты:** 0 (с ef1423a)
- **Файлы:** 3
- **Строки:** +79 −16
- **Тесты notebook_login:** 23 → 26 (cargo test)

## Итог

- Ответ `auth refresh --verify --json` с кодом 0, который не читается как JSON, начинается со строки-предупреждения или не содержит `verified`, теперь считается сбоем продления: тик ждёт следующего, браузерный перезаход не запускается.
- Истёкшим вход считается только при явном `"verified": false` или при обёртке `AUTH_*`, как и раньше.
- Причина сбоя показывает последнюю строку ответа CLI.

## Гайд

### Запуск

```bash
bash ~/.claude/scripts/test-slot.sh -- cargo test -p livingdocs-core --test notebook_login -j 1
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Продление входа, код 0, ответ не разобран | «истёк» → перезаход через профиль браузера, при неудаче все операции ждут входа | «сбой» → тихо ждёт следующего тика (С1б) |

## Техника

### Что поменялось в коде

**Код**

- [изменено] `NotebookLogin::keep_alive` при коде 0 — всё, кроме `verified: true`, — `Expired` → `true` → `Kept`, `false` → `Expired`, иначе `Failed` с `unreadable`
- [новое] Три теста `notebook_login` — нечитаемый ответ не проверялся → не-JSON, предупреждение перед JSON, JSON без `verified`

### Как это работает

#### функция `keep_alive` — `crates/livingdocs-core/src/notebook_login.rs`

```rust
pub fn keep_alive(&self) -> KeepAlive
```

Индекс `reply["verified"]` в `serde_json` на отсутствующем ключе даёт `Value::Null`, поэтому одна ветка `_` покрывает и не-JSON (`None`), и JSON без ключа, и не-логическое значение.

JSON из смешанного вывода не выделяется: по решению Р4-Б это сбой, причина показывает последнюю строку stdout.

```rust
if output.exit_code == Some(0) {
    return match reply.as_ref().map(|reply| &reply["verified"]) {
        Some(Value::Bool(true)) => KeepAlive::Kept,
        Some(Value::Bool(false)) => KeepAlive::Expired,
        _ => KeepAlive::Failed {
            reason: unreadable(&output),
        },
    };
}
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/notebook_login.rs` | +9 −8 | разбор ответа продления при коде 0 по решению Р4-Б |
| `crates/livingdocs-core/tests/notebook_login.rs` | +50 −0 | три теста нечитаемого ответа и помощник `refreshed` |
| `docs/issues/076-keepalive-unreadable-reply.md` | +20 −8 | раздел «План», критерии отмечены, статус done |

### Решения

#### Не выделять JSON из вывода со строкой-предупреждением
- **Почему:** решение spec Р4-Б: нечитаемый ответ — сбой; угадывание JSON скрыло бы смену формата CLI
- **Отвергли:** искать последнюю JSON-строку в stdout
- **Риск:** —

### Проверка

- notebook_login (baseline): 23 / 23
- notebook_login RED (новые тесты до фикса): 3 failed: left: Expired
- notebook_login, keepalive, recovering: 26 / 26, 7 / 7, 12 / 12
- cargo fmt --check: exit 0
- clippy -p livingdocs-core -D warnings: exit 0

### Ход сессии

1. **Координация.** 077 ведёт другая сессия в `D:\LivingDocs-077`; 076 сделан в ветке 078, общий PR собирает сессия 077.
2. **RED.** Три теста упали с `left: Expired`.
3. **GREEN.** `match` по `verified` в `keep_alive`; тесты ядра по входу зелёные.

## Дальше

### Открытые вопросы

- **Полный cargo test --workspace на общей ветке.** После слияния веток 076–078 и 077 — один полный прогон перед PR.

### Ссылки

- Тикет: `docs/issues/076-keepalive-unreadable-reply.md`
- Spec: `docs/specs/login-always-ready.md`
