//! The marking of a project's layers: which files are the client's documentation, the technical
//! one and code, kept in the project's settings. Claude Code's marks and the person's are kept
//! apart, and the person's word is stronger. A mark only picks the layer of a file the app may
//! read anyway (a candidate): it never gives access to one.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::code_files::files_of_any_layer;
use crate::composer::{catalog_documents, is_pdf};
use crate::project_settings::{self, OnMalformed, SETTINGS_FILE};

const LAYERS_KEY: &str = "layers";
const CLAUDE_CODE_KEY: &str = "claude_code";

/// The development journal, which is no layer, and what the app writes itself: marked, its own
/// conclusions would be compared with the project they were drawn from.
const NEVER_MARKED: &[&str] = &["docs/journal/", "docs/mismatches/", "docs/summaries/"];

/// What a file is marked as; `None` is a file of no layer, such as a licence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileLayer {
    Client,
    Docs,
    Code,
    None,
}

impl FileLayer {
    /// The layer as `path` can have it: a PDF is never code, so one a folder of code holds, such
    /// as a datasheet, is technical documentation.
    pub(crate) fn fitting(self, path: &str) -> Self {
        match self {
            Self::Code if is_pdf(path) => Self::Docs,
            layer => layer,
        }
    }
}

/// How many files each layer holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LayerCounts {
    pub client: usize,
    pub docs: usize,
    pub code: usize,
}

impl LayerCounts {
    pub fn of(marks: &BTreeMap<String, FileLayer>) -> Self {
        let count = |wanted| marks.values().filter(|layer| **layer == wanted).count();
        Self {
            client: count(FileLayer::Client),
            docs: count(FileLayer::Docs),
            code: count(FileLayer::Code),
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Разметка слоёв в {SETTINGS_FILE} не читается: {0}")]
pub struct LayersError(String);

/// The marks by path, Claude Code's and the person's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerMarks {
    claude_code: BTreeMap<String, FileLayer>,
    person: BTreeMap<String, FileLayer>,
}

impl LayerMarks {
    pub fn layer_of(&self, path: &str) -> Option<FileLayer> {
        self.person
            .get(path)
            .or_else(|| self.claude_code.get(path))
            .map(|layer| layer.fitting(path))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredMarks {
    claude_code: Option<PathsByLayer>,
    person: Option<PathsByLayer>,
}

/// One author's marks as the file keeps them: a path a line, so a change reads well in git.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct PathsByLayer {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    client: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    docs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    code: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    none: Vec<String>,
}

impl PathsByLayer {
    fn of(marks: &BTreeMap<String, FileLayer>) -> Self {
        let mut paths = Self::default();
        for (path, layer) in marks {
            match layer {
                FileLayer::Client => &mut paths.client,
                FileLayer::Docs => &mut paths.docs,
                FileLayer::Code => &mut paths.code,
                FileLayer::None => &mut paths.none,
            }
            .push(path.clone());
        }
        paths
    }

    fn into_marks(self) -> Result<BTreeMap<String, FileLayer>, LayersError> {
        let mut marks = BTreeMap::new();
        for (layer, paths) in [
            (FileLayer::Client, self.client),
            (FileLayer::Docs, self.docs),
            (FileLayer::Code, self.code),
            (FileLayer::None, self.none),
        ] {
            for path in paths {
                if marks.get(&path).is_some_and(|marked| *marked != layer) {
                    return Err(LayersError(format!("«{path}» отнесён к двум слоям")));
                }
                marks.insert(path, layer);
            }
        }
        Ok(marks)
    }
}

/// The marks the project keeps; `None` while Claude Code has marked nothing, and the layers
/// follow from the folders.
pub fn read(root: &Path) -> Result<Option<LayerMarks>, LayersError> {
    let settings =
        project_settings::read(root).map_err(|error| LayersError(error.into_reason()))?;
    marks_in(&settings)
}

fn marks_in(settings: &Map<String, Value>) -> Result<Option<LayerMarks>, LayersError> {
    let Some(stored) = settings.get(LAYERS_KEY) else {
        return Ok(None);
    };
    let stored =
        StoredMarks::deserialize(stored).map_err(|error| LayersError(error.to_string()))?;
    let person = stored.person.unwrap_or_default().into_marks()?;
    let Some(claude_code) = stored.claude_code else {
        return Ok(None);
    };
    Ok(Some(LayerMarks {
        claude_code: claude_code.into_marks()?,
        person,
    }))
}

/// Keeps what Claude Code marked in place of its marks before; the person's stay. Settings or
/// marks that cannot be read are left as they are: the person's word may be in them.
pub fn write_claude_code(root: &Path, marks: &BTreeMap<String, FileLayer>) -> io::Result<()> {
    project_settings::change(root, OnMalformed::Refuse, |settings| {
        marks_in(settings).map_err(io::Error::other)?;
        let paths = serde_json::to_value(PathsByLayer::of(marks)).map_err(io::Error::other)?;
        let layers = settings
            .entry(LAYERS_KEY)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(layers) = layers {
            layers.insert(CLAUDE_CODE_KEY.to_string(), paths);
        }
        Ok(())
    })
}

/// The files a layer may be given to: all the composer packages by folders, and every Markdown
/// file, PDF without a Markdown twin and code file of the project, none of them hidden or behind
/// a link.
pub fn candidates(root: &Path) -> BTreeSet<String> {
    let mut files: BTreeSet<String> = files_of_any_layer(root).into_iter().collect();
    files.extend(catalog_documents(root));
    let twins: Vec<String> = files
        .iter()
        .filter(|file| is_pdf(file) && files.contains(&markdown_twin(file)))
        .cloned()
        .collect();
    for twin in twins {
        files.remove(&twin);
    }
    files.retain(|file| may_be_marked(file));
    files
}

/// `path` is relative to the project, with `/`.
pub(crate) fn may_be_marked(path: &str) -> bool {
    !NEVER_MARKED.iter().any(|dir| path.starts_with(dir))
}

fn markdown_twin(pdf: &str) -> String {
    let stem = pdf.rsplit_once('.').map_or(pdf, |(stem, _)| stem);
    format!("{stem}.md")
}

/// The candidates of each layer, sorted; those unmarked or of no layer are in none.
#[derive(Debug, Default)]
pub(crate) struct FilesByLayer {
    pub(crate) client: Vec<String>,
    pub(crate) docs: Vec<String>,
    pub(crate) code: Vec<String>,
}

/// The project's files by the marks it keeps; `None` without marks that can be read.
pub(crate) fn files_by_layer(root: &Path) -> Option<FilesByLayer> {
    let marks = read(root).ok().flatten()?;
    let mut files = FilesByLayer::default();
    for path in candidates(root) {
        match marks.layer_of(&path) {
            Some(FileLayer::Client) => files.client.push(path),
            Some(FileLayer::Docs) => files.docs.push(path),
            Some(FileLayer::Code) => files.code.push(path),
            Some(FileLayer::None) | None => {}
        }
    }
    Some(files)
}
