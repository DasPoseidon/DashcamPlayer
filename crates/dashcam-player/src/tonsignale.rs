//! Hupen und Pieptöne der Dashcam aus dem Ton (L-12): je Datei ein Profil im Hintergrund berechnen (Ton dekodieren,
//! 16 kHz mono) und im Zwischenspeicher ablegen (`ton/<Schlüssel>.json`); die Stellen selbst kommen daraus mit
//! den eingestellten Schwellen – ändern sie sich, wird nichts neu ausgewertet.

use dc_analyse::ton::{PIEP_PULSFOLGE, TonArt, TonProfil, TonSchwellen, ereignisse};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

/// Abtastrate für die Auswertung (Band bis 4 kHz).
#[cfg(feature = "ffmpeg")]
const RATE: u32 = 16_000;

/// Gefundene Stellen: Zeit ab Fahrtbeginn (s) und Art.
pub type Stellen = Vec<(f64, TonArt)>;

/// Auswertung der Dateien einer Perspektive.
pub struct TonSignale {
    /// Welche Dateien (Pfad, Beginn in der Fahrt) – zum Erkennen, ob noch die richtige Auswertung läuft.
    pub dateien: Vec<(PathBuf, f64)>,
    empfang: Receiver<(usize, TonProfil)>,
    profile: Vec<Option<TonProfil>>,
    abbrechen: Arc<AtomicBool>,
    /// Zuletzt gefundene Stellen: für welche Schwellen und wie viele fertige Profile.
    gefunden: Option<(TonSchwellen, usize, Stellen)>,
}

