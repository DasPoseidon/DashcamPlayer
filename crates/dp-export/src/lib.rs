//! Videoexport mit Neukodierung (Lastenheft L-16.3): mehrere Perspektiven in einem Bild, darüber Einblendungen
//! (Tempo, Uhrzeit, Karte …), optional verpixelte Bereiche. Klar getrennt vom verlustfreien Zuschnitt (`dp-schnitt`):
//! hier wird jedes Bild neu kodiert.
//!
//! Ohne das Feature `ffmpeg` gibt es nur [`Leinwand`] und [`Zusammensetzer`] (z. B. für eine Vorschau).

mod leinwand;
mod zusammensetzen;

#[cfg(feature = "ffmpeg")]
mod kodierer;
#[cfg(feature = "ffmpeg")]
mod ton;

pub use leinwand::{Farbe, Lage, Leinwand, Rechteck};
pub use zusammensetzen::{Bereiche, Quelle, Zusammensetzer, aus_anteilen, raster};

#[cfg(feature = "ffmpeg")]
pub use kodierer::{KANDIDATEN, Kodierer, TON_KANAELE, TON_RATE};
#[cfg(feature = "ffmpeg")]
pub use lauf::{Auftrag, Ergebnis, Lauf, QuellenAuftrag, Stand, exportieren};

use std::fmt;

/// Fehler beim Export.
#[derive(Debug, Clone, PartialEq)]
pub struct Fehler(pub String);

impl fmt::Display for Fehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fehler {}

#[cfg(feature = "ffmpeg")]
mod lauf {
    use super::*;
    use dp_wiedergabe::Dekoder;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// Fabrik für einen Dekoder – FFmpeg-Objekte müssen im Thread des Exports entstehen.
    pub type Fabrik = Box<dyn FnOnce() -> Result<Box<dyn Dekoder>, String> + Send>;

    /// Zeichnet Einblendungen auf ein fertig zusammengesetztes Bild; bekommt die Uhrzeit in s.
    pub type Einblendung = Box<dyn FnMut(&mut Leinwand, f64) + Send>;

    /// Eine Perspektive des Exports.
    pub struct QuellenAuftrag {
        pub fabrik: Fabrik,
        pub platz: Rechteck,
        pub lage: Lage,
        pub versatz_s: f64,
        /// Bereiche zum Verpixeln (Anteile des Bildes) und Blockgröße (Anteil der Bildbreite).
        pub verpixeln: Option<(Bereiche, f32)>,
    }

    /// Was exportiert wird.
    pub struct Auftrag {
        /// Zieldatei (MP4). Geschrieben wird erst in eine Datei daneben, die am Ende umbenannt wird.
        pub ziel: PathBuf,
        pub breite: u32,
        pub hoehe: u32,
        pub bilder_je_s: f64,
        /// Ausschnitt auf der Uhr (s).
        pub von_s: f64,
        pub bis_s: f64,
        /// 0–100.
        pub qualitaet: u8,
        pub quellen: Vec<QuellenAuftrag>,
        pub einblendung: Option<Einblendung>,
        /// Ton: Dateien mit Beginn und Dauer auf der Uhr (s); leer = ohne Tonspur.
        pub ton: Vec<(PathBuf, f64, f64)>,
    }

