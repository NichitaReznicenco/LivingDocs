# Заявки заказчика и флоу разработки в LivingDocs

**Дата:** 2026-11-11 · **Проект:** LivingDocs · chore/flow-setup · ветка chore/flow-setup — не запушена: нужен Write

- **Коммиты:** 3 (с 33f88df)
- **Файлы:** 20
- **Строки:** +1378 −0
- **Заявки:** 3 (F-001…F-003, MD + PDF)
- **PDF:** 5 документов (заявки по 1 стр., общие требования 2, бриф 1)
- **Варианты дизайна:** 16 (4 макета, 3 палитры, 9 номеров)
- **cargo test --workspace:** exit 0 (baseline на 33f88df, 284 с)

## Итог

- LivingDocs разобран: это реализация идеи из `docs/research`; найдены риски — фильтр секретов пропускает короткие пароли в `*.json` кода, нет пакета изменений из ADR-0003, нет защиты от лимита 50 источников, обход кода молча обрезается на 20 000 записей.
- В `docs/client/` появился слой заказчика: заявки F-001…F-003 (Markdown + PDF), общие требования (NFR, «Вне рамок», термины), бриф, запись первой встречи и реестр заявок.
- Оформление заявок выбрано прототипом в три раунда: макет «Печать» с раскадровкой шагов, палитра «Ризограф», номер `F-nnn` без цветных оттисков.
- Репо настроено под скиллы: `CLAUDE.md`, `CONTRIBUTING.md`, `docs/agents/` — трекер внутри репо, метки триажа, домен с `CONTEXT.md`, уровни тестов.
- Схема работы: Дима — заказчик и говорит, какую фичу хочет, Claude записывает заявку; разработчик проводит заявку по флоу.
- Ветка `chore/flow-setup` (3 коммита) только локальная: у `DmitriiBartash` в репо Никиты права READ, PR ждёт доступа.

## Гайд

### Запуск

```bash
docs/client/README.md
docs/client/features/F-001-mismatch-analysis.pdf
```

### Проверить по шагам

1. Заказчик пишет «хочу фичу: …» — Claude заводит `F-004`: Markdown, строку в реестре, PDF по шаблону и запись в `meetings/`, если фича пришла с обсуждения.
2. Разработчик берёт заявку: `/grill-with-docs` → ADR → `to-spec` (строка `Client: F-nnn`) → `to-tickets` → `implement` → `/journal`.
3. `docs/client/` правит только заказчик; расхождение кода или spec с заявкой — вопрос заказчику на допросе.

### Ограничения

- LivingDocs пока не видит ни заявки, ни spec и тикеты в `docs/`: компоновщик читает журнал, спеки и тикеты из `~/.claude-workspace/<enc>`, пакета для `docs/client/` нет.
- PDF собирается вручную: HTML по шаблону `_template/feature.html` → `python -m http.server` → Playwright `page.pdf`.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Слой заказчика `docs/client/` — требований заказчика в проекте нет → заявки `F-nnn` с `REQ-nnn` и `ACC-nn`, общие `NFR-nnn` и `OUT-nn`
- [изменено] Место артефактов флоу — по общему правилу — вне репо → `docs/specs`, `docs/issues`, `docs/journal` внутри репо, коммитятся
- [новое] Конфиг скиллов `docs/agents/` — трекер, метки, домен, уровни тестов; блок `## Agent skills` в `CLAUDE.md`
- [новое] Формат коммитов в `CONTRIBUTING.md` — английский императив без gitmoji → gitmoji + `[#tag]`, английский

**Код**

- [новое] Шаблон печати `docs/client/_template/` — `client.css` (палитра «Ризограф», раскадровка) и `feature.html` со словарём из 7 иконок
- [перенесено] Исследование — `5. Nikita/docs/research/` → `LivingDocs/docs/research/`

### Как это работает

Заявка живёт в двух видах: Markdown — источник для разработчика и будущего анализатора (у текста есть точные строки), PDF — для чтения заказчиком. PDF собирается из HTML по `_template/feature.html`: страница отдаётся `python -m http.server`, Playwright ждёт `document.fonts.ready` и печатает A4 с колонтитулом.

