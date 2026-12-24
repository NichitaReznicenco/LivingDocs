//! Composer: builds packages from project documentation and code.
//!
//! Only the allowlisted catalog is read, all of it from the repository: `README.md`,
//! `CONTEXT.md`, `docs/adr/*.md`, `docs/journal/<YYYY-MM-DD>/*.md`, `docs/specs/*.md`,
//! `docs/issues/*.md`, `docs/*.md`, `docs/client/**/*.md`, `docs/client/**/*.pdf` without a
//! Markdown twin, and the code files (see `code_files`), one code package per module. A project
//! whose layers are marked (see `layers`) has its files packaged by the marks instead, wherever
//! they lie; the names of the packages stay, so a layer is still told by them.
//! Every document passes secret redaction before it is packaged.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, FixedOffset, NaiveDate};

use crate::code_files::{by_module, code_modules};
use crate::layers::{self, FilesByLayer};
use crate::package::{
    CLIENT_PACKAGE_NAME, CODE_PACKAGE_PREFIX, HISTORY_NAME, Header, PART_SUFFIX_START, Package,
    TECH_DOCS_PACKAGE_NAME, content_hash, format_built_at, hex_sha256, render,
};
use crate::pdf::{self, MAX_PDF_BYTES, Page, PdfProblem};
use crate::secrets::redact;

/// Comfortably below the notebook's per-source limit of 500 000 words.
pub const DEFAULT_MAX_PACKAGE_BYTES: usize = 1_000_000;
/// All client PDFs of one build share it, so a folder of slow PDFs cannot stall every sync of
/// the `Stop` hook; a brief reads in under a second.
pub const DEFAULT_MAX_PDF_READING: Duration = Duration::from_secs(60);
const BYTE_ORDER_MARK: char = '\u{feff}';

pub struct BuildContext<'a> {
    pub repo: &'a Path,
    pub project: &'a str,
    pub built_at: DateTime<FixedOffset>,
    /// Upper bound for a package body; larger packages are split into parts.
    pub max_package_bytes: usize,
    /// Time all client PDFs of this build may take to read; the ones past it are left out.
    pub max_pdf_reading: Duration,
    /// Commit label for the given repository document files (relative to `repo`).
    pub commit_label: &'a dyn Fn(&[String]) -> String,
}

/// A catalog package as composed. A left-out one (`Skipped`, `Failed`) keeps in `files` the files
/// it would be built from, where they were known when it was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageOutcome {
    Ready(Package),
    Skipped {
        name: String,
        reason: String,
        files: Vec<String>,
    },
    Failed {
        name: String,
        reason: String,
        files: Vec<String>,
    },
}

impl PackageOutcome {
    pub fn name(&self) -> &str {
        match self {
            Self::Ready(package) => &package.name,
            Self::Skipped { name, .. } | Self::Failed { name, .. } => name,
        }
    }
}

/// A package made of exactly one repository file, whose text becomes the body verbatim.
struct SingleFilePackage {
    name: &'static str,
    file: &'static str,
    contents: &'static str,
}

const OVERVIEW: SingleFilePackage = SingleFilePackage {
    name: "Обзор проекта",
    file: "README.md",
    contents: "обзор проекта (README.md)",
};

const GLOSSARY: SingleFilePackage = SingleFilePackage {
    name: "Глоссарий домена",
    file: "CONTEXT.md",
    contents: "глоссарий предметной области (CONTEXT.md)",
};

const MARKDOWN_EXTENSION: &str = ".md";
const PDF_EXTENSION: &str = ".pdf";
const DECISIONS_NAME: &str = "Архитектурные решения";
const DECISIONS_DIR: &str = "docs/adr";
const HISTORY_DIR: &str = "docs/journal";
const JOURNAL_DAY_FORMAT: &str = "%Y-%m-%d";
const JOURNAL_MONTH_FORMAT: &str = "%Y-%m";
const SPECS_NAME: &str = "Спеки и тикеты";
const SPECS_DIR: &str = "docs/specs";
const TICKETS_DIR: &str = "docs/issues";
const DOCS_DIR: &str = "docs";
const DESCRIPTION_NAME: &str = "Описание проекта";
const CLIENT_DIR: &str = "docs/client";
const SECTION_SEPARATOR: &str = "\n";

