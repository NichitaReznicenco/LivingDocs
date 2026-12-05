# Предел ответа notebooklm-py: разбор потока и оформление по разделам

**Дата:** 2026-12-05 · **Проект:** LivingDocs-060 · feat/draft-response-size-cap · Тикет 060 — done · ADR 0009 — accepted · Тикет 061 — todo

- **Коммиты:** 0 (с a2fe5e3)
- **Файлы:** 6
- **Строки:** +119 −11
- **Пробы:** 10 (P0–P9: 9 вопросов чата, 1 отчёт Студии)
- **Самый большой чанк:** 1,14 МБ (P5: из них текст ответа — 11 КБ)
- **Оценка черновика user-guide:** ≈900 МБ (предел — 256 МиБ)

## Итог

- Названа причина отказа черновика в 059: поток ответа чата кумулятивный, каждый чанк несёт снимок ответа, трассу агента (≈600 КБ найденных фрагментов) и все сноски дважды.
- Объём потока растёт с длиной ответа квадратично: 5–7 тыс. знаков со сносками — 66–97 МиБ, 13 тыс. — ≈250 МиБ (отказ 059), 29 тыс. — ≈900 МБ.
- Выходов без смены поведения нет: `notebooklm-py` 0.8.7, backend `android` и поднятый предел не помогают.
- Принято решение ADR 0009: блокнот пишет документ планом и по разделу на вопрос; реализация — тикет 061, тикет 059 ждёт его.
- Цифры всех проб — в «Примечаниях» spec `summary-and-discussion.md`.

## Гайд

### Запуск

```bash
node scripts/renumber.mjs --check
```

### Ограничения

- Поведение приложения не менялось: черновик длинного документа по-прежнему отказывает, пока не сделан тикет 061.
- На просьбу «напиши документ объёмом N знаков» блокнот кладёт документ в Студию, а в чат отвечает справкой.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] ADR 0009 — оформление документа по разделам — черновик — один ответ блокнота → план, затем по вопросу на раздел, склейка и общие «Источники»
- [новое] Тикет 061 — реализация оформления по разделам — в его приёмке — живая проверка ACC-03 на `docs/user-guide.md`
- [изменено] Spec `summary-and-discussion.md` — причина отказа «не выяснено» → раздел «Размер потока ответа» с пробами P0–P9; ссылка на ADR 0009 в «Решении»
- [изменено] Тикеты 059 и 060, статус ADR 0006 — 060 — done, 059 ждёт 061, 0006 ссылается на 0009

### Как это работает

CLI `notebooklm ask` получает ответ через `GenerateFreeFormStreamed` и буферизует весь поток в `stream_post_with_size_cap`, обрывая его на `DEFAULT_CHAT_RESPONSE_MAX_BYTES` = 256 МиБ. Предел — сумма байт всего потока; у backend `android` так же (`response_bytes +=` в `_android/session.py`).

Поток кумулятивный: библиотека сама выбирает ответ из «последнего» чанка (`isFinalResponse`), потому что каждый чанк — полный снимок. Разбор самого большого чанка P5 по путям JSON: текст ответа `inner[0][0]` — 11 КБ, документ ответа — 618 КБ, из них элемент с трассой агента (размышления, `semantic_search`, найденные фрагменты) — 592 КБ, сноски `inner[0][4][3]` — 238 КБ и их копия `inner[1]` — 235 КБ.

Пробы шли на копии рабочего блокнота (`notebooklm copy`), чтобы источники совпадали с отказом 059; счётчик байт подменял `stream_post_with_size_cap` в модуле `kernel`, где он импортирован.

#### функция `install_web_meter` — `~/.claude-workspace/D--LivingDocs/research/060-response-size/probe.py`

```python
def install_web_meter() -> None
```

Оборачивает `stream_post_with_size_cap` и для запроса `GenerateFreeFormStreamed` считает байты потока, число чанков и самый большой чанк; при обрыве по пределу берёт `bytes_read` из `RPCResponseTooLargeError`.

Подмена идёт в `notebooklm._web.transport.kernel`, а не в `streaming_post`: `kernel` связал имя при `from … import`, и подмена в исходном модуле вызов бы не перехватила.

