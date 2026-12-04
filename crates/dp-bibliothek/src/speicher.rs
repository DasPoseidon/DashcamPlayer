//! Zwischenspeicher der Auswertungen: eine JSON-Datei je Dateiinhalt in einem eigenen Ordner (nie im eingelesenen).

use crate::analyse::{AUSWERTER_VERSION, DateiAnalyse, analysieren};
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
    fingerabdruck(pfad, true)
}

/// Fingerabdruck nur aus dem Inhalt (Größe, erste und letzte 64 KiB), ohne Änderungszeit – erkennt Kopien derselben
/// Aufnahme (L-1.4), die beim Kopieren eine neue Änderungszeit bekommen haben.
pub fn inhalt(pfad: &Path) -> Option<u64> {
    fingerabdruck(pfad, false)
}

fn fingerabdruck(pfad: &Path, mit_zeit: bool) -> Option<u64> {
    let mut f = File::open(pfad).ok()?;
    let m = f.metadata().ok()?;
    let groesse = m.len();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mischen = |b: &[u8]| {
        for &x in b {
            h ^= u64::from(x);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mischen(&groesse.to_le_bytes());
    if mit_zeit {
        let geaendert =
            m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        mischen(&geaendert.to_le_bytes());
    }
    let mut puffer = vec![0u8; 65_536];
    let n = f.read(&mut puffer).ok()?;
    mischen(&puffer[..n]);
    if groesse > 65_536 {
        f.seek(SeekFrom::Start(groesse.saturating_sub(65_536))).ok()?;
        let n = f.read(&mut puffer).ok()?;
        mischen(&puffer[..n]);
    }
    Some(h)
}

/// Auswertung aus dem Speicher oder neu (und dann ablegen). → (Analyse, aus dem Speicher?)
pub fn auswerten(speicher: Option<&Speicher>, pfad: &Path, telemetrie: bool) -> (DateiAnalyse, bool) {
    let speicher = speicher.zip(schluessel(pfad));
    // mit Telemetrie zuerst (genügt immer); ältere Speicher hatten beides in der Datei ohne Zusatz
    for t in [true, false] {
        if let Some((s, k)) = speicher
            && let Ok(text) = std::fs::read_to_string(s.pfad(k, t))
            && let Ok(e) = serde_json::from_str::<Eintrag>(&text)
            && e.version == AUSWERTER_VERSION
            && (e.telemetrie || !telemetrie)
        {
            return (e.analyse, true);
        }
    }
    let analyse = analysieren(pfad, telemetrie);
    if let Some((s, k)) = speicher
        && let Ok(text) =
            serde_json::to_string(&Eintrag { version: AUSWERTER_VERSION, telemetrie, analyse: analyse.clone() })
    {
        // atomar: erst temporär schreiben, dann umbenennen
        // eindeutige Hilfsdatei: mehrere Fäden können dieselbe Datei (Duplikat) gleichzeitig schreiben
        static ZAEHLER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = ZAEHLER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let z = s.pfad(k, telemetrie);
        let tmp = z.with_extension(format!("{}-{n}.tmp", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &z);
        }
    }
    (analyse, false)
}
