mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::built_at;
use common::denying::Denying;
use common::signed_in::SignedIn;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::media::{MediaStore, project_media};
use livingdocs_core::provider::{
    Answer, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError, SourceId,
    SourceInfo,
};
use livingdocs_core::sync::{SyncError, project_key, sync_project};

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// An MPEG-4 file opens with a box whose type, at bytes 4..8, is `ftyp`.
const MP4_FILE_TYPE_BOX: &[u8] = b"ftyp";

struct App {
    _dir: tempfile::TempDir,
    manifests: FileManifestStore,
    media: MediaStore,
    media_dir: PathBuf,
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let media_dir = dir.path().join("media");
    App {
        manifests: FileManifestStore::new(dir.path().join("manifests")),
        media: MediaStore::new(&media_dir),
        media_dir,
        _dir: dir,
    }
}

fn project(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(name);
    fs::create_dir(&root).unwrap();
    fs::write(
        root.join("CONTEXT.md"),
        "# Глоссарий\n\nПакет — единица компоновки.\n",
    )
    .unwrap();
    (dir, root)
}

fn synced(root: &Path, provider: &dyn NotebookProvider, app: &App) {
    sync_project(root, provider, &app.manifests, built_at()).unwrap();
}

/// The fake notebook with its media swapped for `media` (or none at all).
struct WithMedia<'a> {
    fake: &'a FakeProvider,
    media: Option<&'a (dyn MediaGenerator + Sync)>,
}

impl NotebookProvider for WithMedia<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.fake.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.fake.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.fake.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.fake.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.fake.ask(notebook, question, sources)
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        self.media.map(|media| media as &dyn MediaGenerator)
    }
}

/// Leaves a half-written file behind and fails, like a download cut off midway.
struct BrokenMedia;

impl MediaGenerator for BrokenMedia {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        destination: &Path,
    ) -> Result<(), ProviderError> {
        fs::write(destination, b"\x89PNG half").unwrap();
        Err(ProviderError::Failed(
            "инфографика не сгенерирована: сервер упал".into(),
        ))
    }
}

struct UntouchableMedia;

impl MediaGenerator for UntouchableMedia {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
    ) -> Result<(), ProviderError> {
        panic!("the provider must not be asked for media");
    }
}

#[test]
fn infographic_of_a_synced_project_is_kept_in_the_media_store() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);

    let path = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    assert!(path.starts_with(&app.media_dir), "{}", path.display());
    assert_eq!(path.file_name().unwrap(), "infographic.png");
    assert!(fs::read(&path).unwrap().starts_with(PNG_SIGNATURE));
    assert_eq!(
        project_media(
            &root,
            MediaKind::Infographic,
            &provider,
            &app.manifests,
            &app.media
        )
        .unwrap(),
        path,
        "the same project keeps one infographic"
    );
}

#[test]
fn podcast_of_a_synced_project_is_kept_as_m4a_beside_the_infographic() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);

    let podcast = project_media(
        &root,
        MediaKind::Podcast,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();
    let infographic = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    assert_eq!(podcast.file_name().unwrap(), "podcast.m4a");
    assert_eq!(podcast.parent(), infographic.parent());
    assert_eq!(&fs::read(&podcast).unwrap()[4..8], MP4_FILE_TYPE_BOX);
    let kept = app
        .media
        .kept(&project_key(&root).unwrap(), MediaKind::Podcast)
        .expect("the generated podcast is kept");
    assert_eq!(kept.path, podcast);
}

#[test]
fn video_of_a_synced_project_is_kept_as_mp4_beside_the_podcast() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);

    let video = project_media(
        &root,
        MediaKind::Video,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();
    let podcast = project_media(
        &root,
        MediaKind::Podcast,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    assert_eq!(video.file_name().unwrap(), "video.mp4");
    assert_eq!(video.parent(), podcast.parent());
    assert_eq!(&fs::read(&video).unwrap()[4..8], MP4_FILE_TYPE_BOX);
    assert_ne!(fs::read(&video).unwrap(), fs::read(&podcast).unwrap());
    let kept = app
        .media
        .kept(&project_key(&root).unwrap(), MediaKind::Video)
        .expect("the generated video is kept");
    assert_eq!(kept.path, video);
}

#[test]
fn failed_podcast_keeps_the_previous_one_and_leaves_no_partial_file() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let path = project_media(&root, MediaKind::Podcast, &fake, &app.manifests, &app.media).unwrap();
    let previous = fs::read(&path).unwrap();
    let broken = WithMedia {
        fake: &fake,
        media: Some(&BrokenMedia),
    };

    let error = project_media(
        &root,
        MediaKind::Podcast,
        &broken,
        &app.manifests,
        &app.media,
    )
    .unwrap_err();

    assert!(error.to_string().contains("сервер упал"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), previous);
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec!["podcast.m4a"]);
}

