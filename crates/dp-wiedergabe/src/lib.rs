//! Synchrone Wiedergabe mehrerer Perspektiven.
//!
//! Grundidee: **eine Hauptuhr** ([`Uhr`]) für alle Perspektiven. Jede Perspektive hat einen [`Strom`]: Ein eigener
//! Thread dekodiert voraus in eine kleine Warteschlange; die Oberfläche fragt je Bildaufbau `strom.bild_fuer(t)` und
//! bekommt das Bild mit dem größten Zeitstempel ≤ t. Zu spät gekommene Bilder werden übersprungen und gezählt. So
//! gibt es keine unabhängigen Player, die gegeneinander driften.
//!
//! Dekoder sind austauschbar ([`Dekoder`]): [`Testbild`] (ohne Abhängigkeiten, für Tests und Demo), FFmpeg (Feature
//! `ffmpeg`), später MediaCodec (Android) und WebCodecs (Browser). [`Kette`] reiht die Dateien einer Perspektive
//! (z. B. 1-Minuten-Dateien einer Fahrt) zu einem durchgehenden Strom.

pub mod dehnen;
mod dekoder;
mod kette;
mod strom;
mod uhr;

#[cfg(feature = "ffmpeg")]
pub mod ffmpeg;
#[cfg(feature = "ffmpeg")]
mod roh;
#[cfg(feature = "ton")]
pub mod ton;
#[cfg(feature = "ffmpeg")]
pub mod tondatei;

pub use dekoder::{Bild, Dekoder, Fehler, StromInfo, Testbild};
pub use kette::Kette;
pub use strom::{Statistik, Strom};
pub use uhr::Uhr;
