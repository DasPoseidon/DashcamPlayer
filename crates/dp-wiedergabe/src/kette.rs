use crate::dekoder::{Bild, Dekoder, Fehler, StromInfo};

type Oeffner = Box<dyn FnMut(usize) -> Result<Box<dyn Dekoder>, Fehler> + Send>;

/// Mehrere Dateien einer Perspektive hintereinander als **ein** Strom (z. B. die 1-Minuten-Dateien einer Fahrt).
/// Dateien werden erst geöffnet, wenn sie gebraucht werden. Zeiten im Ergebnis gelten ab Anfang der Kette;
/// `versaetze` erlaubt Lücken zwischen den Dateien (Aufnahmelücken).
pub struct Kette {
    versaetze: Vec<f64>,
    dauern: Vec<f64>,
    oeffnen: Oeffner,
    aktuell: Option<(usize, Box<dyn Dekoder>)>,
    info: StromInfo,
}

impl Kette {
    /// `teile`: (Startzeit in der Kette, Dauer) je Datei, aufsteigend. `oeffnen(i)` liefert den Dekoder der Datei `i`.
    pub fn neu(teile: &[(f64, f64)], bild: (u32, u32, f64), oeffnen: Oeffner) -> Self {
        let dauer_s = teile.last().map_or(0.0, |(s, d)| s + d);
        Self {
            versaetze: teile.iter().map(|t| t.0).collect(),
            dauern: teile.iter().map(|t| t.1).collect(),
            oeffnen,
            aktuell: None,
            info: StromInfo { dauer_s, breite: bild.0, hoehe: bild.1, bilder_je_s: bild.2 },
        }
    }

    /// Datei, in die `t` fällt – oder die nächste danach (in einer Lücke).
    fn datei_fuer(&self, t: f64) -> Option<usize> {
        (0..self.versaetze.len()).find(|&i| t < self.versaetze[i] + self.dauern[i])
    }

    fn wechseln(&mut self, i: usize) -> Result<&mut Box<dyn Dekoder>, Fehler> {
        if self.aktuell.as_ref().is_none_or(|(a, _)| *a != i) {
            self.aktuell = Some((i, (self.oeffnen)(i)?));
        }
        Ok(&mut self.aktuell.as_mut().expect("eben gesetzt").1)
    }
}

impl Dekoder for Kette {
    fn info(&self) -> StromInfo {
        self.info
    }

    fn suchen(&mut self, t_s: f64) -> Result<(), Fehler> {
        let Some(i) = self.datei_fuer(t_s) else {
            self.aktuell = None;
            return Ok(());
        };
        let lokal = (t_s - self.versaetze[i]).max(0.0);
        self.wechseln(i)?.suchen(lokal)
    }

    fn naechstes(&mut self) -> Result<Option<Bild>, Fehler> {
        loop {
            let Some((i, d)) = self.aktuell.as_mut() else {
                return Ok(None);
            };
            let i = *i;
            if let Some(mut b) = d.naechstes()? {
                b.zeit_s += self.versaetze[i];
                return Ok(Some(b));
            }
            if i + 1 >= self.versaetze.len() {
                self.aktuell = None;
                return Ok(None);
            }
            self.wechseln(i + 1)?.suchen(0.0)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Testbild;

    fn kette() -> Kette {
        // zwei Dateien à 1 s, dazwischen 0,5 s Lücke
        Kette::neu(
            &[(0.0, 1.0), (1.5, 1.0)],
            (4, 2, 10.0),
            Box::new(|_| Ok(Box::new(Testbild::neu(4, 2, 10.0, 1.0, [9, 9, 9])) as Box<dyn Dekoder>)),
        )
    }

    #[test]
    fn durchgehend_ueber_dateigrenzen() {
        let mut k = kette();
        assert!((k.info().dauer_s - 2.5).abs() < 1e-12);
        k.suchen(0.0).unwrap();
        let zeiten: Vec<f64> = std::iter::from_fn(|| k.naechstes().unwrap()).map(|b| b.zeit_s).collect();
        assert_eq!(zeiten.len(), 20);
        assert!((zeiten[9] - 0.9).abs() < 1e-9 && (zeiten[10] - 1.5).abs() < 1e-9);
    }

    #[test]
    fn suchen_in_zweite_datei_und_luecke() {
        let mut k = kette();
        k.suchen(2.0).unwrap();
        assert!((k.naechstes().unwrap().unwrap().zeit_s - 2.0).abs() < 1e-9);
        k.suchen(1.2).unwrap(); // in der Lücke → Anfang der nächsten Datei
        assert!((k.naechstes().unwrap().unwrap().zeit_s - 1.5).abs() < 1e-9);
        k.suchen(9.0).unwrap();
        assert!(k.naechstes().unwrap().is_none());
    }
}
