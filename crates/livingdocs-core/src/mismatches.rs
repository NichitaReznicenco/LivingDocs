//! Mismatches of a report as people decide on them: the analysis compares layers in pairs, so one
//! disagreement of three layers comes as several items, gathered here into one. Computed when a
//! report is read; its file keeps the items as they are. And what a person decided on one.

use std::cmp::Reverse;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::analysis::{Item, Layer, MismatchKind, MismatchReport, PairState, Place};
use crate::citing::without_footnotes;
use crate::document::{Catalog, names_a_file};
use crate::report_files::latest_report;

/// One mismatch gathered from the items about the same thing. `text` is the notebook's wording
/// without the kind it starts with and without footnotes; `places` are the exact lines of all its
/// items, each once; `silent` are the layers it was looked for in that say nothing of it, none
/// when the notebook quoted no layer at all; `unplaced` are the layers it quoted whose lines were
/// not found, so nobody may take them for silent; `shared` are the numbers of the `places` another
/// mismatch of its kind in the same report stands on too: such a line does not tell the two apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mismatch {
    pub kind: Option<MismatchKind>,
    pub text: String,
    pub places: Vec<Place>,
    pub silent: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unplaced: Vec<Layer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<usize>,
}

impl Mismatch {
    /// Whether both are the same mismatch, in one report or in two: of one known kind, with an
    /// exact line in common that neither shares with another mismatch of its report, or with any
    /// line in common when they are worded the same; one of an unknown kind or without lines, only
    /// word for word.
    pub fn is_same(&self, other: &Mismatch) -> bool {
        let same_words = self.text == other.text;
        if self.kind != other.kind {
            return false;
        }
        if self.kind.is_none() || (self.places.is_empty() && other.places.is_empty()) {
            return same_words && self.places == other.places;
        }
        self.places.iter().enumerate().any(|(at, place)| {
            other.places.iter().enumerate().any(|(theirs_at, theirs)| {
                let telling = !self.shared.contains(&at) && !other.shared.contains(&theirs_at);
                (same_words || telling) && same_line(place, theirs)
            })
        })
    }