/// Every package of the catalog, in catalog order.
pub fn compose(ctx: &BuildContext) -> Vec<PackageOutcome> {
    compose_into(ctx, None)
}

/// The packages and, by path, the pages of every client PDF read for them, so a caller that
/// looks into the PDFs reads none of them twice.
pub(crate) fn compose_with_pdf_pages(
    ctx: &BuildContext,
) -> (Vec<PackageOutcome>, BTreeMap<String, Vec<Page>>) {
    let mut pdf_pages = BTreeMap::new();
    let outcomes = compose_into(ctx, Some(&mut pdf_pages));
    (outcomes, pdf_pages)
}

fn compose_into(
    ctx: &BuildContext,
    pdf_pages: Option<&mut BTreeMap<String, Vec<Page>>>,
) -> Vec<PackageOutcome> {
    match layers::files_by_layer(ctx.repo) {
        Some(files) => by_marks(ctx, files, pdf_pages),
        None => by_folders(ctx, pdf_pages),
    }
}

fn by_folders(
    ctx: &BuildContext,
    pdf_pages: Option<&mut BTreeMap<String, Vec<Page>>>,
) -> Vec<PackageOutcome> {
    let mut outcomes = Vec::new();
    outcomes.extend(single_file(ctx, &OVERVIEW));
    outcomes.extend(single_file(ctx, &GLOSSARY));
    outcomes.extend(decisions(ctx, markdown_files(ctx.repo, DECISIONS_DIR)));
    outcomes.extend(history(ctx));
    outcomes.extend(specs_and_tickets(ctx, specs_and_ticket_files(ctx.repo)));
    outcomes.extend(description(ctx, markdown_files(ctx.repo, DOCS_DIR)));
    outcomes.extend(client(ctx, pdf_pages));
    outcomes.extend(code(ctx, code_modules(ctx.repo)));
    outcomes
}

/// The technical documentation goes to the package of its folder, or to one of its own from
/// anywhere else; the journal is no layer and stays as it is. The client's PDFs are read first,
/// so manuals never use up the time meant for the brief.
fn by_marks(
    ctx: &BuildContext,
    files: FilesByLayer,
    mut pdf_pages: Option<&mut BTreeMap<String, Vec<Page>>>,
) -> Vec<PackageOutcome> {
    let reading = Reading {
        pdf_deadline: Instant::now() + ctx.max_pdf_reading,
        unreadable: UnreadableText::LeftOut,
    };
    let client = if files.client.is_empty() {
        let reason = "в разметке слоёв нет документов заказчика";
        vec![skipped(CLIENT_PACKAGE_NAME, reason)]
    } else {
        let plan = PackagePlan::marked(CLIENT_PACKAGE_NAME, "документация заказчика");
        documentation(ctx, &plan, &files.client, reading, pdf_pages.as_deref_mut())
    };
    let mut tech_docs = files.docs;
    let mut outcomes = Vec::new();
    for package in [&OVERVIEW, &GLOSSARY] {
        let taken = take_files(&mut tech_docs, |path| path == package.file);
        if taken.is_empty() && ctx.repo.join(package.file).exists() {
            let reason = format!("{} не размечен как техническая документация", package.file);
            outcomes.push(skipped(package.name, &reason));
        } else {
            outcomes.extend(single_file(ctx, package));
        }
    }
    let adrs = take_files(&mut tech_docs, |path| is_markdown_in(path, DECISIONS_DIR));
    outcomes.extend(decisions(ctx, adrs));
    outcomes.extend(history(ctx));
    let mut specs = take_files(&mut tech_docs, |path| is_markdown_in(path, SPECS_DIR));
    specs.extend(take_files(&mut tech_docs, |path| {
        is_markdown_in(path, TICKETS_DIR)
    }));
    outcomes.extend(specs_and_tickets(ctx, specs));
    let described = take_files(&mut tech_docs, |path| is_markdown_in(path, DOCS_DIR));
    outcomes.extend(description(ctx, described));
    if !tech_docs.is_empty() {
        let plan = PackagePlan::marked(
            TECH_DOCS_PACKAGE_NAME,
            "техническая документация из остальных папок",
        );
        outcomes.extend(documentation(ctx, &plan, &tech_docs, reading, pdf_pages));
    }
    outcomes.extend(client);
    outcomes.extend(code(ctx, by_module(files.code)));
    outcomes
}

