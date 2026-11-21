//! Reading a PDF in the app's own executable as a child: PDFs that kill the reader kill only the
//! child, and this process gets a problem to report instead.

use std::path::Path;
use std::time::Duration;

use livingdocs_core::pdf::{ChildReader, Page, PdfProblem};
use lopdf::{Document, Object, Stream, dictionary};

/// Low enough that the bombs below cross it at once, high enough for the executable to start.
const TEST_MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const TEST_TIMEOUT: Duration = Duration::from_secs(60);

fn reader() -> ChildReader {
    ChildReader::new(env!("CARGO_BIN_EXE_livingdocs"))
        .with_limits(TEST_MEMORY_LIMIT_BYTES, TEST_TIMEOUT)
}

fn brief() -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.pdf");
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// One page of text in a standard font whose map of characters to Unicode is `to_unicode`.
fn with_to_unicode(to_unicode: Vec<u8>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut cmap = Stream::new(dictionary! {}, to_unicode);
    cmap.compress().unwrap();
    let cmap_id = doc.add_object(cmap);
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "ToUnicode" => cmap_id,
    });
    let content_id = doc.add_object(Stream::new(
        dictionary! {},
        b"BT /F1 12 Tf 72 720 Td (A) Tj ET\n".to_vec(),
    ));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// A range of 2^22 codes: the character-map parser stores every code of a range one by one.
fn range_bomb() -> Vec<u8> {
    with_to_unicode(
        b"begincmap\n1 begincodespacerange\n<00000000> <FFFFFFFF>\nendcodespacerange\n\
          1 beginbfrange\n<00000000> <003FFFFF> <00000041>\nendbfrange\nendcmap\n"
            .to_vec(),
    )
}

/// Arrays nested far deeper than the character-map parser's stack can follow.
fn nesting_bomb() -> Vec<u8> {
    with_to_unicode(b"[".repeat(200_000))
}

#[test]
fn ordinary_pdf_reads_the_same_in_the_child() {
    assert_eq!(
        reader().read(&brief()),
        Ok(vec![
            Page {
                number: 1,
                text: "Первая страница брифа.\n\nСинхронизация занимает не больше минуты.".into(),
            },
            Page {
                number: 2,
                text: "Вторая страница брифа.\n\nОтчёт о несоответствиях пишется на\nрусском."
                    .into(),
            },
        ])
    );
}

#[test]
fn pdf_that_outgrows_the_memory_limit_kills_only_the_child() {
    assert_eq!(reader().read(&range_bomb()), Err(PdfProblem::Exhausted));
}

#[test]
fn pdf_that_overflows_the_stack_kills_only_the_child() {
    assert_eq!(reader().read(&nesting_bomb()), Err(PdfProblem::Exhausted));
}

/// A stand-in for the child: a batch file with `script` as its body.
#[cfg(windows)]
fn batch_reader(folder: &Path, script: &str, timeout: Duration) -> ChildReader {
    let batch = folder.join("child.bat");
    std::fs::write(&batch, script).unwrap();
    ChildReader::new(batch).with_limits(TEST_MEMORY_LIMIT_BYTES, timeout)
}

fn quickly(started: std::time::Instant) {
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
}

/// A child that never takes its PDF: writing 20 MB into its stdin would block forever.
#[cfg(windows)]
#[test]
fn child_that_never_reads_its_pdf_is_given_up_in_time() {
    let folder = tempfile::tempdir().unwrap();
    let reader = batch_reader(
        folder.path(),
        "@:spin\r\n@goto spin\r\n",
        Duration::from_secs(1),
    );
    let started = std::time::Instant::now();

    let read = reader.read(&vec![b' '; 20 * 1024 * 1024]);

    assert_eq!(read, Err(PdfProblem::TimedOut));
    quickly(started);
}

/// The child exits at once, but a helper it started still holds its answer open.
#[cfg(windows)]
#[test]
fn child_whose_helper_keeps_the_answer_open_is_given_up_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let reader = batch_reader(
        folder.path(),
        "@start \"\" /b ping -n 20 127.0.0.1\r\n",
        Duration::from_secs(60),
    );
    let started = std::time::Instant::now();

    let read = reader.read(&brief());

    assert_eq!(read, Err(PdfProblem::Exhausted));
    quickly(started);
}

/// Text is the PDF author's to choose, but page numbers the parent relies on are checked.
#[cfg(windows)]
#[test]
fn answer_with_impossible_page_numbers_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let reader = batch_reader(
        folder.path(),
        "@echo {\"Ok\":[{\"number\":0,\"text\":\"x\"}]}\r\n",
        Duration::from_secs(60),
    );

    assert_eq!(reader.read(&brief()), Err(PdfProblem::Exhausted));
}

/// A stand-in child that adds a line to `runs.txt` beside it each time it starts, then runs
/// `then`.
#[cfg(windows)]
fn counting_reader(folder: &Path, then: &str, timeout: Duration) -> ChildReader {
    let script = format!("@echo run>>\"%~dp0runs.txt\"\r\n{then}");
    batch_reader(folder, &script, timeout)
}

