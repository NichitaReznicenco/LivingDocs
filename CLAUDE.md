# LivingDocs

Десктоп-приложение, которое синхронизирует знания о проекте с блокнотом Gemini Notebook и сверяет документацию заказчика, техническую документацию и код. Что и как устроено — [README](README.md), термины — [CONTEXT.md](CONTEXT.md), решения — [docs/adr](docs/adr), архитектура — [docs/architecture.md](docs/architecture.md).

## Как здесь работаем

- **Заказчик** формулирует фичи в `docs/client/`: заявки `F-nnn` с требованиями `REQ-nnn` и критериями приёмки `ACC-nn`. Разработчик их не правит.
- **Разработчик** проводит заявку по флоу: бриф → допрос (`/grill-with-docs`), если нужен → ADR, если есть решение такого уровня → spec и тикеты, если работа больше одной сессии → реализация → журнал (📝-коммитом в PR реализации, без отдельного PR). Все артефакты флоу лежат в `docs/` этого репо и коммитятся: LivingDocs работает на самом себе.
- Коммиты — по [CONTRIBUTING.md](CONTRIBUTING.md).

## Agent skills

### Issue tracker

Локальные Markdown-файлы внутри репо: spec — `docs/specs/`, тикеты — `docs/issues/`. См. `docs/agents/issue-tracker.md`.

### Triage labels

Пять стандартных меток (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`) в строке `Triage:`. См. `docs/agents/triage-labels.md`.

### Domain docs

Один контекст: глоссарий — `CONTEXT.md` (не `GLOSSARY.md`), ADR — `docs/adr/`, заявки заказчика — `docs/client/`. См. `docs/agents/domain.md`.

### Test tiers

inner / ticket / integration с командами cargo и vitest. См. `docs/agents/test-tiers.md`.
