# 108: Обновить `notebooklm-py` до 0.8.7

- **Status:** done — ветка `chore/notebooklm-py-0-8-7`; шаг 7 (рабочее окружение) — после слияния
- **Type:** HITL — живая проверка требует входа в Gemini Notebook и квоты аккаунта
- **Spec:** —
- **Blocked by:** —
- **Touches:** core/notebooklm_provider, core/notebook_login, core/provider, core/tests/fixtures, README.md, README.ru.md, docs/development.md
- **Triage:** ready-for-human

**Откуда:** 25.12.2026 проверены версии: стоит и закреплена 0.8.6, на PyPI — 0.8.7 (04.12.2026).

**Зачем:** по [списку изменений](https://github.com/teng-lin/notebooklm-py/releases) 0.8.7:
- `notebooklm login` открывает вход Google, когда сервер отверг сохранённую сессию; при неудаче прежний вход сохраняется (#2579);
- сессия без `__Secure-1PSIDTS` принимается, если остальная привязка полная (#2534);
- `ask --json` сообщает `unresolved_citations` — сноски без источника (#2563);
- исчерпанная квота в чате приходит как `RateLimitError` (#2541);
- обновлены зависимости с известными уязвимостями (#2581).

Несовместимых изменений авторы не называют, Python — по-прежнему 3.10+.

**Риск:** приложение узнаёт часть ошибок по точным фразам 0.8.6 (`crates/livingdocs-core/src/notebooklm_provider.rs`, `notebook_login.rs`): нет блокнота, чужой аккаунт, вход истёк, профиль браузера вышел из аккаунта. О смене фраз в списке изменений не сказано, поэтому её надо проверить.

**Порядок:**
1. Поставить 0.8.7 в отдельное окружение; рабочее не менять, пока проверка не пройдена.
2. Сверить фразы ошибок и формы JSON в исходниках 0.8.7 с кодом и фикстурами `crates/livingdocs-core/tests/fixtures/notebooklm`.
3. Живая проверка на копии блокнота (`notebooklm copy`), копию потом удалить. Истёкший вход проверять подставным `notebooklm.bat`: старые cookie не возвращать, это может завершить живую сессию.
4. Сменить версию в README, подсказке установки (`provider.rs`), тестах и `docs/development.md`; обновить рабочее окружение.

**Критерии готовности:**

- [x] Все фразы, по которым приложение узнаёт ошибки, сверены с 0.8.7; изменившиеся исправлены, фикстуры перезаписаны. *Фразы не изменились, перезаписывать нечего*
- [x] На 0.8.7 вживую прошли: `auth check --test --passive --json`, синхронизация с заменой пакета, вопрос со сносками, одна генерация медиа
- [x] Ответ с лишним полем `unresolved_citations` читается; исчерпанная квота показана понятной ошибкой. *Квота — по исходникам и тесту, вживую не встречалась*
- [x] Версия одинакова в README, README.ru, подсказке установки и `docs/development.md`

**Вне рамок:** показывать в окне предупреждение о сносках без источника — отдельный тикет, если понадобится.

## План

- **Base:** `develop` @ `f04a983`, ветка `chore/notebooklm-py-0-8-7`, worktree `D:\LivingDocs-108`.
- **Seams:** `NotebookLmProvider` через `ScriptedRunner` с записанными ответами CLI (`tests/notebooklm_provider.rs`); существующие тесты `commands.rs` на подсказку установки. Новых швов нет.
- **Окружение 0.8.7:** `~/.claude-workspace/D--LivingDocs/research/108-notebooklm-0.8.7/.venv`. Рабочее, с 0.8.6, до шага 7 не меняется.

**Сверено по исходникам 0.8.6 и 0.8.7 (изменилось около 70 файлов, большинство — Android, MCP, тесты и карточки):**
- Коды `AUTH_*`, `NETWORK_ERROR`, `RATE_LIMITED`, `NOT_FOUND`, `NOTEBOOKLM_ERROR` и фразы «rejected this request (not found / permission denied)», «signed-out page», «Authentication expired» прежние. Истёкший вход проверен вживую на 0.8.7: ответ тот же.
- Справка 15 команд, на которые опирается приложение, совпадает; у `auth check` уточнено только описание cookie.
- `ask --json` получил поле `unresolved_citations`; `Asked` лишние поля пропускает.
- **Отклонение:** исчерпанная квота вопросов раньше приходила как `NOTEBOOKLM_ERROR`, теперь — `RATE_LIMITED`. Приложение ответит «исчерпал лимит генерации», хотя человек задал вопрос. Текст станет общим: «Лимит Gemini Notebook исчерпан. Попробуйте снова через несколько часов».

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 0 | Baseline без правок | — | `test-slot.sh -- cargo test -p livingdocs-core --test notebooklm_provider` → PASS |
| 1 | Тест: вопрос при исчерпанной квоте → `RateLimited`, в тексте нет «генерации»; тест медиа ждёт новый текст | `tests/notebooklm_provider.rs`, фикстура `41-ask-rate-limited.json` (по исходникам `error_handler.py`) | та же команда → FAIL: в тексте «лимит генерации» |
| 2 | Общий текст `RateLimited` | `core/provider.rs` и места, где повторён текст | та же команда → PASS |
| 3 | Тест: ответ с `unresolved_citations` читается. Код уже это умеет, тест закрепляет | `tests/notebooklm_provider.rs`, фикстура `42-ask-unresolved-citations.json` | PASS сразу; проверка теста: с временным `deny_unknown_fields` у `Asked` → FAIL |
| 4 | Тесты подсказки установки ждут `==0.8.7` | `tests/notebooklm_provider.rs`, `src-tauri/src/commands.rs` | FAIL: в подсказке `==0.8.6` |
| 5 | Версия 0.8.7 в подсказке, комментариях к сверенным фразам и документах | `core/provider.rs`, `notebooklm_provider.rs`, `notebook_login.rs`, `README.md`, `README.ru.md`, `docs/user-guide.md`, `docs/how-it-works.md`, `docs/development.md` | PASS; `git grep 0.8.6` — только история и пометки, чем записаны прежние фикстуры |
| 6 | Живая проверка на 0.8.7 после `notebooklm login`: `auth check`; на копии блокнота — добавить, дождаться, перечислить, удалить источник, вопрос со сносками, инфографика с загрузкой. Копию удалить | — | все ответы разбираются, ключи JSON те же, что в фикстурах |
| 7 | После слияния — 0.8.7 в рабочее окружение; откат: `pip install "notebooklm-py[browser]==0.8.6"` | — | `notebooklm --version` → 0.8.7; синхронизация окна прошла |

**Итоговая проверка:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 1` (через очередь) → 0 failures; `npx tsc --noEmit`, `npm test` → 0 failures; итоги шага 6 записаны ниже.

## Живая проверка (25.12.2026, 0.8.7)

Вход выполнен командой `login --browser chrome` из 0.8.7 после истёкшей сессии. Вместо копии рабочего блокнота созданы временные: так проверено и создание. Временные блокноты удалены, рабочий не затронут.

- **Команды с аргументами приложения:** `create`, `source add / wait / list / delete`, `ask` (весь блокнот и один источник), `generate infographic`, `artifact wait` (53 с), `download` (PNG, 3,7 МБ), `artifact delete`, `auth check`, `auth refresh --verify`. Ключи JSON совпали с фикстурами; новые — только `unresolved_citations` и `empty_answer_reason` у `ask`.
- **Удалённый блокнот:** прежняя фраза «rejected this request (not found)».
- **Синхронизация ядра** на временном проекте, одноразовым тестом: пакет добавлен → заменён после правки → без изменений, в блокноте один источник; ответ чата — по новой версии, со сноской.
- **Повторное удаление источника** по полному id отвечает успехом, а не `NOT_FOUND`. В 0.8.6 так же; приложение принимает оба ответа.
- **Не проверено вживую:** исчерпанная квота, ненулевой `unresolved_citations`, чужой аккаунт, подкаст и видео.
