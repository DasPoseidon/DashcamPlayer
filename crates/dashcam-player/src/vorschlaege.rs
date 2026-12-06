//! Vorschläge für interessante Stellen (L-12): Kandidaten aus Telemetrie und Ton, die der Nutzer übernimmt
//! (→ Lesezeichen) oder verwirft. Verworfene merkt sich der Player dauerhaft (Kamerazeit, Datenordner).

use dc_analyse::ton::{TonArt, TonSchwellen};
use dp_bibliothek::{Fahrt, FahrtEreignisArt};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Welche Signale Vorschläge liefern (L-12.3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Signale {
    pub g_spitze: bool,
    pub bremsen: bool,
    pub ausweichen: bool,
    pub ueberschreitung: bool,
    /// Ab so viel über dem Limit (km/h) gilt eine Überschreitung als Vorschlag.
    pub ueber_ab_kmh: f64,
    /// Laute Stellen im Ton (Knall, Schlag) – braucht eine Auswertung des Tons im Hintergrund.
    pub laut: bool,
    /// Hupen und andere Signaltöne.
    pub hupe: bool,
    /// Piepton der Dashcam (meist beim Sichern) – genauer Zeitpunkt der Sicherung.
    pub piep: bool,
    pub ton_schwellen: TonSchwellen,
}

impl Default for Signale {
    fn default() -> Self {
        Self {
            g_spitze: true,
            bremsen: true,
            ausweichen: true,
            ueberschreitung: true,
            ueber_ab_kmh: 20.0,
            laut: true,
            hupe: true,
            piep: true,
            ton_schwellen: TonSchwellen::default(),
        }
    }
}

impl Signale {
    /// Braucht einer der Vorschläge die Auswertung des Tons?
    pub fn ton(&self) -> bool {
        self.laut || self.hupe || self.piep
    }
}

/// Ein Vorschlag.
#[derive(Debug, Clone, PartialEq)]
pub struct Vorschlag {
    /// Zeit ab Fahrtbeginn (s).
    pub t_s: f64,
    pub art: Art,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Art {
    Ereignis(FahrtEreignisArt),
    Ueberschreitung { um_kmh: f64, limit_kmh: f64 },
    Ton(TonArt),
}

/// Kandidaten einer Fahrt, zeitlich sortiert, ohne verworfene und ohne solche, an denen schon ein Lesezeichen
/// steht (± 5 s).
pub fn kandidaten(
    fahrt: &Fahrt,
    signale: &Signale,
    ueber: &[dp_tempolimit::Ueberschreitung],
    ton: &[(f64, TonArt)],
    verworfen: &Verworfen,
    lesezeichen: &[f64],
) -> Vec<Vorschlag> {
    let mut v: Vec<Vorschlag> = fahrt
        .ereignisse
        .iter()
        .filter(|e| match e.art {
            FahrtEreignisArt::GSpitze { .. } => signale.g_spitze,
            FahrtEreignisArt::StarkesBremsen { .. } => signale.bremsen,
            FahrtEreignisArt::Ausweichen { .. } => signale.ausweichen,
            _ => false,
        })
        .map(|e| Vorschlag { t_s: e.t_s, art: Art::Ereignis(e.art.clone()) })
        .collect();
    if signale.ueberschreitung {
        v.extend(ueber.iter().filter(|u| u.um_kmh >= signale.ueber_ab_kmh).map(|u| Vorschlag {
            t_s: u.von_s,
            art: Art::Ueberschreitung { um_kmh: u.um_kmh, limit_kmh: u.limit_kmh },
        }));
    }
    v.extend(
        ton.iter()
            .filter(|(_, a)| match a {
                TonArt::Laut { .. } => signale.laut,
                TonArt::Hupe { .. } => signale.hupe,
                TonArt::Piep { .. } => signale.piep,
            })
            .map(|(t, a)| Vorschlag { t_s: *t, art: Art::Ton(*a) }),
    );
    v.retain(|k| {
        let zeit = fahrt.start_s + k.t_s;
        !verworfen.enthaelt(zeit) && !lesezeichen.iter().any(|l| (l - zeit).abs() <= 5.0)
    });
    v.sort_by(|a, b| a.t_s.total_cmp(&b.t_s));
    v
}

/// Verworfene Vorschläge (Kamerazeit).
#[derive(Debug, Default)]
pub struct Verworfen {
    zeiten: Vec<f64>,
    pfad: Option<PathBuf>,
}

impl Verworfen {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("vorschlaege-verworfen.json"))
    }

    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let zeiten = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { zeiten, pfad }
    }

    pub fn enthaelt(&self, zeit: f64) -> bool {
        self.zeiten.iter().any(|z| (z - zeit).abs() < 0.5)
    }

    pub fn hinzufuegen(&mut self, zeit: f64) -> Result<(), String> {
        if !self.enthaelt(zeit) {
            self.zeiten.push(zeit);
        }
        let Some(p) = &self.pfad else { return Ok(()) };
        let schreiben = || -> std::io::Result<()> {
            if let Some(o) = p.parent() {
                std::fs::create_dir_all(o)?;
            }
            let tmp = p.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_string(&self.zeiten).expect("serialisierbar"))?;
            std::fs::rename(tmp, p)
        };
        schreiben().map_err(|e| format!("{}: {e}", p.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kandidaten_filtern() {
        let f = dp_bibliothek::demo().fahrten.remove(0);
        let s = Signale::default();
        let ueber = [
            dp_tempolimit::Ueberschreitung { von_s: 20.0, bis_s: 30.0, um_kmh: 25.0, limit_kmh: 50.0 },
            dp_tempolimit::Ueberschreitung { von_s: 40.0, bis_s: 45.0, um_kmh: 8.0, limit_kmh: 50.0 },
        ];
        let d = std::env::temp_dir().join(format!("dp-vorschlaege-{}", std::process::id()));
        let mut verworfen = Verworfen::laden(Some(d.join("v.json")));
        let alle = kandidaten(&f, &s, &ueber, &[], &verworfen, &[]);
        // Demo: starkes Bremsen + eine deutliche Überschreitung (die kleine zählt nicht)
        assert!(alle.iter().any(|k| matches!(k.art, Art::Ereignis(FahrtEreignisArt::StarkesBremsen { .. }))));
        assert_eq!(alle.iter().filter(|k| matches!(k.art, Art::Ueberschreitung { .. })).count(), 1);
        // verwerfen wirkt dauerhaft
        verworfen.hinzufuegen(f.start_s + 20.0).unwrap();
        let neu = Verworfen::laden(Some(d.join("v.json")));
        assert_eq!(kandidaten(&f, &s, &ueber, &[], &neu, &[]).len(), alle.len() - 1);
        // Lesezeichen in der Nähe verdeckt den Vorschlag
        let bremsen = alle.iter().find(|k| matches!(k.art, Art::Ereignis(_))).unwrap().t_s;
        assert_eq!(kandidaten(&f, &s, &ueber, &[], &neu, &[f.start_s + bremsen + 2.0]).len(), alle.len() - 2);
        // Signal aus
        let ohne = Signale { bremsen: false, ueberschreitung: false, ..s };
        assert!(
            kandidaten(&f, &ohne, &ueber, &[], &neu, &[])
                .iter()
                .all(|k| !matches!(k.art, Art::Ereignis(FahrtEreignisArt::StarkesBremsen { .. })))
        );
        // Ton: Hupe und laute Stelle, einzeln abschaltbar
        let ton = [(50.0, TonArt::Hupe { dauer_s: 0.8 }), (60.0, TonArt::Laut { ueber_db: 20.0 })];
        let mit = kandidaten(&f, &s, &[], &ton, &neu, &[]);
        assert!(mit.iter().any(|k| k.art == Art::Ton(ton[0].1)) && mit.iter().any(|k| k.art == Art::Ton(ton[1].1)));
        let ohne_hupe = Signale { hupe: false, ..s };
        let k = kandidaten(&f, &ohne_hupe, &[], &ton, &neu, &[]);
        assert!(!k.iter().any(|k| matches!(k.art, Art::Ton(TonArt::Hupe { .. }))));
        assert!(k.iter().any(|k| matches!(k.art, Art::Ton(TonArt::Laut { .. }))));
        std::fs::remove_dir_all(d).unwrap();
    }
}
