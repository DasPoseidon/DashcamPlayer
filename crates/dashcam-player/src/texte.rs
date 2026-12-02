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
    let s = s.max(0.0) as i64;
    let (tage, rest) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = tage + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let tag = doy - (153 * mp + 2) / 5 + 1;
    let monat = if mp < 10 { mp + 3 } else { mp - 9 };
    let jahr = yoe + era * 400 + i64::from(monat <= 2);
    format!("{tag:02}.{monat:02}.{jahr} {:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn uhrzeit() {
        assert_eq!(super::uhrzeit(1_795_887_663.0), "28.11.2026 17:41:03");
        assert_eq!(super::uhrzeit(0.0), "01.01.1970 00:00:00");
    }
}
