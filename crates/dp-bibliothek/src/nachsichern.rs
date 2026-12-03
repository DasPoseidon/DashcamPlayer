//! Vorschläge zum Nachsichern (Lastenheft L-2.6): auffällige Stellen der Telemetrie (G-Kraft-Spitze, starkes
//! Bremsen, Ausweichen) in **ungesicherten** Aufnahmen – Kandidaten, die die Kamera sonst irgendwann überschreibt.

use crate::{Bibliothek, FahrtEreignisArt};
use dc_format::ereignis::Sicherung;

#[derive(Debug, Clone, PartialEq)]
pub struct Vorschlag {
    /// Index der Fahrt.
    pub fahrt: usize,
    /// Zeit ab Fahrtbeginn (s).
    pub t_s: f64,
    /// Kamerazeit (s seit 1970).
    pub zeit_s: f64,
    pub art: FahrtEreignisArt,
}

/// Alle Vorschläge, zeitlich sortiert. `wahl` entscheidet je Ereignisart (Signale abschaltbar, L-12.3); Gesichert
/// und Parkmodus sind nie Vorschläge. Eine Stelle zählt nur, wenn an ihr keine Perspektive gesichert ist und
/// mindestens eine ungesicherte Aufnahme sie zeigt.
pub fn vorschlaege(bib: &Bibliothek, wahl: impl Fn(&FahrtEreignisArt) -> bool) -> Vec<Vorschlag> {
    let mut aus = Vec::new();
    for (i, f) in bib.fahrten.iter().enumerate().filter(|(_, f)| !f.zuschnitt) {
        for e in &f.ereignisse {
            let auffaellig = matches!(
                e.art,
                FahrtEreignisArt::GSpitze { .. }
                    | FahrtEreignisArt::StarkesBremsen { .. }
                    | FahrtEreignisArt::Ausweichen { .. }
            );
            if !auffaellig || !wahl(&e.art) {
                continue;
            }
            let mut ungesichert = false;
            let mut gesichert = false;
            for teil in f.spuren.iter().flat_map(|s| &s.teile) {
                if e.t_s < teil.start_s || e.t_s > teil.start_s + teil.dauer_s {
                    continue;
                }
                match bib.clips.get(teil.clip).map(|c| c.einordnung.sicherung) {
                    Some(Sicherung::Ungesichert) => ungesichert = true,
                    Some(_) => gesichert = true,
                    None => {}
                }
            }
            if ungesichert && !gesichert {
                aus.push(Vorschlag { fahrt: i, t_s: e.t_s, zeit_s: f.start_s + e.t_s, art: e.art.clone() });
            }
        }
    }
    aus.sort_by(|a, b| a.zeit_s.total_cmp(&b.zeit_s));
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_ungesicherte_stellen() {
        let mut b = crate::demo();
        let alle = vorschlaege(&b, |_| true);
        // Demo: starkes Bremsen in ungesicherten Clips, „Gesichert“ selbst ist kein Vorschlag
        assert!(!alle.is_empty());
        assert!(alle.iter().all(|v| !matches!(v.art, FahrtEreignisArt::Gesichert(_))));
        assert!(alle.iter().any(|v| matches!(v.art, FahrtEreignisArt::StarkesBremsen { .. })));
        assert_eq!(alle[0].zeit_s, b.fahrten[0].start_s + alle[0].t_s);
        // Signal aus
        let ohne = vorschlaege(&b, |a| !matches!(a, FahrtEreignisArt::StarkesBremsen { .. }));
        assert!(ohne.iter().all(|v| !matches!(v.art, FahrtEreignisArt::StarkesBremsen { .. })));
        // eine gesicherte Perspektive an der Stelle: kein Vorschlag mehr
        b.clips[1].einordnung.sicherung = Sicherung::Gesichert;
        assert!(vorschlaege(&b, |_| true).is_empty());
    }
}