    /// Ergebnis eines fertigen Exports.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Ergebnis {
        pub ziel: PathBuf,
        pub bilder: u64,
        /// Genutzter Kodierer, z. B. `libx264`.
        pub kodierer: &'static str,
    }

    fn teildatei(ziel: &Path) -> PathBuf {
        let mut n = ziel.as_os_str().to_owned();
        n.push(".teil");
        PathBuf::from(n)
    }

    /// Den Auftrag im aktuellen Thread ausführen. `fortschritt` bekommt den Anteil 0–1 und liefert `false` zum
    /// Abbrechen; bei Abbruch oder Fehler bleibt keine halbe Datei liegen.
    pub fn exportieren(auftrag: Auftrag, fortschritt: &mut dyn FnMut(f32) -> bool) -> Result<Ergebnis, Fehler> {
        let Auftrag { ziel, breite, hoehe, bilder_je_s, von_s, bis_s, qualitaet, quellen, mut einblendung, ton } =
            auftrag;
        if bis_s <= von_s || bilder_je_s <= 0.0 {
            return Err(Fehler("leerer Ausschnitt".into()));
        }
        let mut qs = Vec::new();
        for q in quellen {
            let d = (q.fabrik)().map_err(Fehler)?;
            let mut quelle = Quelle::neu(d, q.platz, q.lage, q.versatz_s);
            quelle.verpixeln = q.verpixeln;
            qs.push(quelle);
        }
        let mut zs = Zusammensetzer::neu(breite, hoehe, qs);
        let teil = teildatei(&ziel);
        let ergebnis = (|| {
            let (b, h) = {
                let l = zs.bild_bei(von_s)?;
                (l.breite(), l.hoehe())
            };
            let mut tonleser = (!ton.is_empty()).then(|| crate::ton::TonLeser::neu(ton, von_s));
            let mut k = if tonleser.is_some() {
                Kodierer::mit_ton(&teil, b, h, bilder_je_s, qualitaet)?
            } else {
                Kodierer::neu(&teil, b, h, bilder_je_s, qualitaet)?
            };
            let anzahl = ((bis_s - von_s) * bilder_je_s).round().max(1.0) as u64;
            for i in 0..anzahl {
                let t = von_s + i as f64 / bilder_je_s;
                let l = zs.bild_bei(t)?;
                if let Some(e) = einblendung.as_mut() {
                    e(l, t);
                }
                k.bild(l)?;
                if let Some(tl) = tonleser.as_mut() {
                    tl.bis(&mut k, t + 1.0 / bilder_je_s)?;
                }
                if !fortschritt((i + 1) as f32 / anzahl as f32) {
                    return Err(Fehler("abgebrochen".into()));
                }
            }
            if let Some(tl) = tonleser.as_mut() {
                tl.bis(&mut k, von_s + anzahl as f64 / bilder_je_s)?;
            }
            let name = k.name();
            let bilder = k.abschliessen()?;
            std::fs::rename(&teil, &ziel).map_err(|e| Fehler(format!("Umbenennen: {e}")))?;
            Ok(Ergebnis { ziel: ziel.clone(), bilder, kodierer: name })
        })();
        if ergebnis.is_err() {
            let _ = std::fs::remove_file(&teil);
        }
        ergebnis
    }

    /// Zustand eines laufenden Exports.
    #[derive(Debug, Clone, PartialEq, Default)]
    pub enum Stand {
        #[default]
        Laeuft,
        Fertig(Ergebnis),
        Fehler(String),
        Abgebrochen,
    }

    #[derive(Default)]
    struct Geteilt {
        anteil: f32,
        stand: Stand,
    }

    /// Export in einem eigenen Thread.
    pub struct Lauf {
        geteilt: Arc<Mutex<Geteilt>>,
        abbrechen: Arc<AtomicBool>,
    }

    impl Lauf {
        pub fn starten(auftrag: Auftrag) -> Self {
            let geteilt = Arc::new(Mutex::new(Geteilt::default()));
            let abbrechen = Arc::new(AtomicBool::new(false));
            let (g, a) = (geteilt.clone(), abbrechen.clone());
            std::thread::spawn(move || {
                let g2 = g.clone();
                let mut melden = move |x: f32| {
                    if let Ok(mut s) = g2.lock() {
                        s.anteil = x;
                    }
                    !a.load(Ordering::Relaxed)
                };
                let stand = match exportieren(auftrag, &mut melden) {
                    Ok(e) => Stand::Fertig(e),
                    Err(e) if e.0 == "abgebrochen" => Stand::Abgebrochen,
                    Err(e) => Stand::Fehler(e.0),
                };
                if let Ok(mut s) = g.lock() {
                    s.stand = stand;
                }
            });
            Self { geteilt, abbrechen }
        }

        /// Anteil 0–1 und Zustand.
        pub fn stand(&self) -> (f32, Stand) {
            self.geteilt.lock().map(|s| (s.anteil, s.stand.clone())).unwrap_or((0.0, Stand::Laeuft))
        }

        pub fn abbrechen(&self) {
            self.abbrechen.store(true, Ordering::Relaxed);
        }
    }
}
