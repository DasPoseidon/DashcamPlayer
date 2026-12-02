//! Start- und Zielort jeder Fahrt aus der Offline-Karte (ohne Netz), im Hintergrund berechnet – für die
//! Fahrtenliste und die Suche (Lastenheft L-8.5). Abschaltbar (Automatik „Ortsnamen“).

use dp_bibliothek::Fahrt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// Fahrt erkennen: Beginn und Dauer.
fn schluessel(f: &Fahrt) -> (u64, u64) {
    (f.start_s.to_bits(), f.dauer_s.to_bits())
}

/// (Start, Ziel)
type Paar = (Option<String>, Option<String>);
/// Kennung einer Fahrt (siehe `schluessel`).
type Kennung = (u64, u64);
/// Karte (Pfad, Änderungszeit) und Fahrten, für die gerechnet wurde.
type Stand = (PathBuf, Option<std::time::SystemTime>, Vec<Kennung>);
/// Auftrag: Fahrt, erster und letzter GPS-Punkt.
type Auftrag = (Kennung, (f64, f64), (f64, f64));

#[derive(Default)]
pub struct Ortsnamen {
    namen: HashMap<(u64, u64), Paar>,
    lauf: Option<Receiver<((u64, u64), Paar)>>,
    /// Wofür zuletzt gerechnet wurde: Karte (Pfad, Änderungszeit) und Fahrten.
    stand: Option<Stand>,
    /// Fahrten mit GPS im laufenden Durchgang, davon fertig.
    pub gesamt: usize,
    pub fertig: usize,
}

impl Ortsnamen {
    /// Bei geänderter Karte oder Bibliothek neu rechnen; ohne Karte alles vergessen.
    pub fn aktualisieren(&mut self, karte: Option<&Path>, fahrten: &[Fahrt], ctx: &egui::Context) {
        let Some(karte) = karte.filter(|p| p.is_file()) else {
            *self = Self::default();
            return;
        };
        let zeit = std::fs::metadata(karte).and_then(|m| m.modified()).ok();
        let schluessel_alle: Vec<(u64, u64)> = fahrten.iter().map(schluessel).collect();
        if self.stand.as_ref().is_some_and(|(p, z, s)| p == karte && *z == zeit && *s == schluessel_alle) {
            self.abholen();
            return;
        }
        let karte_neu = self.stand.as_ref().is_none_or(|(p, z, _)| p != karte || *z != zeit);
        if karte_neu {
            self.namen.clear();
        }
        self.stand = Some((karte.to_path_buf(), zeit, schluessel_alle));
        // Nur Fahrten rechnen, die noch keinen Namen haben
        let auftraege: Vec<Auftrag> = fahrten
            .iter()
            .filter(|f| !self.namen.contains_key(&schluessel(f)))
            .filter_map(|f| {
                let (a, b) = (f.gps.first()?, f.gps.last()?);
                Some((schluessel(f), (a.lat, a.lon), (b.lat, b.lon)))
            })
            .collect();
        (self.gesamt, self.fertig) = (auftraege.len(), 0);
        if auftraege.is_empty() {
            self.lauf = None;
            return;
        }
        let (tx, rx) = channel();
        let (pfad, ctx) = (karte.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let Ok(datei) = dp_vektorkarte::pmtiles::Datei::oeffnen(&pfad) else { return };
            let Ok(archiv) = dp_vektorkarte::pmtiles::Archiv::oeffnen(datei) else { return };
            let suche = dp_vektorkarte::ortsnamen::Ortssuche::neu(archiv);
            for (i, (k, a, b)) in auftraege.into_iter().enumerate() {
                let paar = (suche.beschreibung(a.0, a.1), suche.beschreibung(b.0, b.1));
                if tx.send((k, paar)).is_err() {
                    return;
                }
                if i % 20 == 19 {
                    ctx.request_repaint();
                }
            }
            ctx.request_repaint();
        });
        self.lauf = Some(rx);
    }

    fn abholen(&mut self) {
        let Some(rx) = &self.lauf else { return };
        let mut ende = false;
        loop {
            match rx.try_recv() {
                Ok((k, p)) => {
                    self.namen.insert(k, p);
                    self.fertig += 1;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ende = true;
                    break;
                }
            }
        }
        if ende {
            self.lauf = None;
        }
    }

    /// Wird gerade gerechnet?
    pub fn laeuft(&self) -> bool {
        self.lauf.is_some()
    }

    /// „Start – Ziel“ (oder nur ein Ort, wenn beide gleich sind). Kein Pfeil: der fehlt in der Standardschrift.
    pub fn von_nach(&self, f: &Fahrt) -> Option<String> {
        match self.namen.get(&schluessel(f))? {
            (Some(a), Some(b)) if a == b => Some(a.clone()),
            (Some(a), Some(b)) => Some(format!("{a} – {b}")),
            (Some(a), None) | (None, Some(a)) => Some(a.clone()),
            (None, None) => None,
        }
    }
}
