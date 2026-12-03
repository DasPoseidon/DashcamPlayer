//! Zeichnet Kacheln aus einer lokalen Karte (PMTiles) im Hintergrund – das Gegenstück zum Online-Lader.

use crate::pmtiles::{Archiv, Datei, Fehler};
use crate::zeichnen::{Gezeichnet, Stil, zeichnen_ausschnitt};
use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// (Zoom, x, y)
pub type Kachel = (u8, u32, u32);

/// Kachel der Datei und Ausschnitt daraus für die gewünschte Kachel `k` – über der höchsten Stufe der Datei ein
/// Ausschnitt der Kachel auf `max_zoom` („Überzoomen“).
fn quelle_und_ausschnitt(k: Kachel, max_zoom: u8) -> (Kachel, (f32, f32, f32)) {
    let d = k.0.saturating_sub(max_zoom);
    let quelle = (k.0 - d, k.1 >> d, k.2 >> d);
    let teil = 1.0 / (1u32 << d) as f32;
    let aus = ((k.1 & ((1 << d) - 1)) as f32 * teil, (k.2 & ((1 << d) - 1)) as f32 * teil, teil);
    (quelle, aus)
}

/// Einen quadratischen Kartenausschnitt als Bild zeichnen (z. B. als Hintergrund einer Einblendung): `(x, y)` ist
/// die linke obere Ecke, `kante` die Kantenlänge in Weltpixeln der Zoomstufe `z` (256 je Kachel); das Ergebnis ist
/// `groesse` × `groesse` RGBA (vormultipliziert, deckend). Fehlende Kacheln bleiben in der Landfarbe.
pub fn ausschnitt<Q: crate::pmtiles::Quelle>(
    archiv: &Archiv<Q>,
    z: u8,
    (x, y, kante): (f64, f64, f64),
    groesse: u32,
    stil: &Stil,
) -> Vec<u8> {
    use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, PixmapRef, Transform};
    let mut bild = Pixmap::new(groesse.max(1), groesse.max(1)).expect("Größe > 0");
    let land = stil.land;
    bild.fill(Color::from_rgba8((land >> 16) as u8, (land >> 8) as u8, land as u8, 255));
    let max_zoom = archiv.kopf.max_zoom;
    if z < archiv.kopf.min_zoom || kante <= 0.0 {
        return bild.data().to_vec();
    }
    let f = f64::from(groesse) / kante;
    let kachel_px = 256.0 * f;
    // jede Kachel in der Größe zeichnen, die sie im Ergebnis hat (höchstens 2048)
    let g = (kachel_px.ceil() as u32).clamp(16, 2048);
    let n = 1i64 << z;
    let (tx0, ty0) = ((x / 256.0).floor() as i64, (y / 256.0).floor() as i64);
    let (tx1, ty1) = (((x + kante) / 256.0).floor() as i64, ((y + kante) / 256.0).floor() as i64);
    let malen = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
    for ty in ty0.max(0)..=ty1.min(n - 1) {
        for tx in tx0..=tx1 {
            let k = (z, tx.rem_euclid(n) as u32, ty as u32);
            let (quelle, aus) = quelle_und_ausschnitt(k, max_zoom);
            let Ok(Some(daten)) = archiv.kachel(quelle.0, quelle.1, quelle.2) else { continue };
            let gez = zeichnen_ausschnitt(&crate::mvt::lesen(&daten), g, z, stil, aus);
            let Some(kb) = PixmapRef::from_bytes(&gez.rgba, g, g) else { continue };
            let s = (kachel_px / f64::from(g)) as f32;
            let ox = ((tx as f64 * 256.0 - x) * f) as f32;
            let oy = ((ty as f64 * 256.0 - y) * f) as f32;
            bild.draw_pixmap(0, 0, kb, &malen, Transform::from_row(s, 0.0, 0.0, s, ox, oy), None);
        }
    }
    bild.data().to_vec()
}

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
                    let (quelle, aus) = quelle_und_ausschnitt(k, max_zoom);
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

    /// Ausschnitt über zwei Kacheln: links Wasser (Kachel 3/4/2), rechts fehlt die Kachel (Landfarbe).
    #[test]
    fn ausschnitt_ueber_kacheln() {
        let wasser = Obj { typ: 3, tags: vec![(0, 0)], teile: vec![vec![(0, 0), (4096, 0), (4096, 4096), (0, 4096)]] };
        let mvt = kachel(&[ebene("water", &["kind"], &["lake"], &[wasser])]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&mvt).unwrap();
        let datei = schreiben(
            &[(kachel_id(3, 4, 2), gz.finish().unwrap())],
            &Kopf { kompression_kacheln: 2, kacheltyp: 1, min_zoom: 0, max_zoom: 3, ..Kopf::default() },
            b"{}",
        );
        let archiv = Archiv::oeffnen(datei).unwrap();
        let stil = Stil::DUNKEL;
        // Zoom 4 (Überzoomen): Kachel 3/4/2 entspricht 4/8..9/4..5, also Weltpixel x 2048–2560, y 1024–1536.
        // Ausschnitt x 2304–2816 (halb Wasser, halb ohne Kachel), y 1024–1536.
        let bild = ausschnitt(&archiv, 4, (2304.0, 1024.0, 512.0), 64, &stil);
        assert_eq!(bild.len(), 64 * 64 * 4);
        let px = |x: usize, y: usize| bild[(y * 64 + x) * 4..(y * 64 + x) * 4 + 3].to_vec();
        let rgb = |c: u32| vec![(c >> 16) as u8, (c >> 8) as u8, c as u8];
        assert_eq!(px(10, 32), rgb(stil.wasser));
        assert_eq!(px(54, 32), rgb(stil.land));
    }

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
