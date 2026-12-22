//! Kanalbeschreibung.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Ein Kanal, beschrieben in einer JSON-Datei.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kanal {
    pub name: String,
    #[serde(default)]
    pub beschreibung: String,
    /// Bedingungen, die vor dem Senden bestätigt werden müssen (L-14.4).
    #[serde(default)]
    pub bedingungen: Option<Bedingungen>,
    #[serde(default)]
    pub vorgaben: Vorgaben,
    /// Abgefragte Angaben (Name, E-Mail, anonym, Wünsche …), je Kanal gemerkt (L-14.6).
    #[serde(default)]
    pub angaben: Vec<Angabe>,
    pub ziel: Ziel,
    /// Begleitdatei mit der Telemetrie mitsenden, falls vorhanden.
    #[serde(default = "ja")]
    pub telemetrie: bool,
    /// Adresse, von der die Beschreibung stammt („Kanal von Adresse hinzufügen“); „Aktualisieren“ holt sie dort neu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quelle: Option<String>,
}

fn ja() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bedingungen {
    /// Version – ändert sie sich, muss neu bestätigt werden.
    pub version: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Was der Kanal annimmt (L-14.5).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Vorgaben {
    #[serde(default)]
    pub max_dauer_s: Option<f64>,
    #[serde(default)]
    pub min_dauer_s: Option<f64>,
    #[serde(default)]
    pub max_mb: Option<f64>,
    /// Erlaubte Dateiendungen (klein, ohne Punkt); leer = alle.
    #[serde(default)]
    pub endungen: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Angabe {
    /// Name in Vorlagen: `{schluessel}`.
    pub schluessel: String,
    pub bezeichnung: String,
    #[serde(default)]
    pub art: AngabeArt,
    #[serde(default)]
    pub pflicht: bool,
    /// Für `auswahl`.
    #[serde(default)]
    pub werte: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AngabeArt {
    #[default]
    Text,
    Mehrzeilig,
    Email,
    JaNein,
    Auswahl,
}

/// Wohin gesendet wird.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "art", rename_all = "snake_case")]
pub enum Ziel {
    /// Webformular: `multipart/form-data` an `url`. Feldwerte sind Vorlagen (`{ort}`, `{name}` …).
    Http {
        url: String,
        #[serde(default)]
        felder: BTreeMap<String, String>,
        /// Feldname des Videos.
        datei_feld: String,
        /// Feldname der Begleitdatei (Telemetrie); ohne: nicht mitsenden.
        #[serde(default)]
        begleitdatei_feld: Option<String>,
    },
    /// Wiederaufnehmbarer Upload nach dem tus-Protokoll 1.0 (<https://tus.io>): anlegen per `POST` an `url`,
    /// hochladen per `PATCH`. Nach einem Abbruch geht es später ab dem letzten angekommenen Byte weiter (L-14.8).
    /// Die Angaben gehen als `Upload-Metadata` mit (Werte sind Vorlagen); `filename` und `filetype` setzt der Player.
    Tus {
        url: String,
        #[serde(default)]
        metadaten: BTreeMap<String, String>,
        /// Begleitdatei (Telemetrie) als eigenen Upload hinterher senden; ihre Metadaten tragen unter `bezug` die
        /// Adresse des Videos.
        #[serde(default)]
        begleitdatei: bool,
        /// Höchstens so viele MB je `PATCH` (für Server mit begrenzter Anfragegröße); ohne: alles in einem.
        #[serde(default)]
        stueck_mb: Option<f64>,
    },
    /// E-Mail-Programm öffnen (Anhang hängt der Nutzer selbst an).
    Email {
        adresse: String,
        #[serde(default)]
        betreff: String,
        #[serde(default)]
        text: String,
    },
}

/// `{schluessel}` in `vorlage` durch Werte ersetzen; unbekannte bleiben leer.
pub fn vorlage_fuellen(vorlage: &str, werte: &BTreeMap<String, String>) -> String {
    let mut aus = String::new();
    let mut rest = vorlage;
    while let Some(a) = rest.find('{') {
        aus.push_str(&rest[..a]);
        let Some(e) = rest[a..].find('}') else {
            aus.push_str(&rest[a..]);
            return aus;
        };
        let schluessel = &rest[a + 1..a + e];
        if let Some(w) = werte.get(schluessel) {
            aus.push_str(w);
        }
        rest = &rest[a + e + 1..];
    }
    aus.push_str(rest);
    aus
}

impl Kanal {
    /// `mailto:`-Adresse für ein E-Mail-Ziel (Betreff und Text aus den Vorlagen); `None` bei anderen Zielen.
    pub fn mailto(&self, werte: &BTreeMap<String, String>) -> Option<String> {
        let Ziel::Email { adresse, betreff, text } = &self.ziel else { return None };
        let kodieren = |s: &str| {
            s.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                    _ => format!("%{b:02X}"),
                })
                .collect::<String>()
        };
        Some(format!(
            "mailto:{adresse}?subject={}&body={}",
            kodieren(&vorlage_fuellen(betreff, werte)),
            kodieren(&vorlage_fuellen(text, werte))
        ))
    }
}

/// Dateiname für eine Kanalbeschreibung aus ihrem Namen (nur Buchstaben, Ziffern, `-`).
pub fn kanal_dateiname(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() {
        s = "kanal".into();
    }
    s.chars().take(60).collect::<String>() + ".json"
}

/// Alle Kanäle aus `ordner/*.json` (sortiert nach Name); fehlerhafte Dateien mit Fehlermeldung.
pub fn kanaele_laden(ordner: &Path) -> (Vec<Kanal>, Vec<String>) {
    let (mut gut, mut fehler) = (Vec::new(), Vec::new());
    let Ok(eintraege) = std::fs::read_dir(ordner) else { return (gut, fehler) };
    for e in eintraege.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        match std::fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Kanal>(&t).map_err(|e| e.to_string()))
        {
            Ok(k) => gut.push(k),
            Err(e) => fehler.push(format!("{}: {e}", p.display())),
        }
    }
    gut.sort_by_key(|k| k.name.to_lowercase());
    (gut, fehler)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dateiname_aus_namen() {
        assert_eq!(kanal_dateiname("Mein Kanal (Test)"), "mein-kanal-test.json");
        assert_eq!(kanal_dateiname("../.."), "kanal.json");
    }

    pub const BEISPIEL: &str = r#"{
        "name": "Beispielkanal",
        "bedingungen": { "version": "2026-01", "text": "Ich habe die Rechte am Video." },
        "vorgaben": { "max_dauer_s": 60, "max_mb": 1, "endungen": ["mp4"] },
        "angaben": [
            { "schluessel": "name", "bezeichnung": "Name" },
            { "schluessel": "email", "bezeichnung": "E-Mail", "art": "email", "pflicht": true },
            { "schluessel": "anonym", "bezeichnung": "Anonym", "art": "ja_nein" }
        ],
        "ziel": { "art": "http", "url": "http://127.0.0.1:1/upload", "datei_feld": "video",
                  "begleitdatei_feld": "telemetrie",
                  "felder": { "ort": "{ort} ({lat}, {lon})", "von": "{name} <{email}>" } }
    }"#;

    #[test]
    fn beschreibung_lesen_und_vorlagen() {
        let k: Kanal = serde_json::from_str(BEISPIEL).unwrap();
        assert_eq!(k.angaben[1].art, AngabeArt::Email);
        assert!(k.telemetrie);
        let Ziel::Http { felder, .. } = &k.ziel else { panic!() };
        let w: BTreeMap<String, String> =
            [("ort", "Musterstadt"), ("lat", "51.5"), ("name", "Erika")].map(|(a, b)| (a.into(), b.into())).into();
        assert_eq!(vorlage_fuellen(&felder["ort"], &w), "Musterstadt (51.5, )");
        assert_eq!(vorlage_fuellen(&felder["von"], &w), "Erika <>");
        assert_eq!(vorlage_fuellen("kaputt {offen", &w), "kaputt {offen");
        let m: Kanal = serde_json::from_str(
            r#"{ "name": "M", "ziel": { "art": "email", "adresse": "a@example.org", "betreff": "Clip aus {ort}", "text": "Grüße" } }"#,
        )
        .unwrap();
        assert_eq!(m.mailto(&w).unwrap(), "mailto:a@example.org?subject=Clip%20aus%20Musterstadt&body=Gr%C3%BC%C3%9Fe");
        assert_eq!(k.mailto(&w), None);
        // Ordner mit einer guten und einer kaputten Datei
        let d = std::env::temp_dir().join(format!("dp-kanaele-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.json"), BEISPIEL).unwrap();
        std::fs::write(d.join("b.json"), "{").unwrap();
        std::fs::write(d.join("liesmich.txt"), "x").unwrap();
        let (gut, fehler) = kanaele_laden(&d);
        assert_eq!((gut.len(), fehler.len()), (1, 1));
        std::fs::remove_dir_all(d).unwrap();
    }
}
