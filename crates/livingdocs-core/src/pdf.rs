//! Text of a PDF page by page, read in pure Rust. A parser panic on a malformed file counts as an
//! unreadable PDF, so one bad client document cannot take the sync down.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The parser decompresses streams in memory and nothing catches an out-of-memory or a stack
/// overflow, so a file is sized before a byte of it is read; the client's brief is 150 KB.
pub(crate) const MAX_PDF_BYTES: u64 = 20 * 1024 * 1024;
const MAX_PDF_LABEL: &str = "20 МБ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PdfProblem {
    NoText,
    Unreadable,
    TooLarge,
}

impl fmt::Display for PdfProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoText => f.write_str("нет текстового слоя"),
            Self::Unreadable => f.write_str("не читается как PDF"),
            Self::TooLarge => write!(f, "больше {MAX_PDF_LABEL}"),
        }
    }
}

/// A page of a PDF with its 1-based number and its text without blank lines around it.
pub(crate) struct Page {
    pub number: u32,
    pub text: String,
}

/// The pages that hold text; pages without any are left out and keep the others' numbers.
pub(crate) fn pages(bytes: &[u8]) -> Result<Vec<Page>, PdfProblem> {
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