Оформление подчинено текстовому слою PDF: его будет читать сам LivingDocs. `text-shadow`, `letter-spacing`, `position`, `transform` и `opacity` на тексте запрещены — Chrome пишет из-за них дубли глифов или меняет порядок чтения. Номера и ID набраны Golos Text: у Unbounded ноль неотличим от O.

Связь слоёв держится на номерах: spec получает строку `Client: F-nnn`, требования и критерии упоминаются по `REQ-nnn` и `ACC-nn`, тесты приёмки — по `acc_nn_…` в имени. Так цепочка «заявка → spec → тикет → коммит» собирается поиском по номерам, без модели.

#### конфиг `:root` — `docs/client/_template/client.css`

```css
:root { --ink; --client; --tech; --code; … }
```

Палитра «Ризограф»: по краске на слой проекта. Жёлтый `--code` — только заливка (кнопка в кадре, плашка, маркер): как текст на белом он не проходит контраст.

```css
:root {
  --ink: #1c2b5a;
  --ink-soft: #56618a;
  --ink-faint: #a7aec6;
  --rule: #dfe4f1;
  --client: #2b59c3;
  --tech: #c42a6b;
  --code: #f5c400;
  --client-wash: #edf1fb;
  --frame: #f3f5fc;
  --mark: #ffe766;
```

#### компонент `symbol#i-click` — `docs/client/_template/feature.html`

```html
<symbol id="i-click" viewBox="0 0 120 70">
```

Иконки кадров — один спрайт `<symbol>`, кадр ссылается через `<use>`. Селекторы документа в теневое дерево `<use>` не проходят, поэтому заливки заданы `style="fill:var(--…)"`: CSS-переменные наследуются, классы — нет.

```html
<symbol id="i-click" viewBox="0 0 120 70"><rect style="fill:var(--code)" x="20" y="18" width="80" height="24" rx="12"/><path d="M42 30h36"/><path style="fill:#fff" d="M76 36l10 24 4-10 10-1z"/></symbol>
…
<div class="frame"><span class="step">Шаг 1</span><svg class="ico"><use href="#i-docs"/></svg><p>Я кладу в проект свои документы.</p></div>
```

#### конфиг `Spec header` — `docs/agents/issue-tracker.md`

```md
Client: F-nnn, …
```

Новый ключ шапки spec поверх шаблона Покока: какие заявки заказчика spec закрывает. Шов трассировки для F-001.

```md
- `Status: draft | sliced | done | superseded by <feature>.md`; после нарезки — перечислить её тикеты в пояснении
- `Triage: <label>`
- `Client: F-nnn, …` — заявки заказчика, которые закрывает spec
```

### Кто что пишет

```mermaid
flowchart LR
  client[Заказчик]:::touched --> req[docs/client<br/>F-nnn, REQ, ACC]:::touched
  req --> grill[grill-with-docs]
  grill --> adr[docs/adr]
  grill --> spec[docs/specs<br/>Client: F-nnn]:::touched
  spec --> issues[docs/issues]:::touched
  issues --> code[код]
  code --> journal[docs/journal]:::touched
  ld[LivingDocs] -. сверяет .-> req
  ld -. сверяет .-> spec
  ld -. сверяет .-> code
  classDef touched stroke-width:2px
```
Пунктир — то, что LivingDocs должен научиться делать по F-001.

### Ветки