    fn takes_part(&self, layer: Layer) -> bool {
        self.silent.contains(&layer)
            || self.unplaced.contains(&layer)
            || self.places.iter().any(|place| place.layer == layer)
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
        let unplaced = self
            .unplaced
            .iter()
            .map(|layer| format!("- {}: точное место цитаты не найдено", layer.name()));
        quoted
            .chain(unplaced)
            .chain(silent)
            .collect::<Vec<_>>()
            .join("\n")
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

/// Whether both quote one line. A quote that names its files is one fragment of the notebook,
/// whichever of them each place was led to.
fn same_line(one: &Place, other: &Place) -> bool {
    one.cited_text.trim() == other.cited_text.trim()
        && ((one.path == other.path && one.page == other.page) || names_a_file(&one.cited_text))
}

/// An item with the number of the pair it is of and the two layers that pair compared.
struct Compared<'r> {
    pair: usize,
    item: &'r Item,
    layers: [Layer; 2],
}

/// The report's mismatches in the order of their first items. Items of different pairs told of the
/// same thing are one, and so are those joined through others. Two items of one pair never are,
/// whatever lines they have in common: the notebook told them apart in one answer, and joined, one
/// of them would not be seen.
pub fn mismatches_of(report: &MismatchReport) -> Vec<Mismatch> {
    let mut compared: Vec<Compared> = Vec::new();
    for (pair, told) in report.pairs.iter().enumerate() {
        if let PairState::Checked { items } = &told.state {
            compared.extend(items.iter().map(|item| Compared {
                pair,
                item,
                layers: [told.left, told.right],
            }));
        }
    }
    /* The number of the first item of the mismatch each item is of. */
    let mut first: Vec<usize> = (0..compared.len()).collect();
    for (one, other) in counterparts(&compared) {
        let (kept, joined) = (first[one].min(first[other]), first[one].max(first[other]));
        let of = |group: usize| {
            let numbered = compared.iter().zip(&first);
            numbered.filter(move |(_, at)| **at == group)
        };
        if of(kept).any(|(one, _)| of(joined).any(|(other, _)| other.pair == one.pair)) {
            continue;
        }
        for at in &mut first {
            if *at == joined {
                *at = kept;
            }
        }
    }
    let mut mismatches: Vec<Mismatch> = (0..compared.len())
        .filter(|number| first[*number] == *number)
        .map(|number| {
            let of_group = compared.iter().zip(&first).filter(|(_, at)| **at == number);
            gathered(&of_group.map(|(compared, _)| compared).collect::<Vec<_>>())
        })
        .collect();
    let shared: Vec<Vec<usize>> = (0..mismatches.len())
        .map(|at| shared_lines(&mismatches, at))
        .collect();
    for (mismatch, shared) in mismatches.iter_mut().zip(shared) {
        mismatch.shared = shared;
    }
    mismatches
}

/// Items of different pairs, by number, told of the same thing: of one known kind and each the
/// other's nearest in its pair, those with the most lines in common first. An item as near to two
/// of a pair is counterpart to neither: shown apart, it hides nothing.
fn counterparts(compared: &[Compared]) -> Vec<(usize, usize)> {
    let common: Vec<Vec<usize>> = compared
        .iter()
        .map(|one| {
            let lines = |other: &Compared| lines_in_common(one.item, other.item);
            compared.iter().map(lines).collect()
        })
        .collect();
    let nearest = |one: usize, pair: usize| {
        let mut of_pair: Vec<usize> = (0..compared.len())
            .filter(|at| compared[*at].pair == pair)
            .collect();
        let most = of_pair.iter().map(|at| common[one][*at]).max();
        of_pair.retain(|at| Some(common[one][*at]) == most);
        match of_pair[..] {
            [nearest] => Some(nearest),
            _ => None,
        }
    };
    let mut counterparts: Vec<(usize, usize)> = (0..compared.len())
        .flat_map(|one| (one + 1..compared.len()).map(move |other| (one, other)))
        .filter(|&(one, other)| {
            common[one][other] > 0
                && compared[one].pair != compared[other].pair
                && nearest(one, compared[other].pair) == Some(other)
                && nearest(other, compared[one].pair) == Some(one)
        })
        .collect();
    counterparts.sort_by_key(|&(one, other)| Reverse(common[one][other]));
    counterparts
}

/// How many exact lines, each counted once, two items of one known kind both stand on.
fn lines_in_common(one: &Item, other: &Item) -> usize {
    if one.kind.is_none() || one.kind != other.kind {
        return 0;
    }
    let mut common: Vec<&Place> = Vec::new();
    for place in &one.places {
        let theirs = other.places.iter().any(|theirs| same_line(place, theirs));
        if theirs && !common.iter().any(|counted| same_line(counted, place)) {
            common.push(place);
        }
    }
    common.len()
}

/// The places of the mismatch `at` that another one of its kind stands on too, by number.
fn shared_lines(mismatches: &[Mismatch], at: usize) -> Vec<usize> {
    let mismatch = &mismatches[at];
    let mut others: Vec<&Mismatch> = mismatches.iter().collect();
    others.remove(at);
    others.retain(|other| other.kind == mismatch.kind);
    let is_shared = |place: &Place| {
        let mut theirs = others.iter().flat_map(|other| &other.places);
        theirs.any(|theirs| same_line(place, theirs))
    };
    (0..mismatch.places.len())
        .filter(|number| is_shared(&mismatch.places[*number]))
        .collect()
}

/// Told by the item with the most exact lines, the first of those with as many.
fn gathered(group: &[&Compared]) -> Mismatch {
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
        let same_file = |kept: &Place| kept.path == place.path && kept.page == place.page;
        if !places
            .iter()
            .any(|kept| same_file(kept) && same_line(kept, place))
        {
            places.push(place.clone());
        }
    }
    let speaks = |layer: Layer| places.iter().any(|place| place.layer == layer);
    let mut unplaced: Vec<Layer> = Vec::new();
    for layer in group.iter().flat_map(|compared| &compared.item.unplaced) {
        if !speaks(*layer) && !unplaced.contains(layer) {
            unplaced.push(*layer);
        }
    }
    let mut silent: Vec<Layer> = Vec::new();
    for layer in group.iter().flat_map(|compared| compared.layers) {
        let speaks = speaks(layer) || unplaced.contains(&layer);
        let quoted = !places.is_empty() || !unplaced.is_empty();
        if quoted && !speaks && !silent.contains(&layer) {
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
        unplaced,
        shared: Vec::new(),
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
