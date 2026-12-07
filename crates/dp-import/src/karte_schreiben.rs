//! Die einzigen Schreibzugriffe auf die Karte – beide nie automatisch, nur auf Klick:
//!
//! - **Gesicherte Videos löschen** (L-2.12, nach einer Warnung, die bestätigt werden muss): Dateien aus den
//!   Gesichert-Ordnern der Karte löschen, deren Kopie irgendwo in der Bibliothek liegt (Größe und BLAKE3 von Karte
//!   und Kopie gleich, unmittelbar vor dem Löschen geprüft). Alles andere bleibt – Daueraufnahmen und Parkmodus
//!   verwaltet die Kamera selbst.
//! - **Begleitdateien schreiben** (nur nach ausdrücklichem Einschalten in den Einstellungen): Telemetrie als
//!   `.gps.json` neben die Videos auf der Karte (nur wo noch keine liegt).

use crate::ist_video;
use crate::plan::Kopie;
use dc_format::ereignis::{Sicherung, einordnen};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Ergebnis eines Schreibvorgangs auf der Karte.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KartenBericht {
    /// Gelöschte bzw. geschriebene Dateien (auf der Karte).
    pub dateien: Vec<PathBuf>,
    pub bytes: u64,
    /// Übersprungen ohne Fehler (z. B. Begleitdatei: Video ohne Telemetrie; Beifang, dessen Video bleibt).
    pub uebersprungen: usize,
    pub fehler: Vec<(PathBuf, String)>,
    pub abgebrochen: bool,
}

/// Tesla-Ereignisdateien, die zu allen Videos ihres Ordners gehören.
fn tesla_beifang(p: &Path) -> bool {
    p.file_name().is_some_and(|n| {
        let n = n.to_string_lossy().to_lowercase();
        n == "event.json" || n == "thumb.png"
    })
}

fn stamm(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Videos auf der Karte, zu denen eine Beifang-Datei gehört (Tesla: alle im Ordner, sonst gleicher Stamm).
fn zugehoerige_videos(beifang: &Path) -> Vec<PathBuf> {
    let Some(o) = beifang.parent() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(o) else { return Vec::new() };
    let alle = tesla_beifang(beifang);
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && ist_video(p) && (alle || stamm(p) == stamm(beifang)))
        .collect()
}

/// Liegt die Datei (Pfad relativ zur Karte) in einem Ordner, in den die Kamera gesicherte Aufnahmen legt (`RO`,
/// `Event`, `Locked`, Tesla `SavedClips` …)? Parkmodus, Tesla-Wächtermodus und Sicherungen, die nur am Dateinamen
/// oder am Schreibschutz erkennbar sind (sie liegen zwischen den Daueraufnahmen), zählen nicht.
fn im_gesichert_ordner(rel: &Path) -> bool {
    let e = einordnen(rel, false);
    e.sicherung == Sicherung::Gesichert
        && (e.merkmal.starts_with("ordner:") || e.merkmal == "tesla:SavedClips" || e.merkmal == "tesla:TrackMode")
}

/// Alle Dateien unter den Ordnern (ohne versteckte), nach (Name klein, Größe).
fn bibliotheksdateien(ordner: &[PathBuf], ausser: &Path) -> HashMap<(String, u64), Vec<PathBuf>> {
    let mut aus: HashMap<(String, u64), Vec<PathBuf>> = HashMap::new();
    let mut stapel: Vec<PathBuf> = ordner.iter().filter(|o| !o.starts_with(ausser)).cloned().collect();
    while let Some(o) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&o) else { continue };
        for e in rd.flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
            let Ok(t) = e.file_type() else { continue };
            if name.starts_with('.') || p.starts_with(ausser) {
                continue;
            }
            if t.is_dir() {
                stapel.push(p);
            } else if t.is_file()
                && let Ok(m) = e.metadata()
            {
                aus.entry((name, m.len())).or_default().push(p);
            }
        }
    }
    aus
}

/// Wie viele Pfadteile von hinten gleich sind (Name, Ordner, Ordner darüber …, ohne Groß-/Kleinschreibung) – so
/// gewinnt bei gleichnamigen Dateien (Tesla `event.json`) die Kopie aus dem passenden Ordner.
fn gleiche_enden(a: &Path, b: &Path) -> usize {
    a.iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x.to_string_lossy().eq_ignore_ascii_case(&y.to_string_lossy()))
        .count()
}

