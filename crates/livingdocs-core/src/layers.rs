//! The marking of a project's layers: which files are the client's documentation, the technical
//! one and code, kept in the project's settings. Claude Code's marks and the person's are kept
//! apart, and the person's word is stronger. Until Claude Code has marked anything, the layers
//! follow from the folders, with the person's word over them. A mark only picks the layer of a
//! file the app may read anyway (a candidate): it never gives access to one.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::code_files::{code_modules, files_of_any_layer};
use crate::composer::{catalog_documents, is_client_document, is_pdf};
use crate::project_settings::{self, OnMalformed, SETTINGS_FILE};

const LAYERS_KEY: &str = "layers";
const CLAUDE_CODE_KEY: &str = "claude_code";
const PERSON_KEY: &str = "person";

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
    pub fn of(layers: impl IntoIterator<Item = FileLayer>) -> Self {
        let mut counts = Self::default();
        for layer in layers {
            match layer {
                FileLayer::Client => counts.client += 1,
                FileLayer::Docs => counts.docs += 1,
                FileLayer::Code => counts.code += 1,
                FileLayer::None => {}
            }
        }
        counts
    }
}

#[derive(Debug, thiserror::Error)]
#[error("Разметка слоёв в {SETTINGS_FILE} не читается, исправьте файл: {0}")]
pub struct LayersError(String);

/// Whose word the layer of a file is; `Folder` is where the file lies, in a project Claude Code
/// has not marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkedBy {
    ClaudeCode,
    Person,
    Folder,
}

/// A file and its layer; neither a layer nor an author while the file waits for a mark.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileMark {
    pub path: String,
    pub layer: Option<FileLayer>,
    pub by: Option<MarkedBy>,
}

/// The marks by path. Claude Code's are absent until it has marked the project.
#[derive(Default)]
struct LayerMarks {
    claude_code: Option<BTreeMap<String, FileLayer>>,
    person: BTreeMap<String, FileLayer>,
}

