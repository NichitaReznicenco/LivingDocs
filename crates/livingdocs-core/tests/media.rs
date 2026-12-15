mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};
use common::built_at;
use common::denying::Denying;
use common::signed_in::SignedIn;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::media::{Leftover, MediaStore, discard_leftover, project_media};
use livingdocs_core::provider::{
    Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError,
    SourceId, SourceInfo, StartedArtifact,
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

fn at() -> DateTime<FixedOffset> {
    at_time(NOON)
}

/// The machine's local time, as media files are named by it.
fn at_time(local: &str) -> DateTime<FixedOffset> {
    let time = NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M:%S").unwrap();
    Local
        .from_local_datetime(&time)
        .earliest()
        .unwrap()
        .fixed_offset()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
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
        _on_stage: &mut dyn FnMut(CreationStage),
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
        _on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        panic!("the provider must not be asked for media");
    }
}

#[test]
fn infographic_of_a_synced_project_is_kept_in_the_media_store_named_by_its_time() {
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
        at(),
        &mut |_| {},
    )
    .unwrap();

    assert!(path.starts_with(&app.media_dir), "{}", path.display());
    assert_eq!(file_name(&path), "infographic-2026-12-09-120000.png");
    assert!(fs::read(&path).unwrap().starts_with(PNG_SIGNATURE));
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
        at(),
        &mut |_| {},
    )
    .unwrap();
    let infographic = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(file_name(&podcast), "podcast-2026-12-09-120000.m4a");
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
        at(),
        &mut |_| {},
    )
    .unwrap();
    let podcast = project_media(
        &root,
        MediaKind::Podcast,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(file_name(&video), "video-2026-12-09-120000.mp4");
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
    let path = project_media(
        &root,
        MediaKind::Podcast,
        &fake,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    )
    .unwrap();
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
        at(),
        &mut |_| {},
    )
    .unwrap_err();

    assert!(error.to_string().contains("сервер упал"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), previous);
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec![path.file_name().unwrap().to_owned()]);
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
        at(),
        &mut |_| {},
    )
    .unwrap();
    let second_path = project_media(
        &second,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
    )
    .unwrap_err();

    assert!(error.to_string().contains("сервер упал"), "{error}");
    assert_eq!(fs::read(&path).unwrap(), previous);
    let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec![path.file_name().unwrap().to_owned()]);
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
    )
    .unwrap();

    let kept = app
        .media
        .kept(&project_key(&root).unwrap(), MediaKind::Infographic)
        .expect("the generated infographic is kept");

    assert_eq!(kept.path, path);
    assert_eq!(kept.made_at, SystemTime::from(at()));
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
        at(),
        &mut |_| {},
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
    fs::create_dir_all(
        app.media
            .dir(&key)
            .join("infographic-2026-12-09-120000.png"),
    )
    .unwrap();

    assert_eq!(app.media.kept(&key, MediaKind::Infographic), None);
}

#[test]
fn image_that_cannot_be_put_in_place_leaves_no_partial_file() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let folder = app.media.dir(&project_key(&root).unwrap());
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    fs::write(&folder, b"not a folder").unwrap();

    let result = project_media(
        &root,
        MediaKind::Infographic,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    );

    assert!(
        matches!(result, Err(SyncError::MediaStore(_))),
        "{result:?}"
    );
    assert_eq!(fs::read(&folder).unwrap(), b"not a folder");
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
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
        at(),
        &mut |_| {},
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
        _on_stage: &mut dyn FnMut(CreationStage),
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
        _on_stage: &mut dyn FnMut(CreationStage),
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

    project_media(
        &root,
        kind,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    )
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

/// The stages a synced project's video goes through in `provider`, and how it ends.
fn video_stages(
    media: Option<&(dyn MediaGenerator + Sync)>,
) -> (Result<PathBuf, SyncError>, Vec<CreationStage>, App) {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let provider = WithMedia {
        fake: &fake,
        media: media.or(Some(&fake)),
    };
    let mut stages = Vec::new();

    let result = project_media(
        &root,
        MediaKind::Video,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |stage| stages.push(stage),
    );
    (result, stages, app)
}