impl TonSignale {
    /// Auswertung starten; fertige Profile kommen aus `ordner` (Zwischenspeicher), die übrigen werden berechnet.
    pub fn starten(dateien: Vec<(PathBuf, f64)>, ordner: Option<PathBuf>, ctx: &egui::Context) -> Self {
        let (senden, empfang) = channel();
        let abbrechen = Arc::new(AtomicBool::new(false));
        let (liste, halt, ctx) =
            (dateien.iter().map(|d| d.0.clone()).collect::<Vec<_>>(), abbrechen.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("ton-signale".into()).spawn(move || {
            for (i, p) in liste.iter().enumerate() {
                if halt.load(Ordering::Relaxed) {
                    return;
                }
                let profil = profil_holen(p, ordner.as_deref()).unwrap_or_default();
                if senden.send((i, profil)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        let n = dateien.len();
        Self { dateien, empfang, profile: vec![None; n], abbrechen, gefunden: None }
    }

    /// Fertige Profile abholen; `(fertig, gesamt)`.
    pub fn stand(&mut self) -> (usize, usize) {
        while let Ok((i, p)) = self.empfang.try_recv() {
            self.profile[i] = Some(p);
        }
        (self.profile.iter().filter(|p| p.is_some()).count(), self.profile.len())
    }

    /// Stellen in der Fahrt (s ab Fahrtbeginn), zeitlich sortiert; nur neu gesucht, wenn Profile dazugekommen sind
    /// oder sich die Schwellen geändert haben.
    pub fn stellen(&mut self, s: &TonSchwellen) -> &[(f64, TonArt)] {
        let fertig = self.stand().0;
        if self.gefunden.as_ref().is_none_or(|(a, n, _)| a != s || *n != fertig) {
            self.gefunden = Some((*s, fertig, self.suchen(s)));
        }
        &self.gefunden.as_ref().expect("eben gesetzt").2
    }

    fn suchen(&self, s: &TonSchwellen) -> Stellen {
        let mut v: Stellen = self
            .profile
            .iter()
            .zip(&self.dateien)
            .filter_map(|(p, (_, start))| Some((p.as_ref()?, *start)))
            .flat_map(|(p, start)| ereignisse(p, s).into_iter().map(move |e| (start + e.t_s, e.art)))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        gehaeufte_pieptoene_entfernen(&mut v);
        v
    }
}

/// Liegen zwei „Pieptöne“ näher beieinander, gelten beide nicht als Sichern der Dashcam (s).
const PIEP_HAEUFUNG_S: f64 = 60.0;

/// Pieptöne, die sich häufen, entfernen: Die Dashcam piept beim Sichern einmal (mehrere Pulse zählen schon als ein
/// Ton); Musik im Auto liefert dagegen laufend kurze, übersteuerte hohe Töne – in einer 30-Minuten-Fahrt rund 100
/// Treffer (D-16.26/41). Ein Piepton bleibt nur, wenn innerhalb von [`PIEP_HAEUFUNG_S`] kein weiterer liegt – oder er
/// selbst eine Folge aus mindestens [`PIEP_PULSFOLGE`] Pulsen ist.
fn gehaeufte_pieptoene_entfernen(v: &mut Stellen) {
    let piep: Vec<f64> = v.iter().filter(|(_, a)| matches!(a, TonArt::Piep { .. })).map(|(t, _)| *t).collect();
    v.retain(|(t, a)| match a {
        // eine Pulsfolge (mehrere Pulse gleicher Höhe im gleichen Takt) ist kein Zufallstreffer
        TonArt::Piep { anzahl, .. } => {
            usize::from(*anzahl) >= PIEP_PULSFOLGE
                || piep.iter().filter(|p| (*p - t).abs() < PIEP_HAEUFUNG_S).count() <= 1
        }
        _ => true,
    });
}

impl Drop for TonSignale {
    fn drop(&mut self) {
        self.abbrechen.store(true, Ordering::Relaxed);
    }
}

/// Profil aus dem Zwischenspeicher oder neu berechnet (und dann abgelegt). Dateien ohne Ton: leeres Profil.
fn profil_holen(video: &Path, ordner: Option<&Path>) -> Option<TonProfil> {
    let ablage = ordner.zip(dp_bibliothek::schluessel(video)).map(|(o, k)| o.join(format!("{k:016x}.json")));
    if let Some(a) = &ablage
        && let Some(p) = std::fs::read_to_string(a).ok().and_then(|t| serde_json::from_str::<TonProfil>(&t).ok())
        // ältere Profile ohne alle Werte (Tonhöhe, hohes Band, Spitzen, Ober- und Unterton) neu berechnen
        && (p.vollstaendig() || p.tonal.is_empty())
    {
        return Some(p);
    }
    let profil = berechnen(video)?;
    if let Some(a) = &ablage {
        let _ = a.parent().map(std::fs::create_dir_all);
        let tmp = a.with_extension("json.tmp");
        if std::fs::write(&tmp, serde_json::to_string(&profil).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(tmp, a);
        }
    }
    Some(profil)
}

#[cfg(feature = "ffmpeg")]
fn berechnen(video: &Path) -> Option<TonProfil> {
    let Ok(datei) = dp_wiedergabe::tondatei::TonDatei::oeffnen(video, RATE, 1) else { return None };
    let Some(mut datei) = datei else { return Some(TonProfil::default()) };
    let mut bauer = dc_analyse::ton::ProfilBauer::neu(RATE);
    while let Ok(Some((_, proben))) = datei.naechstes() {
        bauer.hinzufuegen(&proben);
    }
    Some(bauer.fertig())
}

#[cfg(not(feature = "ffmpeg"))]
fn berechnen(_: &Path) -> Option<TonProfil> {
    None
}

/// Ordner im Zwischenspeicher.
pub fn ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|c| c.join("ton"))
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn hupe_im_clip_finden_und_zwischenspeichern() {
        let d = std::env::temp_dir().join(format!("dp-tonsignale-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let clip = d.join("hupe.mp4");
        // 12 s leises Rauschen, bei 6 s eine Hupe (440 + 550 Hz, 1 s)
        let ok = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "anoisesrc=color=brown:amplitude=0.02:duration=12",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=550:duration=1",
            ])
            .args([
                "-filter_complex",
                "[1][2]amix=inputs=2,volume=4,adelay=6000|6000[h];[0][h]amix=inputs=2:duration=first:normalize=0",
                "-c:a",
                "aac",
            ])
            .arg(&clip)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("ffmpeg fehlt – Test übersprungen");
            return;
        }
        let ablage = d.join("ton");
        let ctx = egui::Context::default();
        let mut s = TonSignale::starten(vec![(clip.clone(), 100.0)], Some(ablage.clone()), &ctx);
        let beginn = std::time::Instant::now();
        while s.stand().0 < 1 && beginn.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stellen = s.stellen(&TonSchwellen::default()).to_vec();
        let hupe = stellen.iter().find(|(_, a)| matches!(a, TonArt::Hupe { .. }));
        assert!(hupe.is_some_and(|(t, _)| (t - 106.0).abs() < 0.3), "{stellen:?}");
        // abgelegt: ein zweiter Lauf liest das Profil aus dem Zwischenspeicher
        assert_eq!(std::fs::read_dir(&ablage).unwrap().count(), 1);
        let p = profil_holen(&clip, Some(&ablage)).unwrap();
        assert!(p.pegel_db.len() >= 115, "{}", p.pegel_db.len());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn piepton_im_clip_finden() {
        let d = std::env::temp_dir().join(format!("dp-piep-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let clip = d.join("piep.mp4");
        // 8 s Fahrgeräusch, bei 4 s ein übersteuerter Doppelpiep (2 × 0,12 s, 3 kHz, AAC wie in der Kamera)
        let ok = Command::new("ffmpeg")
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("anoisesrc=color=brown:amplitude=0.03:duration=8")
            .args(["-f", "lavfi", "-i", "sine=frequency=3000:duration=0.12"])
            .args(["-f", "lavfi", "-i", "sine=frequency=3000:duration=0.12"])
            .args([
                "-filter_complex",
                "[1]adelay=4000|4000[a];[2]adelay=4300|4300[b];[a][b]amix=inputs=2:normalize=0,volume=12[p];\
                 [0][p]amix=inputs=2:duration=first:normalize=0",
                "-c:a",
                "aac",
            ])
            .arg(&clip)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("ffmpeg fehlt – Test übersprungen");
            return;
        }
        let p = profil_holen(&clip, None).unwrap();
        let e = ereignisse(&p, &TonSchwellen::default());
        let piep: Vec<_> = e.iter().filter(|e| matches!(e.art, TonArt::Piep { .. })).collect();
        assert_eq!(piep.len(), 1, "{e:?}");
        assert!((piep[0].t_s - 4.0).abs() <= 0.15, "{e:?}");
        assert!(matches!(piep[0].art, TonArt::Piep { anzahl: 2, .. }), "{e:?}");
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(test)]
mod haeufung {
    use super::*;

    #[test]
    fn gehaeufte_pieptoene_fallen_weg() {
        let piep = TonArt::Piep { anzahl: 1, hz: 2000.0 };
        let hupe = TonArt::Hupe { dauer_s: 0.8 };
        // einzelner Piep bei 10 s (Sichern); Musik ab 200 s mit Pieps alle paar Sekunden; Hupe mittendrin bleibt
        let mut v: Stellen =
            vec![(10.0, piep), (200.0, piep), (203.0, piep), (205.0, hupe), (240.0, piep), (400.0, piep)];
        gehaeufte_pieptoene_entfernen(&mut v);
        assert_eq!(v, vec![(10.0, piep), (205.0, hupe), (400.0, piep)]);
        // eine Pulsfolge bleibt, auch wenn kurz davor ein einzelner Piep lag
        let folge = TonArt::Piep { anzahl: 5, hz: 2030.0 };
        let mut v: Stellen = vec![(100.0, piep), (120.0, folge)];
        gehaeufte_pieptoene_entfernen(&mut v);
        assert_eq!(v, vec![(120.0, folge)]);
    }
}
