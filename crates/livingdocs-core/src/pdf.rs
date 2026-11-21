//! Text of a PDF page by page, read in pure Rust. A parser panic on a malformed file counts as an
//! unreadable PDF, so one bad client document cannot take the sync down.
//!
//! pdf-extract inflates every stream without a limit and follows forms and page parents without
//! a depth limit; an out-of-memory or a stack overflow aborts the process, which no
//! `catch_unwind` survives. So a PDF is first walked with lopdf 0.47 the way pdf-extract will
//! walk it, with every inflated byte counted, and refused before pdf-extract sees it.
//!
//! That walk cannot follow every path of pdf-extract's interpreter (fonts, character maps, the
//! graphics state), so the app reads each PDF in a child process with a memory limit
//! (`pdf_child`); an abort there only fails that PDF.

use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;
use std::io::{self, Read, Write};
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{PoisonError, RwLock};
use std::time::Instant;

use lopdf::content::{Content, Operation};
use lopdf::{
    DecompressError, Dictionary, Document, Error as LopdfError, LoadOptions, Object, ObjectId,
    Stream,
};
use serde::{Deserialize, Serialize};

pub use crate::pdf_child::ChildReader;

/// The parser decompresses streams in memory and nothing catches an out-of-memory or a stack
/// overflow, so a file is sized before a byte of it is read; the client's brief is 150 KB.
pub(crate) const MAX_PDF_BYTES: u64 = 20 * 1024 * 1024;
const MAX_PDF_LABEL: &str = "20 МБ";

/// Bytes each phase of reading may hold: the loaded objects, every stream inflated once, and
/// everything the pages draw. A PDF of 20 MB of text inflates to a few times its size.
const MAX_INFLATED_BYTES: usize = 64 * 1024 * 1024;
const MAX_INFLATED_LABEL: &str = "64 МБ";

/// pdf-extract builds the whole page list again for every page, so its work grows with the
/// square of the page count.
pub(crate) const MAX_PAGES: usize = 1000;

/// No real page tree or form nesting comes near these; past them it is a loop or an attack.
const MAX_PARENT_CHAIN: usize = 64;
const MAX_FORM_DEPTH: usize = 16;

/// What one drawing of an XObject costs at least, so a million drawings of an empty form are
/// work the budget sees.
const MIN_DRAW_BYTES: usize = 1024;

/// The argument that makes the app's executable the child reading one PDF.
pub const CHILD_COMMAND: &str = "pdf-pages";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PdfProblem {
    NoText,
    Unreadable,
    TooLarge,
    Inflates,
    TooManyPages,
    Looped,
    /// The child reading the PDF died: out of its memory limit, out of stack, or garbled.
    Exhausted,
    TimedOut,
    /// The build's reading budget ran out before this PDF or while it was read, so nothing tells
    /// whether the PDF itself is too slow.
    OutOfTime,
}

impl PdfProblem {
    /// The same content gives the same problem again: worth remembering. `Unreadable` also
    /// stands for a child that did not start, and the budget's problems belong to the build.
    pub(crate) fn is_the_files_fault(self) -> bool {
        match self {
            Self::NoText
            | Self::Inflates
            | Self::TooManyPages
            | Self::Looped
            | Self::Exhausted
            | Self::TimedOut => true,
            Self::Unreadable | Self::TooLarge | Self::OutOfTime => false,
        }
    }
}

impl fmt::Display for PdfProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoText => f.write_str("нет текстового слоя"),
            Self::Unreadable => f.write_str("не читается как PDF"),
            Self::TooLarge => write!(f, "больше {MAX_PDF_LABEL}"),
            Self::Inflates => write!(f, "после распаковки больше {MAX_INFLATED_LABEL}"),
            Self::TooManyPages => write!(f, "больше {MAX_PAGES} страниц"),
            Self::Looped => f.write_str("зацикленная структура"),
            Self::Exhausted => f.write_str("чтение прервано: файл исчерпал память или стек"),
            Self::TimedOut => f.write_str("читается слишком долго"),
            Self::OutOfTime => f.write_str("не прочитан: время на чтение PDF вышло"),
        }
    }
}

/// A page of a PDF with its 1-based number and its text without blank lines around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub number: u32,
    pub text: String,
}

/// How this process reads client PDFs; unset, it reads them itself, as tests do.
static CHILD_READER: RwLock<Option<ChildReader>> = RwLock::new(None);

/// Every client PDF this process reads from now on is read by `reader`'s child.
pub fn read_in_child(reader: ChildReader) {
    *CHILD_READER.write().unwrap_or_else(PoisonError::into_inner) = Some(reader);
}

/// The pages of `bytes`, in the child when one is set, which gets no longer than `deadline`.
pub(crate) fn read(bytes: &[u8], deadline: Instant) -> Result<Vec<Page>, PdfProblem> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(PdfProblem::OutOfTime);
    }
    match CHILD_READER
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        Some(reader) => reader.read_within(bytes, left),
        None => pages(bytes),
    }
}

