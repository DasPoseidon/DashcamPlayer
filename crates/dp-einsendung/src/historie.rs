//! Einsendehistorie (L-14.7): was wann wohin, mit Status und Quittung.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Gesendet,
    Fehler,
    Abgebrochen,
    /// An das E-Mail-Programm übergeben (ob gesendet, weiß der Player nicht).
    EmailGeoeffnet,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Eintrag {
    /// s seit 1970.
    pub zeit: u64,
    pub kanal: String,
    pub datei: PathBuf,
    pub status: Status,
    /// Antwort des Kanals (gekürzt) oder Fehlermeldung.
    #[serde(default)]
    pub quittung: String,
    /// Kennung der Einsendung, zu der die Datei gehört (mehrere Perspektiven gehen gemeinsam, `{einsendung}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub einsendung: Option<String>,
}

/// Angefangener, wiederaufnehmbarer Upload (tus): wohin er gehört und unter welcher Adresse der Kanal ihn führt.
/// Größe und Änderungszeit der Datei sichern, dass nur dieselbe Datei fortgesetzt wird.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offen {
    pub kanal: String,
    pub datei: PathBuf,
    pub groesse: u64,
    /// Änderungszeit der Datei (s seit 1970).
    pub geaendert: u64,
    /// Adresse des Uploads beim Kanal.
    pub url: String,
    /// Angelegt (s seit 1970).
    pub zeit: u64,
    /// Kennung der Einsendung (siehe [`Eintrag::einsendung`]) – beim Fortsetzen dieselbe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub einsendung: Option<String>,
}

#[derive(Debug, Default)]
pub struct Historie {
    pub eintraege: Vec<Eintrag>,
    pfad: Option<PathBuf>,
    /// Angefangene Uploads (eigene Datei neben der Historie).
    pub offen: Vec<Offen>,
}

/// Größe und Änderungszeit einer Datei.
fn kennung(datei: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(datei).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((m.len(), t))
}

/// Angefangene Uploads gelten so lange (s); danach verwirft sie der Kanal meist ohnehin.
const OFFEN_HOECHSTENS_S: u64 = 7 * 86_400;

