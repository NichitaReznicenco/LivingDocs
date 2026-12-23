//! Mismatches of a report as people decide on them: the analysis compares layers in pairs, so one
//! disagreement of three layers comes as several items, gathered here into one. Computed when a
//! report is read; its file keeps the items as they are. And what a person decided on one.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::analysis::{Item, Layer, MismatchKind, MismatchReport, PairState, Place};
use crate::citing::without_footnotes;
use crate::document::Catalog;
use crate::report_files::latest_report;

/// One mismatch gathered from the items about the same thing. `text` is the notebook's wording
/// without the kind it starts with and without footnotes; `places` are the exact lines of all its
/// items, each once; `silent` are the layers it was looked for in that say nothing of it, none
/// when no exact line is known at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mismatch {
    pub kind: Option<MismatchKind>,
    pub text: String,
    pub places: Vec<Place>,
    pub silent: Vec<Layer>,
}

impl Mismatch {
    /// Whether both are the same mismatch, in one report or in two: of one known kind, with an
    /// exact line in common; one of an unknown kind or without lines, only word for word.
    pub fn is_same(&self, other: &Mismatch) -> bool {
        self == other || about_the_same((self.kind, &self.places), (other.kind, &other.places))
    }

    fn takes_part(&self, layer: Layer) -> bool {
        self.silent.contains(&layer) || self.places.iter().any(|place| place.layer == layer)
    }

    /// The gist without its final period, to go on with.
    fn gist(&self) -> &str {
        self.text.trim().trim_end_matches('.')
    }

    /// What each layer says, a line for each quote, so a secret cut out takes only its own line.
    fn sides(&self) -> String {
        let quoted = self.places.iter().map(|place| {
            let lines = match place.page {
                Some(page) => format!(", стр. {page}"),
                None => format!(":{}-{}", place.line_from, place.line_to),
            };
            format!(
                "- {}, `{}`{lines}: «{}»",
                place.layer.name(),
                place.path,
                place.cited_text.trim()
            )
        });
        let silent = self
            .silent
            .iter()
            .map(|layer| format!("- {}: об этом ничего не сказано", layer.name()));
        quoted.chain(silent).collect::<Vec<_>>().join("\n")
    }

    /// The mismatch as a model is told it, secrets and all.
    pub(crate) fn told(&self) -> String {
        let kind = self.kind.map_or("Несоответствие", MismatchKind::label);
        format!("{kind}: {}.\n{}", self.gist(), self.sides())
            .trim_end()
            .to_string()
    }
}

/// A person's word on a mismatch: the layer that is right, or how it is to be in words of their
/// own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Verdict {
    Layer { layer: Layer },
    Own { text: String },
}

/// A decision with the mismatch as it was then, so it reads after its report is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub mismatch: Mismatch,
    pub verdict: Verdict,
}

/// A mismatch with the word standing on it in the chat it is shown in, found anew on every read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decided {
    pub mismatch: Mismatch,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<Verdict>,
}

impl Decision {
    /// Why the decision cannot be kept, if it cannot.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        match &self.verdict {
            Verdict::Own { text } if text.trim().is_empty() => Some("Напишите, как должно быть"),
            Verdict::Layer { layer } if !self.mismatch.takes_part(*layer) => {
                Some("Этого слоя нет в несоответствии")
            }
            _ => None,
        }
    }

    /// The decision in a sentence, as the chat keeps it.
    pub(crate) fn sentence(&self) -> String {
        format!("Договорённость: {} — {}", self.mismatch.gist(), self.word())
    }

    /// With what each layer says, as a model is told it, secrets and all. The word comes first: a
    /// question has room for the beginning only.
    pub(crate) fn told(&self) -> String {
        let (word, gist) = (self.word(), self.mismatch.gist());
        format!(
            "Договорённость: {word}. Несоответствие: {gist}.\n{}",
            self.mismatch.sides()
        )
        .trim_end()
        .to_string()
    }

    fn word(&self) -> String {
        match &self.verdict {
            Verdict::Own { text } => {
                format!("должно быть так: {}", text.trim().trim_end_matches('.'))
            }
            Verdict::Layer { layer } => {
                let right = match layer {
                    Layer::Client => "верно у заказчика",
                    Layer::TechDocs => "верно в технической документации",
                    Layer::Code => "верно в коде",
                };
                if self.mismatch.silent.contains(layer) {
                    format!("{right}, где об этом ничего не сказано: остальное лишнее")
                } else {
                    right.to_string()
                }
            }
        }
    }
}