#[test]
fn each_project_has_its_own_infographic() {
    let app = app();
    let provider = FakeProvider::new();
    let (_one, first) = project("LivingDocs");
    let (_two, second) = project("Other");
    synced(&first, &provider, &app);
    synced(&second, &provider, &app);

    let first_path = project_media(
        &first,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();
    let second_path = project_media(
        &second,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    assert_ne!(first_path, second_path);
}

#[test]
fn project_never_synced_is_not_synced_and_the_provider_is_not_asked() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    let provider = WithMedia {
        fake: &fake,
        media: Some(&UntouchableMedia),
    };

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    );

    assert!(matches!(result, Err(SyncError::NotSynced)), "{result:?}");
}

#[test]
fn failed_generation_keeps_the_previous_infographic_and_leaves_no_partial_file() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let path = project_media(
        &root,
        MediaKind::Infographic,
        &fake,
        &app.manifests,
        &app.media,
    )
    .unwrap();
    let previous = fs::read(&path).unwrap();
    let broken = WithMedia {
        fake: &fake,
        media: Some(&BrokenMedia),
    };

    let error = project_media(
        &root,
        MediaKind::Infographic,
        &broken,
        &app.manifests,
        &app.media,
    )
    .unwrap_err();

    assert!(error.to_string().contains("сервер упал"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), previous);
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec!["infographic.png"]);
}

#[test]
fn provider_without_media_is_reported_unsupported() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    let provider = WithMedia {
        fake: &fake,
        media: None,
    };
    synced(&root, &provider, &app);

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    );

    assert!(
        matches!(
            result,
            Err(SyncError::Provider(ProviderError::MediaUnsupported))
        ),
        "{result:?}"
    );
}

#[test]
fn notebook_gone_from_the_provider_is_not_synced() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    synced(&root, &FakeProvider::new(), &app);
    let restarted = FakeProvider::new();

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &restarted,
        &app.manifests,
        &app.media,
    );

    assert!(matches!(result, Err(SyncError::NotSynced)), "{result:?}");
}

#[test]
fn nothing_is_kept_before_the_first_infographic() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    synced(&root, &FakeProvider::new(), &app);

    assert_eq!(
        app.media
            .kept(&project_key(&root).unwrap(), MediaKind::Infographic),
        None
    );
}

#[test]
fn generated_infographic_is_found_again_with_the_time_it_was_made() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let path = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    let kept = app
        .media
        .kept(&project_key(&root).unwrap(), MediaKind::Infographic)
        .expect("the generated infographic is kept");

    assert_eq!(kept.path, path);
    let age = SystemTime::now()
        .duration_since(kept.made_at)
        .unwrap_or_default();
    assert!(age < Duration::from_secs(60), "made {age:?} ago");
}

#[test]
fn another_project_does_not_see_the_infographic() {
    let app = app();
    let provider = FakeProvider::new();
    let (_one, first) = project("LivingDocs");
    let (_two, second) = project("Other");
    synced(&first, &provider, &app);
    project_media(
        &first,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    )
    .unwrap();

    assert_eq!(
        app.media
            .kept(&project_key(&second).unwrap(), MediaKind::Infographic),
        None
    );
}

#[test]
fn folder_in_place_of_the_image_is_not_an_infographic() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let key = project_key(&root).unwrap();
    fs::create_dir_all(app.media.path(&key, MediaKind::Infographic)).unwrap();

    assert_eq!(app.media.kept(&key, MediaKind::Infographic), None);
}

#[test]
fn image_that_cannot_be_put_in_place_leaves_no_partial_file() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let kept = app
        .media
        .path(&fs::canonicalize(&root).unwrap(), MediaKind::Infographic);
    fs::create_dir_all(kept.join("blocker")).unwrap();

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
    );

    assert!(
        matches!(result, Err(SyncError::MediaStore(_))),
        "{result:?}"
    );
    assert!(!kept.with_extension("png.part").exists());
}

#[test]
fn media_of_a_notebook_lost_under_another_account_names_both_accounts() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    synced(
        &root,
        &SignedIn::as_email("owner@example.com", &FakeProvider::new()),
        &app,
    );
    let restarted = FakeProvider::new();
    let colleague = SignedIn::as_email("colleague@example.com", &restarted);

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &colleague,
        &app.manifests,
        &app.media,
    );

    assert!(
        matches!(&result, Err(SyncError::OtherAccount { recorded, current })
            if recorded == "owner@example.com" && current == "colleague@example.com"),
        "{result:?}"
    );
}

