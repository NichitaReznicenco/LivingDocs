# Проверки на GitHub Actions (тикет 011) и разбивка 011–016

**Дата:** 2026-11-09 · **Проект:** LivingDocs · main · main @ da40edb — запушен, CI success · issues/011-ci.md — done · issues/012–016 — созданы, ready-for-agent · ci/011-github-actions, ci/011-red-check · worktree D:\LivingDocs-011 — удалены

- **Коммиты:** 1 (с 0e427b8)
- **Файлы:** 2
- **Строки:** +47 −0
- **CI на main:** ≈5 мин (прогон 42689828295: rust и ui success)
- **Тикеты:** +6 (011–016)

## Итог

- Каждый push в `main` и каждый pull request прогоняет на Windows `cargo fmt --check`, clippy с `-D warnings`, `cargo test --workspace`, `tsc` и vitest.
- Красный прогон доказан: ветка с нарушением rustfmt упала на шаге fmt, clippy и тесты пропущены, UI-job зелёный.
- README показывает бейдж статуса `main` («CI - passing»).
- План доработки разложен на тикеты 011–016; 011 закрыт, 015 ждёт 013, остальные свободны.

## Гайд

### Запуск

```bash
https://github.com/NichitaReznicenco/LivingDocs/actions
```

### Проверить по шагам

1. Открыть pull request в `main` — через несколько минут у него появятся два статуса: «Rust (fmt, clippy, test)» и «UI (tsc, vitest)».
2. Новый push в ту же ветку отменяет устаревший прогон.

### Ограничения

- Push веток в `main` без PR проверяется только после попадания в `main`.
- Release-сборки (`tauri build`) в CI нет.
- Изменение `.github/workflows/` требует у PAT права «Workflows: Read and write».

## Техника

### Что поменялось в коде

**Архитектура**

- [изменено] README — без статуса → бейдж CI для `main`

**Код**

- [новое] Workflow `CI` — проверки только локально → два job на `windows-latest` на push в `main` и pull request

### Как это работает

Workflow разделён на два параллельных job: `rust` (fmt → clippy → test) и `ui` (`npm ci` → `tsc --noEmit` → vitest). Порядок в `rust` — от дешёвого к дорогому: ошибка форматирования валит job за секунды, не дожидаясь компиляции.

Раннер Windows: часть тестов ядра и приложения под `cfg(windows)`, а git-идентичность тесты задают сами во временных репозиториях, так что окружение CI ничего не настраивает. Кэш cargo (`Swatinem/rust-cache`) и npm сокращают повторные прогоны; первый прогон на `main` занял около 5 минут.

### Файлы

| Файл | ± | Что изменено |
|---|---|---|
| `.github/workflows/ci.yml` (новый) | +45 −0 | workflow: триггеры, права read-only, concurrency, job rust и ui |
| `README.md` | +2 −0 | бейдж статуса CI |

### Решения

#### Сторонние actions по SHA, официальные по major-тегу
- **Почему:** SHA фиксирует код `dtolnay/rust-toolchain` и `Swatinem/rust-cache`; версии и SHA сверены по API GitHub, а не по памяти
- **Отвергли:** все actions по тегам
- **Риск:** SHA нужно обновлять вручную

#### Тулчейн `stable` без `rust-toolchain.toml`
- **Почему:** локально пиннинга тоже нет; CI проверяет то же, что разработчик
- **Отвергли:** пиннинг версии Rust в репозитории
- **Риск:** новый stable может принести новые предупреждения clippy и покрасить `main`

#### RED-проверка на временной ветке
- **Почему:** история `main` без пары «поломка + revert»
- **Отвергли:** коммит и revert в рабочей ветке
- **Риск (закрыт):** —

#### Прогоны через публичный API вместо `gh`
- **Почему:** `gh` на машине нет, репозиторий публичный
- **Отвергли:** установка `gh` и вход
- **Риск:** лимит 60 запросов в час без токена

### Проверка

- CI на ci/011-github-actions (прогон 42688711704): rust success, ui success
- CI на ci/011-red-check (прогон 42688860754 (ожидаемо красный)): rust failure на `cargo fmt --check`, ui success
- CI на main (прогон 42689828295, da40edb): rust success, ui success
- Бейдж README (main): «CI - passing»

Падающий тест как причина красного прогона отдельно не проверялся: тот же механизм ненулевого кода шага, что у fmt.

### Коммиты

- `da40edb` Run fmt, clippy and tests on GitHub Actions

### Ход сессии

1. **Разбивка.** `/to-tickets`: 011 CI, 012 привязка блокнота к Google-аккаунту, 013 инфографика после перезапуска, 014 окно без тихих сбоев, 015 подкаст по кнопке (ждёт 013), 016 вывод `sync` в release.
2. **План.** «План» в тикете 011; решено смотреть прогоны через публичный API и делать RED-проверку временной веткой.
3. **Версии.** Актуальные версии `actions/checkout` v7, `actions/setup-node` v7, `rust-cache` v2.9.3 и SHA ветки `stable` у `rust-toolchain` сверены по API GitHub.
4. **Push.** GitHub отклонил push workflow: у PAT нет права Workflows; после «+ Add permissions» → Workflows: Read and write push прошёл.
5. **Проверка.** PR основной ветки — зелёный; черновой PR с нарушением rustfmt — красный на fmt; временная ветка удалена.
6. **Слияние.** Fast-forward `main` до da40edb, push, прогон на `main` зелёный; worktree и ветка удалены.

## Дальше

### Открытые вопросы

- **Следующий тикет.** Свободны 012, 013, 014, 016; 012 меняет термин «Манифест» — перед ним `/grill-with-docs`.
- **Обновление SHA actions.** Сторонние actions зафиксированы по SHA вручную; Dependabot для `github-actions` не настроен.
- **Осмотр release-окна.** По-прежнему не выполнен: запуск release-exe и установщика за пользователем.

### Ссылки

- Тикет: `~/.claude-workspace/D--LivingDocs/issues/011-ci.md`
- Workflow: `.github/workflows/ci.yml`
- Тикеты 012–016: `~/.claude-workspace/D--LivingDocs/issues/`