/// The child's side: one PDF from `input`, its pages or its problem as JSON to `output`.
pub fn serve_child(input: &mut impl Read, output: &mut impl Write) -> io::Result<()> {
    let mut bytes = Vec::new();
    input.take(MAX_PDF_BYTES + 1).read_to_end(&mut bytes)?;
    let result = if bytes.len() as u64 > MAX_PDF_BYTES {
        Err(PdfProblem::TooLarge)
    } else {
        pages(&bytes)
    };
    serde_json::to_writer(&mut *output, &result).map_err(io::Error::other)?;
    output.flush()
}

/// The pages that hold text; pages without any are left out and keep the others' numbers.
fn pages(bytes: &[u8]) -> Result<Vec<Page>, PdfProblem> {
    catch_unwind(|| inspect(bytes)).map_err(|_| PdfProblem::Unreadable)??;
    let extracted = catch_unwind(AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem_by_pages(bytes)
    }))
    .map_err(|_| PdfProblem::Unreadable)?
    .map_err(|_| PdfProblem::Unreadable)?;
    let pages: Vec<Page> = (1..)
        .zip(extracted)
        .map(|(number, text)| Page {
            number,
            text: text.trim().to_string(),
        })
        .filter(|page| !page.text.is_empty())
        .collect();
    if pages.is_empty() {
        return Err(PdfProblem::NoText);
    }
    Ok(pages)
}

/// Walks the PDF as pdf-extract will, within the limits above; the document is dropped before
/// pdf-extract loads its own copy.
fn inspect(bytes: &[u8]) -> Result<(), PdfProblem> {
    let doc = load_within_budget(bytes)?;
    let pages: Vec<ObjectId> = doc.page_iter().take(MAX_PAGES + 1).collect();
    if pages.len() > MAX_PAGES {
        return Err(PdfProblem::TooManyPages);
    }
    // Pages this walk cannot see could still be found and read by pdf-extract, unchecked.
    if pages.is_empty() {
        return Err(PdfProblem::NoText);
    }
    inflate_every_stream(&doc)?;
    let mut drawn = Budget::new();
    for page_id in pages {
        let page = doc
            .get_dictionary(page_id)
            .map_err(|_| PdfProblem::Unreadable)?;
        let lineage = lineage(&doc, page_id, page)?;
        let resources = lineage.iter().find_map(|dict| {
            dict.get_deref(b"Resources", &doc)
                .and_then(Object::as_dict)
                .ok()
        });
        let content = drawn.page_content(&doc, page_id)?;
        draw(&doc, &content, resources, 0, &mut drawn)?;
    }
    Ok(())
}

thread_local! {
    static LOADED_BYTES: Cell<usize> = const { Cell::new(0) };
}

/// lopdf bounds each stream it inflates while loading but not their sum, so every loaded object
/// is weighed and the rest dropped once the budget is spent. lopdf's `rayon` feature is off, so
/// the load runs on this thread. An encrypted PDF is loaded without the filter: only its
/// per-stream bound holds.
fn load_within_budget(bytes: &[u8]) -> Result<Document, PdfProblem> {
    LOADED_BYTES.set(0);
    let options = LoadOptions {
        filter: Some(weigh_loaded),
        ..LoadOptions::with_max_decompressed_size(MAX_INFLATED_BYTES)
    };
    let loaded = Document::load_mem_with_options(bytes, options);
    if LOADED_BYTES.get() > MAX_INFLATED_BYTES {
        return Err(PdfProblem::Inflates);
    }
    loaded.map_err(|error| {
        if exceeds_limit(&error) {
            PdfProblem::Inflates
        } else {
            PdfProblem::Unreadable
        }
    })
}

/// lopdf keeps `object` itself for an object read from the file and the returned copy for one
/// read from an object stream, so `object` must stay as it is.
fn weigh_loaded(id: ObjectId, object: &mut Object) -> Option<(ObjectId, Object)> {
    let total = LOADED_BYTES.get().saturating_add(held_bytes(object));
    LOADED_BYTES.set(total);
    (total <= MAX_INFLATED_BYTES).then(|| (id, object.clone()))
}

/// Memory an object holds, its own slot included, so a file of tiny objects weighs what it
/// costs once parsed rather than its bytes on disk.
fn held_bytes(object: &Object) -> usize {
    size_of::<Object>()
        + match object {
            Object::Name(bytes) | Object::String(bytes, _) => bytes.len(),
            Object::Array(items) => items.iter().map(held_bytes).sum(),
            Object::Dictionary(dict) => dictionary_bytes(dict),
            Object::Stream(stream) => dictionary_bytes(&stream.dict) + stream.content.len(),
            Object::Null
            | Object::Boolean(_)
            | Object::Integer(_)
            | Object::Real(_)
            | Object::Reference(_) => 0,
        }
}

