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
