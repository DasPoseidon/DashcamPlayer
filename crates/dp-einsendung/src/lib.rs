//! Einsendung an Kanäle (Lastenheft L-14).
//!
//! Ein **Kanal** wird durch eine JSON-Datei beschrieben (Bedingungen, Vorgaben, abgefragte Angaben, Ziel) – so
//! lassen sich Kanäle nachrüsten, ohne den Player neu zu bauen (L-14.1), und Interna privater Kanäle bleiben in
//! einer Datei beim Nutzer statt im öffentlichen Quelltext. Ziele: HTTP-Upload (Webformular, `multipart/form-data`)
//! oder E-Mail (`mailto:`), wiederaufnehmbar über tus. Nichts wird ohne ausdrücklichen Aufruf von [`senden`] gesendet (L-14.8).

mod historie;
mod kanal;
mod pruefen;
#[cfg(feature = "netz")]
mod senden;

pub use historie::{Eintrag, Historie, Offen, Status};
pub use kanal::{
    Angabe, AngabeArt, Bedingungen, Kanal, Vorgaben, Ziel, kanaele_laden, kanal_dateiname, vorlage_fuellen,
};
pub use pruefen::{Einsendung, Problem, pruefen};
#[cfg(feature = "netz")]
pub use senden::{Fortschritt, Quittung, kanal_abrufen, senden, senden_mit};

/// Gemerkte Angaben und bestätigte Bedingungen je Kanal (L-14.4, L-14.6).
pub mod gemerkt;
