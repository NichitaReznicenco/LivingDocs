# Хвосты полировки: фокус в настройках, живые правки по заданию

**Дата:** 2026-12-10 · **Проект:** LivingDocs · main · fix/ui-followups → PR #91 — слит

- **Коммиты:** 3 (с 8906341)
- **Файлы:** 3
- **Строки:** +307 −3
- **Тесты UI:** 280 → 281 (vitest)
- **Тесты журнала:** 52 / 52 (node --test, render.mjs)

## Итог

- Окно настроек удерживает фокус: Tab с последнего элемента ведёт на первый, Shift+Tab — обратно.
- Правки по голому заданию проверены на настоящем Claude Code через ядро: одна правка `CONTEXT.md` в состоянии `fit`, привязана к реплике 1, 45 с.
- Подсказка «Оформлять не из чего: чат пуст.» в окне не видна ни на 1400, ни на 740 px — правка не нужна.
- `render.mjs` журнала больше не переписывает файлы с тем же текстом и сохраняет CRLF изменённых — фантомов LF после рендера нет.
- PR #91 влит, ветки `fix/ui-followups`, `feat/ui-polish`, `chore/renumber-journal-json` удалены.

## Гайд

### Запуск

```bash
npm run dev
```

### Проверить по шагам

1. Откройте «Мой профиль» внизу слева.
2. Нажимайте Tab: после «Закрыть» фокус возвращается на «Профиль»; Shift+Tab с «Профиля» ведёт на «Закрыть».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Окно настроек | Tab уводил фокус за окно, на элементы под ним | фокус ходит по кругу внутри окна |

## Техника

### Что поменялось в коде

**Код**

- [изменено] Удержание фокуса в `SettingsPopover` — Tab уходил за модальное окно → Tab и Shift+Tab заворачиваются на краях окна; при открытом подтверждении удержание уступает, как и Escape
- [изменено] Запись файлов в `render.mjs` журнала (`~/.claude/skills/journal`, вне репо) — каждый `.md` и `.html` переписывался с LF → файл с тем же текстом не трогается, изменённый сохраняет CRLF

### Как это работает

Удержание фокуса встроено в уже существующий обработчик `keydown` окна настроек: Escape и Tab обрабатываются в одном месте, оба молчат, пока открыт `alertdialog`. Список элементов окна собирается при каждом нажатии, поэтому смена раздела не требует пересчёта.

Живая проверка модели правок шла через ядро без окна: фейковая синхронизация самого LivingDocs во временную папку даёт манифест, `keep_task` кладёт задание первой репликой, `ClaudeCodeEditModel` запускает настоящий `claude` в зеркале. Пример был временным и в репо не попал.

#### функция `keepFocusInside` — `src/SettingsPopover.tsx`

```ts
function keepFocusInside(event: KeyboardEvent)
```

Берёт доступные элементы окна по селектору `FOCUSABLE`, отбрасывает скрытые и переводит фокус с края на край. Если фокус уже снаружи, Tab возвращает его на первый элемент, Shift+Tab — на последний.

```ts
const controls = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((element) => !element.closest("[hidden]"));
if (controls.length === 0) return;
const first = controls[0];
const last = controls[controls.length - 1];
const active = document.activeElement;
const outside = !box.contains(active);
if (event.shiftKey && (active === first || outside)) {
  event.preventDefault();
  last.focus();
} else if (!event.shiftKey && (active === last || outside)) {
  event.preventDefault();
  first.focus();
}
```

#### функция `writeKeepingEol` — `~/.claude/skills/journal/render.mjs`

```js
function writeKeepingEol(path, text)
```

При `autocrlf=true` git выдаёт `.md` с CRLF, а рендер писал LF — файл становился ` M` при пустом `git diff`. Теперь тексты сравниваются без учёта окончаний, и равный файл не пишется вовсе.