/// Takes out of `files` those that `wanted` accepts, both keeping their order.
fn take_files(files: &mut Vec<String>, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let (taken, left) = std::mem::take(files)
        .into_iter()
        .partition(|path| wanted(path));
    *files = left;
    taken
}

fn is_markdown_in(path: &str, dir: &str) -> bool {
    path.rsplit_once('/')
        .is_some_and(|(folder, name)| folder == dir && is_markdown_file(name))
}

/// Whether a file `catalog_documents` lists is the client's.
pub(crate) fn is_client_document(path: &str) -> bool {
    path.strip_prefix(CLIENT_DIR)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether the path is of the overview or the glossary, packaged each by its own name.
pub(crate) fn is_root_document(path: &str) -> bool {
    [OVERVIEW.file, GLOSSARY.file].contains(&path)
}

/// The documentation files packaged by folders: of every package but the journal and code.
pub(crate) fn catalog_documents(repo: &Path) -> Vec<String> {
    let mut files: Vec<String> = [OVERVIEW.file, GLOSSARY.file]
        .into_iter()
        .filter(|file| {
            fs::symlink_metadata(repo.join(file)).is_ok_and(|metadata| metadata.is_file())
        })
        .map(str::to_string)
        .collect();
    files.extend(markdown_files(repo, DECISIONS_DIR));
    files.extend(specs_and_ticket_files(repo));
    files.extend(markdown_files(repo, DOCS_DIR));
    files.extend(client_tree(repo, CLIENT_DIR));
    files
}

/// The files the packages are made of, told by their places and marks alone. None is read, so one
/// that cannot be is still among them, though its package would go without it.
pub(crate) fn packaged_files(repo: &Path) -> Vec<String> {
    let mut files = match layers::files_by_layer(repo) {
        Some(marked) => [marked.client, marked.docs, marked.code].concat(),
        None => {
            let mut files = catalog_documents(repo);
            files.extend(code_modules(repo).into_values().flatten());
            files
        }
    };
    let days = journal_days(repo).into_iter();
    files.extend(days.flat_map(|day| journal_files(repo, day)));
    files
}

/// One package per code module. A project without code gets none, not a skipped one. A file
/// that is a link, is not UTF-8 or cannot be read is left out with a warning instead of
/// failing the whole module; a module of only such files is skipped with them. A file that
/// vanished during the build leaves no trace.
fn code(ctx: &BuildContext, modules: BTreeMap<String, Vec<String>>) -> Vec<PackageOutcome> {
    modules
        .into_iter()
        .flat_map(|(module, files)| code_module(ctx, &module, files))
        .collect()
}

fn code_module(ctx: &BuildContext, module: &str, files: Vec<String>) -> Vec<PackageOutcome> {
    let name = format!("{CODE_PACKAGE_PREFIX}{module}");
    let mut documents = Vec::with_capacity(files.len());
    let mut left_out = LeftOut::default();
    for path in files {
        match read_document(ctx.repo, &path) {
            Ok(text) => documents.push(Document {
                path,
                body: Body::Text(text),
            }),
            Err(problem) => {
                if let Some(warning) = problem.left_out_warning(&path) {
                    left_out.push(path, warning);
                }
            }
        }
    }
    if documents.is_empty() {
        return left_out.into_skipped(&name).into_iter().collect();
    }
    let contents = format!("код модуля {module}: исходники и тесты");
    let outcomes = assemble(ctx, &PackagePlan::marked(&name, &contents), &documents);
    left_out.attach_to_first(outcomes)
}

/// The files a package goes without, by path, and the warning naming each.
#[derive(Default)]
struct LeftOut {
    files: Vec<String>,
    warnings: Vec<String>,
}

impl LeftOut {
    fn push(&mut self, path: String, warning: String) {
        self.files.push(path);
        self.warnings.push(warning);
    }

    /// The package left out for want of any readable file, or none when nothing was left out.
    fn into_skipped(self, name: &str) -> Option<PackageOutcome> {
        (!self.files.is_empty()).then(|| PackageOutcome::Skipped {
            name: name.into(),
            reason: self.warnings.join("; "),
            files: self.files,
        })
    }

    /// The warnings and files go on the first part, as the sync summary tells them once.
    fn attach_to_first(self, mut outcomes: Vec<PackageOutcome>) -> Vec<PackageOutcome> {
        if let Some(PackageOutcome::Ready(first)) = outcomes.first_mut() {
            first.warnings = self.warnings;
            first.left_out = self.files;
        }
        outcomes
    }
}

fn single_file(ctx: &BuildContext, package: &SingleFilePackage) -> Vec<PackageOutcome> {
    let text = match read_document(ctx.repo, package.file) {
        Ok(text) => text,
        Err(DocumentProblem::Missing) => {
            return vec![skipped(package.name, &format!("нет {}", package.file))];
        }
        Err(DocumentProblem::Linked) => {
            return vec![skipped(package.name, &linked_reason(package.file))];
        }
        Err(problem) => {
            let reason = problem.failure(package.file);
            return vec![failed(package.name, reason, vec![package.file.into()])];
        }
    };
    let plan = PackagePlan {
        layout: Layout::Verbatim,
        name: package.name,
        contents: package.contents,
    };
    let document = Document {
        path: package.file.to_string(),
        body: Body::Text(text),
    };
    assemble(ctx, &plan, &[document])
}

/// All ADRs as one package; numbered file names put the newest first when reversed.
fn decisions(ctx: &BuildContext, mut files: Vec<String>) -> Vec<PackageOutcome> {
    if files.is_empty() {
        return vec![skipped(DECISIONS_NAME, "нет ADR в docs/adr")];
    }
    files.reverse();
    let plan = PackagePlan::marked(
        DECISIONS_NAME,
        "архитектурные решения (docs/adr), новые сверху",
    );
    read_and_assemble(ctx, &plan, &files)
}

/// One package per month from `docs/journal/<YYYY-MM-DD>/*.md`, months and days in date
/// order. Files directly in the journal folder, such as a generated index, are not read.
fn history(ctx: &BuildContext) -> Vec<PackageOutcome> {
    let mut months: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for day in journal_days(ctx.repo) {
        let files = journal_files(ctx.repo, day);
        if !files.is_empty() {
            let month = day.format(JOURNAL_MONTH_FORMAT).to_string();
            months.entry(month).or_default().extend(files);
        }
    }
    if months.is_empty() {
        return vec![skipped(HISTORY_NAME, "нет журналов в docs/journal")];
    }
    months
        .iter()
        .flat_map(|(month, files)| {
            let name = format!("{HISTORY_NAME} {month}");
            let contents = format!("журнал разработки за {month} (docs/journal)");
            read_and_assemble(ctx, &PackagePlan::marked(&name, &contents), files)
        })
        .collect()
}

fn journal_files(repo: &Path, day: NaiveDate) -> Vec<String> {
    let folder = day.format(JOURNAL_DAY_FORMAT);
    markdown_files(repo, &format!("{HISTORY_DIR}/{folder}"))
}

/// Day folders of the journal named exactly `YYYY-MM-DD` with a real date, oldest first;
/// links are not followed.
fn journal_days(repo: &Path) -> Vec<NaiveDate> {
    entry_names(repo, HISTORY_DIR, fs::FileType::is_dir)
        .iter()
        .filter_map(|name| journal_day(name))
        .collect()
}

/// Lenient date parsing accepts `2026-1-5`; only the canonical spelling names a day folder.
fn journal_day(name: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(name, JOURNAL_DAY_FORMAT)
        .ok()
        .filter(|day| day.format(JOURNAL_DAY_FORMAT).to_string() == name)
}

fn specs_and_ticket_files(repo: &Path) -> Vec<String> {
    let mut files = markdown_files(repo, SPECS_DIR);
    files.extend(markdown_files(repo, TICKETS_DIR));
    files
}

fn specs_and_tickets(ctx: &BuildContext, files: Vec<String>) -> Vec<PackageOutcome> {
    if files.is_empty() {
        return vec![skipped(SPECS_NAME, "нет docs/specs и docs/issues")];
    }
    let plan = PackagePlan::marked(
        SPECS_NAME,
        "спецификации и тикеты (docs/specs, docs/issues)",
    );
    read_and_assemble(ctx, &plan, &files)
}

/// The project's own description: the Markdown files directly in `docs/`. Its subfolders
/// belong to other packages or to none.
fn description(ctx: &BuildContext, files: Vec<String>) -> Vec<PackageOutcome> {
    if files.is_empty() {
        return vec![skipped(DESCRIPTION_NAME, "нет .md в docs")];
    }
    let plan = PackagePlan::marked(DESCRIPTION_NAME, "описание проекта (docs/*.md)");
    read_and_assemble(ctx, &plan, &files)
}

/// Everything the client wrote under `docs/client`, subfolders included, in path order: the
/// Markdown files and the PDFs no Markdown file of the same name stands beside. Styles and
/// templates are not read.
fn client(
    ctx: &BuildContext,
    pdf_pages: Option<&mut BTreeMap<String, Vec<Page>>>,
) -> Vec<PackageOutcome> {
    if !stays_inside(ctx.repo, CLIENT_DIR) {
        return vec![skipped(CLIENT_PACKAGE_NAME, &linked_reason(CLIENT_DIR))];
    }
    if !ctx.repo.join(CLIENT_DIR).is_dir() {
        return vec![skipped(CLIENT_PACKAGE_NAME, "нет docs/client")];
    }
    let mut files = client_tree(ctx.repo, CLIENT_DIR);
    files.sort();
    if files.is_empty() {
        return vec![skipped(CLIENT_PACKAGE_NAME, "нет .md и .pdf в docs/client")];
    }
    let plan = PackagePlan::marked(CLIENT_PACKAGE_NAME, "документация заказчика (docs/client)");
    let reading = Reading {
        pdf_deadline: Instant::now() + ctx.max_pdf_reading,
        unreadable: UnreadableText::FailsPackage,
    };
    documentation(ctx, &plan, &files, reading, pdf_pages)
}

/// How the files of a documentation package are read.
#[derive(Clone, Copy)]
struct Reading {
    pdf_deadline: Instant,
    unreadable: UnreadableText,
}

/// What one text file that cannot be read does to its package: marks gather files from anywhere,
/// so an old letter in another encoding must not hold back all the others.
#[derive(Clone, Copy)]
enum UnreadableText {
    FailsPackage,
    LeftOut,
}

/// A package of text files and PDFs, in the order given. A PDF without text is left out with a
/// warning naming it, and a package of only such PDFs is skipped with them.
fn documentation(
    ctx: &BuildContext,
    plan: &PackagePlan,
    files: &[String],
    reading: Reading,
    mut pdf_pages: Option<&mut BTreeMap<String, Vec<Page>>>,
) -> Vec<PackageOutcome> {
    let mut documents = Vec::with_capacity(files.len());
    let mut left_out = LeftOut::default();
    for path in files {
        if !is_pdf(path) {
            match (read_document(ctx.repo, path), reading.unreadable) {
                (Ok(text), _) => documents.push(Document {
                    path: path.clone(),
                    body: Body::Text(text),
                }),
                (Err(problem), UnreadableText::FailsPackage) => {
                    return vec![failed(plan.name, problem.failure(path), files.to_vec())];
                }
                (Err(problem), UnreadableText::LeftOut) => {
                    if let Some(warning) = problem.left_out_warning(path) {
                        left_out.push(path.clone(), warning);
                    }
                }
            }
            continue;
        }
        match read_pdf(ctx.repo, path, reading.pdf_deadline) {
            Ok(pages) => {
                if let Some(kept) = pdf_pages.as_deref_mut() {
                    kept.insert(path.clone(), pages.clone());
                }
                documents.push(Document {
                    path: path.clone(),
                    body: Body::Pages(pages),
                });
            }
            Err(problem) => left_out.push(path.clone(), left_out_warning(path, &problem)),
        }
    }
    if documents.is_empty() {
        return left_out.into_skipped(plan.name).into_iter().collect();
    }
    left_out.attach_to_first(assemble(ctx, plan, &documents))
}

/// The client's files directly in `dir` and in all its visible subfolders. Links are not
/// entered, so the walk cannot loop.
fn client_tree(root: &Path, dir: &str) -> Vec<String> {
    let names = entry_names(root, dir, fs::FileType::is_file);
    let mut files: Vec<String> = names
        .iter()
        .filter(|name| !name.starts_with('.'))
        .filter(|name| {
            name.ends_with(MARKDOWN_EXTENSION) || (is_pdf(name) && !has_markdown_twin(&names, name))
        })
        .map(|name| format!("{dir}/{name}"))
        .collect();
    for folder in entry_names(root, dir, fs::FileType::is_dir) {
        if !folder.starts_with('.') {
            files.extend(client_tree(root, &format!("{dir}/{folder}")));
        }
    }
    files
}

pub(crate) fn is_pdf(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(PDF_EXTENSION)
}

/// As the composer takes Markdown: lowercase only.
pub(crate) fn is_markdown_file(name: &str) -> bool {
    name.ends_with(MARKDOWN_EXTENSION)
}

pub(crate) fn is_markdown(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(MARKDOWN_EXTENSION)
}

/// A PDF copy of a document the client also wrote in Markdown: `F-001.pdf` beside `F-001.md`.
fn has_markdown_twin(names: &[String], pdf: &str) -> bool {
    let stem = &pdf[..pdf.len() - PDF_EXTENSION.len()];
    names.contains(&format!("{stem}{MARKDOWN_EXTENSION}"))
}

/// Regular, visible `*.md` files directly inside `dir`, as `dir/<name>`, sorted by name.
fn markdown_files(root: &Path, dir: &str) -> Vec<String> {
    entry_names(root, dir, fs::FileType::is_file)
        .into_iter()
        .filter(|name| !name.starts_with('.') && name.ends_with(MARKDOWN_EXTENSION))
        .map(|name| format!("{dir}/{name}"))
        .collect()
}

/// Sorted names of the entries directly inside `dir` whose own kind passes `keep`. Neither
/// `dir` nor an entry is followed through a link, so nothing outside the root is listed.
fn entry_names(root: &Path, dir: &str, keep: fn(&fs::FileType) -> bool) -> Vec<String> {
    if !stays_inside(root, dir) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root.join(dir)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| keep(&kind)))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