#[test]
fn fake_video_goes_through_sending_generating_and_saving_in_order() {
    let (result, stages, _app) = video_stages(None);

    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        stages,
        vec![
            CreationStage::Sending,
            CreationStage::Generating,
            CreationStage::Saving
        ]
    );
}

/// Starts the generation, then fails while the notebook generates.
struct FailsWhileGenerating;

impl MediaGenerator for FailsWhileGenerating {
    fn generate(
        &self,
        kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        on_stage(CreationStage::Sending);
        on_stage(CreationStage::Generating);
        Err(ProviderError::MediaTimedOut { kind, minutes: 30 })
    }
}

#[test]
fn failure_at_the_second_stage_ends_the_generation_there_with_no_file() {
    let (result, stages, app) = video_stages(Some(&FailsWhileGenerating));

    assert!(
        matches!(result, Err(SyncError::NotGenerated(_))),
        "{result:?}"
    );
    assert_eq!(
        stages,
        vec![CreationStage::Sending, CreationStage::Generating]
    );
    let left: Vec<_> = fs::read_dir(&app.media_dir)
        .into_iter()
        .flatten()
        .flat_map(|project| fs::read_dir(project.unwrap().path()).unwrap())
        .map(|file| file.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Writes part of the file, then is stopped by the person with what it had begun by then.
struct StoppedWith(Option<StartedArtifact>);

impl MediaGenerator for StoppedWith {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        on_stage(CreationStage::Sending);
        fs::write(destination, b"half").unwrap();
        Err(ProviderError::Cancelled {
            started: self.0.clone(),
        })
    }
}

fn started(ready: bool) -> Option<StartedArtifact> {
    Some(StartedArtifact {
        id: "art-1".to_string(),
        ready,
    })
}

#[test]
fn a_cancelled_generation_leaves_no_file_and_is_told_as_cancelled_with_what_it_began() {
    for begun in [None, started(false), started(true)] {
        let app = app();
        let (_project, root) = project("LivingDocs");
        let fake = FakeProvider::new();
        synced(&root, &fake, &app);
        let stopped = StoppedWith(begun.clone());
        let provider = WithMedia {
            fake: &fake,
            media: Some(&stopped),
        };

        let result = project_media(
            &root,
            MediaKind::Podcast,
            &provider,
            &app.manifests,
            &app.media,
            at(),
            &mut |_| {},
        );

        assert!(
            matches!(
                &result,
                Err(SyncError::Provider(ProviderError::Cancelled { started })) if *started == begun
            ),
            "{begun:?}: {result:?}"
        );
        let left: Vec<_> = fs::read_dir(app.media.dir(&project_key(&root).unwrap()))
            .unwrap()
            .map(|file| file.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "{begun:?}: {left:?}");
    }
}

/// Stopped while the CLI's Python still holds the half-written file, as Windows lets it for a
/// moment after its job is ended: opened without sharing deletion, let go 400 ms later.
#[cfg(windows)]
struct StoppedHoldingTheFile;

#[cfg(windows)]
impl MediaGenerator for StoppedHoldingTheFile {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        destination: &Path,
        _on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        fs::write(destination, b"half").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(destination)
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(held);
        });
        Err(ProviderError::Cancelled {
            started: started(true),
        })
    }
}

#[cfg(windows)]
#[test]
fn a_half_written_file_still_held_when_the_generation_is_stopped_is_removed_once_let_go() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let provider = WithMedia {
        fake: &fake,
        media: Some(&StoppedHoldingTheFile),
    };

    let result = project_media(
        &root,
        MediaKind::Video,
        &provider,
        &app.manifests,
        &app.media,
        at(),
        &mut |_| {},
    );

    assert!(result.is_err());
    let left: Vec<_> = fs::read_dir(app.media.dir(&project_key(&root).unwrap()))
        .unwrap()
        .map(|file| file.unwrap().file_name())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Deletes the artifacts it is asked to, answering each time with `answer`.
struct Discarding {
    answer: Result<(), ProviderError>,
    discarded: std::sync::Mutex<Vec<(String, String)>>,
}

