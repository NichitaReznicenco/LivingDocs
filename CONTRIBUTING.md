# Как оформлять изменения

## Коммиты

```
<emoji> [#<tag>] <Title>

<Description>
```

- **emoji** — [gitmoji](https://gitmoji.dev): ✨ фича, 🐛 багфикс, 📝 документация, ♻️ рефакторинг, 🔧 конфигурация, ✅ тесты, 💄 интерфейс и оформление, ⬆️ зависимости, 🔥 удаление.
- **tag** — kebab-case: slug тикета без номера (`docs/issues/014-client-docs-package.md` → `[#client-docs-package]`), без тикета — slug ветки.
- **Title** — по-английски, в повелительном наклонении, до 72 символов.
- **Description** — по-английски: что изменилось и зачем, чтобы ревьюер понял без тикета. Номеров тикетов в коммитах нет.
- Фича и рефакторинг — разными коммитами; рефакторинг по итогам ревью — отдельный ♻️.

Пример:

```
✨ [#client-docs-package] Compose client requests into their own package

The composer now reads docs/client/ and builds the «Документация заказчика»
package, so the notebook can compare client requests with specs and code.
```

## Ветки и PR

- Работа идёт на ветке от `main`: `feat/<slug>`, `fix/<slug>`, `chore/<slug>`.
- Перед PR зелёные те же проверки, что в CI: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npx tsc --noEmit`, `npm test`.
- Заголовок и описание PR — по-английски, по тем же правилам, что коммит.