/// Verbatim: the single document is the body as is. Marked: each document under a
/// `=== файл: <path> ===` line, documents separated by a blank line.
#[derive(Clone, Copy)]
enum Layout {
    Verbatim,
    Marked,
}

/// What a package is made of, before it is rendered and possibly split into parts.
struct PackagePlan<'a> {
    layout: Layout,
    name: &'a str,
    contents: &'a str,
}

impl<'a> PackagePlan<'a> {
    fn marked(name: &'a str, contents: &'a str) -> Self {
        Self {
            layout: Layout::Marked,
            name,
            contents,
        }
    }
}

struct Document {
    path: String,
    body: Body,
}

/// A text file as it is, or a PDF as its pages with text.
enum Body {
    Text(String),
    Pages(Vec<Page>),
}

#[derive(Default)]
struct Part {
    files: Vec<String>,
    body: String,
}

fn read_and_assemble(
    ctx: &BuildContext,
    plan: &PackagePlan,
    files: &[String],
) -> Vec<PackageOutcome> {
    let mut documents = Vec::with_capacity(files.len());
    for path in files {
        match read_text(ctx.repo, path) {
            Ok(document) => documents.push(document),
            Err(reason) => return vec![failed(plan.name, reason, files.to_vec())],
        }
    }
    assemble(ctx, plan, &documents)
}

