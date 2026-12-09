//! Proxies (Lastenheft L-3.6): verkleinerte Fassungen der Aufnahmen im Zwischenspeicher
//! (`~/.cache/dashcam-player/proxies/<Fingerabdruck>.mp4`), damit mehrere Perspektiven auch auf schwachen Rechnern
//! flüssig laufen. Sie behalten die Zeitachse des Originals, haben keinen Ton (der kommt weiter aus dem Original)
//! und dürfen jederzeit gelöscht werden. Geschrieben wird nie neben die Aufnahmen.

use dp_bibliothek::{Bibliothek, Clip, Quelle};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Breite der Proxies in Bildpunkten.
pub const PROXY_BREITE: u32 = 640;

/// Welche Fassung die Wiedergabe zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Modus {
    /// Proxies nur bei großer Last, und nur für laufende Ansichten außer der fokussierten.
    #[default]
    Auto,
    /// Immer die Proxies, wo es welche gibt.
    Proxy,
    /// Immer die Originale.
    Original,
}

pub fn ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|c| c.join("proxies"))
}

fn datei(ordner: &Path, inhalt: u64) -> PathBuf {
    ordner.join(format!("{inhalt:016x}.mp4"))
}

/// Lohnt ein Proxy für diesen Clip (Video, breiter als der Proxy, Fingerabdruck bekannt)? Liefert Original und
/// Ziel des Proxys.
fn ziel(ordner: &Path, c: &Clip) -> Option<(PathBuf, PathBuf)> {
    let Quelle::Datei(p) = &c.quelle else { return None };
    (u32::from(c.analyse.breite) > PROXY_BREITE).then_some(())?;
    Some((p.clone(), datei(ordner, c.inhalt?)))
}

/// Proxy eines Clips als Quelle, wenn er schon erstellt ist.
pub fn vorhanden(ordner: Option<&Path>, c: &Clip) -> Option<Quelle> {
    let (_, z) = ziel(ordner?, c)?;
    z.is_file().then_some(Quelle::Datei(z))
}

/// Clips (Indizes in `bib.clips`), denen noch ein Proxy fehlt: Original und Ziel.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn fehlende(bib: &Bibliothek, clips: impl IntoIterator<Item = usize>, ordner: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut v: Vec<(PathBuf, PathBuf)> =
        clips.into_iter().filter_map(|i| ziel(ordner, bib.clips.get(i)?)).filter(|(_, z)| !z.is_file()).collect();
    v.sort();
    v.dedup_by(|a, b| a.1 == b.1);
    v
}

/// Clips einer Fahrt (nur Teile mit Video).
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn clips_der_fahrt(bib: &Bibliothek, fahrt: usize) -> Vec<usize> {
    bib.fahrten
        .get(fahrt)
        .map(|f| f.spuren.iter().flat_map(|s| s.teile.iter().filter(|t| !t.nur_telemetrie).map(|t| t.clip)).collect())
        .unwrap_or_default()
}

/// Belegter Platz aller Proxies in Bytes und ihre Zahl.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
pub fn belegt(ordner: &Path) -> (u64, usize) {
    let Ok(rd) = std::fs::read_dir(ordner) else { return (0, 0) };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "mp4"))
        .filter_map(|e| e.metadata().ok())
        .fold((0, 0), |(b, n), m| (b + m.len(), n + 1))
}

/// Alle Proxies löschen (nur `.mp4` und halbe `.teil`-Dateien in ihrem eigenen Ordner).
pub fn loeschen(ordner: &Path) -> std::io::Result<()> {
    let Ok(rd) = std::fs::read_dir(ordner) else { return Ok(()) };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "mp4" || x == "teil") {
            std::fs::remove_file(p)?;
        }
    }
    Ok(())
}

#[cfg(feature = "ffmpeg")]
pub use lauf::Lauf;

#[cfg(feature = "ffmpeg")]
mod lauf {
    use super::PROXY_BREITE;
    use dp_export::{Kodierer, Lage, Leinwand, Rechteck};
    use dp_wiedergabe::Dekoder;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// Proxy von `original` nach `ziel` schreiben (erst `ziel.teil`, am Ende umbenannt). `abbrechen` wird je Bild
    /// geprüft; bei Abbruch oder Fehler bleibt nichts liegen.
    pub fn erstellen(original: &Path, ziel: &Path, abbrechen: &AtomicBool) -> Result<(), String> {
        let mut d =
            dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_mit(original, Some(PROXY_BREITE), false).map_err(|e| e.0)?;
        let fps = d.info().bilder_je_s;
        let Some(erstes) = d.naechstes().map_err(|e| e.0)? else { return Err("kein Bild".into()) };
        if let Some(o) = ziel.parent() {
            std::fs::create_dir_all(o).map_err(|e| e.to_string())?;
        }
        let teil = ziel.with_extension("teil");
        let ergebnis = (|| {
            let mut l = Leinwand::neu(erstes.breite, erstes.hoehe);
            let ganz = Rechteck::neu(0.0, 0.0, l.breite() as f32, l.hoehe() as f32);
            let mut k =
                Kodierer::neu(&teil, l.breite(), l.hoehe(), if fps > 0.0 { fps } else { 30.0 }, 35).map_err(|e| e.0)?;
            let mut bild = Some(erstes);
            while let Some(b) = bild {
                if abbrechen.load(Ordering::Relaxed) {
                    return Err("abgebrochen".to_owned());
                }
                l.bild(&b, ganz, Lage::default());
                k.bild_zu(&l, Some(b.zeit_s)).map_err(|e| e.0)?;
                bild = d.naechstes().map_err(|e| e.0)?;
            }
            k.abschliessen().map_err(|e| e.0)?;
            std::fs::rename(&teil, ziel).map_err(|e| e.to_string())
        })();
        if ergebnis.is_err() {
            let _ = std::fs::remove_file(&teil);
        }
        ergebnis
    }

