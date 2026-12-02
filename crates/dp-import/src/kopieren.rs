//! Kopieren mit Prüfung: Quelle lesen (nur lesend!) und dabei prüfsummieren → `ziel.teil` schreiben →
//! `ziel.teil` erneut lesen und vergleichen → Änderungszeit übernehmen → umbenennen.

use crate::TEIL_ENDUNG;
use crate::plan::{Kopie, Plan};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const BLOCK: usize = 1 << 20;

/// Stand während des Imports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fortschritt {
    pub datei: usize,
    pub dateien: usize,
    pub bytes: u64,
    pub bytes_gesamt: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bericht {
    pub kopiert: Vec<PathBuf>,
    pub bytes: u64,
    pub fehler: Vec<(PathBuf, String)>,
    pub abgebrochen: bool,
    /// Begleitdateien mit der Telemetrie ungesicherter Aufnahmen.
    pub telemetrie: usize,
    /// Angekündigte Aufnahmen, die doch keine Telemetrie hatten (gemerkt, nicht erneut angekündigt).
    pub ohne_telemetrie: usize,
}

fn teil_pfad(ziel: &Path) -> PathBuf {
    let mut s = ziel.as_os_str().to_owned();
    s.push(".");
    s.push(TEIL_ENDUNG);
    PathBuf::from(s)
}

/// Führt den Plan aus. `abbrechen` wird zwischen den Blöcken geprüft; eine halbe Kopie wird dann entfernt.
pub fn ausfuehren(plan: &Plan, abbrechen: &AtomicBool, fortschritt: &mut dyn FnMut(Fortschritt)) -> Bericht {
    let mut b = Bericht::default();
    let gesamt = plan.bytes();
    let mut erledigt = 0u64;
    for (i, k) in plan.kopien.iter().enumerate() {
        if abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        let basis = erledigt;
        let mut melde = |n: u64| {
            fortschritt(Fortschritt { datei: i, dateien: plan.kopien.len(), bytes: basis + n, bytes_gesamt: gesamt })
        };
        match eine(k, abbrechen, &mut melde) {
            Ok(true) => {
                b.bytes += k.groesse;
                b.kopiert.push(k.ziel.clone());
            }
            Ok(false) => {
                b.abgebrochen = true;
                break;
            }
            Err(e) => b.fehler.push((k.quelle.clone(), e)),
        }
        erledigt += k.groesse;
    }
    // Telemetrie der ungesicherten Aufnahmen (nur lesen von der Karte, Begleitdatei in die Bibliothek)
    for (quelle, ziel) in &plan.telemetrie {
        if b.abgebrochen || abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        let Some(daten) = dp_bibliothek::telemetrie_lesen(quelle) else {
            b.ohne_telemetrie += 1;
            if let (Some(liste), Some(k)) = (&plan.ohne_telemetrie, crate::plan::merk_schluessel(quelle)) {
                let _ = liste.parent().map(std::fs::create_dir_all);
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(liste)
                    .and_then(|mut f| writeln!(f, "{k}"));
            }
            continue;
        };
        let ergebnis = ziel
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(ziel, daten.schreiben()));
        match ergebnis {
            Ok(()) => b.telemetrie += 1,
            Err(e) => b.fehler.push((quelle.clone(), format!("Telemetrie: {e}"))),
        }
    }
    fortschritt(Fortschritt {
        datei: plan.kopien.len(),
        dateien: plan.kopien.len(),
        bytes: erledigt,
        bytes_gesamt: gesamt,
    });
    b
}

/// Eine Datei; `Ok(false)` = abgebrochen.
fn eine(k: &Kopie, abbrechen: &AtomicBool, melde: &mut dyn FnMut(u64)) -> Result<bool, String> {
    let f = |was: &str, e: std::io::Error| format!("{was}: {e}");
    if let Some(o) = k.ziel.parent() {
        std::fs::create_dir_all(o).map_err(|e| f("Zielordner", e))?;
    }
    if k.ziel.exists() {
        return Err(format!("{} gibt es schon (anderer Inhalt)", k.ziel.display()));
    }
    let teil = teil_pfad(&k.ziel);
    let ergebnis = (|| {
        let mut ein = File::open(&k.quelle).map_err(|e| f("Quelle öffnen", e))?;
        let mut aus = File::create(&teil).map_err(|e| f("Ziel anlegen", e))?;
        let mut h = blake3::Hasher::new();
        let mut puffer = vec![0u8; BLOCK];
        let mut n = 0u64;
        loop {
            if abbrechen.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let r = ein.read(&mut puffer).map_err(|e| f("Lesen", e))?;
            if r == 0 {
                break;
            }
            h.update(&puffer[..r]);
            aus.write_all(&puffer[..r]).map_err(|e| f("Schreiben", e))?;
            n += r as u64;
            melde(n);
        }
        aus.sync_all().map_err(|e| f("Schreiben", e))?;
        if let Some(t) = k.geaendert {
            aus.set_modified(t).map_err(|e| f("Änderungszeit", e))?;
        }
        drop(aus);
        if n != k.groesse {
            return Err(format!("Quelle hat sich verändert ({n} statt {} Bytes)", k.groesse));
        }
        // Prüfen: Kopie erneut lesen
        let mut h2 = blake3::Hasher::new();
        let mut kopie = File::open(&teil).map_err(|e| f("Prüfen", e))?;
        loop {
            let r = kopie.read(&mut puffer).map_err(|e| f("Prüfen", e))?;
            if r == 0 {
                break;
            }
            h2.update(&puffer[..r]);
        }
        if h.finalize() != h2.finalize() {
            return Err("Prüfsumme der Kopie weicht ab".into());
        }
        std::fs::rename(&teil, &k.ziel).map_err(|e| f("Umbenennen", e))?;
        if k.schreibschutz {
            let mut rechte = std::fs::metadata(&k.ziel).map_err(|e| f("Schreibschutz", e))?.permissions();
            rechte.set_readonly(true);
            std::fs::set_permissions(&k.ziel, rechte).map_err(|e| f("Schreibschutz", e))?;
        }
        Ok(true)
    })();
    if !matches!(ergebnis, Ok(true)) {
        let _ = std::fs::remove_file(&teil);
    }
    ergebnis
}