/// A text document of the catalog, or why the package it belongs to fails.
fn read_text(root: &Path, path: &str) -> Result<Document, String> {
    match read_document(root, path) {
        Ok(text) => Ok(Document {
            path: path.to_string(),
            body: Body::Text(text),
        }),
        Err(problem) => Err(problem.failure(path)),
    }
}

/// Renders the plan as one package, or as numbered parts when the body exceeds the limit.
fn assemble(ctx: &BuildContext, plan: &PackagePlan, documents: &[Document]) -> Vec<PackageOutcome> {
    let parts = split_into_parts(documents, plan.layout, ctx.max_package_bytes);
    let total = parts.len();
    parts
        .into_iter()
        .enumerate()
        .map(|(index, part)| {
            let (name, contents) = if total == 1 {
                (plan.name.to_string(), plan.contents.to_string())
            } else {
                let number = index + 1;
                (
                    format!("{}{PART_SUFFIX_START}{number} из {total})", plan.name),
                    format!("{}, часть {number} из {total}", plan.contents),
                )
            };
            let commit = (ctx.commit_label)(&part.files);
            let header = Header {
                project: ctx.project,
                contents: &contents,
                commit: &commit,
                built_at: ctx.built_at,
            };
            PackageOutcome::Ready(Package {
                name,
                text: render(&header, &part.body),
                content_hash: content_hash(&part.body),
                document_files: part.files,
                built_at: format_built_at(ctx.built_at),
                commit,
                warnings: Vec::new(),
                left_out: Vec::new(),
            })
        })
        .collect()
}

