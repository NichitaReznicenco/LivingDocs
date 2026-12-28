//! Mismatch analysis: asks the notebook about each pair of layers and cuts its answers into a
//! report whose items point at exact lines of the project's files.

use std::fmt;
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

use crate::citing;
use crate::document::Catalog;
use crate::git;
use crate::manifest::{FileManifestStore, Manifest};
use crate::package::{HISTORY_NAME, PackageKind};
use crate::provider::{Answer, CreationStage, NotebookId, NotebookProvider, Reference, SourceId};
use crate::report_files;
use crate::sync::{
    PackageStatus, SyncError, SyncSummary, lost_notebook, project_key, sync_project_noting_edits,
    synced_notebook,
};

/// One of the three parts of a project compared with each other; the journal is none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Client,
    TechDocs,
    Code,
}

impl Layer {
    /// The layer a package belongs to; `None` for the journal, which no question is given.
    pub fn of(package: &str) -> Option<Self> {
        if package.starts_with(HISTORY_NAME) {
            return None;
        }
        Some(match PackageKind::of(package) {
            PackageKind::Client => Self::Client,
            PackageKind::Docs => Self::TechDocs,
            PackageKind::Code => Self::Code,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Client => "документация заказчика",
            Self::TechDocs => "техническая документация",
            Self::Code => "код",
        }
    }

    /// Why a pair without this layer was not checked: "нет кода".
    pub fn missing(self) -> &'static str {
        match self {
            Self::Client => "нет документации заказчика",
            Self::TechDocs => "нет технической документации",
            Self::Code => "нет кода",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MismatchKind {
    Contradiction,
    Unimplemented,
    Unrequested,
    OutOfScope,
}

impl MismatchKind {
    const ALL: [MismatchKind; 4] = [
        Self::Contradiction,
        Self::Unimplemented,
        Self::Unrequested,
        Self::OutOfScope,
    ];

    /// By the label the item starts with; markup and punctuation around it do not count.
    fn of_item(text: &str) -> Option<Self> {
        let start = letters(text);
        Self::ALL
            .into_iter()
            .find(|kind| start.starts_with(&letters(kind.label())))
    }

    /// `text`, an item of this kind, without the label it starts with and the marks and quotes
    /// around it, for where the label is shown apart; as it is when it starts with anything else. A
    /// quote after the label is of the label only when it was opened before it.
    pub(crate) fn without_label(self, text: &str) -> String {
        let label = letters(self.label());
        let last = text
            .char_indices()
            .filter(|(_, ch)| ch.is_alphabetic())
            .nth(label.chars().count() - 1);
        let Some((at, ch)) = last.filter(|_| letters(text).starts_with(&label)) else {
            return text.to_string();
        };
        let quoted = text
            .chars()
            .take_while(|ch| !ch.is_alphabetic())
            .any(|ch| "«“„\"".contains(ch));
        let mut told = &text[at + ch.len_utf8()..];
        if quoted {
            told = told.trim_start_matches(|ch: char| "*_:.»”“\"".contains(ch));
        }
        let told = told.trim_start_matches(|ch: char| ch.is_whitespace() || "*_:.—–-".contains(ch));
        let mut rest = told.chars();
        rest.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(rest).collect()
        })
    }

    /// The label an item of the answer starts with, worded as the glossary names the kind.
    pub fn label(self) -> &'static str {
        match self {
            Self::Contradiction => "Слои говорят разное",
            Self::Unimplemented => "Требование без реализации",
            Self::Unrequested => "Реализация без требования",
            Self::OutOfScope => "Сделано вне рамок",
        }
    }
}

/// What the analysis is doing now, in the order it goes; `Asking` counts only the pairs asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisStep {
    Syncing,
    Asking {
        number: usize,
        of: usize,
        left: Layer,
        right: Layer,
    },
    Placing,
    Writing,
}

impl AnalysisStep {
    /// The stage of creation this step belongs to.
    pub fn stage(&self) -> CreationStage {
        match self {
            Self::Syncing => CreationStage::Sending,
            Self::Asking { .. } => CreationStage::Generating,
            Self::Placing | Self::Writing => CreationStage::Saving,
        }
    }
}

impl fmt::Display for AnalysisStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syncing => f.write_str("синхронизация"),
            Self::Asking {
                number,
                of,
                left,
                right,
            } => write!(
                f,
                "вопрос {number} из {of}: {} ↔ {}",
                left.name(),
                right.name()
            ),
            Self::Placing => f.write_str("точные строки"),
            Self::Writing => f.write_str("запись отчёта"),
        }
    }
}