```python
def install_web_meter() -> None:
    original = web_kernel.stream_post_with_size_cap

    async def metered(client, url, **kwargs):
        try:
            response = await original(client, url, **kwargs)
        except RPCResponseTooLargeError as error:
            STATS["bytes"] = max(STATS["bytes"], error.bytes_read or 0)
            STATS["capped"] = True
            raise
        if "GenerateFreeFormStreamed" in url:
            STATS["calls"] += 1
            STATS["bytes"] = len(response.content)
            sizes = chunk_sizes(response.text)
            STATS["chunks"] = len(sizes)
            STATS["max_chunk"] = max(sizes, default=0)
            STATS["largest"] = largest_frame(response.text)
        return response

    web_kernel.stream_post_with_size_cap = metered
```

#### функция `install_android_meter` — `~/.claude-workspace/D--LivingDocs/research/060-response-size/probe.py`

```python
def install_android_meter() -> None
```

Для `android` считает каждое protobuf-сообщение через `_serialize_message` — тем же способом, каким библиотека сама меряет поток для предела, поэтому цифры web и android сравнимы.

```python
def install_android_meter() -> None:
    original = android_session._serialize_message

    def metered(item):
        data = original(item)
        STATS["bytes"] += len(data)
        STATS["chunks"] += 1
        STATS["max_chunk"] = max(STATS["max_chunk"], len(data))
        return data

    android_session._serialize_message = metered
```

#### функция `walk` — `~/.claude-workspace/D--LivingDocs/research/060-response-size/breakdown.py`

```python
def walk(node, path, depth, out)
```

Раскладывает внутренний JSON чанка (`wrb.fr`, `item[2]`) по путям и размерам до заданной глубины; сортировка по размеру сразу показала, что 99 % чанка — служебные данные, а не текст.

```python
def walk(node, path, depth, out):
    out.append((path, size(node), type(node).__name__, len(node) if isinstance(node, list) else None))
    if depth == 0 or not isinstance(node, list):
        return
    for i, child in enumerate(node):
        walk(child, f"{path}[{i}]", depth - 1, out)
```

### Состав самого большого чанка P5 (1,11 МБ)

```mermaid
flowchart LR
  C[Чанк 1,11 МБ] --> T[Текст ответа 11 КБ]
  C --> D[Документ ответа 618 КБ]
  D --> A[Трасса агента 592 КБ]:::touched
  C --> R1[Сноски 238 КБ]:::touched
  C --> R2[Копия сносок 235 КБ]:::touched
  classDef touched stroke-width:2px
```
Такой снимок приходит примерно на каждые 55 знаков ответа и растёт вместе с ним.

### Оформление по разделам (ADR 0009)