impl Historie {
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let eintraege = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let offen: Vec<Offen> = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(Self::offen_pfad(p)).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let jetzt = crate::gemerkt::jetzt();
        let offen = offen.into_iter().filter(|o| o.zeit + OFFEN_HOECHSTENS_S > jetzt).collect();
        Self { eintraege, pfad, offen }
    }

    fn offen_pfad(p: &Path) -> PathBuf {
        p.with_file_name("einsendungen_offen.json")
    }

    fn offen_speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        crate::gemerkt::schreiben(
            &Self::offen_pfad(p),
            &serde_json::to_string_pretty(&self.offen).expect("serialisierbar"),
        )
    }

    /// Adresse eines angefangenen Uploads dieser (unveränderten) Datei an den Kanal.
    pub fn offen_fuer(&self, kanal: &str, datei: &Path) -> Option<&Offen> {
        let (groesse, geaendert) = kennung(datei)?;
        self.offen
            .iter()
            .rev()
            .find(|o| o.kanal == kanal && o.datei == datei && o.groesse == groesse && o.geaendert == geaendert)
    }

    /// Angefangenen Upload merken (ersetzt einen älteren derselben Datei).
    pub fn offen_merken(
        &mut self,
        kanal: &str,
        datei: &Path,
        url: &str,
        einsendung: Option<&str>,
    ) -> Result<(), String> {
        let (groesse, geaendert) = kennung(datei).ok_or_else(|| format!("{}: nicht lesbar", datei.display()))?;
        self.offen.retain(|o| !(o.kanal == kanal && o.datei == datei));
        self.offen.push(Offen {
            kanal: kanal.to_owned(),
            datei: datei.to_owned(),
            groesse,
            geaendert,
            url: url.to_owned(),
            zeit: crate::gemerkt::jetzt(),
            einsendung: einsendung.map(str::to_owned),
        });
        self.offen_speichern()
    }

    /// Upload abgeschlossen oder verworfen.
    pub fn offen_entfernen(&mut self, kanal: &str, datei: &Path) -> Result<(), String> {
        let vorher = self.offen.len();
        self.offen.retain(|o| !(o.kanal == kanal && o.datei == datei));
        if self.offen.len() == vorher { Ok(()) } else { self.offen_speichern() }
    }

    pub fn hinzufuegen(&mut self, e: Eintrag) -> Result<(), String> {
        self.eintraege.push(e);
        let Some(p) = &self.pfad else { return Ok(()) };
        crate::gemerkt::schreiben(p, &serde_json::to_string_pretty(&self.eintraege).expect("serialisierbar"))
    }

    /// Dateien, die zur Einsendung `einsendung` schon vollständig beim Kanal sind.
    pub fn gesendet_in(&self, kanal: &str, einsendung: &str) -> Vec<PathBuf> {
        self.eintraege
            .iter()
            .filter(|e| e.kanal == kanal && e.status == Status::Gesendet && e.einsendung.as_deref() == Some(einsendung))
            .map(|e| e.datei.clone())
            .collect()
    }

    /// Wurde diese Datei schon erfolgreich an den Kanal gesendet?
    pub fn schon_gesendet(&self, kanal: &str, datei: &std::path::Path) -> bool {
        self.eintraege.iter().any(|e| e.kanal == kanal && e.datei == datei && e.status == Status::Gesendet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hinzufuegen_und_laden() {
        let p = std::env::temp_dir().join(format!("dp-historie-{}/h.json", std::process::id()));
        let mut h = Historie::laden(Some(p.clone()));
        let e = Eintrag {
            zeit: 1,
            kanal: "K".into(),
            datei: "a.mp4".into(),
            status: Status::Gesendet,
            quittung: "ok".into(),
            einsendung: Some("e1".into()),
        };
        h.hinzufuegen(e.clone()).unwrap();
        let h2 = Historie::laden(Some(p.clone()));
        assert_eq!(h2.eintraege, [e]);
        assert!(h2.schon_gesendet("K", std::path::Path::new("a.mp4")));
        assert!(!h2.schon_gesendet("L", std::path::Path::new("a.mp4")));
        assert_eq!(h2.gesendet_in("K", "e1"), [PathBuf::from("a.mp4")]);
        assert!(h2.gesendet_in("K", "e2").is_empty());
        // ältere Historie ohne Kennung bleibt lesbar
        let alt: Vec<Eintrag> =
            serde_json::from_str(r#"[{"zeit":1,"kanal":"K","datei":"b.mp4","status":"gesendet"}]"#).unwrap();
        assert_eq!(alt[0].einsendung, None);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn offene_uploads() {
        let d = std::env::temp_dir().join(format!("dp-historie-offen-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let datei = d.join("clip.mp4");
        std::fs::write(&datei, b"123").unwrap();
        let p = d.join("einsendungen.json");
        let mut h = Historie::laden(Some(p.clone()));
        assert!(h.offen_fuer("K", &datei).is_none());
        h.offen_merken("K", &datei, "http://x/1", None).unwrap();
        h.offen_merken("K", &datei, "http://x/2", Some("e1")).unwrap();
        let h2 = Historie::laden(Some(p.clone()));
        assert_eq!(h2.offen.len(), 1);
        assert_eq!(h2.offen_fuer("K", &datei).unwrap().url, "http://x/2");
        assert_eq!(h2.offen_fuer("K", &datei).unwrap().einsendung.as_deref(), Some("e1"));
        assert!(h2.offen_fuer("L", &datei).is_none());
        // Datei geändert: nicht fortsetzen
        std::fs::write(&datei, b"12345").unwrap();
        assert!(h2.offen_fuer("K", &datei).is_none());
        let mut h3 = Historie::laden(Some(p.clone()));
        h3.offen_entfernen("K", &datei).unwrap();
        assert!(Historie::laden(Some(p)).offen.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
}