type Told<'m> = (Option<MismatchKind>, &'m [Place]);

fn about_the_same(one: Told<'_>, other: Told<'_>) -> bool {
    one.0.is_some()
        && one.0 == other.0
        && one
            .1
            .iter()
            .any(|place| other.1.iter().any(|theirs| same_line(place, theirs)))
}

fn same_line(one: &Place, other: &Place) -> bool {
    one.path == other.path
        && one.page == other.page
        && one.cited_text.trim() == other.cited_text.trim()
}

/// An item with its number in the whole report and the two layers its pair compared.
struct Compared<'r> {
    number: usize,
    item: &'r Item,
    layers: [Layer; 2],
}

/// The report's mismatches in the order of their first items. Items of one kind with an exact line
/// in common are one, and so are those joined through others; an item of an unknown kind stays
/// alone.
pub fn mismatches_of(report: &MismatchReport) -> Vec<Mismatch> {
    let compared = report
        .pairs
        .iter()
        .filter_map(|pair| match &pair.state {
            PairState::Checked { items } => Some((items, [pair.left, pair.right])),
            _ => None,
        })
        .flat_map(|(items, layers)| items.iter().map(move |item| (item, layers)))
        .enumerate()
        .map(|(number, (item, layers))| Compared {
            number,
            item,
            layers,
        });
    let mut groups: Vec<Vec<Compared>> = Vec::new();
    for one in compared {
        let told = (one.item.kind, one.item.places.as_slice());
        let (joined, apart): (Vec<_>, Vec<_>) = groups.into_iter().partition(|group| {
            group
                .iter()
                .any(|other| about_the_same((other.item.kind, &other.item.places), told))
        });
        groups = apart;
        let mut group: Vec<Compared> = joined.into_iter().flatten().collect();
        group.push(one);
        group.sort_by_key(|compared| compared.number);
        groups.push(group);
    }
    groups.sort_by_key(|group| group[0].number);
    groups.iter().map(|group| gathered(group)).collect()
}

/// Told by the item with the most exact lines, the first of those with as many.
fn gathered(group: &[Compared]) -> Mismatch {
    let telling = group
        .iter()
        .map(|compared| compared.item)
        .reduce(|most, item| {
            if item.places.len() > most.places.len() {
                item
            } else {
                most
            }
        })
        .expect("a group holds an item");
    let text = without_footnotes(&telling.text);
    let mut places: Vec<Place> = Vec::new();
    for place in group.iter().flat_map(|compared| &compared.item.places) {
        if !places.iter().any(|kept| same_line(kept, place)) {
            places.push(place.clone());
        }
    }
    let mut silent: Vec<Layer> = Vec::new();
    for layer in group.iter().flat_map(|compared| compared.layers) {
        let speaks = places.iter().any(|place| place.layer == layer);
        if !places.is_empty() && !speaks && !silent.contains(&layer) {
            silent.push(layer);
        }
    }
    Mismatch {
        kind: telling.kind,
        text: telling
            .kind
            .map_or_else(|| text.clone(), |kind| kind.without_label(&text))
            .trim()
            .to_string(),
        places,
        silent,
    }
}

/// Lines of a project file an answer stands on, in a PDF within its page.
pub(crate) struct CitedLines {
    pub path: String,
    pub page: Option<u32>,
    pub from: usize,
    pub to: usize,
}

/// The mismatches of the latest report with a place, as its file reads now, on some of the lines
/// `cited`: a place changed since counts for nothing. A report that cannot be read gives none.
pub(crate) fn standing_on(root: &Path, catalog: &Catalog, cited: &[CitedLines]) -> Vec<Decided> {
    let Ok(Some(saved)) = latest_report(root) else {
        return Vec::new();
    };
    let is_cited = |place: &Place| {
        catalog.place_now(place).is_some_and(|found| {
            let (from, to) = found.lines();
            cited.iter().any(|lines| {
                lines.path == found.path
                    && lines.page == found.page
                    && lines.from <= to
                    && from <= lines.to
            })
        })
    };
    mismatches_of(&saved.report)
        .into_iter()
        .filter(|mismatch| mismatch.places.iter().any(is_cited))
        .map(|mismatch| Decided {
            mismatch,
            verdict: None,
        })
        .collect()
}
