//! Import von der Dashcam-Speicherkarte (Lastenheft L-2).
//!
//! Grundsätze:
//! - **Auf die Karte wird nicht geschrieben** – Quellen werden nur zum Lesen geöffnet. Einzige Ausnahmen, beide nie
//!   automatisch, nur auf Klick, im Modul `karte_schreiben`: gesicherte Videos löschen, die schon in der Bibliothek
//!   liegen (L-2.12, nach bestätigter Warnung), und – nach ausdrücklichem Einschalten – Begleitdateien neben die
//!   Videos schreiben.
//! - Standard: **nur gesicherte** Aufnahmen (Event/RO/Locked/Parken, Tesla `SavedClips`/`SentryClips`, Schreibschutz).
//! - Jede Kopie wird **gegen das Original geprüft** (BLAKE3), erst dann umbenannt; vorher heißt sie `*.teil`.
//! - Schon importierte Dateien werden übersprungen → ein abgebrochener Import setzt einfach wieder an.

mod karte;
mod karte_schreiben;
mod kopieren;
mod plan;
#[cfg(windows)]
mod roh;
mod schaetzung;

pub use karte::{Karte, Kartenart, einhaengepunkte, finden, untersuchen};
pub use karte_schreiben::{KartenBericht, begleitdateien_schreiben, leeren, loeschbare, ohne_begleitdatei};
pub use kopieren::{Bericht, Fortschritt, Schritt, ausfuehren};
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
