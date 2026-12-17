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
#[derive(Debug, Clone, PartialEq)]
pub struct Fortschritt {
    pub schritt: Schritt,
    /// Datei, die gerade kopiert bzw. ausgelesen wird (Name).
    pub name: String,
    pub datei: usize,
    pub dateien: usize,
    pub bytes: u64,
    pub bytes_gesamt: u64,
    /// GPS-Daten ungesicherter Aufnahmen bzw. der 70mai: ausgelesen und als Begleitdatei geschrieben.
    pub telemetrie: usize,
    pub telemetrie_gesamt: usize,
}

/// Was der Import gerade tut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schritt {
    Kopieren,
    /// GPS-Daten auslesen und als Begleitdatei speichern.
    Gps,
    Fertig,
}

impl Fortschritt {
    /// Anteil am ganzen Import (0…1). Das Auslesen der GPS-Daten zählt je Aufnahme wie das Kopieren von 20 MB.
    pub fn anteil(&self) -> f32 {
        if self.schritt == Schritt::Fertig {
            return 1.0;
        }
        let je_gps = 20u64 << 20;
        let gesamt = self.bytes_gesamt + self.telemetrie_gesamt as u64 * je_gps;
        if gesamt == 0 {
            return 0.0;
        }
        (self.bytes + self.telemetrie as u64 * je_gps) as f32 / gesamt as f32
    }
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
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stand = |schritt, name: String, datei, bytes, telemetrie| Fortschritt {
        schritt,
        name,
        datei,
        dateien: plan.kopien.len(),
        bytes,
        bytes_gesamt: gesamt,
        telemetrie,
        telemetrie_gesamt: plan.telemetrie.len(),
    };
    for (i, k) in plan.kopien.iter().enumerate() {
        if abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        let basis = erledigt;
        let n_name = name(&k.quelle);
        let mut melde = |n: u64| fortschritt(stand(Schritt::Kopieren, n_name.clone(), i, basis + n, 0));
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
    // Einordnung flach kopierter Videos merken (nur die, deren Kopie jetzt da ist)
    let mut merken: std::collections::BTreeMap<&Path, Vec<(String, dc_format::ereignis::Einordnung)>> =
        std::collections::BTreeMap::new();
    for (ziel, e) in plan.merken.iter().filter(|(z, _)| z.exists()) {
        if let Some(o) = ziel.parent() {
            merken.entry(o).or_default().push((name(ziel), e.clone()));
        }
    }
    for (ordner, eintraege) in merken {
        if let Err(e) = dp_bibliothek::import_merk::ergaenzen(ordner, &eintraege) {
            b.fehler.push((ordner.join(dp_bibliothek::import_merk::DATEI), e.to_string()));
        }
    }
    // Telemetrie der ungesicherten Aufnahmen (nur lesen von der Karte, Begleitdatei in die Bibliothek)
    for (j, (quelle, ziel)) in plan.telemetrie.iter().enumerate() {
        if b.abgebrochen || abbrechen.load(Ordering::Relaxed) {
            b.abgebrochen = true;
            break;
        }
        fortschritt(stand(Schritt::Gps, name(quelle), plan.kopien.len(), erledigt, j));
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
    fortschritt(stand(Schritt::Fertig, String::new(), plan.kopien.len(), erledigt, plan.telemetrie.len()));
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