/// The step the analysis stopped at, and why.
#[derive(Debug, thiserror::Error)]
#[error("Анализ остановился на шаге «{step}»: {error}")]
pub struct AnalysisError {
    pub step: AnalysisStep,
    pub error: SyncError,
}

/// A report as saved in the project: `path` is its Markdown file, relative to the root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedReport {
    pub path: String,
    pub report: MismatchReport,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MismatchReport {
    /// RFC 3339.
    pub started_at: String,
    /// Full HEAD sha; `None` outside git or before the first commit.
    pub commit: Option<String>,
    /// The analysis's own sync sent files that differ from `commit`; absent when it did not and
    /// in reports saved before it was kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uncommitted: bool,
    pub pairs: Vec<PairReport>,
    /// Files the analysis's own sync left out and why; absent in reports saved before it was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<SyncWarning>,
}

/// A file a package of the sync left out, named as the sync summary names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncWarning {
    pub package: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairReport {
    pub left: Layer,
    pub right: Layer,
    #[serde(flatten)]
    pub state: PairState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairState {
    Checked {
        items: Vec<Item>,
    },
    NoMismatches,
    NotChecked {
        missing: Layer,
    },
    /// A package of one of the layers did not build, so the notebook holds an old version of it
    /// or none; the pair is not asked.
    PackageFailed {
        layer: Layer,
        package: String,
        reason: String,
    },
}

/// One mismatch: `kind` is `None` when the item's label is not one of the known kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub number: u32,
    pub kind: Option<MismatchKind>,
    pub text: String,
    pub places: Vec<Place>,
    /// The layers the item cites whose lines were found in none of their files, so they are not
    /// taken for silent; absent in reports saved before it was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unplaced: Vec<Layer>,
}

/// Exact lines of one side of a mismatch, 1-based and inclusive; in a PDF, `page` is its page and
/// the lines are counted within that page. `footnotes` are the numbers in the item's text that
/// led here, in order of appearance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub layer: Layer,
    pub package: String,
    pub path: String,
    pub line_from: usize,
    pub line_to: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub cited_text: String,
    #[serde(default)]
    pub footnotes: Vec<u32>,
}

/// Two layers compared by one question, and what each kind of mismatch means between them.
struct Pair {
    left: Layer,
    right: Layer,
    task: &'static str,
    kinds: &'static [(MismatchKind, &'static str)],
}

const PAIRS: [Pair; 3] = [
    Pair {
        left: Layer::Client,
        right: Layer::TechDocs,
        task: "Сравни документацию заказчика (пакет «Документация заказчика») с технической \
               документацией проекта (обзор проекта, глоссарий, архитектурные решения, описание \
               проекта, спеки и тикеты).",
        kinds: &[
            (
                MismatchKind::Contradiction,
                "техническая документация говорит не то, что документация заказчика",
            ),
            (
                MismatchKind::Unimplemented,
                "требования заказчика нет в технической документации",
            ),
            (
                MismatchKind::Unrequested,
                "в технической документации есть то, чего заказчик не просил",
            ),
        ],
    },
    Pair {
        left: Layer::Client,
        right: Layer::Code,
        task: "Сравни документацию заказчика (пакет «Документация заказчика») с кодом проекта \
               (пакеты «Код: …»).",
        kinds: &[
            (
                MismatchKind::Contradiction,
                "код делает не то, что просил заказчик",
            ),
            (
                MismatchKind::Unimplemented,
                "требование заказчика не реализовано в коде",
            ),
            (
                MismatchKind::Unrequested,
                "в коде есть то, чего заказчик не просил",
            ),
            (
                MismatchKind::OutOfScope,
                "в коде сделано то, что заказчик вынес за рамки",
            ),
        ],
    },
    Pair {
        left: Layer::TechDocs,
        right: Layer::Code,
        task: "Сравни техническую документацию проекта (обзор проекта, глоссарий, архитектурные \
               решения, описание проекта, спеки и тикеты) с кодом проекта (пакеты «Код: …»).",
        kinds: &[
            (
                MismatchKind::Contradiction,
                "документация говорит одно, а код делает другое",
            ),
            (
                MismatchKind::Unimplemented,
                "в документации описано то, чего нет в коде",
            ),
            (
                MismatchKind::Unrequested,
                "в коде есть то, чего нет в документации",
            ),
        ],
    },
];

pub(crate) const CLEAN_ANSWER: &str = "Несоответствий нет";

/// The pair of layers `question` is the analysis question of, told by its very wording.
pub(crate) fn pair_of_question(question: &str) -> Option<(Layer, Layer)> {
    PAIRS
        .iter()
        .find(|pair| pair.question() == question)
        .map(|pair| (pair.left, pair.right))
}

