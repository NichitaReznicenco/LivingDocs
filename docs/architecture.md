# Архитектура

## Слои

```
src/ (React)            окно: три колонки — проект и файлы · чат · медиа
   │  invoke(...)       IPC Tauri, ошибки — { kind, message }
src-tauri/ (Tauri 2)    команды окна, настройки, режим `sync` без окна, блокировки
   │  вызовы функций
crates/livingdocs-core  компоновщик, манифест, синхронизация, чат, медиа
   │  trait NotebookProvider
провайдеры              NotebookLmProvider (CLI notebooklm-py) · FakeProvider (память)
```

Ядро ничего не знает о Tauri, а Tauri-слой — о протоколе блокнота. Окно знает только команды и их JSON.

## Ядро: `crates/livingdocs-core`

| Модуль | Отвечает за |
|---|---|
| `composer` | Каталог пакетов: что брать из репозитория (документация, описание проекта из `docs/*.md`, документация заказчика из `docs/client/` — `.md` и PDF без одноимённого `.md`, документы процесса из `docs/`, код), порядок, деление на части, предупреждения о пропущенных PDF |
| `pdf` | Текст PDF по страницам через `pdf-extract`; PDF без текста и паника разбора — пропуск, а не сбой |
| `pdf_child` | Чтение одного PDF в дочернем `livingdocs.exe pdf-pages`: Job Object с лимитом памяти, таймаут на файл; таймаут, урезанный общим сроком сборки, — «время вышло», а не вина файла |
| `pdf_refusals` | Кэш отказов по SHA-256 содержимого PDF вместе с версией приложения и лимитами читателя: отказ по вине файла (нет текста, раздувание, цикл, больше 1000 страниц, исчерпал память, полный таймаут) не запускает ребёнка, пока файл не изменится |
| `package` | Шапка пакета, `content_hash` тела (SHA-256 без шапки), вид пакета `PackageKind` (документация, документация заказчика, код) по его имени |
| `secrets` | Вырезание строк, похожих на секреты |
| `git` | HEAD, метка коммита для набора файлов, корень репозитория |
| `manifest` | `FileManifestStore`: манифест проекта (`<sha256 пути>.json`), атомарная запись через rename |
| `sync` | `sync_project`, свежесть блокнота, `project_files` — список пакетов с файлами для окна |
| `reconcile` | Сверка манифеста с живыми источниками и запись изменений по одной |
| `chat` | Вопрос блокноту, сопоставление цитат с пакетами по манифесту, вид каждой цитаты, файл и страница цитаты из PDF заказчика |
| `analysis` | `analyze_project`: синхронизация, вопрос на каждую пару слоёв с источниками только этой пары, нарезка ответа на пункты, места `путь:с-по` по сноскам; шаги `AnalysisStep` колбэком, ошибка `AnalysisError` с шагом |
| `report_files` | Отчёт в `docs/mismatches/`: `.md` и `.json` атомарной парой, суффикс при занятом имени; `latest_report` — новейший по минуте и суффиксу |
| `document` | Открытие файла проекта с отмеченной цитатой, PDF — страницей с цитатой; каталог файлов пакетов и нечёткий поиск цитаты (в PDF — постранично), общий с чатом и анализом; страницы PDF каталог берёт из сборки, без второго чтения |
| `media` | `MediaStore` и `project_media(kind)`: генерация во временный файл, переименование при успехе |
| `provider` | Трейты `NotebookProvider` и `MediaGenerator`, `MediaKind`, `ProviderError` |
| `notebooklm_provider` | CLI-адаптер: аргументы, разбор JSON-ответов, классификация ошибок |
| `fake_provider` | Блокнот в памяти, журнал записей для тестов, заготовленные медиа |
| `store_file` | Имена файлов по ключу проекта |

### Шов `NotebookProvider`

```rust
trait NotebookProvider: Send + Sync {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError>;
    fn add_source(&self, notebook: &NotebookId, title: &str, content: &str) -> Result<SourceId, ProviderError>;
    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError>;
    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError>;
    fn ask(&self, notebook: &NotebookId, question: &str, sources: &[SourceId]) -> Result<Answer, ProviderError>;
    fn media(&self) -> Option<&dyn MediaGenerator> { None }
}

trait MediaGenerator {
    fn generate(&self, kind: MediaKind, notebook: &NotebookId, destination: &Path) -> Result<(), ProviderError>;
}
```

Методы блокирующие: реальный провайдер ждёт дочерний процесс. Tauri-команды поэтому вызывают ядро через `spawn_blocking`.

### CLI-адаптер `notebooklm-py`

