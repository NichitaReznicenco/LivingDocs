//! Client PDFs refused for what they are, remembered by the SHA-256 of their content in one file
//! of the app's data folder. The window and the `Stop` hook share it, so a PDF that exhausted
//! its child is not read again, by either, until its content changes.
//!
//! The file is a cache: unreadable, oversized or garbled, it counts as empty; a write that fails
//! or loses a race with another process only costs one more reading.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::pdf::PdfProblem;
use crate::store_file::write_json_atomically;

/// Thousands of refusals, far more than any folder of client PDFs gives; a file past it starts
/// over, so it never grows without bound.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Refusals {
    file: PathBuf,
}

impl Refusals {
    pub(crate) fn new(file: PathBuf) -> Self {
        Self { file }
    }

    pub(crate) fn known(&self, key: &str) -> Option<PdfProblem> {
        self.load().get(key).copied()
    }

    pub(crate) fn remember(&self, key: &str, problem: PdfProblem) {
        let mut refusals = self.load();
        refusals.insert(key.to_string(), problem);
        let _ = write_json_atomically(&self.file, &refusals);
    }

    fn load(&self) -> BTreeMap<String, PdfProblem> {
        let mut json = Vec::new();
        let read = fs::File::open(&self.file)
            .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut json));
        if read.is_err() || json.len() as u64 > MAX_FILE_BYTES {
            return BTreeMap::new();
        }
        serde_json::from_slice(&json).unwrap_or_default()
    }
}

/// The key a PDF is remembered under: its content, wherever the file lies, and the `reader`
/// that refused it, so another version of the app or other limits read it again.
pub(crate) fn key_of(reader: &str, bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(reader.as_bytes());
    hash.update([0]);
    hash.update(bytes);
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