fn infographic_of_a_denied_notebook(account: &str) -> Result<PathBuf, SyncError> {
    let app = app();
    let (_project, root) = project("LivingDocs");
    synced(
        &root,
        &SignedIn::as_email("owner@example.com", &FakeProvider::new()),
        &app,
    );
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);

    project_media(
        &root,
        MediaKind::Infographic,
        &SignedIn::as_email(account, &denying),
        &app.manifests,
        &app.media,
    )
}

#[test]
fn media_of_a_notebook_denied_under_another_account_names_both_accounts() {
    let result = infographic_of_a_denied_notebook("colleague@example.com");

    assert!(
        matches!(&result, Err(SyncError::OtherAccount { recorded, current })
            if recorded == "owner@example.com" && current == "colleague@example.com"),
        "{result:?}"
    );
}

#[test]
fn media_of_a_notebook_denied_under_the_same_account_says_so_instead_of_asking_to_sync() {
    let result = infographic_of_a_denied_notebook("owner@example.com");

    assert!(
        matches!(result, Err(SyncError::NotebookAccessDenied)),
        "{result:?}"
    );
}

#[test]
fn media_of_a_notebook_lost_under_the_same_account_asks_to_sync_again() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    synced(
        &root,
        &SignedIn::as_email("owner@example.com", &FakeProvider::new()),
        &app,
    );
    let restarted = FakeProvider::new();
    let owner = SignedIn::as_email("owner@example.com", &restarted);

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &owner,
        &app.manifests,
        &app.media,
    );

    assert!(matches!(result, Err(SyncError::NotSynced)), "{result:?}");
}

/// Gives up waiting for the notebook, as `artifact wait` does after its timeout.
struct TimesOut;

impl MediaGenerator for TimesOut {
    fn generate(
        &self,
        kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
    ) -> Result<(), ProviderError> {
        Err(ProviderError::MediaTimedOut { kind, minutes: 30 })
    }
}

/// Fails every generation with the same error.
struct Refusing(fn() -> ProviderError);

impl MediaGenerator for Refusing {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
    ) -> Result<(), ProviderError> {
        Err((self.0)())
    }
}

/// What the window is told when a synced project's media of `kind` fails in `media`.
fn generation_failure(kind: MediaKind, media: &(dyn MediaGenerator + Sync)) -> String {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let provider = WithMedia {
        fake: &fake,
        media: Some(media),
    };

    project_media(&root, kind, &provider, &app.manifests, &app.media)
        .unwrap_err()
        .to_string()
}

#[test]
fn not_generated_in_time_names_the_wait_and_not_an_unavailable_notebook() {
    for (kind, expected) in [
        (
            MediaKind::Infographic,
            "Gemini Notebook не успел сгенерировать инфографику за 30 минут. Попробуйте позже",
        ),
        (
            MediaKind::Podcast,
            "Gemini Notebook не успел сгенерировать подкаст за 30 минут. Попробуйте позже",
        ),
        (
            MediaKind::Video,
            "Gemini Notebook не успел сгенерировать видео за 30 минут. Попробуйте позже",
        ),
    ] {
        assert_eq!(generation_failure(kind, &TimesOut), expected, "{kind:?}");
    }
}

#[test]
fn media_timeout_text_declines_the_minutes() {
    for (minutes, expected) in [
        (1, "за 1 минуту."),
        (3, "за 3 минуты."),
        (5, "за 5 минут."),
        (11, "за 11 минут."),
        (14, "за 14 минут."),
        (21, "за 21 минуту."),
        (22, "за 22 минуты."),
        (112, "за 112 минут."),
    ] {
        let text = ProviderError::MediaTimedOut {
            kind: MediaKind::Podcast,
            minutes,
        }
        .to_string();

        assert!(text.contains(expected), "{minutes}: {text}");
    }
}

#[test]
fn not_generated_for_the_rate_limit_says_so_and_not_an_unavailable_notebook() {
    let media = Refusing(|| ProviderError::RateLimited);

    assert_eq!(
        generation_failure(MediaKind::Podcast, &media),
        "Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов"
    );
}

#[test]
fn not_generated_without_login_is_still_an_unavailable_notebook() {
    let media = Refusing(|| ProviderError::AuthRequired);

    let message = generation_failure(MediaKind::Video, &media);

    assert!(
        message.starts_with("Блокнот недоступен: вход в Gemini Notebook истёк"),
        "{message}"
    );
}