impl LayerMarks {
    fn of(&self, path: &str) -> Option<(FileLayer, MarkedBy)> {
        let person = self.person.get(path).map(|layer| (layer, MarkedBy::Person));
        let claude_code = || {
            let layer = self.claude_code.as_ref()?.get(path)?;
            Some((layer, MarkedBy::ClaudeCode))
        };
        person
            .or_else(claude_code)
            .map(|(layer, by)| (layer.fitting(path), by))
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

fn read(root: &Path) -> Result<LayerMarks, LayersError> {
    let settings =
        project_settings::read(root).map_err(|error| LayersError(error.into_reason()))?;
    marks_in(&settings)
}

fn marks_in(settings: &Map<String, Value>) -> Result<LayerMarks, LayersError> {
    let Some(stored) = settings.get(LAYERS_KEY) else {
        return Ok(LayerMarks::default());
    };
    let stored =
        StoredMarks::deserialize(stored).map_err(|error| LayersError(error.to_string()))?;
    Ok(LayerMarks {
        claude_code: stored
            .claude_code
            .map(PathsByLayer::into_marks)
            .transpose()?,
        person: stored.person.unwrap_or_default().into_marks()?,
    })
}

/// Keeps what Claude Code marked in place of its marks before; the person's stay. Settings or
/// marks that cannot be read are left as they are: the person's word may be in them.
pub fn write_claude_code(root: &Path, marks: &BTreeMap<String, FileLayer>) -> io::Result<()> {
    change_marks(root, |_| Ok((CLAUDE_CODE_KEY, marks.clone())))
}

/// Adds what Claude Code marked of the files that appeared since, and drops its marks of files the
/// project no longer offers; a mark it made before and the person's stay. Refused once its marks
/// before are gone: with the new files' alone, every other file would wait for a mark.
pub fn add_claude_code(root: &Path, marks: &BTreeMap<String, FileLayer>) -> io::Result<()> {
    let offered = candidates(root);
    change_marks(root, |kept| {
        let mut all = kept
            .claude_code
            .ok_or_else(|| io::Error::other("прежней разметки слоёв в нём больше нет"))?;
        all.retain(|path, _| offered.contains(path));
        for (path, layer) in marks {
            all.entry(path.clone()).or_insert(*layer);
        }
        Ok((CLAUDE_CODE_KEY, all))
    })
}

/// Keeps the person's word on the layer of the files, stronger than Claude Code's and the folder's:
/// of all of them at once, or of none when the project does not offer one.
pub fn set_by_person(root: &Path, paths: &[impl AsRef<str>], layer: FileLayer) -> io::Result<()> {
    let candidates = candidates(root);
    let paths = || paths.iter().map(AsRef::as_ref);
    if let Some(path) = paths().find(|path| !candidates.contains(*path)) {
        return Err(io::Error::other(format!(
            "«{path}» нет среди файлов, которым можно поставить слой"
        )));
    }
    change_marks(root, |kept| {
        let mut person = kept.person;
        person.extend(paths().map(|path| (path.to_string(), layer.fitting(path))));
        Ok((PERSON_KEY, person))
    })
}

/// Replaces the marks of one author with what `alter` makes of the marks kept now.
fn change_marks(
    root: &Path,
    alter: impl FnOnce(LayerMarks) -> io::Result<(&'static str, BTreeMap<String, FileLayer>)>,
) -> io::Result<()> {
    project_settings::change(root, OnMalformed::Refuse, |settings| {
        let kept = marks_in(settings).map_err(io::Error::other)?;
        let (author, marks) = alter(kept)?;
        let paths = serde_json::to_value(PathsByLayer::of(&marks)).map_err(io::Error::other)?;
        let layers = settings
            .entry(LAYERS_KEY)
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(layers) = layers {
            layers.insert(author.to_string(), paths);
        }
        Ok(())
    })
}

/// Every file a layer may be given to, with the layer it has now: those waiting for a mark first,
/// then by path.
pub fn files(root: &Path) -> Result<Vec<FileMark>, LayersError> {
    let marks = read(root)?;
    let by_folders = marks.claude_code.is_none().then(|| layers_by_folders(root));
    let by_folder = |path: &str| {
        let layers = by_folders.as_ref()?;
        let layer = layers.get(path).copied().unwrap_or(FileLayer::None);
        Some((layer, MarkedBy::Folder))
    };
    let mut files: Vec<FileMark> = candidates(root)
        .into_iter()
        .map(|path| {
            let mark = marks.of(&path).or_else(|| by_folder(&path));
            FileMark {
                path,
                layer: mark.map(|(layer, _)| layer),
                by: mark.map(|(_, by)| by),
            }
        })
        .collect();
    files.sort_by_key(|file| file.layer.is_some());
    Ok(files)
}

/// The files waiting for a mark, which go to no package; `None` while Claude Code has marked
/// nothing, and no file waits.
pub fn unmarked(root: &Path) -> Result<Option<BTreeSet<String>>, LayersError> {
    let marks = read(root)?;
    if marks.claude_code.is_none() {
        return Ok(None);
    }
    let mut files = candidates(root);
    files.retain(|path| marks.of(path).is_none());
    Ok(Some(files))
}

pub(crate) fn waits_for_mark(root: &Path, path: &str) -> bool {
    matches!(unmarked(root), Ok(Some(files)) if files.contains(path))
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

/// The project's files by the marks it keeps; `None` without any, or when they cannot be read. The
/// person's marks alone go over the folders, so every file they do not name is packaged as before.
pub(crate) fn files_by_layer(root: &Path) -> Option<FilesByLayer> {
    let marks = read(root).ok()?;
    let mut layers = match marks.claude_code {
        Some(_) => BTreeMap::new(),
        None if marks.person.is_empty() => return None,
        None => layers_by_folders(root),
    };
    for path in candidates(root) {
        if let Some((layer, _)) = marks.of(&path) {
            layers.insert(path, layer);
        }
    }
    let mut files = FilesByLayer::default();
    for (path, layer) in layers {
        match layer {
            FileLayer::Client => files.client.push(path),
            FileLayer::Docs => files.docs.push(path),
            FileLayer::Code => files.code.push(path),
            FileLayer::None => {}
        }
    }
    Some(files)
}

/// Every file packaged by folders, with the layer of its package.
fn layers_by_folders(root: &Path) -> BTreeMap<String, FileLayer> {
    let code = code_modules(root)
        .into_values()
        .flatten()
        .map(|path| (path, FileLayer::Code));
    let documents = catalog_documents(root).into_iter().map(|path| {
        let layer = if is_client_document(&path) {
            FileLayer::Client
        } else {
            FileLayer::Docs
        };
        (path, layer)
    });
    code.chain(documents).collect()
}
