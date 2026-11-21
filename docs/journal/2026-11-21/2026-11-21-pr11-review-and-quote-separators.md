# Слияние PR #11 и места для цитат с разделителями файлов

**Дата:** 2026-11-21 · **Проект:** LivingDocs · PR #11 — слит merge-коммитом d641509 · fix/analysis-label-and-places — запушена, PR открывает пользователь · fix/docs-drift — запушена 8689d78, PR не открыт

- **Коммиты:** 12 (с 9406bd5)
- **Файлы:** 44
- **Строки:** +2328 −769
- **cargo test --workspace:** 310 → 318 (0 failed)
- **npm test:** 104 / 104
- **Места на обеих сторонах:** 7 из 8 → 8 из 8 (живой анализ LivingDocs)
- **Живой анализ:** 203 с (синхронизация 83 с — ушёл изменённый код)

## Итог

- PR #11 «Анализ несоответствий» прошёл ревью по осям Standards и Spec, перебазирован на `main`, перенумерован и слит merge-коммитом `d641509`.
- Анализ не задаёт вопрос паре, у которой пакет не собрался при синхронизации, и называет пакет и причину; предупреждения синхронизации попадают в отчёт.
- После нового анализа старый «Последний отчёт» в чате пропадает.
- Цитата блокнота с разделителем `=== файл: <путь> ===` находит своё место: у пункта о консольной синхронизации появились строки `src-tauri`.
- Метка противоречия — «Слои говорят разное», годится для пары без кода.
- Находки ревью, отложенные на потом, оформлены тикетами 031 и 032; правки README и CONTEXT — веткой `fix/docs-drift`.

## Гайд

### Запуск

```bash
cargo test -p livingdocs-core --test analysis
notebooklm.exe auth check --test
```

### Что изменилось в поведении

| Где | Было | Стало |
|---|---|---|
| Пара со сбоем пакета | спрашивалась по старой версии или «не проверена: нет <слой>» | не спрашивается: «не проверена: пакет «X» не собран — причина» |
| Шапка отчёта | предупреждений синхронизации нет | раздел «Предупреждения синхронизации» |
| Цитата с разделителем файла | место не находилось | место в файле, который назван разделителем |
| Метка противоречия | «Документация и код говорят разное» | «Слои говорят разное» |

### Ограничения

- Разделитель, обрезанный на краю цитаты, по-прежнему мешает поиску места.
- Ссылка блокнота с пустым `cited_text` местом не становится.

## Техника

### Что поменялось в коде

**Архитектура**

- [новое] Состояние пары `PairState::PackageFailed` — сбой пакета не виден анализу → `package_failed` в JSON отчёта с пакетом и причиной
- [новое] `MismatchReport.warnings` — — → предупреждения синхронизации; старые отчёты читаются без поля
- [новое] Тикеты 031 и 032 — находки Spec 3–6 без тикетов → хвост ответа и язык; исход анализа после перезагрузки и смена папки

**Код**

- [изменено] `Catalog::find` — цитата ищется целиком в каждом файле → целиком, затем по кускам между разделителями в названных файлах
- [рефакторинг] Разделитель файла пакета — `format!` в компоновщике и отдельный текст в разборе → константы `SEPARATOR_*` и функция `separator` в `composer`
- [изменено] Метка `MismatchKind::Contradiction` — «Документация и код говорят разное» → «Слои говорят разное»

### Как это работает

Анализ теперь читает итог своей синхронизации: `synced` возвращает `SyncSummary` вместе с манифестом. `Pair::sources` сначала смотрит, нет ли среди пакетов слоёв пары `PackageStatus::Failed`, и только потом — есть ли у слоёв источники. Предупреждения пакетов (`PackageSummary.warnings`) становятся `SyncWarning` в отчёте.