- Длинный текст источника и вопрос передаются через stdin, а не argv: так обходится лимит длины командной строки, и вопрос, начинающийся с `-`, не принимается за опцию. stdin пишется из отдельного потока, чтобы заполненный pipe не подвесил процесс.
- Для Python принудительно включён UTF-8 (`PYTHONUTF8`, `PYTHONIOENCODING`). На Windows дочерний процесс запускается без консольного окна (`CREATE_NO_WINDOW`).
- Ответ — всегда JSON на stdout. Конверт `{error: true, code}` разбирается в `ProviderError`: `AUTH_*` → `AuthRequired`, `NETWORK_ERROR` → `Network`, `RATE_LIMITED` → `RateLimited`, «not found» → `NotebookNotFound` или `SourceNotFound`, остальное → `Failed` с текстом.
- Медиа запускается без `--wait` и ждётся отдельной командой `artifact wait --timeout N`. У каждого шага свой бюджет времени. Ответ `{"status":"timeout"}` превращается в `MediaTimedOut { kind, minutes }` с понятным текстом.
- Параметры каждого вида медиа описывает `MediaRecipe`: слово CLI (`infographic`, `audio`), бриф, опции, бюджет ожидания, формулировка ошибки.

## Приложение: `src-tauri`

| Файл | Отвечает за |
|---|---|
| `lib.rs` | Запуск: окно или `sync` без окна; регистрация команд |
| `cli.rs` | Разбор аргументов: `sync <папка>`, иначе окно |
| `commands.rs` | `AppState` и команды: `sync`, `ask`, `analyze`, `analysis_state`, `latest_report`, `infographic`, `podcast`, `video`, `media_state`, `project_files`, `notebook_freshness`, `last_background_sync`, `media_supported`, `get_settings`/`save_settings` |
| `settings.rs` | `settings.json`: провайдер и путь к `notebooklm.exe` |
| `background.rs` | Итог фоновой синхронизации на диске, коды выхода |

Ключевые инварианты `AppState`:

- **Провайдер читается заново на каждый вызов**: смена в настройках действует со следующей операции, без перезапуска.
- **Своя папка на провайдера**: `manifests/<провайдер>`, `media/<провайдер>`, `background/<провайдер>`. id фейкового блокнота никогда не попадёт в манифест настоящего.
- **Одна синхронизация на машину**: файловая блокировка `sync.lock` общая для окна, хука и анализа несоответствий. Анализ держит её от синхронизации до последнего ответа. Окно получает отказ сразу («Синхронизация или анализ уже идут»), хук ждёт.
- **Шаг анализа в памяти**: `analysis` хранит проект и шаг идущего анализа словами. `analysis_state` отдаёт шаг окну только для своего проекта, поэтому шаг виден и после перезагрузки окна. Метка снимается, как бы анализ ни закончился.
- **Одна генерация медиа за раз**: `generating` хранит путь файла, который сейчас пишется. По нему `media_state` сообщает окну, что генерируется и для какого проекта; состояние переживает перезагрузку окна.

Ошибки команд приходят в окно как `{ kind, message }`. `kind` — одно из `root_not_found`, `provider`, `manifest`, `not_synced`, `busy`, `no_consent`, `internal`. Окно по нему решает, показать подсказку («сначала синхронизируйте») или ошибку.

## Окно: `src`

| Компонент | Колонка | Что делает |
|---|---|---|
| `SyncPanel` | раскладка и левая | Папка проекта, «Синхронизировать», настройки провайдера, предупреждения, итог синхронизации; опрос фоновой синхронизации |
| `ProjectFiles` | левая | Пакеты и их файлы с меткой вида («док», «заказчик», «код») и отметкой «в блокноте / изменён / не в блокноте / пропущен» |
| `ChatPanel` | центр | История вопросов и ответов с цитатами и сносками трёх видов, строка «Сверка», поле вопроса внизу |
| `MediaPanel` | правая | «Инфографика», «Подкаст» и «Видео», прогресс, картинка и плееры |
| `api.ts` | — | Типы и обёртки над `invoke` |

Окно не хранит ничего важного: всё, что должно пережить перезапуск, лежит у бэкенда на диске.

## Данные на диске

```
%APPDATA%\dev.livingdocs.desktop\
  settings.json                              провайдер, путь к CLI
  sync.lock                                  блокировка синхронизации
  pdf-refusals.json                          отказы PDF по SHA-256 содержимого, общие для окна и хука
  manifests\<провайдер>\<sha256 пути>.json   манифесты проектов
  media\<провайдер>\<sha256 пути>\           infographic.png, podcast.m4a, video.mp4
  background\<провайдер>\<sha256 пути>.json  итог последней фоновой синхронизации
```

Вход в Google хранит сам `notebooklm-py` в своей папке. LivingDocs не видит ни cookies, ни токенов.

## Безопасность

- Секреты вырезаются до отправки в блокнот (`secrets.rs`). Пакет строится только из файлов allowlist, а файлы-ссылки (symlink) отвергаются.
- Asset protocol открыт только на `$APPDATA/media/**`. CSP разрешает `img-src data:` и `media-src asset:`, внешних источников нет.
- Текст ответа блокнота рендерится React-элементами (жирный, код, заголовки), без `innerHTML`: ответ не может внедрить разметку.