/// Packs sections greedily into parts of at most `limit` bytes. A document that alone exceeds
/// the limit is cut at line boundaries; a single line longer than the limit stays whole.
fn split_into_parts(documents: &[Document], layout: Layout, limit: usize) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut current = Part::default();
    for document in documents {
        for section in sections(document, layout, limit) {
            let grown = current.body.len() + SECTION_SEPARATOR.len() + section.len();
            if !current.files.is_empty() && grown > limit {
                parts.push(std::mem::take(&mut current));
            }
            if !current.files.is_empty() {
                current.body.push_str(SECTION_SEPARATOR);
            }
            current.body.push_str(&section);
            if current.files.last() != Some(&document.path) {
                current.files.push(document.path.clone());
            }
        }
    }
    if !current.files.is_empty() {
        parts.push(current);
    }
    parts
}

/// The separator a marked package puts before each file, and before each page of a PDF:
/// `=== файл: <path> ===` or `=== файл: <path>, стр. N ===`. The notebook quotes it back, so
/// citations are cut at it when they are looked up.
pub(crate) const SEPARATOR_OPEN: &str = "=== файл: ";
pub(crate) const SEPARATOR_PAGE: &str = ", стр. ";
pub(crate) const SEPARATOR_CLOSE: &str = " ===";