impl Discarding {
    fn answering(answer: Result<(), ProviderError>) -> Self {
        Self {
            answer,
            discarded: std::sync::Mutex::default(),
        }
    }
}

impl MediaGenerator for Discarding {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
        _on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        unreachable!("only leftovers are discarded here")
    }

    fn discard(&self, notebook: &NotebookId, artifact: &str) -> Result<(), ProviderError> {
        self.discarded
            .lock()
            .unwrap()
            .push((notebook.0.clone(), artifact.to_string()));
        self.answer.clone()
    }
}

fn leftover_of(begun: Option<StartedArtifact>, media: &Discarding) -> Leftover {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let fake = FakeProvider::new();
    synced(&root, &fake, &app);
    let provider = WithMedia {
        fake: &fake,
        media: Some(media),
    };
    discard_leftover(&root, &provider, &app.manifests, begun.as_ref())
}

#[test]
fn an_artifact_begun_but_not_ready_is_deleted_from_the_notebook() {
    let media = Discarding::answering(Ok(()));

    assert_eq!(leftover_of(started(false), &media), Leftover::Discarded);
    let discarded = media.discarded.lock().unwrap().clone();
    assert_eq!(discarded.len(), 1);
    assert_eq!(discarded[0].1, "art-1");
}

#[test]
fn an_artifact_ready_stays_in_the_notebook() {
    let media = Discarding::answering(Ok(()));

    assert_eq!(leftover_of(started(true), &media), Leftover::KeptReady);
    assert!(media.discarded.lock().unwrap().is_empty());
}

#[test]
fn a_generation_stopped_before_its_artifact_was_named_leaves_it_unknown() {
    let media = Discarding::answering(Ok(()));

    assert_eq!(leftover_of(None, &media), Leftover::Unknown);
    assert!(media.discarded.lock().unwrap().is_empty());
}

#[test]
fn an_artifact_the_notebook_does_not_delete_is_told_left_with_the_reason() {
    let media = Discarding::answering(Err(ProviderError::Network("нет сети".into())));

    assert_eq!(
        leftover_of(started(false), &media),
        Leftover::NotDiscarded(
            "Блокнот недоступен: нет связи с Gemini Notebook (нет сети). Проверьте подключение к \
             интернету и повторите"
                .to_string()
        )
    );
}

fn generate(
    app: &App,
    root: &Path,
    provider: &FakeProvider,
    kind: MediaKind,
    time: &str,
) -> PathBuf {
    project_media(
        root,
        kind,
        provider,
        &app.manifests,
        &app.media,
        at_time(time),
        &mut |_| {},
    )
    .unwrap()
}

const NOON: &str = "2026-12-09T12:00:00";

#[test]
fn two_videos_two_days_apart_are_both_kept_and_listed_newest_first() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let key = project_key(&root).unwrap();

    let first = generate(
        &app,
        &root,
        &provider,
        MediaKind::Video,
        "2026-12-08T18:30:00",
    );
    let second = generate(
        &app,
        &root,
        &provider,
        MediaKind::Video,
        "2026-12-09T09:05:07",
    );

    assert_eq!(file_name(&first), "video-2026-12-08-183000.mp4");
    assert_eq!(file_name(&second), "video-2026-12-09-090507.mp4");
    assert!(first.is_file() && second.is_file());
    let listed: Vec<(MediaKind, PathBuf)> = app
        .media
        .list(&key)
        .into_iter()
        .map(|media| (media.kind, media.path))
        .collect();
    assert_eq!(
        listed,
        vec![
            (MediaKind::Video, second.clone()),
            (MediaKind::Video, first)
        ]
    );
    assert_eq!(app.media.kept(&key, MediaKind::Video).unwrap().path, second);
}

#[test]
fn two_generations_in_the_same_second_keep_both_files() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);

    let first = generate(&app, &root, &provider, MediaKind::Podcast, NOON);
    let second = generate(&app, &root, &provider, MediaKind::Podcast, NOON);

    assert_eq!(file_name(&first), "podcast-2026-12-09-120000.m4a");
    assert_eq!(file_name(&second), "podcast-2026-12-09-120000-2.m4a");
    assert_eq!(app.media.list(&project_key(&root).unwrap()).len(), 2);
}