fn dictionary_bytes(dict: &Dictionary) -> usize {
    dict.iter()
        .map(|(key, value)| key.len() + held_bytes(value))
        .sum()
}

/// Fonts, maps of characters and images are inflated by pdf-extract outside the page walk; the
/// object and cross-reference streams were already weighed while loading.
fn inflate_every_stream(doc: &Document) -> Result<(), PdfProblem> {
    let mut budget = Budget::new();
    for object in doc.objects.values() {
        if let Object::Stream(stream) = object
            && !stream.dict.has_type(b"ObjStm")
            && !stream.dict.has_type(b"XRef")
        {
            budget.inflate(stream)?;
        }
    }
    Ok(())
}

/// The page and its parents, nearest first, as pdf-extract climbs them for inherited keys.
fn lineage<'a>(
    doc: &'a Document,
    page_id: ObjectId,
    page: &'a Dictionary,
) -> Result<Vec<&'a Dictionary>, PdfProblem> {
    let mut seen = HashSet::from([page_id]);
    let mut lineage = vec![page];
    let mut current = page;
    while let Ok(parent_id) = current.get(b"Parent").and_then(Object::as_reference) {
        if !seen.insert(parent_id) || lineage.len() > MAX_PARENT_CHAIN {
            return Err(PdfProblem::Looped);
        }
        let Ok(parent) = doc.get_dictionary(parent_id) else {
            break;
        };
        lineage.push(parent);
        current = parent;
    }
    Ok(lineage)
}

/// Every `Do` of `content` inflates the XObject it names and walks it with its own resources, or
/// the drawing ones, as pdf-extract does; each drawing is charged again.
fn draw(
    doc: &Document,
    content: &[u8],
    resources: Option<&Dictionary>,
    depth: usize,
    budget: &mut Budget,
) -> Result<(), PdfProblem> {
    // Both lopdf versions stop quietly at the first operation they cannot parse; a hard failure
    // is refused, since pdf-extract's older grammar might read past it into an unchecked `Do`.
    for operation in Content::decode_iter(content) {
        let operation = operation.map_err(|_| PdfProblem::Unreadable)?;
        let Some(xobject) = drawn_xobject(doc, resources, &operation) else {
            continue;
        };
        if depth == MAX_FORM_DEPTH {
            return Err(PdfProblem::Looped);
        }
        budget.charge(MIN_DRAW_BYTES)?;
        let inner = budget.inflate(xobject)?;
        let inner_resources = xobject
            .dict
            .get_deref(b"Resources", doc)
            .and_then(Object::as_dict)
            .ok()
            .or(resources);
        draw(doc, &inner, inner_resources, depth + 1, budget)?;
    }
    Ok(())
}

fn drawn_xobject<'a>(
    doc: &'a Document,
    resources: Option<&'a Dictionary>,
    operation: &Operation,
) -> Option<&'a Stream> {
    if operation.operator != "Do" {
        return None;
    }
    let name = operation.operands.first()?.as_name().ok()?;
    resources?
        .get_deref(b"XObject", doc)
        .and_then(Object::as_dict)
        .and_then(|xobjects| xobjects.get_deref(name, doc))
        .and_then(Object::as_stream)
        .ok()
}

/// Bytes left to inflate in one phase.
struct Budget {
    left: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            left: MAX_INFLATED_BYTES,
        }
    }

    fn charge(&mut self, bytes: usize) -> Result<(), PdfProblem> {
        self.left = self.left.checked_sub(bytes).ok_or(PdfProblem::Inflates)?;
        Ok(())
    }

    /// A stream that fails to decode for another reason is read raw, as pdf-extract reads it.
    fn inflate(&mut self, stream: &Stream) -> Result<Vec<u8>, PdfProblem> {
        let bytes = match stream.decompressed_content_with_limit(self.left) {
            Ok(bytes) => bytes,
            Err(error) if exceeds_limit(&error) => return Err(PdfProblem::Inflates),
            Err(_) => stream.content.clone(),
        };
        self.charge(bytes.len())?;
        Ok(bytes)
    }

    fn page_content(&mut self, doc: &Document, page_id: ObjectId) -> Result<Vec<u8>, PdfProblem> {
        let content = doc
            .get_page_content_with_limit(page_id, self.left)
            .map_err(|error| {
                if exceeds_limit(&error) {
                    PdfProblem::Inflates
                } else {
                    PdfProblem::Unreadable
                }
            })?;
        self.charge(content.len())?;
        Ok(content)
    }
}

fn exceeds_limit(error: &LopdfError) -> bool {
    matches!(
        error,
        LopdfError::Decompress(DecompressError::MemoryLimitExceeded { .. })
    )
}
