//! Zeichnet Kacheln aus einer lokalen Karte (PMTiles) im Hintergrund – das Gegenstück zum Online-Lader.

use crate::pmtiles::{Archiv, Datei, Fehler};
use crate::zeichnen::{Gezeichnet, Stil, zeichnen_ausschnitt};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// (Zoom, x, y)
pub type Kachel = (u8, u32, u32);

/// Ergebnis einer Anfrage.
pub enum Antwort {
    Fertig(Kachel, Gezeichnet),
    /// Kachel liegt nicht in der Karte (außerhalb des geladenen Gebiets).
    Fehlt(Kachel),
    Fehler(Kachel, String),
}

/// Zeichnet angefragte Kacheln in einem eigenen Faden; die zuletzt angefragten zuerst.
pub struct Zeichner {
    auftraege: Arc<Mutex<Vec<Kachel>>>,
    offen: Arc<Mutex<HashSet<Kachel>>>,
    wecker: Sender<()>,
    antworten: Receiver<Antwort>,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// Metadaten der Karte (JSON).
    pub metadaten: String,
}

impl Zeichner {
    /// Karte öffnen. `groesse`: Kantenlänge der Bilder in Pixeln; `stil`: hell oder dunkel; `nachricht` nach jeder
    /// fertigen Kachel.
    pub fn neu(pfad: &Path, groesse: u32, stil: Stil, nachricht: impl Fn() + Send + 'static) -> Result<Self, Fehler> {
        let archiv = Archiv::oeffnen(Datei::oeffnen(pfad)?)?;
        let (min_zoom, max_zoom) = (archiv.kopf.min_zoom, archiv.kopf.max_zoom);
        let metadaten = archiv.metadaten().unwrap_or_default();
        let auftraege: Arc<Mutex<Vec<Kachel>>> = Arc::default();
        let offen: Arc<Mutex<HashSet<Kachel>>> = Arc::default();
        let (tx, antworten) = channel();
        let (wecker, wrx) = channel::<()>();
        let (a, o) = (auftraege.clone(), offen.clone());
        std::thread::spawn(move || {
            while wrx.recv().is_ok() {
                let naechste = || a.lock().ok().and_then(|mut a| a.pop());
                while let Some(k) = naechste() {
                    // Über der höchsten Stufe der Karte: Ausschnitt der Vorfahr-Kachel neu zeichnen (scharf)
                    let d = k.0.saturating_sub(max_zoom);
                    let quelle = (k.0 - d, k.1 >> d, k.2 >> d);
                    let teil = 1.0 / (1u32 << d) as f32;
                    let aus = ((k.1 & ((1 << d) - 1)) as f32 * teil, (k.2 & ((1 << d) - 1)) as f32 * teil, teil);
                    let antwort = match archiv.kachel(quelle.0, quelle.1, quelle.2) {
                        Ok(Some(d)) => {
                            Antwort::Fertig(k, zeichnen_ausschnitt(&crate::mvt::lesen(&d), groesse, k.0, &stil, aus))
                        }
                        Ok(None) => Antwort::Fehlt(k),
                        Err(e) => Antwort::Fehler(k, e.0),
                    };
                    if let Ok(mut o) = o.lock() {
                        o.remove(&k);
                    }
                    if tx.send(antwort).is_err() {
                        return;
                    }
                    nachricht();
                }
            }
        });
        Ok(Self { auftraege, offen, wecker, antworten, min_zoom, max_zoom, metadaten })
    }

    /// Kachel anfragen (doppelte Anfragen werden ignoriert).
    pub fn anfragen(&self, k: Kachel) {
        if self.offen.lock().map(|mut o| o.insert(k)).unwrap_or(false) {
            if let Ok(mut a) = self.auftraege.lock() {
                a.push(k);
            }
            let _ = self.wecker.send(());
        }
    }

    /// Nicht mehr gebrauchte Anfragen verwerfen, bis auf `behalten`.
    pub fn ausduennen(&self, behalten: &HashSet<Kachel>) {
        if let (Ok(mut a), Ok(mut o)) = (self.auftraege.lock(), self.offen.lock()) {
            a.retain(|k| {
                let bleibt = behalten.contains(k);
                if !bleibt {
                    o.remove(k);
                }
                bleibt
            });
        }
    }

    /// Fertige Antworten abholen.
    pub fn abholen(&self) -> Vec<Antwort> {
        self.antworten.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mvt::kodieren::{Obj, ebene, kachel};
    use crate::pmtiles::{Kopf, kachel_id, schreiben};
    use std::io::Write;

    #[test]
    fn kacheln_aus_datei_zeichnen() {
        let wasser = Obj { typ: 3, tags: vec![(0, 0)], teile: vec![vec![(0, 0), (4096, 0), (4096, 4096), (0, 4096)]] };
        let mvt = kachel(&[ebene("water", &["kind"], &["lake"], &[wasser])]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&mvt).unwrap();
        let datei = schreiben(
            &[(kachel_id(3, 4, 2), gz.finish().unwrap())],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 3, max_zoom: 3, ..Kopf::default() },
            b"{\"name\":\"t\"}",
        );
        let pfad = std::env::temp_dir().join(format!("dp-zeichner-{}.pmtiles", std::process::id()));
        std::fs::write(&pfad, datei).unwrap();
        let z = Zeichner::neu(&pfad, 64, Stil::HELL, || {}).unwrap();
        assert_eq!((z.min_zoom, z.max_zoom), (3, 3));
        assert!(z.metadaten.contains("\"t\""));
        z.anfragen((3, 4, 2));
        z.anfragen((3, 0, 0));
        z.anfragen((5, 17, 9)); // über der höchsten Stufe: Ausschnitt von 3/4/2
        let mut fertig = 0;
        let mut fehlt = 0;
        let ende = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while fertig + fehlt < 3 && std::time::Instant::now() < ende {
            for a in z.abholen() {
                match a {
                    Antwort::Fertig(k, g) => {
                        assert!(k == (3, 4, 2) || k == (5, 17, 9), "{k:?}");
                        assert_eq!(g.rgba.len(), 64 * 64 * 4);
                        fertig += 1;
                    }
                    Antwort::Fehlt(k) => {
                        assert_eq!(k, (3, 0, 0));
                        fehlt += 1;
                    }
                    Antwort::Fehler(_, e) => panic!("{e}"),
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!((fertig, fehlt), (2, 1));
        std::fs::remove_file(pfad).unwrap();
    }
}