#[test]
fn media_kept_by_an_earlier_version_is_listed_beside_the_new() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let key = project_key(&root).unwrap();
    let folder = app.media.dir(&key);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("video.mp4"), b"....ftyp old").unwrap();
    fs::write(folder.join("notes.txt"), b"not media").unwrap();
    fs::write(folder.join("video-2026-12-09-120000.mp4.part"), b"cut off").unwrap();

    let new = generate(
        &app,
        &root,
        &provider,
        MediaKind::Video,
        "2026-12-09T13:00:00",
    );

    let mut listed: Vec<String> = app
        .media
        .list(&key)
        .iter()
        .map(|media| file_name(&media.path))
        .collect();
    listed.sort();
    assert_eq!(listed, vec![file_name(&new), "video.mp4".to_string()]);
    assert!(
        app.media
            .list(&key)
            .iter()
            .all(|media| media.kind == MediaKind::Video)
    );
}

#[test]
fn a_renamed_media_file_stays_listed_by_its_extension_at_its_file_time() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let key = project_key(&root).unwrap();
    let made = generate(&app, &root, &provider, MediaKind::Podcast, NOON);
    let renamed = made.with_file_name("Обзор проекта.m4a");
    fs::rename(&made, &renamed).unwrap();
    let folder = app.media.dir(&key);
    fs::write(folder.join("Схема.png"), b"png").unwrap();
    fs::write(folder.join("Заметки.txt"), b"not media").unwrap();
    fs::write(folder.join("Черновик.mp4.part"), b"cut off").unwrap();
    fs::create_dir(folder.join("Папка.mp4")).unwrap();

    let listed: Vec<(MediaKind, String, SystemTime)> = app
        .media
        .list(&key)
        .into_iter()
        .map(|media| (media.kind, file_name(&media.path), media.made_at))
        .collect();

    let modified = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
    let mut expected = vec![
        (
            MediaKind::Podcast,
            "Обзор проекта.m4a".to_string(),
            modified(&renamed),
        ),
        (
            MediaKind::Infographic,
            "Схема.png".to_string(),
            modified(&folder.join("Схема.png")),
        ),
    ];
    expected.sort_by_key(|(_, _, made_at)| std::cmp::Reverse(*made_at));
    assert_eq!(listed, expected);
}

#[test]
fn deleting_media_removes_its_file_and_leaves_the_others() {
    let app = app();
    let (_project, root) = project("LivingDocs");
    let provider = FakeProvider::new();
    synced(&root, &provider, &app);
    let key = project_key(&root).unwrap();
    let gone = generate(&app, &root, &provider, MediaKind::Video, NOON);
    let stays = generate(&app, &root, &provider, MediaKind::Podcast, NOON);

    app.media.delete(&key, &gone).unwrap();

    assert!(!gone.exists());
    assert!(stays.is_file());
    let listed: Vec<PathBuf> = app
        .media
        .list(&key)
        .into_iter()
        .map(|media| media.path)
        .collect();
    assert_eq!(listed, vec![stays]);
}

#[test]
fn deleting_a_file_that_is_not_this_projects_media_is_refused_and_touches_nothing() {
    let app = app();
    let provider = FakeProvider::new();
    let (_one, first) = project("LivingDocs");
    let (_two, second) = project("Other");
    synced(&first, &provider, &app);
    synced(&second, &provider, &app);
    let others = generate(&app, &second, &provider, MediaKind::Video, NOON);
    let key = project_key(&first).unwrap();
    let context = first.join("CONTEXT.md");

    for path in [
        others.clone(),
        context.clone(),
        app.media.dir(&key).join("video-x.mp4"),
    ] {
        let result = app.media.delete(&key, &path);
        assert!(
            matches!(result, Err(SyncError::Refused(_))),
            "{}: {result:?}",
            path.display()
        );
    }
    assert!(others.is_file());
    assert!(context.is_file());
}
