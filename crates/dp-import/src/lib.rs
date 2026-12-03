//! Import von der Dashcam-Speicherkarte (Lastenheft L-2).
//!
//! Grundsätze:
//! - **Auf die Karte wird nie geschrieben** – Quellen werden nur zum Lesen geöffnet.
//! - Standard: **nur gesicherte** Aufnahmen (Event/RO/Locked/Parken, Tesla `SavedClips`/`SentryClips`, Schreibschutz).
//! - Jede Kopie wird **gegen das Original geprüft** (BLAKE3), erst dann umbenannt; vorher heißt sie `*.teil`.
//! - Schon importierte Dateien werden übersprungen → ein abgebrochener Import setzt einfach wieder an.

mod karte;
mod kopieren;
mod plan;
mod schaetzung;

pub use karte::{Karte, Kartenart, einhaengepunkte, finden, untersuchen};
pub use kopieren::{Bericht, Fortschritt, ausfuehren};
pub use plan::{Kopie, Optionen, Plan, Struktur, planen};
pub use schaetzung::{Schaetzung, schaetzen};

/// Endung, unter der eine Kopie liegt, bis sie geprüft ist.
pub const TEIL_ENDUNG: &str = "teil";

pub(crate) fn ist_video(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_lowercase().as_str(),
            "mp4" | "mov" | "m4v" | "mkv" | "ts" | "mts" | "m2ts" | "avi"
        )
    })
}
