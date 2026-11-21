# Цитаты через ссылки Markdown находят своё место

**Дата:** 2026-11-21 · **Проект:** LivingDocs · main · Тикет 033 — done — aca3b6f, рефакторинг 298a6af · PR #19, #20 — слиты · PR #21 — триаж слит в main, 5f41acb

- **Коммиты:** 7 (с c28721a · без 2 чужих)
- **Файлы:** 10
- **Строки:** +1105 −21
- **cargo test --workspace:** 335 / 335 (0 failed, -j 1)
- **Тесты ядра на тикет:** +5 (analysis 47 → 49, open_document 10 → 13)
- **Полный прогон:** 3 запуска (2 остановлены из-за памяти на линковке)

## Итог

- Цитата блокнота, которая проходит через ссылку `[текст](адрес)` в файле `.md`, находится в своём файле: в отчёте анализа у пункта есть место со строками, модалка сноски чата отмечает фрагмент.
- Цитата с разделителем файла получает место в файле, который назван разделителем, а не в общей таблице «История» файла до него.
- Отмеченный фрагмент, который режет ссылку, отмечается вместе с ней целиком.
- Цитаты из PDF, из кода и цитаты, где адрес ссылки есть буквами (ссылка в инлайн-коде), находятся как раньше.
- `livingdocs.exe` для Stop-хука пересобран с `main` 5f41acb.

## Гайд

### Запуск

```bash
cargo test -p livingdocs-core --test analysis link
cargo test -p livingdocs-core --test open_document
bash ~/.claude/scripts/test-slot.sh -- cargo test --workspace -j 1
```

### Проверить по шагам

1. Новый анализ проекта: у пункта о шапке F-002 место в `docs/client/features/F-002-summary-and-discussion.md`, а не в конце F-001.
2. Сноска чата на строку заявки со ссылкой открывает модалку с отмеченной цитатой вместо «Файл изменился после синхронизации — фрагмент не найден».

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Место пункта анализа | цитата через ссылку — без места или в файле до разделителя | в файле цитаты с её строками |
| Модалка сноски чата | «Файл изменился после синхронизации» | фрагмент отмечен, ссылки целиком |

### Ограничения

- Ссылка-значок `[![подпись](картинка)](адрес)`: внешний адрес остаётся в сравнении.
- Ссылки вида `[текст][id]`, HTML-теги и ссылки, текст которых занимает несколько строк, не обрабатываются.

## Техника

### Что поменялось в коде

**Код**

- [изменено] Поиск цитаты `locate` — одна проекция файла по буквам и цифрам → для `.md` при промахе — вторая проекция без адресов ссылок, затем расширение до целых ссылок
- [новое] `markdown_links`, `widened`, `letters_and_digits_outside` — — → ссылки строки, расширение фрагмента, проекция с пропуском диапазонов
- [новое] `is_markdown` в `composer.rs` — только `is_pdf` → признак Markdown по расширению у `Piece`
- [рефакторинг] Адрес ссылки — группа regex, явный цикл проекции — `find("](")` с `expect`, сдвиг итератора в `filter` → `captures_iter`, цикл `for`
- [новое] 5 тестов через `analyze_project` и `open_citation` — — → место по тексту ссылки, кусок после разделителя, отметка ссылок, страж кода, страж адреса в инлайн-коде

### Как это работает

Поиск цитаты сравнивает только буквы и цифры: из файла строится проекция, у каждой буквы — её байтовый диапазон в исходнике, найденная подпоследовательность переводится обратно в границы `Found`. Блокнот цитирует Markdown отрисованным, и буквы адреса ссылки были в проекции файла, но не в цитате.

Для файла `.md` `locate` сначала ищет по полной проекции, как до тикета, и только при промахе строит вторую — без букв внутри адресов `(…)` ссылок и картинок. Найденный диапазон расширяется до границ ссылок, которые он режет; границы остаются байтами файла, поэтому `Found::lines`, места отчёта и модалка не менялись.

Разбивка цитаты по разделителям файлов в `Catalog::find` не тронута: кусок после разделителя теперь находится в названном файле, он длиннее куска до разделителя и ищется первым.

#### функция `locate` — `crates/livingdocs-core/src/document.rs`

```rust
fn locate(piece: &Piece, cited: &str) -> Option<(usize, usize)>
```

Строгий поиск первым, ослабленный — запасным: совпадение полной проекции требует букв, которые в файле есть буквально, поэтому ложным не бывает. Проекция без адресов строится только для `.md` и только при промахе.

