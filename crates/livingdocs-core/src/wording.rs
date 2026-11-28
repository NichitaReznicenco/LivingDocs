//! Wording: Russian declension for the texts shown to the user.

use crate::provider::MediaKind;

/// "инфографику", "подкаст": as the object of "сгенерировать".
pub(crate) fn media_accusative(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Infographic => "инфографику",
        MediaKind::Podcast => "подкаст",
        MediaKind::Video => "видео",
    }
}

/// "1 коммит", "2 коммита", "5 коммитов".
pub(crate) fn commits(commits: u32) -> String {
    let word = match (commits % 10, commits % 100) {
        (_, 11..=14) => "коммитов",
        (1, _) => "коммит",
        (2..=4, _) => "коммита",
        _ => "коммитов",
    };
    format!("{commits} {word}")
}

/// "1 минуту", "3 минуты", "45 минут".
pub(crate) fn minutes(minutes: u32) -> String {
    let word = match (minutes % 10, minutes % 100) {
        (_, 11..=14) => "минут",
        (1, _) => "минуту",
        (2..=4, _) => "минуты",
        _ => "минут",
    };
    format!("{minutes} {word}")
}

/// "1 реплика", "2 реплики", "5 реплик".
pub(crate) fn remarks(remarks: usize) -> String {
    let word = match (remarks % 10, remarks % 100) {
        (_, 11..=14) => "реплик",
        (1, _) => "реплика",
        (2..=4, _) => "реплики",
        _ => "реплик",
    };
    format!("{remarks} {word}")
}

/// "1 раз", "2 раза", "5 раз".
pub(crate) fn times(times: usize) -> String {
    let word = match (times % 10, times % 100) {
        (_, 11..=14) => "раз",
        (2..=4, _) => "раза",
        _ => "раз",
    };
    format!("{times} {word}")
}
