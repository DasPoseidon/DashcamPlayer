//! Vor dem Senden prüfen (L-14.4, L-14.5): Vorgaben des Kanals, Pflichtangaben, Bedingungen.

use crate::kanal::{AngabeArt, Kanal};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Was gesendet werden soll.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Einsendung {
    pub video: PathBuf,
    /// Begleitdatei (Telemetrie), falls vorhanden.
    pub begleitdatei: Option<PathBuf>,
    pub dauer_s: f64,
    /// Werte für die Vorlagen: Angaben des Nutzers und automatische (`ort`, `lat`, `lon`, `rolle`, `datum` …).
    pub werte: BTreeMap<String, String>,
}

/// Ein Hindernis vor dem Senden. Die Oberfläche übersetzt es.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    ZuLang {
        dauer_s: f64,
        max_s: f64,
    },
    ZuKurz {
        dauer_s: f64,
        min_s: f64,
    },
    ZuGross {
        mb: f64,
        max_mb: f64,
    },
    Format {
        endung: String,
        erlaubt: Vec<String>,
    },
    /// Pflichtangabe fehlt (Bezeichnung).
    Fehlt(String),
    /// E-Mail-Adresse sieht nicht gültig aus (Bezeichnung).
    EmailUngueltig(String),
    BedingungenOffen,
    DateiFehlt(PathBuf),
}

/// Prüfen. `bestaetigt`: bestätigte Version der Bedingungen (falls schon einmal bestätigt).
pub fn pruefen(k: &Kanal, e: &Einsendung, bestaetigt: Option<&str>) -> Vec<Problem> {
    let mut p = Vec::new();
    let v = &k.vorgaben;
    if let Some(max) = v.max_dauer_s
        && e.dauer_s > max + 0.5
    {
        p.push(Problem::ZuLang { dauer_s: e.dauer_s, max_s: max });
    }
    if let Some(min) = v.min_dauer_s
        && e.dauer_s + 0.5 < min
    {
        p.push(Problem::ZuKurz { dauer_s: e.dauer_s, min_s: min });
    }
    match std::fs::metadata(&e.video) {
        Ok(m) => {
            let mb = m.len() as f64 / 1e6;
            if let Some(max) = v.max_mb
                && mb > max
            {
                p.push(Problem::ZuGross { mb, max_mb: max });
            }
        }
        Err(_) => p.push(Problem::DateiFehlt(e.video.clone())),
    }
    let endung = e.video.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !v.endungen.is_empty() && !v.endungen.iter().any(|x| x.eq_ignore_ascii_case(&endung)) {
        p.push(Problem::Format { endung, erlaubt: v.endungen.clone() });
    }
    for a in &k.angaben {
        let wert = e.werte.get(&a.schluessel).map(|w| w.trim()).unwrap_or("");
        if a.pflicht && wert.is_empty() {
            p.push(Problem::Fehlt(a.bezeichnung.clone()));
        } else if a.art == AngabeArt::Email && !wert.is_empty() && !email_ok(wert) {
            p.push(Problem::EmailUngueltig(a.bezeichnung.clone()));
        }
    }
    if let Some(b) = &k.bedingungen
        && bestaetigt != Some(b.version.as_str())
    {
        p.push(Problem::BedingungenOffen);
    }
    p
}

fn email_ok(s: &str) -> bool {
    let Some((name, domain)) = s.split_once('@') else { return false };
    !name.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !s.contains(' ')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kanal::Kanal;

    #[test]
    fn vorgaben_und_angaben() {
        let k: Kanal = serde_json::from_str(
            r#"{ "name": "K", "bedingungen": { "version": "2" },
                 "vorgaben": { "max_dauer_s": 30, "max_mb": 0.000001, "endungen": ["mp4"] },
                 "angaben": [ { "schluessel": "email", "bezeichnung": "E-Mail", "art": "email", "pflicht": true } ],
                 "ziel": { "art": "email", "adresse": "x@example.org" } }"#,
        )
        .unwrap();
        let d = std::env::temp_dir().join(format!("dp-pruefen-{}.mov", std::process::id()));
        std::fs::write(&d, b"12345").unwrap();
        let mut e = Einsendung { video: d.clone(), dauer_s: 45.0, ..Default::default() };
        let p = pruefen(&k, &e, Some("1"));
        assert!(p.contains(&Problem::ZuLang { dauer_s: 45.0, max_s: 30.0 }));
        assert!(p.iter().any(|x| matches!(x, Problem::ZuGross { .. })));
        assert!(p.iter().any(|x| matches!(x, Problem::Format { .. })));
        assert!(p.contains(&Problem::Fehlt("E-Mail".into())));
        assert!(p.contains(&Problem::BedingungenOffen), "alte Version bestätigt");
        e.werte.insert("email".into(), "keine-adresse".into());
        assert!(pruefen(&k, &e, Some("2")).contains(&Problem::EmailUngueltig("E-Mail".into())));
        e.werte.insert("email".into(), "erika@example.org".into());
        e.dauer_s = 20.0;
        let p = pruefen(&k, &e, Some("2"));
        assert!(!p.iter().any(|x| matches!(
            x,
            Problem::EmailUngueltig(_) | Problem::Fehlt(_) | Problem::BedingungenOffen | Problem::ZuLang { .. }
        )));
        std::fs::remove_file(d).unwrap();
    }
}
