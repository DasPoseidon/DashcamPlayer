//! Anzeigetexte für Werte aus dem Kern (Rollen, Gründe, Ereignisse) – übersetzbar.

use dc_format::ereignis::Grund;
use dc_heuristik::Rolle;
use dp_bibliothek::FahrtEreignisArt;
use dp_l10n::Uebersetzer;
use std::collections::BTreeMap;

/// Name einer Perspektive: der eigene aus dem Profil (L-19.1), sonst der übersetzte Rollenname.
pub fn rolle(tr: &Uebersetzer, r: Rolle, eigene: &BTreeMap<String, String>) -> String {
    match eigene.get(r.name()).map(|n| n.trim()) {
        Some(n) if !n.is_empty() => n.to_owned(),
        _ => tr.t(r.name()).to_owned(),
    }
}

pub fn grund(tr: &Uebersetzer, g: Option<&Grund>) -> String {
    match g {
        None => tr.t("Grund unbekannt").to_owned(),
        Some(Grund::Manuell) => tr.t("manuell").to_owned(),
        Some(Grund::GSensor) => tr.t("G-Sensor").to_owned(),
        Some(Grund::Hupe) => tr.t("Hupe").to_owned(),
        Some(Grund::ObjektErkannt) => tr.t("Objekt erkannt").to_owned(),
        Some(Grund::Erschuetterung) => tr.t("Erschütterung").to_owned(),
        Some(Grund::Notfall) => tr.t("Notfall").to_owned(),
        Some(Grund::Nachgesichert(t) | Grund::Sonstiger(t)) => t.clone(),
    }
}

/// Wie [`ereignis`], mit Hinweis, wenn der Zeitpunkt einer Sicherung nicht bekannt ist.
pub fn fahrt_ereignis(tr: &Uebersetzer, e: &dp_bibliothek::FahrtEreignis) -> String {
    match e.bereich {
        Some(_) => format!("{} ({})", ereignis(tr, &e.art), tr.t("Zeitpunkt unbekannt")),
        None => ereignis(tr, &e.art),
    }
}

pub fn ereignis(tr: &Uebersetzer, art: &FahrtEreignisArt) -> String {
    match art {
        FahrtEreignisArt::Gesichert(g) => tr.tf("Gesichert: {grund}", &[("grund", grund(tr, g.as_ref()))]),
        FahrtEreignisArt::Parkmodus => tr.t("Parkmodus").to_owned(),
        FahrtEreignisArt::GSpitze { g } => format!("{} ({} g)", tr.t("G-Kraft-Spitze"), tr.zahl(*g, 2)),
        FahrtEreignisArt::StarkesBremsen { g } => format!("{} ({} g)", tr.t("starkes Bremsen"), tr.zahl(*g, 2)),
        FahrtEreignisArt::Ausweichen { g } => format!("{} ({} g)", tr.t("Ausweichbewegung"), tr.zahl(*g, 2)),
    }
}

/// Tempo in der gewählten Einheit: (Zahl, Einheit).
pub fn tempo(tr: &Uebersetzer, kmh: f64, meilen: bool) -> (String, &'static str) {
    if meilen { (tr.zahl(kmh * 0.621_371, 0), "mph") } else { (tr.zahl(kmh, 0), "km/h") }
}

/// Himmelsrichtung (8 Teile) aus Grad: 0 = Nord.
pub fn himmelsrichtung(tr: &Uebersetzer, grad: f64) -> String {
    const NAMEN: [&str; 8] = [
        "nach Norden",
        "nach Nordosten",
        "nach Osten",
        "nach Südosten",
        "nach Süden",
        "nach Südwesten",
        "nach Westen",
        "nach Nordwesten",
    ];
    tr.t(NAMEN[((grad.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]).to_owned()
}

/// Uhrzeit aus Sekunden seit 1970 (Kamerazeit) als `TT.MM.JJJJ hh:mm:ss`.
pub fn uhrzeit(s: f64) -> String {
    let (j, mo, t, h, mi, se) = dp_bibliothek::zeit::zerlegen(s);
    format!("{t:02}.{mo:02}.{j} {h:02}:{mi:02}:{se:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn himmelsrichtung() {
        let tr = dp_l10n::Uebersetzer::neu(dp_l10n::Sprache::De);
        assert_eq!(super::himmelsrichtung(&tr, 0.0), "nach Norden");
        assert_eq!(super::himmelsrichtung(&tr, 350.0), "nach Norden");
        assert_eq!(super::himmelsrichtung(&tr, 100.0), "nach Osten");
        assert_eq!(super::himmelsrichtung(&tr, 225.0), "nach Südwesten");
    }

    #[test]
    fn uhrzeit() {
        assert_eq!(super::uhrzeit(1_795_887_663.0), "28.11.2026 17:41:03");
        assert_eq!(super::uhrzeit(0.0), "01.01.1970 00:00:00");
    }
}