```mermaid
gitGraph
  commit id: "33f88df"
  branch chore/flow-setup
  commit id: "143aac9 research"
  commit id: "fc259e9 client"
  commit id: "f76d32f agents"
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `CLAUDE.md` (новый) | +27 −0 | как заявки заказчика и флоу разработки связаны; блок `## Agent skills` |
| `CONTRIBUTING.md` (новый) | +30 −0 | формат коммитов gitmoji + `[#tag]`, проверки CI перед PR |
| `docs/agents/domain.md` (новый) | +50 −0 | `CONTEXT.md` как глоссарий, `docs/adr`, правила для `docs/client/` |
| `docs/agents/issue-tracker.md` (новый) | +62 −0 | локальный трекер внутри репо, ключ `Client:` у spec |
| `docs/agents/test-tiers.md` (новый) | +16 −0 | inner / ticket / integration с командами cargo и vitest |
| `docs/agents/triage-labels.md` (новый) | +13 −0 | пять стандартных меток |
| `docs/client/README.md` (новый) | +49 −0 | реестр заявок, номера, статусы, слои |
| `docs/client/_template/client.css` (новый) | +113 −0 | оформление печати: палитра, раскадровка, талон приёмки |
| `docs/client/_template/feature.html` (новый) | +79 −0 | образец заявки и словарь иконок |
| `docs/client/features/F-001-mismatch-analysis.md` (новый) | +36 −0 | заявка «Анализ несоответствий» |
| `docs/client/features/F-001-mismatch-analysis.pdf` (новый) | +0 −0 | PDF заявки F-001 |
| `docs/client/features/F-002-summary-and-discussion.md` (новый) | +37 −0 | заявка «Сводка и новая документация через обсуждение» |
| `docs/client/features/F-002-summary-and-discussion.pdf` (новый) | +0 −0 | PDF заявки F-002 |
| `docs/client/features/F-003-edit-model.md` (новый) | +35 −0 | заявка «Модель для правок» |
| `docs/client/features/F-003-edit-model.pdf` (новый) | +0 −0 | PDF заявки F-003 |
| `docs/client/meetings/2026-11-11-first-requirements.md` (новый) | +18 −0 | итоги первого обсуждения |
| `docs/client/originals/2026-11-11-brief.pdf` (новый) | +0 −0 | бриф заказчика |
| `docs/client/project.md` (новый) | +56 −0 | общие требования: NFR-001…007, OUT-01…05, термины |
| `docs/client/project.pdf` (новый) | +0 −0 | PDF общих требований |
| `docs/research/ide-chat-gemini-notebook.html` (новый) | +757 −0 | исследование, перенесено в репо |

### Решения

#### Артефакты флоу внутри репо
- **Почему:** LivingDocs кладёт спеки, тикеты и журнал в блокнот и сверяет с кодом — продукт работает на самом себе.
- **Отвергли:** `5. Nikita/docs/` по общему правилу «вне репо».
- **Риск:** компоновщик ищет их в `~/.claude-workspace` и пока не видит.

#### Глоссарий остаётся `CONTEXT.md`
- **Почему:** компоновщик читает файл по этому имени как пакет «Глоссарий домена».
- **Отвергли:** переименовать в `GLOSSARY.md` по общему правилу — правка `composer.rs`, тестов и README.
- **Риск:** —

#### Заявка: Markdown — источник, PDF — для чтения
- **Почему:** у Markdown есть точные строки для анализатора, PDF удобен заказчику.
- **Отвергли:** только PDF или только Markdown.
- **Риск:** MD и PDF могут разойтись — PDF пересобирается из того же текста.

#### Номер заявки без цветных оттисков
- **Почему:** сдвиг оттисков Дима счёл рябью, а копии текста портят текстовый слой PDF.
- **Отвергли:** оттиски через `text-shadow`, затем через canvas; оверпринт, плашка, номерной знак и ещё 5 вариантов.
- **Риск:** —

#### Трекер — локальные файлы
- **Почему:** LivingDocs читает файлы проекта; к GitHub Issues чужого репо нет прав на запись.
- **Отвергли:** GitHub Issues в `NichitaReznicenco/LivingDocs`.
- **Риск:** —

#### Запросить доступ Write, а не форкать
- **Почему:** решение Димы.
- **Отвергли:** публичный форк `DmitriiBartash/LivingDocs` и PR из него.
- **Риск:** PR откладывается до ответа Никиты.

### Ошибки и разборы

#### Предложения исполнителя в документах заказчика
- **Симптом:** «Нет ты не понял, я хочу выступить как клиент и записывать требования и что нужно от проекта, а флоу остаётся как и был»
- **Причина:** в `requirements.md` смешаны слова заказчика и идеи исполнителя (П-1…П-7, статусы, «кто правит: исполнитель»).
- **Исправление:** `docs/client/` — только слова заказчика; идеи исполнителя идут на допрос.
- **Урок:** Требования заказчика — вход флоу: в его документы не вписывать свои предложения и процессную разметку.

