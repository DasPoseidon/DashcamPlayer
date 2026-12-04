//! Texterkennung der Einblendung mit **ocrs** (reines Rust, neuronale Modelle über rten). Im Desktop-Test D-14 las
//! ocrs die Einblendungen zweier Kameras fehlerfrei, wo Tesseract 77–95 % der Zeichen traf – und es braucht unter
//! Windows keine Installation.
//!
//! Die beiden Modelle (≈ 12 MB) liegen nicht im Programm: Der Player lädt sie erst nach Klick in den Einstellungen
//! (Netz nur nach Zustimmung) in seinen Datenordner und prüft sie gegen feste SHA-256-Werte; alternativ legt man die
//! Dateien selbst dorthin.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Modelle: Dateiname, Herkunft, SHA-256.
pub const MODELLE: [(&str, &str, &str); 2] = [
    (
        "text-detection.onnx",
        "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx",
        "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
    ),
    (
        "text-recognition.onnx",
        "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx",
        "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
    ),
];

/// Ordner der Modelle (im Datenordner des Players).
pub fn ordner() -> Option<PathBuf> {
    crate::pfade::daten().map(|d| d.join("ocrs"))
}

/// Liegen beide Modelle im Ordner?
pub fn vorhanden(ordner: &Path) -> bool {
    MODELLE.iter().all(|(name, _, _)| ordner.join(name).is_file())
}

fn sha256(daten: &[u8]) -> String {
    Sha256::digest(daten).iter().map(|b| format!("{b:02x}")).collect()
}

/// Beide Modelle herunterladen und prüfen (blockiert – im Hintergrund aufrufen). Erst prüfen, dann ablegen: Eine
/// falsche oder abgebrochene Datei landet nie im Ordner.
#[cfg(feature = "online-karte")]
pub fn herunterladen(ordner: &Path) -> Result<(), String> {
    use std::io::Read;
    std::fs::create_dir_all(ordner).map_err(|e| format!("{}: {e}", ordner.display()))?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("DashcamPlayer/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(300)))
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into();
    for (name, url, soll) in MODELLE {
        let ziel = ordner.join(name);
        if ziel.is_file() {
            continue;
        }
        let mut daten = Vec::new();
        agent
            .get(url)
            .call()
            .map_err(|e| format!("{url}: {e}"))?
            .body_mut()
            .as_reader()
            .take(64 << 20)
            .read_to_end(&mut daten)
            .map_err(|e| format!("{url}: {e}"))?;
        if sha256(&daten) != soll {
            return Err(format!("{name}: Prüfsumme stimmt nicht"));
        }
        let tmp = ziel.with_extension("tmp");
        std::fs::write(&tmp, &daten)
            .and_then(|()| std::fs::rename(&tmp, &ziel))
            .map_err(|e| format!("{}: {e}", ziel.display()))?;
    }
    Ok(())
}

/// Geladene ocrs-Maschine.
pub struct Ocrs {
    maschine: ocrs::OcrEngine,
}

impl std::fmt::Debug for Ocrs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ocrs")
    }
}

impl Ocrs {
    /// Modelle aus `ordner` laden (geprüft gegen [`MODELLE`]).
    pub fn laden(ordner: &Path) -> Result<Self, String> {
        let mut modelle = Vec::new();
        for (name, _, soll) in MODELLE {
            let pfad = ordner.join(name);
            let daten = std::fs::read(&pfad).map_err(|e| format!("{}: {e}", pfad.display()))?;
            if sha256(&daten) != soll {
                return Err(format!("{}: Prüfsumme stimmt nicht", pfad.display()));
            }
            modelle.push(rten::Model::load(daten).map_err(|e| format!("{}: {e}", pfad.display()))?);
        }
        let erkennung = modelle.pop();
        let suche = modelle.pop();
        let maschine = ocrs::OcrEngine::new(ocrs::OcrEngineParams {
            detection_model: suche,
            recognition_model: erkennung,
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
        Ok(Self { maschine })
    }

    /// Text eines Graubilds (`b`×`h`, ein Byte je Bildpunkt): alle gefundenen Zeilen, mit Leerzeichen verbunden.
    pub fn lesen(&self, grau: &[u8], b: usize, h: usize) -> Option<String> {
        let quelle = ocrs::ImageSource::from_bytes(grau, (b as u32, h as u32)).ok()?;
        let eingabe = self.maschine.prepare_input(quelle).ok()?;
        let woerter = self.maschine.detect_words(&eingabe).ok()?;
        let zeilen = self.maschine.find_text_lines(&eingabe, &woerter);
        let texte = self.maschine.recognize_text(&eingabe, &zeilen).ok()?;
        let text = texte.iter().flatten().map(|z| z.to_string()).collect::<Vec<_>>().join(" ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Modelle für Tests: `DP_OCRS_MODELLE=/ordner` (sonst übersprungen – die CI lädt nichts).
    pub(crate) fn test_ocrs() -> Option<Ocrs> {
        let d = PathBuf::from(std::env::var_os("DP_OCRS_MODELLE")?);
        Some(Ocrs::laden(&d).expect("Modelle laden"))
    }

    #[test]
    fn falsche_datei_wird_abgelehnt() {
        let d = std::env::temp_dir().join(format!("dp-ocrs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (name, _, _) in MODELLE {
            std::fs::write(d.join(name), b"kein Modell").unwrap();
        }
        assert!(vorhanden(&d));
        let e = Ocrs::laden(&d).unwrap_err();
        assert!(e.contains("Prüfsumme"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn liest_eine_einblendung() {
        let Some(o) = test_ocrs() else {
            eprintln!("ohne DP_OCRS_MODELLE übersprungen");
            return;
        };
        let (b, h) = (1280u32, 720u32);
        let text = "04/12/2026 10:11:12 N 51.500000 W 0.123456 63MPH";
        let rgba = crate::tesseract::tests::einblendung(text, [255, 255, 255, 255], b, h);
        // untere Bildzeilen (dort steht die Einblendung), nur die hellen Pixel als Schrift
        let k = dc_ocr::schrift::Kasten { x0: 0, y0: (h - 90) as usize, x1: b as usize, y1: h as usize };
        let l = crate::tesseract::Textleser::Ocrs(std::sync::Arc::new(o));
        let gelesen = l.streifen(&rgba, b as usize, h as usize, &k, crate::tesseract::Variante::Hell).expect("Text");
        let l = dc_ocr::auswerten(&gelesen, &dc_ocr::OCR_REGION);
        assert_eq!((l.lat, l.kmh), (Some(51.5), Some(101.4)), "{gelesen}");
    }
}