impl Pair {
    fn question(&self) -> String {
        let kinds = self
            .kinds
            .iter()
            .map(|(kind, meaning)| format!("«{}» — {meaning}", kind.label()))
            .collect::<Vec<_>>()
            .join("; ");
        format!(
            "{task} Найди несоответствия между ними. Виды несоответствий: {kinds}.\n\n\
             Ответь на русском только нумерованным списком, без вступления и заключения: один \
             пункт — одно несоответствие. Начни пункт с метки вида ровно так, как она написана \
             выше, дальше одной фразой — суть. Процитируй обе стороны, где они есть, дословно \
             и без перевода. Не ищи ошибки в коде: нужны только несоответствия между \
             этими двумя частями проекта. Не опирайся на предыдущие вопросы и ответы этого \
             разговора. Если несоответствий нет, ответь ровно «{CLEAN_ANSWER}».",
            task = self.task,
        )
    }

    /// Sources of both layers, by the manifest; or why the pair is not asked: a package of one
    /// of its layers did not build in this sync, or a layer has no packages.
    fn sources(
        &self,
        manifest: &Manifest,
        summary: &SyncSummary,
    ) -> Result<Vec<SourceId>, PairState> {
        if let Some(failed) = self.failed_package(summary) {
            return Err(failed);
        }
        self.sources_of_both(manifest)
            .map_err(|missing| PairState::NotChecked { missing })
    }

    fn failed_package(&self, summary: &SyncSummary) -> Option<PairState> {
        [self.left, self.right].into_iter().find_map(|layer| {
            summary
                .packages
                .iter()
                .find_map(|package| match &package.status {
                    PackageStatus::Failed { reason } if Layer::of(&package.name) == Some(layer) => {
                        Some(PairState::PackageFailed {
                            layer,
                            package: package.name.clone(),
                            reason: reason.clone(),
                        })
                    }
                    _ => None,
                })
        })
    }

    fn sources_of_both(&self, manifest: &Manifest) -> Result<Vec<SourceId>, Layer> {
        let of = |layer: Layer| -> Vec<SourceId> {
            manifest
                .packages
                .iter()
                .filter(|(name, _)| Layer::of(name) == Some(layer))
                .map(|(_, entry)| entry.source_id.clone())
                .collect()
        };
        let (left, right) = (of(self.left), of(self.right));
        if left.is_empty() {
            return Err(self.left);
        }
        if right.is_empty() {
            return Err(self.right);
        }
        Ok([left, right].concat())
    }
}

/// Syncs the project first, so the exact lines match the files as they are now, then asks one
/// question per pair of layers, each narrowed to the sources of its pair, and only then ties the
/// answers to exact lines. `on_step` hears of every step before it runs.
pub fn analyze_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
    started_at: DateTime<FixedOffset>,
    on_step: &mut dyn FnMut(&AnalysisStep),
) -> Result<SavedReport, AnalysisError> {
    let mut progress = Progress::start(on_step);
    let Synced {
        summary,
        uncommitted,
        manifest,
        notebook,
    } = synced(root, provider, store, started_at).map_err(|error| progress.fail(error))?;
    let answers = ask_pairs(provider, &notebook, &manifest, &summary, &mut progress)?;
    progress.enter(AnalysisStep::Placing);
    let catalog = Catalog::load(root).map_err(|error| progress.fail(error))?;
    let pairs = answers
        .into_iter()
        .map(|(pair, answer)| PairReport {
            left: pair.left,
            right: pair.right,
            state: match answer {
                Err(unasked) => unasked,
                Ok(answer) => report_on(answer, pair.left, &manifest, &catalog),
            },
        })
        .collect();
    let report = MismatchReport {
        started_at: started_at.to_rfc3339(),
        commit: git::head_sha(root),
        uncommitted,
        pairs,
        warnings: sync_warnings(&summary),
    };
    progress.enter(AnalysisStep::Writing);
    let path =
        report_files::save(root, &report, started_at).map_err(|error| progress.fail(error))?;
    Ok(SavedReport { path, report })
}

fn sync_warnings(summary: &SyncSummary) -> Vec<SyncWarning> {
    summary
        .packages
        .iter()
        .flat_map(|package| {
            package.warnings.iter().map(|text| SyncWarning {
                package: package.name.clone(),
                text: text.clone(),
            })
        })
        .collect()
}

