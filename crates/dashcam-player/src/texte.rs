//! Anzeigetexte für Werte aus dem Kern (Rollen, Gründe, Ereignisse) – übersetzbar.

use dc_format::ereignis::Grund;
use dc_heuristik::Rolle;
use dp_bibliothek::FahrtEreignisArt;
use dp_l10n::Uebersetzer;

pub fn rolle(tr: &Uebersetzer, r: Rolle) -> String {
    tr.t(r.name()).to_owned()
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

pub fn ereignis(tr: &Uebersetzer, art: &FahrtEreignisArt) -> String {
    match art {
        FahrtEreignisArt::Gesichert(g) => tr.tf("Gesichert: {grund}", &[("grund", grund(tr, g.as_ref()))]),
        FahrtEreignisArt::Parkmodus => tr.t("Parkmodus").to_owned(),
        FahrtEreignisArt::GSpitze { g } => format!("{} ({} g)", tr.t("G-Kraft-Spitze"), tr.zahl(*g, 2)),
        FahrtEreignisArt::StarkesBremsen { g } => format!("{} ({} g)", tr.t("starkes Bremsen"), tr.zahl(*g, 2)),
    }
}

/// Uhrzeit aus Sekunden seit 1970 (Kamerazeit) als `TT.MM.JJJJ hh:mm:ss`.
pub fn uhrzeit(s: f64) -> String {
    let (j, mo, t, h, mi, se) = dp_bibliothek::zeit::zerlegen(s);
    format!("{t:02}.{mo:02}.{j} {h:02}:{mi:02}:{se:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn uhrzeit() {
        assert_eq!(super::uhrzeit(1_795_887_663.0), "28.11.2026 17:41:03");
        assert_eq!(super::uhrzeit(0.0), "01.01.1970 00:00:00");
    }
}
