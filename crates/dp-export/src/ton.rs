//! Ton für den Export: die Dateien einer Perspektive nacheinander auf der Uhr, Lücken (und Dateien ohne Ton) als
//! Stille – so bleibt der Ton auch über Schnittstellen zwischen Clips synchron zum Bild.

use crate::Fehler;
use crate::kodierer::{Kodierer, TON_KANAELE, TON_RATE};
use dp_wiedergabe::tondatei::TonDatei;
use std::path::PathBuf;

/// Liest den Ton des Ausschnitts und gibt ihn fortlaufend an den Kodierer.
pub struct TonLeser {
    /// Dateien: Pfad, Beginn und Dauer auf der Uhr (s), nach Beginn sortiert.
    dateien: Vec<(PathBuf, f64, f64)>,
    naechste: usize,
    offen: Option<(TonDatei, f64)>,
    /// Gelesener, noch nicht geschriebener Block: Beginn auf der Uhr und Proben.
    block: Option<(f64, Vec<f32>)>,
    von_s: f64,
    /// Bereits geschriebene Proben je Kanal ab `von_s`.
    geschrieben: u64,
}

const K: usize = TON_KANAELE as usize;

impl TonLeser {
    pub fn neu(mut dateien: Vec<(PathBuf, f64, f64)>, von_s: f64) -> Self {
        dateien.sort_by(|a, b| a.1.total_cmp(&b.1));
        Self { dateien, naechste: 0, offen: None, block: None, von_s, geschrieben: 0 }
    }

    fn zeit(&self, proben: u64) -> f64 {
        self.von_s + proben as f64 / f64::from(TON_RATE)
    }

    fn proben_bis(&self, t_s: f64) -> u64 {
        ((t_s - self.von_s) * f64::from(TON_RATE)).round().max(0.0) as u64
    }

    fn stille(&mut self, k: &mut Kodierer, n: u64) -> Result<(), Fehler> {
        let mut rest = n as usize;
        let null = vec![0.0f32; 4096 * K];
        while rest > 0 {
            let m = rest.min(4096);
            k.ton(&null[..m * K])?;
            rest -= m;
        }
        self.geschrieben += n;
        Ok(())
    }

    /// Nächsten Block holen; `false`, wenn es keinen Ton mehr gibt.
    fn holen(&mut self) -> Result<bool, Fehler> {
        loop {
            if let Some((d, start)) = self.offen.as_mut() {
                match d.naechstes().map_err(|e| Fehler(e.0))? {
                    Some((t, proben)) => {
                        let start = *start;
                        self.block = Some((start + t, proben));
                        return Ok(true);
                    }
                    None => self.offen = None,
                }
            }
            // nächste Datei, die nach der aktuellen Stelle noch Ton haben kann
            let jetzt = self.zeit(self.geschrieben);
            while self.dateien.get(self.naechste).is_some_and(|(_, s, d)| s + d <= jetzt) {
                self.naechste += 1;
            }
            let Some((pfad, start, _)) = self.dateien.get(self.naechste).cloned() else { return Ok(false) };
            self.naechste += 1;
            // Dateien ohne Tonspur oder unlesbare: Stille
            if let Ok(Some(mut d)) = TonDatei::oeffnen(&pfad, TON_RATE, TON_KANAELE) {
                if jetzt > start {
                    d.suchen(jetzt - start).map_err(|e| Fehler(e.0))?;
                }
                self.offen = Some((d, start));
            }
        }
    }

    /// Ton bis zur Uhrzeit `t_s` schreiben.
    pub fn bis(&mut self, k: &mut Kodierer, t_s: f64) -> Result<(), Fehler> {
        let ziel = self.proben_bis(t_s);
        while self.geschrieben < ziel {
            if self.block.is_none() && !self.holen()? {
                // kein Ton mehr: Stille bis zum Ziel
                return self.stille(k, ziel - self.geschrieben);
            }
            let Some((beginn, proben)) = self.block.take() else { continue };
            let erste = self.proben_bis(beginn);
            if erste > self.geschrieben {
                // Lücke vor dem Block
                let n = (erste - self.geschrieben).min(ziel - self.geschrieben);
                self.stille(k, n)?;
                self.block = Some((beginn, proben));
                continue;
            }
            // was vor der aktuellen Stelle liegt, verwerfen (Überlappung, Sprung)
            let weg = ((self.geschrieben - erste) as usize).min(proben.len() / K);
            let verfuegbar = proben.len() / K - weg;
            let n = verfuegbar.min((ziel - self.geschrieben) as usize);
            k.ton(&proben[weg * K..(weg + n) * K])?;
            self.geschrieben += n as u64;
            if n < verfuegbar {
                let neu_beginn = self.zeit(self.geschrieben);
                self.block = Some((neu_beginn, proben[(weg + n) * K..].to_vec()));
            }
        }
        Ok(())
    }
}