/// Was „Gesicherte Videos löschen“ löschen würde: Videos in Gesichert-Ordnern der Karte, deren Kopie irgendwo in
/// den Bibliotheksordnern liegt (gleicher Name und gleiche Größe – auch wenn sie dort verschoben wurde; den Inhalt
/// prüft [`leeren`] unmittelbar vor dem Löschen), dazu Beifang im selben Ordner (Tesla `event.json`/`thumb.png`,
/// gleichnamige Telemetrie), wenn alle zugehörigen Videos mitgehen. Liest nur.
pub fn loeschbare(karte: &Path, bibliothek: &[PathBuf]) -> Vec<Kopie> {
    let index = bibliotheksdateien(bibliothek, karte);
    let mut alle = Vec::new();
    let mut stapel = vec![karte.to_path_buf()];
    while let Some(o) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&o) else { continue };
        for e in rd.flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let Ok(t) = e.file_type() else { continue };
            if name.starts_with('.') || name.eq_ignore_ascii_case("System Volume Information") {
                continue;
            }
            if t.is_dir() {
                stapel.push(p);
            } else if t.is_file() && im_gesichert_ordner(p.strip_prefix(karte).unwrap_or(&p)) {
                alle.push(p);
            }
        }
    }
    alle.sort();
    let kopie = |p: &Path| -> Option<Kopie> {
        let m = std::fs::metadata(p).ok()?;
        let name = p.file_name()?.to_string_lossy().to_lowercase();
        let ziel = index.get(&(name, m.len()))?.iter().max_by_key(|z| gleiche_enden(p, z))?.clone();
        Some(Kopie {
            quelle: p.to_path_buf(),
            ziel,
            groesse: m.len(),
            geaendert: m.modified().ok(),
            video: ist_video(p),
            sicherung: Sicherung::Gesichert,
            schreibschutz: m.permissions().readonly(),
        })
    };
    let videos: Vec<Kopie> = alle.iter().filter(|p| ist_video(p)).filter_map(|p| kopie(p)).collect();
    let mut aus = videos.clone();
    for b in alle.iter().filter(|p| !ist_video(p)) {
        if zugehoerige_videos(b).iter().all(|v| videos.iter().any(|k| &k.quelle == v))
            && let Some(k) = kopie(b)
        {
            aus.push(k);
        }
    }
    aus
}

fn pruefsumme(p: &Path, abbrechen: &AtomicBool) -> Result<Option<blake3::Hash>, String> {
    let mut f = File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let mut h = blake3::Hasher::new();
    let mut puffer = vec![0u8; 1 << 20];
    loop {
        if abbrechen.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = f.read(&mut puffer).map_err(|e| format!("{}: {e}", p.display()))?;
        if n == 0 {
            return Ok(Some(h.finalize()));
        }
        h.update(&puffer[..n]);
    }
}

/// Datei löschen; schreibgeschützte (gesicherte Viofo-Aufnahmen) vorher freigeben.
fn entfernen(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            let mut r = std::fs::metadata(p)?.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            r.set_readonly(false);
            std::fs::set_permissions(p, r)?;
            std::fs::remove_file(p)
        }
        x => x,
    }
}

