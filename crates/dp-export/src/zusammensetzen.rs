//! Mehrere Perspektiven zur selben Zeit in ein Bild legen. Jede Quelle hat ihren Platz auf der Leinwand, ihre Lage
//! (spiegeln, drehen) und ihren Zeitversatz; gezeigt wird je Quelle das letzte Bild, dessen Zeit erreicht ist.

use crate::Fehler;
use crate::leinwand::{Farbe, Lage, Leinwand, Rechteck};
use dp_wiedergabe::{Bild, Dekoder};

/// Bereiche, die zur Uhrzeit (s) verpixelt werden – als Anteile (0–1) des gezeigten Bildes.
pub type Bereiche = Box<dyn FnMut(f64) -> Vec<Rechteck> + Send>;

/// Eine Perspektive im Ausgabebild.
pub struct Quelle {
    dekoder: Box<dyn Dekoder>,
    pub platz: Rechteck,
    pub lage: Lage,
    /// Versatz gegenüber der Uhr in s: positiv = das Bild kommt später.
    pub versatz_s: f64,
    /// Zu verpixelnde Bereiche (Anonymisieren), Größe der Blöcke als Anteil der Bildbreite.
    pub verpixeln: Option<(Bereiche, f32)>,
    aktuell: Option<Bild>,
    naechstes: Option<Bild>,
    gesucht: bool,
    ende: bool,
}

impl Quelle {
    pub fn neu(dekoder: Box<dyn Dekoder>, platz: Rechteck, lage: Lage, versatz_s: f64) -> Self {
        Self {
            dekoder,
            platz,
            lage,
            versatz_s,
            verpixeln: None,
            aktuell: None,
            naechstes: None,
            gesucht: false,
            ende: false,
        }
    }

    fn holen(&mut self) -> Result<(), Fehler> {
        if self.naechstes.is_none() && !self.ende {
            self.naechstes = self.dekoder.naechstes().map_err(|e| Fehler(e.0))?;
            self.ende = self.naechstes.is_none();
        }
        Ok(())
    }

    /// Bis zur Uhrzeit `t_s` vorrücken.
    fn vorruecken(&mut self, t_s: f64) -> Result<Option<&Bild>, Fehler> {
        let t = t_s - self.versatz_s;
        if !self.gesucht {
            self.gesucht = true;
            self.dekoder.suchen(t.max(0.0)).map_err(|e| Fehler(e.0))?;
        }
        self.holen()?;
        while self.naechstes.as_ref().is_some_and(|b| b.zeit_s <= t + 1e-4) {
            self.aktuell = self.naechstes.take();
            self.holen()?;
        }
        // vor dem ersten Bild der Quelle (Versatz) bleibt ihr Platz leer
        Ok(self.aktuell.as_ref())
    }
}

/// Setzt die Quellen Bild für Bild zusammen.
pub struct Zusammensetzer {
    leinwand: Leinwand,
    quellen: Vec<Quelle>,
    pub hintergrund: Farbe,
}

impl Zusammensetzer {
    pub fn neu(breite: u32, hoehe: u32, quellen: Vec<Quelle>) -> Self {
        Self { leinwand: Leinwand::neu(breite, hoehe), quellen, hintergrund: [0, 0, 0, 255] }
    }

    /// Das Bild zur Uhrzeit `t_s` (Zeiten nur vorwärts). Danach kann man darauf Einblendungen zeichnen.
    pub fn bild_bei(&mut self, t_s: f64) -> Result<&mut Leinwand, Fehler> {
        self.leinwand.fuellen(self.hintergrund);
        for q in &mut self.quellen {
            let (platz, lage) = (q.platz, q.lage);
            let Some(flaeche) = q.vorruecken(t_s)?.and_then(|b| self.leinwand.bild(b, platz, lage)) else {
                continue;
            };
            if let Some((bereiche, block)) = q.verpixeln.as_mut() {
                let block = (flaeche.breite * *block).round().max(4.0) as u32;
                for a in bereiche(t_s) {
                    let r = Rechteck::neu(
                        flaeche.x + a.x * flaeche.breite,
                        flaeche.y + a.y * flaeche.hoehe,
                        a.breite * flaeche.breite,
                        a.hoehe * flaeche.hoehe,
                    );
                    self.leinwand.verpixeln(r, block);
                }
            }
        }
        Ok(&mut self.leinwand)
    }
}