```mermaid
sequenceDiagram
  participant App as Приложение
  participant NB as Блокнот
  App->>NB: материалы обсуждения (один раз)
  App->>NB: ask: план — заголовки разделов
  NB-->>App: план
  loop каждый раздел
    App->>NB: ask: раздел k, план целиком, ≤ 5 тыс. знаков
    NB-->>App: текст раздела со сносками
  end
  App->>App: склейка, перенумерация сносок, «Источники»
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `docs/adr/0006-discussion-document-written-by-notebook.md` | +1 −1 | статус ссылается на 0009 |
| `docs/issues/059-materials-live-check.md` | +3 −3 | ждёт тикет 061 |
| `docs/issues/060-draft-response-size-cap.md` | +31 −4 | «План», статус done, отметки критериев |
| `docs/specs/summary-and-discussion.md` | +25 −3 | раздел «Размер потока ответа» с пробами P0–P9, ADR 0009 в шапке и «Решении» |
| `docs/adr/0009-document-drafted-section-by-section.md` (новый) | +25 −0 | решение: план и по вопросу на раздел; отвергнуты отчёт Студии, гибрид, Python-шим, android, отказ |
| `docs/issues/061-draft-section-by-section.md` (новый) | +34 −0 | тикет реализации с приёмкой и живой проверкой ACC-03 |

### Решения

#### Оформлять документ по разделам (ADR-0009)
- **Почему:** раздел до ≈5 тыс. знаков даёт 66–97 МиБ — запас в 2,5–4 раза до предела, точные строки сносок сохраняются
- **Отвергли:** отчёт Студии (сноски без точных строк), гибрид по длине, Python-шим с поднятым пределом, backend android, принять ограничение
- **Риск:** N + 1 вопросов квоты и швы между разделами

#### Пробы на копии рабочего блокнота
- **Почему:** те же 13 пакетов и материалы, что в отказе 059; трасса агента зависит от источников
- **Отвергли:** временный блокнот из трёх файлов — нерепрезентативные сноски и трасса
- **Риск:** —

#### Проба android в отдельном venv и профиле
- **Почему:** закреплённые `grpcio`/`protobuf` и перевыпуск кук мастер-токеном не трогают CLI и вход приложения
- **Отвергли:** установка extra в venv приложения и вход в профиле `default`
- **Риск:** —

### Ошибки и разборы

#### Сессия Gemini Notebook протухла
- **Симптом:** Authentication expired or invalid. https://notebook.google.com/ served a signed-out page
- **Причина:** `auth check` проверяет куки локально и проходит, сеть отдаёт страницу без входа
- **Исправление:** повторный `notebooklm login --browser chrome`
- **Урок:** локальный `auth check` не доказывает рабочий вход — проверка только сетевым вызовом

#### Студия вместо ответа в чат
- **Симптом:** ответ 638–716 знаков: «В панели Студии доступен документ…»
- **Причина:** формулировка «напиши документ объёмом N тысяч знаков» уводит блокнот в Студию
- **Исправление:** длину в пробах сравнивать по P0/P1/P5; предупреждение записано в тикет 061
- **Урок:** вопросы раздела — «напиши/перепиши раздел…», без объёма документа

#### Вывод разбора на кириллице
- **Симптом:** UnicodeEncodeError: 'charmap' codec can't encode character '\u2248'
- **Причина:** консоль `cp1251` при `python -I`, который игнорирует `PYTHONIOENCODING`
- **Исправление:** `sys.stdout.reconfigure(encoding="utf-8")` в скрипте

### Проверка

- renumber --check: Номера тикетов и ADR в порядке

Код не менялся; cargo и vitest не запускались.

### Ход сессии

1. **Чтение.** Исходники `notebooklm-py` 0.8.6: поток кумулятивный, предел — сумма по потоку и на web, и на android; CLI предел не поднимает.
2. **План.** «План» в тикете 060, worktree `D:\LivingDocs-060` от `a2fe5e3`; пробы и android согласованы.
3. **Пробы web.** Копия блокнота; P0 (вопрос черновика), P1–P5 (длина, сноски), P6–P7 (источники, история); разбор самого большого чанка.
4. **Выходы.** 0.8.7 и toolset preferences (#2546) — нет; отчёт Студии P8 — 29 тыс. знаков, но без ссылок блокнота; android P9 — поток как у web.
5. **Решение.** Выбрано оформление по разделам; ADR 0009, тикет 061, обновлены spec, 059, 060, 0006.
6. **Уборка.** Временный блокнот удалён; профиль `probe060` с мастер-токеном перенесён в `~/.claude/backups/`.

## Дальше

### Открытые вопросы

- **Мастер-токен пробы android.** Профиль `probe060` лежит в `~/.claude/backups/`; токен действует до отзыва в аккаунте Google — отозвать и удалить `master_token.json`.
- **Оформление по разделам.** Тикет 061: план, разделы, склейка сносок, шаги окна, живая проверка ACC-03 на `docs/user-guide.md`.
- **Скрипты проб.** `research/060-response-size/` (probe.py, breakdown.py, .venv-android) — убрать после 061.

### Закрыто

- **Предел ответа notebooklm-py для черновика** (2026-12-05)

### Ссылки

- Тикет 060: `docs/issues/060-draft-response-size-cap.md`
- Тикет 061: `docs/issues/061-draft-section-by-section.md`
- ADR: `docs/adr/0009-document-drafted-section-by-section.md`
- Spec: `docs/specs/summary-and-discussion.md`