/// Gesicherte Videos löschen: jede Datei unmittelbar vorher gegen ihre Kopie prüfen, dann löschen. Leere Tesla-Ereignisordner
/// (unter `SavedClips`/`SentryClips`) gehen mit; andere Ordner bleiben, die Kamera erwartet sie.
pub fn leeren(
    karte: &Path,
    eintraege: &[Kopie],
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(usize, usize),
) -> KartenBericht {
    let mut b = KartenBericht::default();
    // Videos zuerst: Beifang nur, wenn danach kein zugehöriges Video mehr auf der Karte liegt
    let mut reihe: Vec<&Kopie> = eintraege.iter().collect();
    reihe.sort_by_key(|k| !k.video);
    for (i, k) in reihe.iter().enumerate() {
        fortschritt(i, reihe.len());
        if abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        if !k.quelle.starts_with(karte) || k.ziel.starts_with(karte) {
            b.fehler.push((k.quelle.clone(), "liegt nicht auf der Karte".into()));
            continue;
        }
        if !k.video && !zugehoerige_videos(&k.quelle).is_empty() {
            b.uebersprungen += 1;
            continue;
        }
        let gleich = (|| {
            let (mq, mz) = (std::fs::metadata(&k.quelle), std::fs::metadata(&k.ziel));
            let (mq, mz) =
                (mq.map_err(|e| e.to_string())?, mz.map_err(|_| "Kopie fehlt in der Bibliothek".to_owned())?);
            if mq.len() != mz.len() {
                return Err("Kopie hat eine andere Größe".to_owned());
            }
            let Some(hq) = pruefsumme(&k.quelle, abbrechen)? else { return Ok(None) };
            let Some(hz) = pruefsumme(&k.ziel, abbrechen)? else { return Ok(None) };
            if hq != hz {
                return Err("Kopie weicht vom Original ab".to_owned());
            }
            Ok(Some(mq.len()))
        })();
        match gleich {
            Ok(None) => {
                b.abgebrochen = true;
                break;
            }
            Err(e) => b.fehler.push((k.quelle.clone(), format!("bleibt auf der Karte: {e}"))),
            Ok(Some(n)) => match entfernen(&k.quelle) {
                Ok(()) => {
                    b.dateien.push(k.quelle.clone());
                    b.bytes += n;
                }
                Err(e) => b.fehler.push((k.quelle.clone(), e.to_string())),
            },
        }
    }
    // leere Tesla-Ereignisordner
    let mut ordner: Vec<PathBuf> = b.dateien.iter().filter_map(|p| p.parent().map(Path::to_path_buf)).collect();
    ordner.sort();
    ordner.dedup();
    for o in ordner {
        let unter_tesla = o.parent().and_then(|e| e.file_name()).is_some_and(|n| {
            let n = n.to_string_lossy().to_lowercase();
            n == "savedclips" || n == "sentryclips"
        });
        if unter_tesla && std::fs::read_dir(&o).is_ok_and(|mut rd| rd.next().is_none()) {
            let _ = std::fs::remove_dir(&o);
        }
    }
    fortschritt(reihe.len(), reihe.len());
    b
}

fn begleit_pfad(video: &Path) -> PathBuf {
    let mut s = video.as_os_str().to_owned();
    s.push(".gps.json");
    PathBuf::from(s)
}

/// Videos auf der Karte, neben denen eine Begleitdatei fehlt (nur Front bzw. ohne erkennbare Perspektive – nur
/// dort steckt die Telemetrie). Liest nur.
pub fn ohne_begleitdatei(karte: &Path) -> Vec<PathBuf> {
    let mut aus = Vec::new();
    let mut stapel = vec![karte.to_path_buf()];
    while let Some(o) = stapel.pop() {
        let Ok(rd) = std::fs::read_dir(&o) else { continue };
        for e in rd.flatten() {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() && !name.starts_with('.') && !name.eq_ignore_ascii_case("System Volume Information") {
                stapel.push(p);
            } else if t.is_file()
                && ist_video(&p)
                && matches!(dc_heuristik::erkenne_rolle(&name), None | Some(dc_heuristik::Rolle::Front))
                && !begleit_pfad(&p).exists()
            {
                aus.push(p);
            }
        }
    }
    aus.sort();
    aus
}

/// Begleitdateien (`.gps.json`) neben die Videos schreiben; Videos ohne Telemetrie werden übersprungen.
pub fn begleitdateien_schreiben(
    videos: &[PathBuf],
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(usize, usize),
) -> KartenBericht {
    let mut b = KartenBericht::default();
    for (i, v) in videos.iter().enumerate() {
        fortschritt(i, videos.len());
        if abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        let ziel = begleit_pfad(v);
        if ziel.exists() {
            b.uebersprungen += 1;
            continue;
        }
        let Some(daten) = dp_bibliothek::telemetrie_lesen(v) else {
            b.uebersprungen += 1;
            continue;
        };
        let text = daten.schreiben();
        match std::fs::write(&ziel, &text) {
            Ok(()) => {
                b.bytes += text.len() as u64;
                b.dateien.push(ziel);
            }
            Err(e) => b.fehler.push((ziel, e.to_string())),
        }
    }
    fortschritt(videos.len(), videos.len());
    b
}