/// A pair of layers with the notebook's answer, or the state of a pair that was not asked.
type PairAnswer = (&'static Pair, Result<Answer, PairState>);

/// One answer per pair of layers, in order; a pair lacking a layer or with a package that did
/// not build is not asked.
fn ask_pairs(
    provider: &dyn NotebookProvider,
    notebook: &NotebookId,
    manifest: &Manifest,
    summary: &SyncSummary,
    progress: &mut Progress<'_>,
) -> Result<Vec<PairAnswer>, AnalysisError> {
    let questions: Vec<_> = PAIRS
        .iter()
        .map(|pair| (pair, pair.sources(manifest, summary)))
        .collect();
    let of = questions
        .iter()
        .filter(|(_, sources)| sources.is_ok())
        .count();
    let mut answers = Vec::with_capacity(questions.len());
    let mut asked = 0;
    for (pair, sources) in questions {
        let answer = match sources {
            Err(unasked) => Err(unasked),
            Ok(sources) => {
                asked += 1;
                progress.enter(AnalysisStep::Asking {
                    number: asked,
                    of,
                    left: pair.left,
                    right: pair.right,
                });
                let answer = provider
                    .ask(notebook, &pair.question(), &sources)
                    .map_err(|error| progress.fail(lost_notebook(error, manifest, provider)))?;
                Ok(answer)
            }
        };
        answers.push((pair, answer));
    }
    Ok(answers)
}

/// The step the analysis is at, told to the caller as it begins and named by a failure.
struct Progress<'a> {
    current: AnalysisStep,
    on_step: &'a mut dyn FnMut(&AnalysisStep),
}

impl<'a> Progress<'a> {
    fn start(on_step: &'a mut dyn FnMut(&AnalysisStep)) -> Self {
        on_step(&AnalysisStep::Syncing);
        Self {
            current: AnalysisStep::Syncing,
            on_step,
        }
    }

    fn enter(&mut self, step: AnalysisStep) {
        (self.on_step)(&step);
        self.current = step;
    }

    fn fail(&self, error: SyncError) -> AnalysisError {
        AnalysisError {
            step: self.current.clone(),
            error,
        }
    }
}

/// What a fresh sync of the project leaves: `uncommitted` when it sent files that differ from
/// HEAD.
struct Synced {
    summary: SyncSummary,
    uncommitted: bool,
    manifest: Manifest,
    notebook: NotebookId,
}

fn synced(
    root: &Path,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
    started_at: DateTime<FixedOffset>,
) -> Result<Synced, SyncError> {
    let (summary, uncommitted) = sync_project_noting_edits(root, provider, store, started_at)?;
    let manifest = store.load(&project_key(root)?)?;
    let notebook = synced_notebook(&manifest)?.clone();
    Ok(Synced {
        summary,
        uncommitted,
        manifest,
        notebook,
    })
}

fn report_on(answer: Answer, left: Layer, manifest: &Manifest, catalog: &Catalog) -> PairState {
    if is_clean(&answer.text) {
        return PairState::NoMismatches;
    }
    let items = split_items(&answer.text)
        .into_iter()
        .map(|(number, text)| {
            let (places, unplaced) = places(&text, &answer.references, left, manifest, catalog);
            Item {
                number,
                kind: MismatchKind::of_item(&text),
                places,
                unplaced,
                text,
            }
        })
        .collect();
    PairState::Checked { items }
}

/// Cuts the answer as Markdown reads a list. A line indented past its item's number stays in the
/// item, so a nested list or an indented paragraph does, and so do bullets and quotes; other
/// unindented text after a blank line, or a heading, closes the item. Text outside the items is
/// left out. A line numbered as the next item, or `1.` for a list numbered afresh, starts an
/// item, and the report's numbers go on in order. An answer that is not a list is one item.
fn split_items(text: &str) -> Vec<(u32, String)> {
    let mut items: Vec<(u32, String)> = Vec::new();
    let mut open: Option<OpenItem> = None;
    let mut listed = 0;
    for line in text.lines() {
        let body = line.trim_start();
        let indent = line.len() - body.len();
        let blank = body.is_empty();
        if blank || open.as_ref().is_some_and(|item| item.nests(indent)) {
            if let Some(item) = &mut open {
                item.after_blank = blank;
                push_line(&mut items, line);
            }
            continue;
        }
        if let Some((number, rest)) = item_start(line, listed) {
            listed = number;
            open = Some(OpenItem {
                number_at: indent,
                after_blank: false,
            });
            items.push((items.len() as u32 + 1, rest.to_string()));
            continue;
        }
        let so_far = items.last().map_or("", |(_, item)| item.as_str());
        match &mut open {
            Some(item) if item.keeps(body, so_far) => {
                item.after_blank = false;
                push_line(&mut items, line);
            }
            _ => open = None,
        }
    }
    if items.is_empty() {
        return vec![(1, text.trim().to_string())];
    }
    items
        .into_iter()
        .map(|(number, item)| (number, item.trim().to_string()))
        .collect()
}