Места терялись не из-за поиска по краям: компоновщик ставит перед каждым файлом пакета строку-разделитель, а блокнот цитирует пакет как есть. Живой вопрос пары «заказчик ↔ код» показал это на сырых ссылках [11] и [12]. `Catalog::find` ищет цитату целиком, как раньше, а не найдя — режет её по разделителям и ищет куски в названных файлах и страницах, от длинного к короткому.

Поиск цитаты общий для анализа, сносок чата и модалки, поэтому исправление действует во всех трёх местах.

#### функция `Catalog::find` — `crates/livingdocs-core/src/document.rs`

```rust
pub(crate) fn find(&self, package: &str, cited_text: &str) -> Result<Option<Found>, SyncError>
```

Сначала вся цитата, без учёта разделителей: так находится цитата кода, который сам пишет `=== файл: {path} ===`, — без этого шага её литерал принимался за разделитель.

Куски короче `MIN_PART_CHARS` (20 букв и цифр) не ищутся: обрывок вроде `}` или «ok;» перед разделителем находился бы в чужом файле, когда названный файл изменился.

```rust
if let Some(found) = self.find_part(package, &whole)? {
    return Ok(Some(found));
}
let mut parts: Vec<(usize, QuotedPart)> = quoted_parts(cited_text)
    .into_iter()
    .map(|part| (letters_and_digits(part.text).0.len(), part))
    .filter(|(weight, _)| *weight >= MIN_PART_CHARS)
    .collect();
parts.sort_by_key(|(weight, _)| std::cmp::Reverse(*weight));
for (_, part) in &parts {
    if let Some(found) = self.find_part(package, part)? {
        return Ok(Some(found));
    }
}
Ok(None)
```

#### функция `Pair::failed_package` — `crates/livingdocs-core/src/analysis.rs`

```rust
fn failed_package(&self, summary: &SyncSummary) -> Option<PairState>
```

Пакет, не собравшийся в этой синхронизации, оставляет в блокноте старую версию или ничего. Вопрос по такой паре дал бы ответ по устаревшим источникам, поэтому пара не задаётся и получает причину из итога синхронизации.

```rust
[self.left, self.right].into_iter().find_map(|layer| {
    summary
        .packages
        .iter()
        .find_map(|package| match &package.status {
            PackageStatus::Failed { reason } if Layer::of(&package.name) == Some(layer) => {
                Some(PairState::PackageFailed {
                    layer,
                    package: package.name.clone(),
                    reason: reason.clone(),
                })
            }
            _ => None,
        })
})
```

### Ветки сессии