    /// Mehrere Proxies nacheinander in einem Hintergrund-Thread.
    pub struct Lauf {
        gesamt: usize,
        fertig: Arc<AtomicUsize>,
        ende: Arc<AtomicBool>,
        abbrechen: Arc<AtomicBool>,
        fehler: Arc<Mutex<Vec<String>>>,
    }

    impl Lauf {
        pub fn starten(auftraege: Vec<(PathBuf, PathBuf)>, ctx: Option<egui::Context>) -> Self {
            let gesamt = auftraege.len();
            let (fertig, ende, abbrechen) =
                (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            let fehler = Arc::new(Mutex::new(Vec::new()));
            let (f, e, a, fe) = (fertig.clone(), ende.clone(), abbrechen.clone(), fehler.clone());
            let _ = std::thread::Builder::new().name("proxies".into()).spawn(move || {
                for (original, ziel) in auftraege {
                    if a.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Err(x) = erstellen(&original, &ziel, &a)
                        && x != "abgebrochen"
                        && let Ok(mut v) = fe.lock()
                    {
                        v.push(format!("{}: {x}", original.display()));
                    }
                    f.fetch_add(1, Ordering::Relaxed);
                    if let Some(c) = &ctx {
                        c.request_repaint();
                    }
                }
                e.store(true, Ordering::Relaxed);
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            });
            Self { gesamt, fertig, ende, abbrechen, fehler }
        }

        /// Erledigt, gesamt, beendet.
        pub fn stand(&self) -> (usize, usize, bool) {
            (self.fertig.load(Ordering::Relaxed), self.gesamt, self.ende.load(Ordering::Relaxed))
        }

        pub fn fehler(&self) -> Vec<String> {
            self.fehler.lock().map(|v| v.clone()).unwrap_or_default()
        }

        pub fn abbrechen(&self) {
            self.abbrechen.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    use super::lauf::erstellen;
    use super::*;
    use dp_export::{Kodierer, Leinwand};
    use dp_wiedergabe::Dekoder;
    use std::sync::atomic::AtomicBool;

    /// Eine kleine „Aufnahme“ (1280×720, 2 s) schreiben, Proxy erstellen: 640 breit, gleiche Bilder und Zeiten.
    #[test]
    fn proxy_erstellen() {
        let ordner = std::env::temp_dir().join(format!("dp-proxy-test-{}", std::process::id()));
        std::fs::create_dir_all(&ordner).unwrap();
        let original = ordner.join("original.mp4");
        let mut k = Kodierer::neu(&original, 1280, 720, 25.0, 30).unwrap();
        let mut l = Leinwand::neu(1280, 720);
        for i in 0..50u8 {
            l.fuellen([i * 5, 80, 160, 255]);
            k.bild(&l).unwrap();
        }
        k.abschliessen().unwrap();

        let ziel = ordner.join("proxies").join("x.mp4");
        erstellen(&original, &ziel, &AtomicBool::new(false)).unwrap();
        assert!(!ziel.with_extension("teil").exists());
        let mut d = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen(&ziel, None).unwrap();
        let info = d.info();
        assert_eq!((info.breite, info.hoehe), (640, 360));
        let mut n = 0;
        let mut letzte = 0.0;
        while let Some(b) = d.naechstes().unwrap() {
            n += 1;
            letzte = b.zeit_s;
        }
        assert_eq!(n, 50);
        assert!((letzte - 49.0 / 25.0).abs() < 0.02, "{letzte}");
        // Dekoder schließen – Windows löscht keine offenen Dateien
        drop(d);
        assert_eq!(belegt(&ordner.join("proxies")).1, 1);

        // Abbruch: keine halbe Datei
        let ziel2 = ordner.join("proxies").join("y.mp4");
        assert!(erstellen(&original, &ziel2, &AtomicBool::new(true)).is_err());
        assert!(!ziel2.exists() && !ziel2.with_extension("teil").exists());

        loeschen(&ordner.join("proxies")).unwrap();
        assert_eq!(belegt(&ordner.join("proxies")), (0, 0));
        let _ = std::fs::remove_dir_all(&ordner);
    }
}
