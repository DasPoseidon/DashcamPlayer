//! Je Kanal gemerkte Angaben (L-14.6) und bestätigte Bedingungen mit Zeitpunkt (L-14.4).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JeKanal {
    #[serde(default)]
    pub angaben: BTreeMap<String, String>,
    /// Bestätigte Version der Bedingungen und wann (s seit 1970).
    #[serde(default)]
    pub bestaetigt: Option<(String, u64)>,
}

#[derive(Debug, Default)]
pub struct Gemerkt {
    pub kanaele: BTreeMap<String, JeKanal>,
    pfad: Option<PathBuf>,
}

impl Gemerkt {
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let kanaele = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { kanaele, pfad }
    }

    pub fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        schreiben(p, &serde_json::to_string_pretty(&self.kanaele).expect("serialisierbar"))
    }

    pub fn kanal(&self, name: &str) -> JeKanal {
        self.kanaele.get(name).cloned().unwrap_or_default()
    }

    pub fn setzen(&mut self, name: &str, j: JeKanal) {
        self.kanaele.insert(name.to_owned(), j);
    }
}

pub(crate) fn schreiben(p: &Path, text: &str) -> Result<(), String> {
    let f = |e: std::io::Error| format!("{}: {e}", p.display());
    if let Some(o) = p.parent() {
        std::fs::create_dir_all(o).map_err(f)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(f)?;
    std::fs::rename(tmp, p).map_err(f)
}

/// Jetzt (s seit 1970).
pub fn jetzt() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