```js
if (!existsSync(path)) return writeFileSync(path, text);
const current = readFileSync(path, "utf8");
if (current.replace(/\r\n/g, "\n") === text.replace(/\r\n/g, "\n")) return;
writeFileSync(path, current.includes("\r\n") ? text.replace(/\r?\n/g, "\r\n") : text);
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `docs/journal/2026-12-10/2026-12-10-ui-polish-starter-chips.md` (новый) | +263 −0 | журнал прошлой сессии в репо |
| `src/SettingsPopover.test.tsx` | +17 −0 | тест: Tab и Shift+Tab не выходят из окна |
| `src/SettingsPopover.tsx` | +27 −3 | `keepFocusInside`, `FOCUSABLE`, ссылка на окно; Escape и Tab в одном обработчике |

### Решения

#### Живую проверку правок вести через ядро, а не через окно
- **Почему:** Окну нужен манифест `notebooklm`, то есть синхронизация с Gemini Notebook — загрузка проекта в Google. Ядро с фейковой синхронизацией проверяет то, чего не покрывает фейк: поймёт ли настоящая модель голое задание.
- **Отвергли:** Синхронизировать проект с блокнотом и проверить через окно по CDP.
- **Риск:** Связка «окно → `propose_task_edits`» с настоящей моделью не запускалась; покрыта тестами на фейке.

#### Подсказку «Оформлять не из чего» не менять
- **Почему:** В окне действия всегда в слоте «Создать», там подсказка скрыта визуально и остаётся описанием и всплывающей подписью кнопки. Видимой она бывает только в ветке без слота, куда окно не попадает.
- **Отвергли:** Убрать видимую строку в ветке без слота — правка кода, который пользователь не видит.
- **Риск:** —

### Ошибки и разборы

#### Vite слушал только IPv6
- **Симптом:** net::ERR_CONNECTION_REFUSED at http://localhost:5191/
- **Причина:** Vite поднялся на `::1`, а Playwright разрешал `localhost` в IPv4.
- **Исправление:** Адрес `http://[::1]:5191/`.

#### Полный vitest не проходил ни мимо очереди, ни через неё
- **Симптом:** [test-slot] refusing: only single-line heavy test/build commands go through the slot
- **Причина:** Хук не пускает vitest рядом с чужим cargo, а очередь не принимает vitest как не тяжёлую команду.
- **Исправление:** Дождаться освобождения слота cargo и запустить vitest напрямую.

### Проверка

- vitest (#91): 281 / 281
- tsc --noEmit (#91): 0 ошибок
- CI: UI, Rust, Docs (#91): pass
- render.test.mjs (render.mjs): 52 / 52
- Playwright, Chromium (#91): Tab по кругу в окне
- Claude Code, задание (ядро): 1 правка fit, 45 с

Rust в ветке не менялся, `cargo test` локально не перезапускался — прошёл в CI.

### Коммиты

- `b2919df` ♿ [#ui-followups] Keep Tab focus inside the settings window
- `14aa793` 📝 [#ui-followups] Add the journal of the UI polish session
- `d2667d2` 🔀 Merge pull request #91 from NichitaReznicenco/fix/ui-followups

### Ход сессии

1. **Разбор.** Хвосты прошлой сессии по handoff, `.remember` и git.
2. **Проверка.** Подсказка «Оформлять не из чего» в браузере на 1400 и 740 px — не видна.
3. **Фокус.** RED-тест, `keepFocusInside`, проверка настоящими нажатиями в Chromium.
4. **Журнал.** RED-тест на CRLF, `writeKeepingEol` в `render.mjs`, адаптеры пересобраны.
5. **Живая проверка.** Временный пример в ядре: настоящий Claude Code по голому заданию.
6. **Слияние.** PR #91, CI зелёный, слит; три влитые ветки удалены.

## Дальше

### Открытые вопросы

- **Правки по заданию через окно с настоящей моделью.** Связка окна и `propose_task_edits` на настоящем Claude Code не запускалась: нужна синхронизация с Gemini Notebook.
- **Урок о фантомах LF устарел.** Часть `.claude/rules/lessons-journal.md` про `rm` + `git restore` механизирована в `render.mjs`; сократить через `/lesson`.

### Закрыто

- **Правки по заданию с настоящим Claude Code** (2026-12-10)
- **#87–#90 влиты без ревью Никиты** (2026-12-10)
- **Фокус в окне настроек** (2026-12-10)
- **Подсказка «Оформлять не из чего: чат пуст.»** (2026-12-10)
- **Ревью Никиты постфактум** (2026-12-09)

### Ссылки

- PR #91: `https://github.com/NichitaReznicenco/LivingDocs/pull/91`