/// Indent from which a line sits inside the item above it rather than beside it.
pub(crate) const NESTED_INDENT: usize = 2;

/// Starts of an unindented bullet or quote, which Markdown keeps in the item above.
pub(crate) const LIST_OR_QUOTE: [&str; 4] = ["* ", "- ", "+ ", ">"];

/// The item being cut: where its number stands and whether a blank line came last.
struct OpenItem {
    number_at: usize,
    after_blank: bool,
}

impl OpenItem {
    fn nests(&self, indent: usize) -> bool {
        indent >= self.number_at + NESTED_INDENT
    }

    /// Whether an unindented line that numbers no item still belongs here: the text of a bare
    /// number, a bullet or quote, or a line running on with no blank line or heading between.
    fn keeps(&self, body: &str, so_far: &str) -> bool {
        so_far.trim().is_empty()
            || LIST_OR_QUOTE.iter().any(|start| body.starts_with(start))
            || (!self.after_blank && !body.starts_with('#'))
    }
}

/// The list number and text of the item `line` starts: the one after `listed`, or `1.` for a
/// list numbered afresh.
fn item_start(line: &str, listed: u32) -> Option<(u32, &str)> {
    if let Some(rest) = numbered(line, listed + 1) {
        return Some((listed + 1, rest));
    }
    (listed > 0)
        .then(|| numbered(line, 1))
        .flatten()
        .map(|rest| (1, rest))
}

fn push_line(items: &mut [(u32, String)], line: &str) {
    if let Some((_, item)) = items.last_mut() {
        item.push('\n');
        item.push_str(line);
    }
}

/// `1. text`, `**1.** text` and a bare `1.` whose text follows on the next lines.
fn numbered(line: &str, number: u32) -> Option<&str> {
    let rest = line.trim_start().trim_start_matches(EMPHASIS);
    let rest = rest.strip_prefix(&number.to_string())?;
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    let rest = rest.trim_start_matches(EMPHASIS);
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
}

const EMPHASIS: [char; 2] = ['*', '_'];

/// The exact lines of every footnote of `text` that leads to a project file still holding its
/// quote, each with the footnotes that led to it; a footnote on the journal, on a source outside
/// the project or on a changed file is no place. Places of the pair's `left` layer come first,
/// then the right one's, each in order of the footnotes. With them, the layers cited without any
/// such place.
fn places(
    text: &str,
    references: &[Reference],
    left: Layer,
    manifest: &Manifest,
    catalog: &Catalog,
) -> (Vec<Place>, Vec<Layer>) {
    let last = references.iter().map(|r| r.number).max().unwrap_or(0);
    let mut places: Vec<Place> = Vec::new();
    let mut unplaced: Vec<Layer> = Vec::new();
    for number in citing::footnotes(text, last) {
        for reference in references.iter().filter(|r| r.number == number) {
            let Some(place) = place(reference, manifest, catalog, text) else {
                let layer = citing::cited_package(reference, manifest).and_then(Layer::of);
                unplaced.extend(layer.filter(|layer| !unplaced.contains(layer)));
                continue;
            };
            let at = |p: &Place| (p.path.clone(), p.page, p.line_from, p.line_to);
            match places.iter_mut().find(|p| at(p) == at(&place)) {
                Some(known) if known.footnotes.contains(&number) => {}
                Some(known) => known.footnotes.push(number),
                None => places.push(place),
            }
        }
    }
    places.sort_by_key(|place| place.layer != left);
    unplaced.retain(|layer| places.iter().all(|place| place.layer != *layer));
    (places, unplaced)
}

fn place(
    reference: &Reference,
    manifest: &Manifest,
    catalog: &Catalog,
    about: &str,
) -> Option<Place> {
    let lines = citing::cited_lines(reference, manifest, catalog, about)?;
    Some(Place {
        layer: lines.layer,
        package: lines.package,
        path: lines.path,
        line_from: lines.line_from,
        line_to: lines.line_to,
        page: lines.page,
        cited_text: reference.cited_text.clone(),
        footnotes: vec![reference.number],
    })
}

/// "Несоответствий нет." and "**Несоответствий нет**" alike: only letters count.
fn is_clean(text: &str) -> bool {
    letters(text) == letters(CLEAN_ANSWER)
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect()
}