#### Текстовый слой PDF испорчен оформлением
- **Симптом:** `LivingDocs` извлекался как `LLiivviinnggDoDoccss`, «БРИФ» — как «Б Р И Ф», шапка — в конце текста
- **Причина:** `text-shadow` пишет копии глифов, `letter-spacing` разбивает слово, `position`/`transform`/`opacity` меняют порядок отрисовки.
- **Исправление:** убраны эффекты с текста; цветные копии — на canvas, потом от них отказались совсем.
- **Урок:** PDF проверять чтением текстового слоя, а не только картинкой.

#### Ноль читается как O
- **Симптом:** `F-001` и `REQ-001` выглядели как `F-OO1`
- **Причина:** у Unbounded круглый ноль без черты, `slashed-zero` шрифт не поддерживает.
- **Исправление:** номера и ID набраны Golos Text.

#### Пустые страницы в общих требованиях
- **Симптом:** 4 страницы, первая почти пустая
- **Причина:** `break-inside: avoid` на целых разделах переносил их на новую страницу.
- **Исправление:** запрет разрыва только на строках, `h2 { break-after: avoid }`; «Термины» на всю ширину — 2 страницы.

### Проверка

- cargo test --workspace (baseline 33f88df): exit 0, 284 с
- PDF: страницы и текстовый слой (docs/client): 5 / 5
- npm test (нет node_modules): не запускался

Код не менялся: в ветке 0 файлов в `crates/`, `src/`, `src-tauri/`.

### Коммиты

- `143aac9` 📝 [#flow-setup] Add the research behind the project
- `fc259e9` 📝 [#client-requests] Add client requests: brief, F-001..F-003, general requirements
- `f76d32f` 🔧 [#flow-setup] Configure the engineering skills for this repo

### Ход сессии

1. **Анализ.** Разобран LivingDocs: слои, шов `NotebookProvider`, Reconciler, компоновщик; baseline `cargo test --workspace` зелёный.
2. **Роли.** Решено: Дима — заказчик, `docs/client/` — только его слова, разработчик идёт по флоу.
3. **Заявки.** Бриф разложен на F-001…F-003, общие требования — NFR, OUT, термины; запись встречи.
4. **Дизайн.** `/prototype` в три раунда: макет, палитра, номер; прототип удалён по просьбе Димы.
5. **PDF.** Пересборка всех PDF по шаблону с проверкой страниц и текстового слоя.
6. **Флоу.** `/setup-matt-pocock-skills`: `CLAUDE.md`, `CONTRIBUTING.md`, `docs/agents/`.
7. **Публикация.** Push невозможен — права READ; подготовлены описание PR и сообщение Никите с просьбой о доступе.

## Дальше

### Открытые вопросы

- **Доступ Write и PR.** Когда Никита выдаст доступ: `git push -u origin chore/flow-setup` и `gh pr create` с телом из `5. Nikita/docs/drafts/pr-flow-setup.md`.
- **Компоновщик и `docs/`.** Научить компоновщик читать `docs/client/`, `docs/specs/`, `docs/issues/`, `docs/journal/` из репо — первый вопрос допроса по F-001.
- **Фильтр секретов.** Шаблон в `secrets.rs:23` пропускает пароли короче 16 символов или со спецсимволами, а `*.json` кода уходит в блокнот целиком — отдельная задача тира S.
- **Долги по ADR-0003.** Нет снимка синхронизации и пакета изменений; нет защиты от лимита 50 источников; обход кода молча обрезается на 20 000 записей.
- **Уточнить у заказчика.** Цифры NFR-005 предварительные; кто, кроме заказчика, читает отчёт о несоответствиях.

### Ссылки

- Реестр заявок: `docs/client/README.md`
- Конфиг скиллов: `docs/agents/`
- ADR: `docs/adr/0003-code-and-sync-snapshot-in-notebook.md`
- Описание PR: `5. Nikita/docs/drafts/pr-flow-setup.md`
