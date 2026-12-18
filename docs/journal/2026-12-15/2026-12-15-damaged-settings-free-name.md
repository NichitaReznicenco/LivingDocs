# Копии повреждённых настроек под свободным именем

**Дата:** 2026-12-15 · **Проект:** LivingDocs · main · PR #123 — слит

- **Коммиты:** 3 (с ba6fa5b · без 4 чужих)
- **Файлы:** 7
- **Строки:** +391 −10
- **Тесты consent:** 29 → 30 (cargo test -p livingdocs-core --test consent)

## Итог

- Повторная замена повреждённого `.livingdocs.json` больше не затирает прежнюю копию: новая ложится в `.livingdocs.damaged-2.json`, `-3` и дальше.
- Подсказка окна «Заменить повреждённый файл настроек?» и `docs/user-guide.md` называют нумерованные копии.
- Журнал 15.12 (тикеты 088 и 090) влит вместе с фиксом, его неверная запись об этом случае исправлена.
- С этой сессии журналы LivingDocs коммитятся только в PR реализации, без отдельных PR.

## Гайд

### Проверить по шагам

1. Открыть проект, у которого `.livingdocs.json` повреждён, а рядом уже лежит `.livingdocs.damaged.json` от прошлой замены.
2. Включить разрешение Gemini Notebook или Claude Code и ответить «Заменить файл».
3. Прежняя копия остаётся как была, новая — `.livingdocs.damaged-2.json`.

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Вторая замена повреждённого файла | `.livingdocs.damaged.json` молча перезаписывался, слои из первой копии терялись | копия ложится под первое свободное имя, прежние не трогаются |

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] Правило проекта: журнал — в PR реализации — отдельные ветки и PR под журналы (#119) → 📝-коммит в ветке тикета

**Код**

- [изменено] Копия повреждённых настроек — `project_settings::keep_damaged` — `write_new` по фиксированному имени: удаляет файл и пишет заново → перебор `.livingdocs.damaged.json`, `-2`, `-3` … через `create_new`
- [новое] Тест повторной замены в `tests/consent.rs`

### Как это работает

`consent::write_over_damaged` и `write_edit_model_over_damaged` идут в `project_settings::change` с `OnMalformed::Replace`. При нечитаемом файле `change` откладывает его байты в копию и пишет настройки заново. Копию теперь пишет `keep_damaged`: открывает имена по порядку с `create_new` и пропускает занятые по `AlreadyExists`.

`store_file::write_new` остался для временных файлов (`document_file`, `report_files`, `summary_files`, `write_json_atomically`): там удалить остаток на месте временного файла — нужное поведение.

#### функция `keep_damaged` — `crates/livingdocs-core/src/project_settings.rs`

```rust
fn keep_damaged(root: &Path, damaged: &[u8]) -> io::Result<()>
```

Ищет первое свободное имя без предварительного `exists()`: `create_new` сам отказывает, если по пути что-то есть, и не идёт по ссылке. Подложенная в проект ссылка с таким именем просто пропускается.

Первое имя без номера (`.livingdocs.damaged.json`), чтобы обычный случай выглядел как раньше и совпадал с текстом окна.

```rust
for n in 1.. {
    let name = match n {
        1 => format!("{DAMAGED_STEM}.json"),
        n => format!("{DAMAGED_STEM}-{n}.json"),
    };
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(name))
    {
        Ok(mut file) => return file.write_all(damaged),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
        Err(error) => return Err(error),
    }
}
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/consent.rs` | +2 −1 | doc-комментарий `write_over_damaged` о нумерованных копиях |
| `crates/livingdocs-core/src/project_settings.rs` | +27 −5 | `DAMAGED_FILE` → `DAMAGED_STEM`, новая `keep_damaged` вместо `write_new` |
| `crates/livingdocs-core/tests/consent.rs` | +18 −0 | тест `replacing_a_damaged_file_again_keeps_the_earlier_copy_and_takes_a_free_name` |
| `docs/journal/2026-12-15/2026-12-15-damaged-settings-and-flaky-test.md` (новый) | +318 −0 | журнал 088/090 добавлен, запись о повторной замене исправлена |
| `docs/user-guide.md` | +1 −1 | строка о повреждённом `.livingdocs.json` |
| `src/Shell.tsx` | +12 −2 | подсказка вопроса о замене называет `-2.json` и дальше |
| `src/api.ts` | +13 −1 | комментарий `replaceDamaged` |

### Решения

#### Свободное имя с номером, а не перезапись или отказ
- **Почему:** в каждой копии могут быть ручные слои; номер повторяет приём `discussion::start_over` (`damaged-{n}.json`)
- **Отвергли:** ошибка при занятом имени — человек не сможет включить разрешение, пока не уберёт файл руками
- **Риск:** —

#### Перебор по `AlreadyExists`, а не `exists()`
- **Почему:** `create_new` атомарен и не ходит по ссылкам; `exists()` для битой ссылки даёт `false`
- **Отвергли:** `exists()` + `write_new` — `write_new` удаляет то, что стоит на пути
- **Риск:** —

### Ошибки и разборы

#### Поведение `write_new` записано по имени, а не по коду
- **Симптом:** в журнале 15.12: «`write_new` откажет и «Заменить файл» вернёт ошибку записи»
- **Причина:** `store_file::write_new` сначала делает `fs::remove_file`, потом `create_new` — повторная замена молча затирала копию
- **Исправление:** прочитал `store_file.rs:33` перед фиксом; тест проверяет сохранность первой копии, до фикса `left: "{ third"`, `right: "{ first"`

#### Хук очереди принял описание PR за запуск vitest
- **Симптом:** Refused: a cargo run holds the test queue now, and vitest beside it starves process spawning
- **Причина:** в `--body` команды `gh pr create` был текст `npx vitest run src/Shell.test.tsx`
- **Исправление:** описание в файл scratchpad и `--body-file`

### Проверка

- consent + layers (core): 30 + 24 passed
- vitest Shell.test.tsx: 116 / 116
- fmt, clippy -D warnings, tsc: чисто
- CI PR #123 (#123): Rust, UI, Docs — pass

### Коммиты

- `ed172e3` ✨ [#creation-cancel] Stop a creation from the stage ring — влито из main
- `ff4fd3a` 💄 [#creation-cancel] Stop a creation from the stopwatch of variant D — влито из main
- `b17c715` 🐛 [#damaged-settings-free-name] Keep earlier copies of damaged settings
- `d399f6f` 📝 [#damaged-settings-free-name] Add the session journal for December 15
- `41d3a6c` 🔀 Merge remote-tracking branch 'origin/main' into feat/creation-cancel — влито из main
- `80a28fd` 🔀 Merge pull request #122 from NichitaReznicenco/feat/creation-cancel — влито из main
- `a68f6d2` 🔀 Merge pull request #123 from NichitaReznicenco/fix/damaged-settings-free-name

### Ход сессии

1. **Разбор.** Хэндофф устарел: #120 и #121 влиты, CI `main` на `ba6fa5b` зелёный; 089 — тикет Никиты, оставлен ему.
2. **Правило.** Дима: журналы только через PR реализации — записано в память проекта.
3. **RED.** Тест трёх подряд замен упал: первая копия содержала `{ third`.
4. **GREEN.** `keep_damaged` с `create_new`; гейт тикета зелёный.
5. **PR.** #123 с фиксом и журналом 15.12, CI зелёный, влит `a68f6d2`.

## Дальше

### Открытые вопросы

- **Влитые ветки.** `fix/damaged-settings-free-name`, `fix/flaky-chat-sources-test`, `feat/damaged-settings-replaced-knowingly` и старые локальные ветки не удалены.
- **`docs/research/ui-redesign/`.** Не отслеживается; решения оставить или удалить нет.
- **Журнал этой сессии.** Не закоммичен — уйдёт в PR следующей реализации.

### Закрыто

- **Повторная замена повреждённого файла** (2026-12-15)
- **`main` после #120 и #121** (2026-12-15)
- **Ветки 088 и 090** (2026-12-15)

### Ссылки

- Тикет 088: `docs/issues/088-damaged-settings-replaced-knowingly.md`
- PR: `https://github.com/NichitaReznicenco/LivingDocs/pull/123`