Порядок появился по ревью: первая версия сразу убирала адреса, и цитата с адресом в инлайн-коде `` `[текст](адрес)` `` переставала находиться.

```rust
let (haystack, spans) = letters_and_digits(&piece.text);
let found = matched(&haystack, &spans, cited);
if !piece.markdown {
    return found;
}
let links = markdown_links(&piece.text);
let (start, end) = found.or_else(|| {
    let addresses: Vec<Range<usize>> = links.iter().map(|link| link.address.clone()).collect();
    let (haystack, spans) = letters_and_digits_outside(&piece.text, &addresses);
    matched(&haystack, &spans, cited)
})?;
Some(widened(start, end, &links))
```

#### функция `widened` — `crates/livingdocs-core/src/document.rs`

```rust
fn widened(mut start: usize, mut end: usize, links: &[Link]) -> (usize, usize)
```

Начало фрагмента стоит на первой букве, конец — исключающий, после последней буквы. Поэтому начало проверяется `contains`, а конец — строго внутри ссылки: фрагмент, который кончается прямо перед `[`, не расширяется.

```rust
for link in links {
    if link.whole.contains(&start) {
        start = link.whole.start;
    }
    if link.whole.start < end && end < link.whole.end {
        end = link.whole.end;
    }
}
(start, end)
```

#### функция `letters_and_digits_outside` — `crates/livingdocs-core/src/document.rs`

```rust
fn letters_and_digits_outside(text: &str, skipped: &[Range<usize>]) -> (Vec<char>, Vec<(usize, usize)>)
```

Один проход по символам и по упорядоченным диапазонам адресов через `Peekable::next_if`: O(символов + ссылок). `letters_and_digits` — тот же проход без диапазонов, для цитаты и путей разделителей.

```rust
for (at, ch) in text.char_indices() {
    while skipped.next_if(|range| range.end <= at).is_some() {}
    let is_skipped = skipped.peek().is_some_and(|range| range.contains(&at));
    if ch.is_alphanumeric() && !is_skipped {
        letters.push(ch.to_lowercase().next().unwrap_or(ch));
        spans.push((at, at + ch.len_utf8()));
    }
}
```

#### функция `markdown_links` — `crates/livingdocs-core/src/document.rs`

```rust
fn markdown_links(text: &str) -> Vec<Link>
```

Регулярное выражение `!?\[[^\]\n]*\](\([^)\n]*\))`: ссылка или картинка в одной строке, группа 1 — адрес в скобках. Вложенный значок `[![…](…)](…)` разбирается как внутренняя картинка, внешний адрес остаётся — записано в тикет для `/triage`.

```rust
MARKDOWN_LINK
    .captures_iter(text)
    .map(|link| Link {
        whole: link.get(0).expect("a match has its whole").range(),
        address: link.get(1).expect("a link has its address").range(),
    })
    .collect()
```

### Поиск цитаты в куске файла

```mermaid
flowchart LR
  Q[цитата] --> F["Catalog::find"]
  F --> P["find_part: файл, страница"]
  P --> L["locate"]:::touched
  L --> A["полная проекция"]
  L -->|".md, промах"| B["проекция без адресов"]:::touched
  A --> W["widened"]:::touched
  B --> W
  W --> R["Found: байты файла"]
  R --> AN["место в отчёте"]
  R --> M["модалка чата"]
  classDef touched stroke-width:2px
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/composer.rs` | +4 −0 | `is_markdown` рядом с `is_pdf` |
| `crates/livingdocs-core/src/document.rs` | +93 −20 | проекция без адресов ссылок для `.md`, расширение фрагмента до целых ссылок |
| `crates/livingdocs-core/tests/analysis.rs` | +73 −0 | места цитат через ссылки: по тексту ссылки и по куску после разделителя |
| `crates/livingdocs-core/tests/open_document.rs` | +65 −0 | отметка ссылок целиком, стражи для кода и адреса в инлайн-коде |
| `docs/how-it-works.md` | +1 −1 | адрес ссылки Markdown не входит в сравнение |
| `docs/issues/033-quote-across-markdown-links.md` (новый) | +73 −0 | захват, план, итоги ревью, закрытие |
| `docs/mismatches/2026-11-21-0117.json` (новый) | +275 −0 | отчёт анализа до сессии, не коммитится |
| `docs/mismatches/2026-11-21-0117.md` (новый) | +114 −0 | отчёт анализа до сессии, не коммитится |
| `docs/mismatches/2026-11-21-1106.json` (новый) | +291 −0 | отчёт анализа до сессии, не коммитится; на нём найден баг тикета |
| `docs/mismatches/2026-11-21-1106.md` (новый) | +116 −0 | отчёт анализа до сессии, не коммитится |