fn separator(path: &str, page: Option<u32>) -> String {
    match page {
        None => format!("{SEPARATOR_OPEN}{path}{SEPARATOR_CLOSE}\n\n"),
        Some(number) => {
            format!("{SEPARATOR_OPEN}{path}{SEPARATOR_PAGE}{number}{SEPARATOR_CLOSE}\n\n")
        }
    }
}

/// A PDF goes in page by page, each page under a marker naming its number.
fn sections(document: &Document, layout: Layout, limit: usize) -> Vec<String> {
    let path = &document.path;
    match (&document.body, layout) {
        (Body::Text(text), Layout::Verbatim) => fitted(String::new(), text.clone(), limit),
        (Body::Text(text), Layout::Marked) => {
            fitted(separator(path, None), ending_line(text), limit)
        }
        (Body::Pages(pages), _) => pages
            .iter()
            .flat_map(|page| {
                fitted(
                    separator(path, Some(page.number)),
                    ending_line(&page.text),
                    limit,
                )
            })
            .collect(),
    }
}

fn ending_line(text: &str) -> String {
    let mut text = text.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// `prefix` and `text` as one section, or cut at line boundaries into sections under the same
/// prefix when together they exceed `limit`.
fn fitted(prefix: String, text: String, limit: usize) -> Vec<String> {
    if prefix.len() + text.len() <= limit {
        return vec![prefix + &text];
    }
    let budget = limit.saturating_sub(prefix.len());
    let mut chunks = Vec::new();
    let mut chunk = String::new();
    for line in text.split_inclusive('\n') {
        if !chunk.is_empty() && chunk.len() + line.len() > budget {
            chunks.push(format!("{prefix}{}", std::mem::take(&mut chunk)));
        }
        chunk.push_str(line);
    }
    if !chunk.is_empty() {
        chunks.push(format!("{prefix}{chunk}"));
    }
    chunks
}

fn failed(name: &str, reason: String, files: Vec<String>) -> PackageOutcome {
    PackageOutcome::Failed {
        name: name.into(),
        reason,
        files,
    }
}

fn skipped(name: &str, reason: &str) -> PackageOutcome {
    PackageOutcome::Skipped {
        name: name.into(),
        reason: reason.into(),
        files: Vec::new(),
    }
}

fn linked_reason(path: &str) -> String {
    format!("{path} — ссылка, не читается")
}

pub(crate) enum DocumentProblem {
    Missing,
    Linked,
    NotUtf8,
    Unreadable(std::io::Error),
}

impl DocumentProblem {
    /// Why a package that fails on `path` fails.
    fn failure(&self, path: &str) -> String {
        match self {
            Self::Missing => format!("{path} исчез во время сборки"),
            Self::Linked => linked_reason(path),
            Self::NotUtf8 => format!("{path} не в кодировке UTF-8"),
            Self::Unreadable(error) => format!("не удалось прочитать {path}: {error}"),
        }
    }

    /// The warning for `path` left out of a package that is built without it; none for a file
    /// that vanished, which is no longer part of the project.
    fn left_out_warning(&self, path: &str) -> Option<String> {
        let reason = match self {
            Self::Missing => return None,
            Self::Linked => "ссылка, не читается".to_string(),
            Self::NotUtf8 => "не в кодировке UTF-8".to_string(),
            Self::Unreadable(error) => format!("не удалось прочитать: {error}"),
        };
        Some(left_out_warning(path, &reason))
    }
}

fn left_out_warning(path: &str, reason: &dyn std::fmt::Display) -> String {
    format!("{path} — {reason}, файл пропущен")
}

/// False when any component of `relative` under `root` is a symlink or junction, so no
/// file or folder of the catalog can redirect reading outside its root.
pub(crate) fn stays_inside(root: &Path, relative: &str) -> bool {
    let mut path = root.to_path_buf();
    Path::new(relative).components().all(|component| {
        path.push(component);
        !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}

/// The pages of a PDF with text, with secret-looking lines cut out of each; a file that grows
/// between its size check and its reading is still read no further than the limit.
pub(crate) fn read_pdf(
    root: &Path,
    relative: &str,
    deadline: Instant,
) -> Result<Vec<Page>, PdfProblem> {
    pdf_pages(&pdf_bytes(root, relative)?, deadline)
}

/// As `read_pdf`, for a PDF asked for at every pause in the typing: reading one takes a child
/// process, so its pages are kept until its bytes change.
pub(crate) fn read_pdf_once(
    root: &Path,
    relative: &str,
    deadline: Instant,
) -> Result<Vec<Page>, PdfProblem> {
    static KEPT: Mutex<BTreeMap<PathBuf, (String, Vec<Page>)>> = Mutex::new(BTreeMap::new());
    let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let path = root.join(relative);
    let bytes = pdf_bytes(root, relative)?;
    let hash = hex_sha256(&bytes);
    if let Some((of, pages)) = kept().get(&path)
        && *of == hash
    {
        return Ok(pages.clone());
    }
    let pages = pdf_pages(&bytes, deadline)?;
    kept().insert(path, (hash, pages.clone()));
    Ok(pages)
}

fn pdf_bytes(root: &Path, relative: &str) -> Result<Vec<u8>, PdfProblem> {
    if !stays_inside(root, relative) {
        return Err(PdfProblem::Unreadable);
    }
    let path = root.join(relative);
    let size = fs::metadata(&path)
        .map_err(|_| PdfProblem::Unreadable)?
        .len();
    if size > MAX_PDF_BYTES {
        return Err(PdfProblem::TooLarge);
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .and_then(|file| file.take(MAX_PDF_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| PdfProblem::Unreadable)?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(PdfProblem::TooLarge);
    }
    Ok(bytes)
}

fn pdf_pages(bytes: &[u8], deadline: Instant) -> Result<Vec<Page>, PdfProblem> {
    Ok(pdf::read(bytes, deadline)?
        .into_iter()
        .map(|page| Page {
            number: page.number,
            text: redact(&page.text),
        })
        .collect())
}

/// Reads a UTF-8 document without its byte order mark, with secret-looking lines cut out.
pub(crate) fn read_document(root: &Path, relative: &str) -> Result<String, DocumentProblem> {
    read_source(root, relative).map(|text| redact(&text))
}

/// As `read_document`, secrets included: the text must reach neither the window nor a log.
pub(crate) fn read_source(root: &Path, relative: &str) -> Result<String, DocumentProblem> {
    if !stays_inside(root, relative) {
        return Err(DocumentProblem::Linked);
    }
    let bytes = fs::read(root.join(relative)).map_err(|error| match error.kind() {
        ErrorKind::NotFound => DocumentProblem::Missing,
        _ => DocumentProblem::Unreadable(error),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| DocumentProblem::NotUtf8)?;
    Ok(match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(unmarked) => unmarked.to_string(),
        None => text,
    })
}
