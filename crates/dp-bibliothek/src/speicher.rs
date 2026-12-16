//! Zwischenspeicher der Auswertungen: eine JSON-Datei je Dateiinhalt in einem eigenen Ordner (nie im eingelesenen).

use crate::analyse::{AUSWERTER_VERSION, DateiAnalyse};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Ordner des Zwischenspeichers.
#[derive(Debug, Clone)]
pub struct Speicher {
    pub ordner: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Eintrag {
    version: u32,
    telemetrie: bool,
    analyse: DateiAnalyse,
}

impl Speicher {
    pub fn neu(ordner: impl Into<PathBuf>) -> std::io::Result<Self> {
        let ordner = ordner.into();
        std::fs::create_dir_all(&ordner)?;
        Ok(Self { ordner })
    }

    /// Einträge mit Telemetrie liegen in einer eigenen Datei: Werten mehrere Fäden Kopien derselben Datei aus,
    /// kann so keiner einen Eintrag mit Telemetrie durch einen ärmeren ersetzen.
    fn pfad(&self, schluessel: u64, telemetrie: bool) -> PathBuf {
        let zusatz = if telemetrie { "-t" } else { "" };
        self.ordner.join(format!("{schluessel:016x}{zusatz}.json"))
    }
}

/// Schlüssel aus dem Dateiinhalt: Größe, Änderungszeit, erste und letzte 64 KiB (FNV-1a, 64 Bit).
pub fn schluessel(pfad: &Path) -> Option<u64> {
    fingerabdruecke(pfad).map(|f| f.schluessel)
}

/// Fingerabdruck nur aus dem Inhalt (Größe, erste und letzte 64 KiB), ohne Änderungszeit – erkennt Kopien derselben
/// Aufnahme (L-1.4), die beim Kopieren eine neue Änderungszeit bekommen haben.
pub fn inhalt(pfad: &Path) -> Option<u64> {
    fingerabdruecke(pfad).map(|f| f.inhalt)
}

/// Beide Fingerabdrücke einer Datei.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerabdruecke {
    /// Mit Änderungszeit: Schlüssel im Zwischenspeicher ([`schluessel`]).
    pub schluessel: u64,
    /// Ohne Änderungszeit: erkennt Kopien ([`inhalt`]).
    pub inhalt: u64,
}

/// [`schluessel`] und [`inhalt`] mit einem Lesen der Datei (auf Speicherkarten zählt jeder Zugriff).
pub fn fingerabdruecke(pfad: &Path) -> Option<Fingerabdruecke> {
    let mut f = File::open(pfad).ok()?;
    let m = f.metadata().ok()?;
    let groesse = m.len();
    let geaendert =
        m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mischen = |h: &mut u64, b: &[u8]| {
        for &x in b {
            *h ^= u64::from(x);
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let (mut mit, mut ohne) = (0xcbf2_9ce4_8422_2325_u64, 0xcbf2_9ce4_8422_2325_u64);
    mischen(&mut mit, &groesse.to_le_bytes());
    mischen(&mut ohne, &groesse.to_le_bytes());
    mischen(&mut mit, &geaendert.to_le_bytes());
    let mut puffer = vec![0u8; 65_536];
    let n = f.read(&mut puffer).ok()?;
    mischen(&mut mit, &puffer[..n]);
    mischen(&mut ohne, &puffer[..n]);
    if groesse > 65_536 {
        f.seek(SeekFrom::Start(groesse.saturating_sub(65_536))).ok()?;
        let n = f.read(&mut puffer).ok()?;
        mischen(&mut mit, &puffer[..n]);
        mischen(&mut ohne, &puffer[..n]);
    }
    Some(Fingerabdruecke { schluessel: mit, inhalt: ohne })
}

impl Speicher {
    /// Auswertung zum Schlüssel, falls schon (mit diesem Auswerter, bei `telemetrie` mit Telemetrie) abgelegt.
    pub fn lesen(&self, schluessel: u64, telemetrie: bool) -> Option<DateiAnalyse> {
        // mit Telemetrie zuerst (genügt immer); ältere Speicher hatten beides in der Datei ohne Zusatz
        [true, false].into_iter().find_map(|t| {
            let text = std::fs::read_to_string(self.pfad(schluessel, t)).ok()?;
            let e = serde_json::from_str::<Eintrag>(&text).ok()?;
            (e.version == AUSWERTER_VERSION && (e.telemetrie || !telemetrie)).then_some(e.analyse)
        })
    }

    /// Eine Auswertung zum Schlüssel, auch von einem älteren Auswerter (nur für eine Vorschau: die Werte können
    /// veraltet sein; `None`, wenn das alte Format nicht mehr lesbar ist).
    pub fn lesen_alt(&self, schluessel: u64) -> Option<DateiAnalyse> {
        [true, false].into_iter().find_map(|t| {
            let text = std::fs::read_to_string(self.pfad(schluessel, t)).ok()?;
            serde_json::from_str::<Eintrag>(&text).ok().map(|e| e.analyse)
        })
    }

    /// Auswertung ablegen (atomar: erst in eine Hilfsdatei, dann umbenennen).
    pub fn ablegen(&self, schluessel: u64, telemetrie: bool, analyse: &DateiAnalyse) {
        let Ok(text) =
            serde_json::to_string(&Eintrag { version: AUSWERTER_VERSION, telemetrie, analyse: analyse.clone() })
        else {
            return;
        };
        // eindeutige Hilfsdatei: mehrere Fäden können dieselbe Datei (Duplikat) gleichzeitig schreiben
        static ZAEHLER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let z = self.pfad(schluessel, telemetrie);
        let tmp = z.with_extension(format!("{}-{n}.tmp", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &z);
        }
    }
}

/// Auswertung aus dem Speicher (mit schon berechnetem Schlüssel) oder neu – und dann ablegen. → (Analyse, aus dem
/// Speicher?). `schritt` erfährt, woran gerade gearbeitet wird.
pub fn auswerten_mit(
    speicher: Option<(&Speicher, u64)>,
    pfad: &Path,
    telemetrie: bool,
    schritt: &dyn Fn(crate::analyse::Schritt),
) -> (DateiAnalyse, bool) {
    schritt(crate::analyse::Schritt::Zwischenspeicher);
    if let Some(a) = speicher.and_then(|(s, k)| s.lesen(k, telemetrie)) {
        return (a, true);
    }
    let analyse = crate::analyse::analysieren_mit(pfad, telemetrie, schritt);
    if let Some((s, k)) = speicher {
        s.ablegen(k, telemetrie, &analyse);
    }
    (analyse, false)
}