#[cfg(windows)]
fn runs(folder: &Path) -> usize {
    std::fs::read_to_string(folder.join("runs.txt")).map_or(0, |runs| runs.lines().count())
}

#[cfg(windows)]
const DIES: &str = "@exit /b 1\r\n";
#[cfg(windows)]
const SPINS: &str = "@:spin\r\n@goto spin\r\n";
#[cfg(windows)]
const ANSWERS_A_PAGE: &str = "@echo {\"Ok\":[{\"number\":1,\"text\":\"x\"}]}\r\n";
#[cfg(windows)]
const PDF_A: &[u8] = b"%PDF-1.7 A";
#[cfg(windows)]
const PDF_B: &[u8] = b"%PDF-1.7 B";

#[cfg(windows)]
#[test]
fn refused_pdf_starts_no_child_until_it_changes() {
    let folder = tempfile::tempdir().unwrap();
    let reader = counting_reader(folder.path(), DIES, TEST_TIMEOUT)
        .with_refusals(folder.path().join("pdf-refusals.json"));

    assert_eq!(reader.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(reader.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(runs(folder.path()), 1);
    assert_eq!(reader.read(PDF_B), Err(PdfProblem::Exhausted));
    assert_eq!(runs(folder.path()), 2);
}

/// A refusal holds for the reader that gave it: a reader with other limits tries again.
#[cfg(windows)]
#[test]
fn refusal_by_a_reader_with_other_limits_is_tried_again() {
    let folder = tempfile::tempdir().unwrap();
    let refusals = folder.path().join("pdf-refusals.json");
    let strict = counting_reader(folder.path(), DIES, TEST_TIMEOUT).with_refusals(&refusals);
    let roomier = counting_reader(folder.path(), DIES, TEST_TIMEOUT)
        .with_limits(2 * TEST_MEMORY_LIMIT_BYTES, TEST_TIMEOUT)
        .with_refusals(&refusals);

    assert_eq!(strict.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(roomier.read(PDF_A), Err(PdfProblem::Exhausted));

    assert_eq!(runs(folder.path()), 2);
}

#[cfg(windows)]
#[test]
fn pdf_that_took_the_whole_timeout_is_remembered() {
    let folder = tempfile::tempdir().unwrap();
    let reader = counting_reader(folder.path(), SPINS, Duration::from_secs(1))
        .with_refusals(folder.path().join("pdf-refusals.json"));

    assert_eq!(reader.read(PDF_A), Err(PdfProblem::TimedOut));
    let again = std::time::Instant::now();
    assert_eq!(reader.read(PDF_A), Err(PdfProblem::TimedOut));

    assert!(
        again.elapsed() < Duration::from_secs(1),
        "{:?}",
        again.elapsed()
    );
    assert_eq!(runs(folder.path()), 1);
}

#[cfg(windows)]
#[test]
fn broken_refusal_file_counts_as_empty() {
    let folder = tempfile::tempdir().unwrap();
    let refusals = folder.path().join("pdf-refusals.json");
    std::fs::write(&refusals, "не JSON").unwrap();
    let reader = counting_reader(folder.path(), DIES, TEST_TIMEOUT).with_refusals(refusals);

    assert_eq!(reader.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(reader.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(runs(folder.path()), 1);
}

#[cfg(windows)]
#[test]
fn pdf_read_once_is_read_again() {
    let folder = tempfile::tempdir().unwrap();
    let reader = counting_reader(folder.path(), ANSWERS_A_PAGE, TEST_TIMEOUT)
        .with_refusals(folder.path().join("pdf-refusals.json"));
    let page = Ok(vec![Page {
        number: 1,
        text: "x".into(),
    }]);

    assert_eq!(reader.read(PDF_A), page);
    assert_eq!(reader.read(PDF_A), page);
    assert_eq!(runs(folder.path()), 2);
}

#[cfg(windows)]
#[test]
fn child_that_cannot_start_is_not_remembered() {
    let folder = tempfile::tempdir().unwrap();
    let refusals = folder.path().join("pdf-refusals.json");
    let missing = ChildReader::new(folder.path().join("missing.exe")).with_refusals(&refusals);
    let counting = counting_reader(folder.path(), DIES, TEST_TIMEOUT).with_refusals(&refusals);

    assert_eq!(missing.read(PDF_A), Err(PdfProblem::Unreadable));
    assert_eq!(counting.read(PDF_A), Err(PdfProblem::Exhausted));
    assert_eq!(runs(folder.path()), 1);
}

#[test]
fn pdf_read_past_the_timeout_is_given_up() {
    let impatient = ChildReader::new(env!("CARGO_BIN_EXE_livingdocs"))
        .with_limits(TEST_MEMORY_LIMIT_BYTES, Duration::from_millis(1));

    assert_eq!(impatient.read(&brief()), Err(PdfProblem::TimedOut));
}