```mermaid
gitGraph
  commit id: "9a09e20"
  branch feat/mismatch-analysis
  commit id: "rebase, renumber"
  commit id: "7fb1c4f fix"
  commit id: "fa0ca9a docs"
  checkout main
  merge feat/mismatch-analysis id: "d641509"
  branch fix/analysis-label-and-places
  commit id: "b9766dc fix"
  commit id: "5b50e8d refactor"
  checkout main
  branch fix/docs-drift
  commit id: "8689d78"
```

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `crates/livingdocs-core/src/analysis.rs` | +87 −18 | итог синхронизации в анализе, `PackageFailed`, `SyncWarning`, новая метка противоречия |
| `crates/livingdocs-core/src/composer.rs` | +20 −6 | разделитель файла пакета в константах и одной функции |
| `crates/livingdocs-core/src/document.rs` | +92 −5 | поиск цитаты по кускам между разделителями файлов |
| `crates/livingdocs-core/src/report_files.rs` | +11 −0 | раздел предупреждений и строка несобранного пакета в Markdown |
| `crates/livingdocs-core/tests/analysis.rs` | +364 −10 | тесты несобранного пакета, предупреждений, метки и цитат с разделителями |
| `docs/adr/0005-mismatch-report-from-citations.md` (новый) | +17 −0 | номер вместо заглушки |
| `docs/adr/NNNN-mismatch-report-from-citations.md` | +0 −17 | переименован в 0005 |
| `docs/architecture.md` | +2 −1 | модуль `consent` и команды согласия |
| `docs/how-it-works.md` | +1 −1 | ссылка на ADR 0005 после перенумерации |
| `docs/issues/021-ask-limited-to-sources.md` (новый) | +41 −0 | номер вместо заглушки, ссылка без `.md` поправлена вручную |
| `docs/issues/022-upload-consent.md` (новый) | +67 −0 | номер вместо заглушки |
| `docs/issues/023-client-docs-package.md` (новый) | +72 −0 | номер вместо заглушки |
| `docs/issues/024-mismatch-report-tracer.md` (новый) | +96 −0 | номер вместо заглушки, ссылки без `.md` поправлены вручную |
| `docs/issues/025-client-pdf.md` (новый) | +74 −0 | номер вместо заглушки |
| `docs/issues/026-mismatch-report-files-and-progress.md` (новый) | +81 −0 | номер вместо заглушки |
| `docs/issues/027-mismatch-analysis-live-check.md` (новый) | +50 −0 | номер вместо заглушки |
| `docs/issues/028-renumber-dependency-order.md` (новый) | +30 −0 | номер вместо заглушки |
| `docs/issues/029-pdf-reader-followups.md` (новый) | +119 −0 | номер вместо заглушки |
| `docs/issues/030-analysis-label-and-places.md` (новый) | +99 −0 | план, причина по сырым ссылкам, итог ревью и живого повтора, `done` |
| `docs/issues/031-analysis-answer-tail-and-language.md` (новый) | +57 −0 | тикет: хвост ответа и язык |
| `docs/issues/032-analysis-state-per-project.md` (новый) | +58 −0 | тикет: исход анализа после перезагрузки и смена папки |
| `docs/issues/NNN-analysis-label-and-places.md` | +0 −63 | переименован в 030 |
| `docs/issues/NNN-ask-limited-to-sources.md` | +0 −41 | переименован в 021 |
| `docs/issues/NNN-client-docs-package.md` | +0 −72 | переименован в 023 |
| `docs/issues/NNN-client-pdf.md` | +0 −74 | переименован в 025 |
| `docs/issues/NNN-mismatch-analysis-live-check.md` | +0 −50 | переименован в 027 |
| `docs/issues/NNN-mismatch-report-files-and-progress.md` | +0 −81 | переименован в 026 |
| `docs/issues/NNN-mismatch-report-tracer.md` | +0 −96 | переименован в 024 |
| `docs/issues/NNN-pdf-reader-followups.md` | +0 −119 | переименован в 029 |
| `docs/issues/NNN-renumber-dependency-order.md` | +0 −30 | переименован в 028 |
| `docs/issues/NNN-upload-consent.md` | +0 −67 | переименован в 022 |
| `docs/journal/2026-11-11/2026-11-11-client-requests-flow-setup.html` | +1 −1 | меню журналов после rebase |
| `docs/journal/2026-11-11/2026-11-11-redact-short-passwords.html` | +1 −1 | меню журналов после rebase |
| `docs/specs/mismatch-analysis.md` | +5 −5 | тикеты 029–032 в статусе, история 37 с новой меткой |
| `docs/user-guide.md` | +1 −1 | новая метка противоречия |
| `src/App.css` | +2 −1 | список предупреждений в карточке |
| `src/ChatPanel.test.tsx` | +50 −0 | тесты карточки со сбоем пакета и смены отчёта |
| `src/ChatPanel.tsx` | +24 −6 | строка несобранного пакета, предупреждения в карточке, старый отчёт пропадает после анализа, термин в пустом чате |
| `src/api.ts` | +9 −2 | типы `package_failed` и `SyncWarning` |
| `src/kinds.ts` | +1 −1 | подпись вида «Слои говорят разное» |
| `docs/mismatches/2026-11-21-0117.json` (новый) | +275 −0 | отчёт утреннего живого анализа, не коммитится |
| `docs/mismatches/2026-11-21-0117.md` (новый) | +114 −0 | отчёт утреннего живого анализа, не коммитится |
| `docs/mismatches/2026-11-21-1106.json` (новый) | +291 −0 | отчёт живого повтора после исправления, не коммитится |
| `docs/mismatches/2026-11-21-1106.md` (новый) | +116 −0 | отчёт живого повтора после исправления, не коммитится |

