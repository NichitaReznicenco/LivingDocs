//! Mismatches of a report as people decide on them: the analysis compares layers in pairs, so one
//! disagreement of three layers comes as several items, gathered here into one. Computed when a
//! report is read; its file keeps the items as they are.

use serde::{Deserialize, Serialize};

use crate::analysis::{Item, Layer, MismatchKind, MismatchReport, PairState, Place};
use crate::citing::without_footnotes;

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
