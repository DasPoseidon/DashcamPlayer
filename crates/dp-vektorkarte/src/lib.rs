//! Offline-Karte (Lastenheft L-5.7): Vektorkacheln im PMTiles-Format.
//!
//! - [`pmtiles`]: Archive lesen (Datei oder HTTP-Teilabruf) und schreiben.
//! - [`mvt`]: Mapbox-Vector-Tiles dekodieren.
//! - [`zeichnen`]: eine Kachel als Bild (RGBA) zeichnen – Stil für das Protomaps-Basiskartenschema.
//! - [`gebiet`]: Kacheln für ein Rechteck oder einen Streifen um Strecken bestimmen und in ein eigenes Archiv
//!   übernehmen.
//! - [`wege`]: eindeutigen Weg auf dem Straßennetz suchen (GPS-Lücken im Tunnel).

pub mod gebiet;
pub mod mvt;
pub mod ortsnamen;
pub mod pmtiles;
pub mod wege;
pub mod zeichnen;
pub mod zeichner;