### Решения

#### Пара с несобранным пакетом не спрашивается
- **Почему:** в блокноте старая версия пакета или ничего — ответ был бы по устаревшим источникам
- **Отвергли:** спросить с пометкой; остановить весь анализ
- **Риск:** —

#### Цитата сначала целиком, потом по разделителям
- **Почему:** сохраняет прежнее поведение как частный случай; цитата кода, пишущего разделитель, не ломается
- **Отвергли:** сразу резать по разделителям — так сделал первый вариант, ревью нашло регрессию
- **Риск:** —

#### Журналы не перенумеровываются
- **Почему:** журнал — запись того, как было; рендер строит таблицу файлов из `.facts.json` с историческими путями
- **Отвергли:** переписать `NNN-…` и в JSON журналов — дало дубли строк в таблицах файлов
- **Риск:** —

#### `architecture.md` — в PR #11, а не в `fix/docs-drift`
- **Почему:** модуля `consent` в `main` ещё не было
- **Отвергли:** одна ветка документации от `main`
- **Риск:** —

#### Сбой анализа хранится в памяти `AppState` (тикет 032)
- **Почему:** успешный анализ оставляет файл, сбой — нет; после перезапуска приложения его видеть не нужно
- **Отвергли:** писать сбой в `docs/mismatches/`
- **Риск:** —

### Ошибки и разборы

#### Хук держит exe во время сборки
- **Симптом:** error: failed to remove file `D:\LivingDocs\target\debug\livingdocs.exe`
- **Причина:** фоновая сборка переживала конец хода, Stop-хук запускал `livingdocs.exe sync`
- **Исправление:** ждать, пока не останется `livingdocs.exe`, и собирать на переднем плане того же хода
- **Урок:** записано в память `stop-hook-syncs-every-turn`

#### Падения vitest под нагрузкой
- **Симптом:** Tests  11 failed | 93 passed (104)
- **Причина:** `npm test` шёл параллельно с `cargo test --workspace`
- **Исправление:** перепрогон в тишине: 104/104

#### Тест с невозможной фикстурой
- **Симптом:** left: "…Не проверена: пакет «Документация заказчика» не собран…" без раздела предупреждений
- **Причина:** битый файл и PDF без текста лежали в одном пакете; компоновщик бросает пакет на первом нечитаемом файле
- **Исправление:** сбой и предупреждение разнесены по разным слоям

#### Тест ревью, зелёный на старом коде
- **Симптом:** line_from: 1, line_to: 3 против ожидания 1–4
- **Причина:** место кончается на последней букве или цифре, а строка 4 — одна `}`; фикстура не воспроизводила находку
- **Исправление:** новая фикстура, RED доказан отключением поиска целиком
- **Урок:** регрессионный тест проверять на коде без исправления

#### Окно убито нехваткой памяти
- **Симптом:** stopped because the system is running low on memory
- **Причина:** 6 ГБ RAM: `tauri dev` и WebView2 в фоне, пока сессия простаивала
- **Исправление:** запуск окна и анализ одной серией вызовов без паузы

#### Вход в Gemini истёк дважды
- **Симптом:** Блокнот недоступен: вход в Gemini Notebook истёк или не выполнен
- **Причина:** у профиля нет master token, вход держится часы
- **Исправление:** `notebooklm login --browser chrome`
- **Урок:** `auth check --test` — перед тяжёлым живым шагом

### Проверка