/// Plätze für `n` Perspektiven im Raster (wie das Layout „Raster“ der Oberfläche), mit `abstand` Bildpunkten dazwischen.
pub fn raster(n: usize, breite: u32, hoehe: u32, abstand: f32) -> Vec<Rechteck> {
    if n == 0 {
        return Vec::new();
    }
    let spalten = (n as f64).sqrt().ceil() as usize;
    let zeilen = n.div_ceil(spalten);
    let (b, h) = (breite as f32, hoehe as f32);
    let zb = (b - abstand * (spalten as f32 - 1.0)) / spalten as f32;
    let zh = (h - abstand * (zeilen as f32 - 1.0)) / zeilen as f32;
    (0..n)
        .map(|i| {
            let (s, z) = (i % spalten, i / spalten);
            Rechteck::neu(s as f32 * (zb + abstand), z as f32 * (zh + abstand), zb, zh)
        })
        .collect()
}

/// Platz aus Anteilen der Fläche (`[x, y, breite, hoehe]` in 0–1, wie in den Layouts der Oberfläche).
pub fn aus_anteilen(a: [f32; 4], breite: u32, hoehe: u32) -> Rechteck {
    let (b, h) = (breite as f32, hoehe as f32);
    Rechteck::neu(a[0] * b, a[1] * h, a[2] * b, a[3] * h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_wiedergabe::Testbild;

    fn punkt(l: &Leinwand, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * l.breite() + x) * 4) as usize;
        l.rgba()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn raster_plaetze() {
        let r = raster(3, 100, 50, 0.0);
        assert_eq!(r.len(), 3);
        assert_eq!(r[1], Rechteck::neu(50.0, 0.0, 50.0, 25.0));
        assert_eq!(r[2], Rechteck::neu(0.0, 25.0, 50.0, 25.0));
        assert_eq!(raster(1, 100, 50, 4.0), [Rechteck::neu(0.0, 0.0, 100.0, 50.0)]);
        assert!(raster(0, 100, 50, 0.0).is_empty());
        assert_eq!(aus_anteilen([0.5, 0.5, 0.5, 0.5], 100, 50), Rechteck::neu(50.0, 25.0, 50.0, 25.0));
    }

    #[test]
    fn zwei_quellen_mit_versatz() {
        let rot = Box::new(Testbild::neu(32, 18, 10.0, 5.0, [250, 0, 0]));
        let blau = Box::new(Testbild::neu(32, 18, 10.0, 5.0, [0, 0, 250]));
        let plaetze = raster(2, 128, 36, 0.0);
        let mut z = Zusammensetzer::neu(
            128,
            36,
            vec![
                Quelle::neu(rot, plaetze[0], Lage::default(), 0.0),
                Quelle::neu(blau, plaetze[1], Lage::default(), 1.0),
            ],
        );
        // bei 0,5 s: links das Testbild, rechts noch nichts (Versatz 1 s)
        let l = z.bild_bei(0.5).unwrap();
        assert_ne!(punkt(l, 32, 2), [0, 0, 0, 255]);
        assert_eq!(punkt(l, 96, 18), [0, 0, 0, 255]);
        let l = z.bild_bei(1.5).unwrap();
        assert_ne!(punkt(l, 96, 18), [0, 0, 0, 255]);
        // über das Ende hinaus bleibt das letzte Bild stehen
        assert!(z.bild_bei(9.0).is_ok());
    }

    #[test]
    fn bereiche_verpixeln() {
        // Testbild 64×36 füllt die Leinwand; der laufende weiße Streifen (x ≈ 4·Bildnummer) wird im linken Viertel
        // mit dem Rot darum gemittelt
        let quelle = || Box::new(Testbild::neu(64, 36, 10.0, 5.0, [250, 0, 0]));
        let mut ohne =
            Zusammensetzer::neu(64, 36, vec![Quelle::neu(quelle(), raster(1, 64, 36, 0.0)[0], Lage::default(), 0.0)]);
        let mut q = Quelle::neu(quelle(), raster(1, 64, 36, 0.0)[0], Lage::default(), 0.0);
        q.verpixeln = Some((Box::new(|_| vec![Rechteck::neu(0.0, 0.5, 0.25, 0.5)]), 0.25));
        let mut mit = Zusammensetzer::neu(64, 36, vec![q]);
        let (a, b) = (ohne.bild_bei(0.2).unwrap(), mit.bild_bei(0.2).unwrap());
        // Streifen bei x = 8 (Bild 2): ohne weiß, mit verpixelt rötlich
        assert_eq!(punkt(a, 8, 30), [255, 255, 255, 255]);
        let p = punkt(b, 8, 30);
        assert!(p[0] > 200 && p[1] < 120, "{p:?}");
        // oberhalb des Bereichs unverändert
        assert_eq!(punkt(a, 8, 5), punkt(b, 8, 5));
    }
}
