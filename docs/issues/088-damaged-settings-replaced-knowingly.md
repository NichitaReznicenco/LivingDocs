# 088: Разрешение не заменяет повреждённый файл настроек молча

Status: done — 60422a6
Spec: ../specs/agent-layers.md
Blocked by: 087-layers-settings-and-new-files.md
Touches: core/consent, core/project_settings, tauri/commands, ui/SettingsPopover, ui/Shell
Type: AFK
Triage: ready-for-agent

**Откуда:** ревью тикета `087-layers-settings-and-new-files.md`; F-006, REQ-025, сценарий spec С1а.

**Проблема:** `.livingdocs.json` повреждён (например, в нём остались метки конфликта слияния), и человек заново включает разрешение. Файл заменяется новым, а прежний остаётся рядом как `.livingdocs.damaged.json`. Вместе с ним перестают действовать слои, поставленные человеком: синхронизация идёт по папкам, и файл, который он отнёс к «вне слоёв», может уйти в блокнот. Окно об этом не говорит.

**Что сделать:** до замены окно предупреждает, что вместе с разрешением в файле лежит разметка слоёв, и называет, где останется прежний файл. Без согласия человека файл не меняется и ничего не отправляется.

**Критерии готовности:**

- [x] Файл повреждён, человек включает разрешение (Gemini Notebook или Claude Code) → окно спрашивает до замены и называет `.livingdocs.damaged.json`; отказ оставляет файл как есть, синхронизация не начинается
- [x] Согласие → файл заменён, прежний сохранён рядом, разрешение действует
- [x] Исправный файл или его отсутствие → разрешение записывается без вопроса, как сейчас
- [x] Запрет записывается без вопроса: отказ в отправке ничем не задерживается
- [x] Живая приёмка в окне, светлая и тёмная темы — скриншоты

## План

- **Base:** `main` `e5e0fcb`, ветка `feat/damaged-settings-replaced-knowingly`
- **Seams:** `consent::write` / `write_edit_model` и новые `write_over_damaged` / `write_edit_model_over_damaged` (ядро); `AppState::set_consent_with` / `set_edit_model_consent_with` с `replace_damaged` (прежние `set_consent` / `set_edit_model_consent` остались для тестов) и новый `ErrorKind::SettingsDamaged` (Tauri); `Shell` через замоканный IPC (окно).

Решение: запрет проверяет само ядро, а не окно. Разрешение поверх повреждённого файла — ошибка `Damaged`, файл не тронут; только явное `…_over_damaged` откладывает файл в `.livingdocs.damaged.json` и пишет новый. Так файл не заменится без согласия, даже если он сломался уже после того, как окно его прочитало. Запрет (`allowed = false`) заменяет файл, как раньше, без вопроса. Все три места, где даётся согласие (переключатель в настройках, вопрос о блокноте, вопрос о Claude Code), проходят через `useConsent.change` в `Shell`: вопрос задаётся там один раз для всех.

| # | Шаг | Файлы | Проверка → ожидание |
|---|---|---|---|
| 1 | Тесты ядра: разрешение (блокнот и Claude Code) поверх повреждённого файла — ошибка `Damaged`, файл тот же, `.damaged.json` нет; `…_over_damaged` — разрешение есть, прежний файл рядом; запрет поверх повреждённого — записан без ошибки | `crates/livingdocs-core/tests/consent.rs`, `tests/layers.rs` | `cargo test -p livingdocs-core --test consent` → FAIL: разрешение записано поверх повреждённого / нет `write_over_damaged` |
| 2 | `OnMalformed::Refuse` отдаёт отличимую ошибку `Malformed`; `consent::WriteError { Damaged, Io }`, `write_mark` с `OnDamaged` | `src/project_settings.rs`, `src/consent.rs` | `cargo test -p livingdocs-core --test consent --test layers` → PASS |
| 3 | Тесты Tauri: `set_consent(.., true, false)` на повреждённом — `SettingsDamaged`, файл тот же; с `true` — разрешено, прежний рядом; то же для Claude Code | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib consent` → FAIL |
| 4 | `replace_damaged` в `AppState` и командах, `ErrorKind::SettingsDamaged` | `src-tauri/src/commands.rs` | `cargo test -p livingdocs --lib consent` → PASS |
| 5 | Тесты окна: переключатель на повреждённом файле → вопрос называет `.livingdocs.damaged.json`; «Оставить как есть» — второго вызова нет, переключатель выключен; «Заменить файл» — вызов с `replaceDamaged: true`, переключатель включён; то же из вопроса о Claude Code | `src/Shell.test.tsx` | `npx vitest run src/Shell.test.tsx` → FAIL: нет alertdialog |
| 6 | `replaceDamaged` в `api.ts`, вопрос в `useConsent` + `ConfirmDialog` в `Shell`, ответы бэкендов-заглушек | `src/api.ts`, `src/Shell.tsx`, `src/dev/browserBackend.ts` | `npx vitest run src/Shell.test.tsx` → PASS |
| 7 | Руководство: строка про «Файл .livingdocs.json не читается» | `docs/user-guide.md` | чтение |

**Ticket-гейт:** меняются команды Tauri и IPC → `cargo test --workspace`, `npm test`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `npx tsc --noEmit` → 0 failures; живое окно (браузерный dev-бэкенд, Playwright) с повреждённым файлом → вопрос, отказ и согласие, скриншоты в светлой и тёмной темах.

## Итог

- **Ticket-гейт зелёный:** `cargo test --workspace` — 932 passed, 0 failed; `cargo clippy … -D warnings` — exit 0; `cargo fmt --check` — чисто; `npm test` — 507/507; `npx tsc --noEmit` — чисто.
- **Живая приёмка** (браузерный dev-бэкенд, `?mode=normal&consent=damaged&claude=damaged`): включение Gemini Notebook → вопрос «Заменить повреждённый файл настроек?» с `.livingdocs.damaged.json`; «Оставить как есть» → переключатель выключен, вопроса нет; «Заменить файл» → разрешение включено, ошибка файла пропала, синхронизация началась. Светлая и тёмная темы.
- **Ревью** (`/code-review medium`): одна находка — вопрос переживал смену проекта, и «Заменить файл» записал бы прежний проект. Исправлено в том же коммите, регрессионный тест без исправления падал.
- Перенос ручных слоёв из повреждённого файла в новый не делался — не входит в тикет.