### Решения

#### Сначала полная проекция, потом без адресов
- **Почему:** цитаты без ссылок и с адресом буквами находятся ровно как до тикета
- **Отвергли:** сразу убирать адреса — регресс для ссылок в инлайн-коде и блоках кода `.md`, найден ревью
- **Риск:** —

#### Markdown — по расширению `.md`
- **Почему:** то же правило, что у компоновщика; в коде `](` — обычный текст
- **Отвергли:** правило для всех файлов — ломало бы цитаты кода с `[{text}]({url})`
- **Риск:** —

#### Ветка тикета от непослитого триажа
- **Почему:** тикет 033 был только на `docs/triage-report-findings`
- **Отвергли:** копия тикета на ветке от `main` — конфликт по файлу при слиянии триажа
- **Риск (закрыт):** PR содержал коммит триажа до его слияния

### Ошибки и разборы

#### Полный прогон гаснет на линковке
- **Симптом:** process didn't exit successfully: rustc.exe … (exit code: 0xc0000142, STATUS_DLL_INIT_FAILED); linking with `link.exe` failed: exit code: 0xc0000142
- **Причина:** 6 ГБ памяти, параллельные `rustc`/`link.exe` на ~20 тестовых бинарях; Claude Code гасит фоновую задачу при нехватке памяти, пока сессия простаивает
- **Исправление:** `cargo test --workspace -j 1` через очередь — 335/0
- **Урок:** на этой машине финальный полный прогон — с `-j 1`; оборванный прогон не перезапускать без вопроса

### Проверка

- cargo test --workspace (до правки по ревью, -j 2): 334 / 0
- cargo test --workspace (после правки по ревью, -j 1): 335 / 0
- analysis / chat / open_document (после рефакторинга 298a6af): 49 / 8 / 13
- cargo fmt --check, clippy -D warnings: чисто
- /review Standards + Spec (sonnet): 1 регресс исправлен, 1 в триаж

После рефакторинга полный прогон — в CI PR; локально только тесты затронутых модулей.

### Коммиты

- `643449d` 📝 [#triage-report-findings] Triage the review findings on the saved mismatch reports — влито из main
- `74360f6` 🔀 Merge pull request #18 from NichitaReznicenco/docs/triage-report-findings — влито из main
- `f5cf9d4` 📝 [#quote-across-markdown-links] Claim the quote across markdown links ticket
- `aca3b6f` 🐛 [#quote-across-markdown-links] Find quotes that run across Markdown links
- `298a6af` ♻️ [#quote-across-markdown-links] Take the link address from a regex group
- `58bc96f` 📝 [#quote-across-markdown-links] Close the quote across markdown links ticket
- `469e12e` 🔀 Merge pull request #19 from NichitaReznicenco/fix/quote-across-markdown-links
- `f3898f3` 🔀 Merge pull request #20 from NichitaReznicenco/fix/quote-across-markdown-links
- `5f41acb` 🔀 Merge pull request #21 from NichitaReznicenco/docs/triage-report-findings

### Ход сессии

1. **Тикет.** 033 нашёлся только на ветке триажа; ветка `fix/quote-across-markdown-links` от `643449d` в отдельном worktree, захват и draft PR.
2. **RED.** Три теста упали как ожидалось: `places` пустой, место в `F-001.md` строка 9, модалка без отметки; страж кода зелёный.
3. **GREEN.** Проекция без адресов ссылок и расширение фрагмента; затронутые модули и полный прогон 334/0.
4. **Ревью.** `/review` по двум осям: Spec нашла регресс для адреса в инлайн-коде — тест RED, порядок «полная проекция, затем без адресов»; значок — в Comments тикета.
5. **Память машины.** Повторный полный прогон дважды гаснет на линковке; `-j 1` проходит 335/0.
6. **Завершение.** Коммиты 🐛, ♻️, 📝; PR слиты, `main` подтянут, `livingdocs.exe` пересобран, worktree убраны.

## Дальше

### Открытые вопросы

- **Ссылка-значок в цитате.** `[![подпись](картинка)](адрес)` — внешний адрес остаётся в сравнении; кандидат для `/triage`, записан в тикете 033.
- **Тикеты 034–036 из триажа.** Коммит отчёта и незакоммиченные правки, висящие номера сносок в `.md`, места по слоям пары.

### Ссылки

- Тикет: `docs/issues/033-quote-across-markdown-links.md`
- Spec: `docs/specs/mismatch-analysis.md`