- cargo test --workspace (fix/analysis-label-and-places): 318 / 0
- npm test: 104 / 104
- cargo fmt --check, clippy -D warnings, tsc --noEmit: exit 0
- renumber --check: номера в порядке
- /review Standards + Spec (PR #11): 2 Important исправлены, остальное — тикеты 031, 032
- /code-review medium (тикет 030): 5 из 9 исправлены, 3 отклонены, 1 — ♻️
- Живой анализ: 8 из 8 пунктов с местами обеих сторон

CI GitHub Actions на PR #11 — зелёный со слов пользователя; на ветке тикета 030 не проверялся.

### Коммиты

- `abac210` 📝 [#mismatch-analysis] Re-render the journal navigation after the rebase on main
- `c432a8e` 📝 [#mismatch-analysis] Number the mismatch analysis tickets and ADR
- `7fb1c4f` 🐛 [#mismatch-analysis] Keep pairs with an unbuilt package out of the analysis
- `8ef21fc` 💄 [#mismatch-analysis] Word the empty chat with the glossary term
- `e916e2a` 📝 [#mismatch-analysis] List the follow-up tickets in the mismatch analysis spec
- `440749c` 📝 [#mismatch-analysis] Describe the upload consent module in the architecture
- `fa0ca9a` 📝 [#mismatch-analysis] Triage the analysis review findings left for later
- `d641509` 🔀 Merge pull request #11 from NichitaReznicenco/feat/mismatch-analysis
- `a6bf4ae` 📝 [#analysis-label-and-places] Claim the analysis label and places ticket
- `b9766dc` 🐛 [#analysis-label-and-places] Place quotes that carry package file separators
- `5b50e8d` ♻️ [#analysis-label-and-places] Write the package file separator in one place
- `8eaffa1` 📝 [#analysis-label-and-places] Close the analysis label and places ticket

### Ход сессии

1. **Ревью PR #11.** Две оси на Opus; две важные находки Spec подтверждены по коду и исправлены по TDD.
2. **Rebase и номера.** Ветка поставлена на `main` с PR #10; тикеты 021–030 и ADR 0005 получили номера, журналы оставлены с заглушками.
3. **Слияние.** PR #11 слит merge-коммитом; `livingdocs.exe` пересобран на `main`.
4. **Триаж.** Находки Spec 3–6 — тикеты 031 и 032; `architecture.md` — в PR #11; README и CONTEXT — ветка `fix/docs-drift`.
5. **Тикет 030.** Сырые ссылки живого вопроса показали разделители в цитатах; RED на живых цитатах, исправление поиска и метки.
6. **Ревью и живой повтор.** `/code-review medium` нашёл регрессию собственного исправления; повтор анализа дал места у всех 8 пунктов.

## Дальше

### Открытые вопросы

- **PR тикета 030.** Ветка `fix/analysis-label-and-places` запушена (`8eaffa1`); PR открыть, перевести в Ready, слить merge-коммитом; CI не проверен.
- **PR `fix/docs-drift`.** README про видео и пометки «не реализован» в CONTEXT; ветка запушена, PR не открыт.
- **Правило «1 тикет — 1 PR».** Правка `CONTRIBUTING.md` в `D:\LivingDocs-ticket-per-pr` не закоммичена; ветка от старого `main`, нужен rebase.
- **Следующие тикеты.** 031 — после слияния 030; 032 свободен; 012, 016 — `ready-for-agent`; 019 — `needs-triage`.
- **Обрезанный разделитель в цитате.** Разделитель на краю цитаты мешает поиску места; вживую не встречался.
- **Хук и сборка делят один exe.** Stop-хук запускает тот же `target/debug/livingdocs.exe`, что перелинковывает cargo; копия exe для хука сняла бы гонку.

### Закрыто

- **Следующий тикет** (2026-11-21)
- **Пара при сбое пакета** (2026-11-16)

### Ссылки

- Тикет: `docs/issues/030-analysis-label-and-places.md`
- Тикет: `docs/issues/031-analysis-answer-tail-and-language.md`
- Тикет: `docs/issues/032-analysis-state-per-project.md`
- Spec: `docs/specs/mismatch-analysis.md`
- Отчёт: `docs/mismatches/2026-11-21-1106.md`
