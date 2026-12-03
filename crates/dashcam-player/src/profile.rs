//! Profile (Lastenheft L-19): mehrere Fahrzeuge bzw. Kamerasets mit eigenem Namen, Kameramodell, Namen der
//! Perspektiven, Standardlayout, Versatz und Ausrichtung je Perspektive, Zeitzone der Kamerauhr und Einheit.
//!
//! Die Einstellungen halten die **wirksamen** Werte (Ausrichtung, Perspektivennamen, Einheit); das aktive Profil
//! bekommt sie beim Speichern zurück ([`aktiv_sichern`]). Ein Wechsel sichert das alte Profil und lädt die Werte
//! des neuen ([`wechseln`]). Erkannt wird ein Profil an der Kennung der Speicherkarte (Name des Datenträgers) oder
//! an der Kameraart der Aufnahmen ([`erkennen`]) – abschaltbar über die Automatik `profil_erkennen`.

use crate::ansicht::Ausrichtung;
use crate::einstellungen::Einstellungen;
use dc_heuristik::Rolle;
use dp_bibliothek::Bibliothek;
use dp_l10n::Uebersetzer;
use egui::RichText;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profil {
    pub name: String,
    /// Kameramodell, frei eingetragen (z. B. „Viofo A229 Pro“).
    pub kamera: String,
    /// Kameraart der Aufnahmen, an der das Profil erkannt wird (`tesla`, `novatek`); leer = nicht daran erkennen.
    pub kameraart: String,
    /// Name des Datenträgers der Speicherkarte; leer = nicht daran erkennen.
    pub karte: String,
    /// Eigene Namen der Perspektiven (Rolle → Name), z. B. „Heck“ → „Anhänger“.
    pub perspektiven: BTreeMap<String, String>,
    /// Standardlayout: `front`, `raster`, `bib` oder der Name eines eigenen Layouts; leer = unverändert.
    pub layout: String,
    /// Spiegeln, Drehen und Zeitversatz je Perspektive.
    pub ausrichtung: BTreeMap<String, Ausrichtung>,
    /// Zeitzone der Kamerauhr: Abstand zu UTC in Minuten (z. B. 60 für MEZ); `None` = unbekannt.
    pub zeitzone_min: Option<i32>,
    /// Tempo in mph statt km/h.
    pub meilen: bool,
}

/// Ab dieser Abweichung der Kamerauhr von der GPS-Zeit (nach der Zeitzone) gibt es einen Hinweis (s).
const GANG_HINWEIS_S: f64 = 30.0;

/// Kameraarten, an denen ein Profil erkannt werden kann.
pub use dp_bibliothek::filter::KAMERAARTEN;

/// Kameraart der eingelesenen Aufnahmen: die häufigste unter den Clips mit Video, `None` bei keiner erkannten.
pub fn kameraart(bib: &Bibliothek) -> Option<&'static str> {
    dp_bibliothek::filter::kameraart_von(bib.clips.iter())
}

/// Kennung einer Speicherkarte: der Name des Datenträgers, wie er im Einhängepunkt steht (`/media/nutzer/A229 PRO`
/// → `A229 PRO`). Laufwerksbuchstaben (Windows) haben keinen – dann `None`.
pub fn kartenkennung(pfad: &Path) -> Option<String> {
    let n = pfad.file_name()?.to_string_lossy().trim().to_owned();
    (!n.is_empty()).then_some(n)
}

/// Passendes Profil: zuerst die Kartenkennung, dann die Kameraart. Passt das aktive Profil, bleibt es (zwei
/// Fahrzeuge mit derselben Kamera wechseln nicht hin und her).
pub fn erkennen(profile: &[Profil], aktiv: Option<&str>, karte: Option<&str>, art: Option<&str>) -> Option<usize> {
    if let Some(k) = karte
        && let Some(i) = profile.iter().position(|p| !p.karte.is_empty() && p.karte.eq_ignore_ascii_case(k))
    {
        return Some(i);
    }
    let art = art?;
    let passt = |p: &Profil| p.kameraart == art && (karte.is_none() || p.karte.is_empty());
    if let Some(i) = aktiv.and_then(|a| profile.iter().position(|p| p.name == a))
        && passt(&profile[i])
    {
        return Some(i);
    }
    profile.iter().position(passt)
}

/// Index des aktiven Profils.
pub fn aktiv(e: &Einstellungen) -> Option<usize> {
    let name = e.profil.as_deref()?;
    e.profile.iter().position(|p| p.name == name)
}

/// Die wirksamen Werte ins aktive Profil zurückschreiben.
pub fn aktiv_sichern(e: &mut Einstellungen) {
    if let Some(i) = aktiv(e) {
        let p = &mut e.profile[i];
        p.ausrichtung = e.ausrichtung.clone();
        p.perspektiven = e.perspektiven.clone();
        p.meilen = e.meilen;
    }
}

/// Zu Profil `neu` wechseln (`None`: ohne Profil, die Werte bleiben). Gibt das Standardlayout des neuen Profils
/// zurück, wenn es eines hat.
pub fn wechseln(e: &mut Einstellungen, neu: Option<usize>) -> Option<String> {
    aktiv_sichern(e);
    let Some(p) = neu.and_then(|i| e.profile.get(i)).cloned() else {
        e.profil = None;
        return None;
    };
    e.profil = Some(p.name.clone());
    e.ausrichtung = p.ausrichtung;
    e.perspektiven = p.perspektiven;
    e.meilen = p.meilen;
    (!p.layout.is_empty()).then_some(p.layout)
}

/// Neues Profil mit den wirksamen Werten anlegen (Name eindeutig gemacht) und aktiv setzen; gibt den Index zurück.
pub fn anlegen(e: &mut Einstellungen, name: &str, kameraart: Option<&str>) -> usize {
    aktiv_sichern(e);
    let basis = if name.trim().is_empty() { "Profil" } else { name.trim() };
    let mut name = basis.to_owned();
    let mut n = 2;
    while e.profile.iter().any(|p| p.name == name) {
        name = format!("{basis} {n}");
        n += 1;
    }
    e.profile.push(Profil {
        name: name.clone(),
        kameraart: kameraart.unwrap_or_default().to_owned(),
        perspektiven: e.perspektiven.clone(),
        ausrichtung: e.ausrichtung.clone(),
        meilen: e.meilen,
        ..Default::default()
    });
    e.profil = Some(name);
    e.profile.len() - 1
}

/// Profil umbenennen (leer oder schon vergeben: nein); der Verweis auf das aktive Profil folgt.
pub fn umbenennen(e: &mut Einstellungen, i: usize, neu: &str) -> bool {
    let neu = neu.trim();
    if neu.is_empty() || e.profile.iter().enumerate().any(|(k, p)| k != i && p.name == neu) {
        return false;
    }
    let Some(p) = e.profile.get_mut(i) else { return false };
    if e.profil.as_deref() == Some(p.name.as_str()) {
        e.profil = Some(neu.to_owned());
    }
    p.name = neu.to_owned();
    true
}

/// Profil löschen; war es aktiv, gilt danach keines (die Werte bleiben).
pub fn loeschen(e: &mut Einstellungen, i: usize) {
    if i >= e.profile.len() {
        return;
    }
    let p = e.profile.remove(i);
    if e.profil.as_deref() == Some(p.name.as_str()) {
        e.profil = None;
    }
}

/// Zeitzone als Text: `UTC+1`, `UTC-3:30`, `UTC`.
pub fn zeitzone_text(min: i32) -> String {
    let (v, a) = (if min < 0 { '-' } else { '+' }, min.unsigned_abs());
    match (a / 60, a % 60) {
        (0, 0) => "UTC".into(),
        (h, 0) => format!("UTC{v}{h}"),
        (h, m) => format!("UTC{v}{h}:{m:02}"),
    }
}

/// Kamerazeit (s seit 1970, „als wäre sie UTC“) in echte UTC-Zeit als ISO 8601 (`2026-03-14T08:20:00Z`).
pub fn utc_iso(kamerazeit_s: f64, zeitzone_min: i32) -> String {
    let (j, mo, t, h, mi, s) = dp_bibliothek::zeit::zerlegen(kamerazeit_s - f64::from(zeitzone_min) * 60.0);
    format!("{j:04}-{mo:02}-{t:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// Werte des aktiven Profils für die Vorlagen der Einsendung: `{profil}`, `{kamera}` und – mit bekannter
/// Zeitzone – `{zeitzone}` und `{zeit_utc}` (Beginn als UTC, ISO 8601).
pub fn vorlagenwerte(e: &Einstellungen, start_s: f64) -> BTreeMap<String, String> {
    let mut w = BTreeMap::new();
    let Some(p) = aktiv(e).map(|i| &e.profile[i]) else { return w };
    w.insert("profil".into(), p.name.clone());
    w.insert("kamera".into(), p.kamera.clone());
    if let Some(z) = p.zeitzone_min {
        w.insert("zeitzone".into(), zeitzone_text(z));
        w.insert("zeit_utc".into(), utc_iso(start_s, z));
    }
    w
}

/// Was das Fenster von der App möchte.
pub enum Aktion {
    Wechseln(Option<usize>),
    /// Neues Profil mit den jetzigen Werten anlegen.
    Anlegen,
}

/// Was das Fenster zum Anzeigen braucht.
pub struct Fensterdaten {
    /// Layouts zur Wahl: (Name, Anzeigename).
    pub layouts: Vec<(String, String)>,
    /// Perspektiven der gezeigten Fahrt.
    pub rollen: Vec<Rolle>,
    /// Kameraart der eingelesenen Aufnahmen.
    pub art: Option<&'static str>,
    /// Kamerauhr der eingelesenen Aufnahmen gegenüber der GPS-Zeit.
    pub uhr: Option<dp_bibliothek::zeit::Uhrvergleich>,
}

pub fn art_text(tr: &Uebersetzer, art: &str) -> String {
    match art {
        "tesla" => "Tesla".into(),
        "blackvue" => "BlackVue".into(),
        "novatek" => tr.t("Novatek (Viofo u. a.)").to_owned(),
        "" => tr.t("nicht automatisch").to_owned(),
        dp_bibliothek::filter::ANDERE => tr.t("andere Kameras").to_owned(),
        a => a.to_owned(),
    }
}

/// Fenster „Profile“: aktives Profil wählen, anlegen, löschen und bearbeiten.
pub fn fenster(
    ctx: &egui::Context,
    tr: &Uebersetzer,
    offen: &mut bool,
    e: &mut Einstellungen,
    name_entwurf: &mut Option<(usize, String)>,
    d: &Fensterdaten,
) -> Option<Aktion> {
    let mut aktion = None;
    egui::Window::new(tr.t("Profile"))
        .open(offen)
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .default_height(470.0)
        .vscroll(true)
        .max_height((ctx.content_rect().height() - 80.0).max(200.0))
        .show(ctx, |ui| {
            ui.label(
                RichText::new(tr.t("Ein Profil je Fahrzeug oder Kameraset: Namen der Perspektiven, Standardlayout, Ausrichtung und Versatz, Zeitzone und Einheit."))
                    .weak(),
            );
            let jetzt = aktiv(e);
            ui.horizontal(|ui| {
                ui.label(tr.t("Aktives Profil"));
                let mut wahl = jetzt;
                egui::ComboBox::from_id_salt("aktives_profil")
                    .selected_text(jetzt.map_or_else(|| tr.t("ohne Profil").to_owned(), |i| e.profile[i].name.clone()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut wahl, None, tr.t("ohne Profil"));
                        for (i, p) in e.profile.iter().enumerate() {
                            ui.selectable_value(&mut wahl, Some(i), &p.name);
                        }
                    });
                if wahl != jetzt {
                    aktion = Some(Aktion::Wechseln(wahl));
                }
                if ui.button(tr.t("Neues Profil")).on_hover_text(tr.t("Mit den jetzigen Einstellungen anlegen")).clicked() {
                    aktion = Some(Aktion::Anlegen);
                }
            });
            let Some(i) = jetzt else {
                if e.profile.is_empty() {
                    ui.label(RichText::new(tr.t("Noch keine Profile.")).weak());
                }
                return;
            };
            ui.separator();
            egui::Grid::new("profil").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr.t("Name"));
                let entwurf = name_entwurf.get_or_insert_with(|| (i, e.profile[i].name.clone()));
                if entwurf.0 != i {
                    *entwurf = (i, e.profile[i].name.clone());
                }
                let r = ui.text_edit_singleline(&mut entwurf.1);
                if r.lost_focus() && !umbenennen(e, i, &entwurf.1) {
                    entwurf.1 = e.profile[i].name.clone();
                }
                ui.end_row();
                let p = &mut e.profile[i];
                ui.label(tr.t("Kameramodell"));
                ui.add(egui::TextEdit::singleline(&mut p.kamera).hint_text(tr.t("z. B. Viofo A229 Pro")));
                ui.end_row();
                ui.label(tr.t("Erkennen an der Kamera"));
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("profil_art").selected_text(art_text(tr, &p.kameraart)).show_ui(
                        ui,
                        |ui| {
                            for a in std::iter::once("").chain(KAMERAARTEN) {
                                ui.selectable_value(&mut p.kameraart, a.to_owned(), art_text(tr, a));
                            }
                        },
                    );
                    if let Some(a) = d.art {
                        ui.label(RichText::new(tr.tf("eingelesen: {a}", &[("a", art_text(tr, a))])).weak().small());
                    }
                });
                ui.end_row();
                ui.label(tr.t("Speicherkarte"));
                ui.add(egui::TextEdit::singleline(&mut p.karte).hint_text(tr.t("Name des Datenträgers")))
                    .on_hover_text(tr.t("Steckt eine Karte mit diesem Namen, gilt dieses Profil – vor der Kameraart."));
                ui.end_row();
                ui.label(tr.t("Standardlayout"));
                let name = d.layouts.iter().find(|(n, _)| *n == p.layout).map(|(_, a)| a.clone());
                egui::ComboBox::from_id_salt("profil_layout")
                    .selected_text(name.unwrap_or_else(|| tr.t("unverändert").to_owned()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut p.layout, String::new(), tr.t("unverändert"));
                        for (n, a) in &d.layouts {
                            ui.selectable_value(&mut p.layout, n.clone(), a);
                        }
                    });
                ui.end_row();
                ui.label(tr.t("Zeitzone der Kamera"));
                ui.horizontal(|ui| {
                    let mut bekannt = p.zeitzone_min.is_some();
                    if ui.checkbox(&mut bekannt, "").on_hover_text(tr.t("Uhrzeit der Kamera gegenüber UTC")).changed() {
                        p.zeitzone_min = bekannt.then_some(60);
                    }
                    if let Some(z) = &mut p.zeitzone_min {
                        let mut h = f64::from(*z) / 60.0;
                        if ui
                            .add(
                                egui::DragValue::new(&mut h)
                                    .range(-12.0..=14.0)
                                    .speed(0.25)
                                    .custom_formatter(|h, _| zeitzone_text((h * 60.0).round() as i32)),
                            )
                            .changed()
                        {
                            *z = ((h * 4.0).round() * 15.0) as i32;
                        }
                    } else {
                        ui.label(RichText::new(tr.t("unbekannt")).weak());
                    }
                    // Vorschlag aus der GPS-Zeit der eingelesenen Aufnahmen (L-19)
                    if let Some(u) = d.uhr {
                        let hinweis = tr.tn(
                            "Kamerazeit der eingelesenen Aufnahmen verglichen mit der GPS-Zeit ({n} Datei)",
                            "Kamerazeit der eingelesenen Aufnahmen verglichen mit der GPS-Zeit ({n} Dateien)",
                            u.dateien,
                        );
                        ui.label(
                            RichText::new(tr.tf("laut GPS: {z}", &[("z", zeitzone_text(u.zeitzone_min))])).weak(),
                        )
                        .on_hover_text(&hinweis);
                        if p.zeitzone_min != Some(u.zeitzone_min)
                            && ui.small_button(tr.t("Zeitzone übernehmen")).on_hover_text(hinweis).clicked()
                        {
                            p.zeitzone_min = Some(u.zeitzone_min);
                        }
                    }
                });
                ui.end_row();
                if let Some(u) = d.uhr.filter(|u| u.abweichung_s.abs() >= GANG_HINWEIS_S) {
                    ui.label("");
                    let s = u.abweichung_s.abs().round().to_string();
                    let text = if u.abweichung_s > 0.0 {
                        tr.tf("Die Kamerauhr geht etwa {s} s vor.", &[("s", s)])
                    } else {
                        tr.tf("Die Kamerauhr geht etwa {s} s nach.", &[("s", s)])
                    };
                    ui.label(RichText::new(text).weak().small())
                        .on_hover_text(tr.t("Am besten in der Kamera stellen oder die GPS-Zeit übernehmen lassen."));
                    ui.end_row();
                }
                ui.label(tr.t("Tempo in"));
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut e.meilen, false, "km/h");
                    ui.selectable_value(&mut e.meilen, true, "mph");
                });
                ui.end_row();
            });
            ui.add_space(6.0);
            ui.label(RichText::new(tr.t("Perspektiven")).strong());
            let mut rollen: Vec<Rolle> = d.rollen.clone();
            for r in e.perspektiven.keys().chain(e.ausrichtung.keys()).filter_map(|n| Rolle::aus_name(n)) {
                if !rollen.contains(&r) {
                    rollen.push(r);
                }
            }
            if rollen.is_empty() {
                ui.label(RichText::new(tr.t("Erst eine Fahrt öffnen.")).weak());
            }
            egui::Grid::new("profil_perspektiven").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                for r in rollen {
                    ui.label(tr.t(r.name()));
                    let mut n = e.perspektiven.get(r.name()).cloned().unwrap_or_default();
                    if ui.add_sized([150.0, 20.0], egui::TextEdit::singleline(&mut n).hint_text(tr.t(r.name()))).changed() {
                        if n.trim().is_empty() {
                            e.perspektiven.remove(r.name());
                        } else {
                            e.perspektiven.insert(r.name().to_owned(), n);
                        }
                    }
                    ui.label(RichText::new(ausrichtung_text(tr, e.ausrichtung.get(r.name()))).weak().small());
                    ui.end_row();
                }
            });
            ui.label(
                RichText::new(tr.t("Spiegeln, Drehen und Zeitversatz stellst du im Menü der Perspektive ein; sie gehören zum aktiven Profil."))
                    .weak()
                    .small(),
            );
            ui.add_space(6.0);
            if ui.button(tr.t("Profil löschen")).clicked() {
                loeschen(e, i);
                *name_entwurf = None;
            }
        });
    aktion
}

/// Kurzfassung der Ausrichtung einer Perspektive, z. B. „gespiegelt · 90° · +0,20 s“.
fn ausrichtung_text(tr: &Uebersetzer, a: Option<&Ausrichtung>) -> String {
    let Some(a) = a else { return String::new() };
    let mut teile = Vec::new();
    if a.spiegeln {
        teile.push(tr.t("gespiegelt").to_owned());
    }
    if a.drehung % 4 != 0 {
        teile.push(format!("{}°", u32::from(a.drehung % 4) * 90));
    }
    if a.versatz_ms != 0 {
        let v = f64::from(a.versatz_ms) / 1000.0;
        teile.push(format!("{}{} s", if v > 0.0 { "+" } else { "" }, tr.zahl(v, 2)));
    }
    teile.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, art: &str, karte: &str) -> Profil {
        Profil { name: name.into(), kameraart: art.into(), karte: karte.into(), ..Default::default() }
    }

    #[test]
    fn erkennen_nach_karte_und_art() {
        let pr = [p("Golf", "novatek", "A229 PRO"), p("Model 3", "tesla", ""), p("Anhänger", "novatek", "")];
        // Karte geht vor
        assert_eq!(erkennen(&pr, None, Some("a229 pro"), Some("novatek")), Some(0));
        // unbekannte Karte: nur Profile ohne Kartenkennung
        assert_eq!(erkennen(&pr, None, Some("NO NAME"), Some("novatek")), Some(2));
        // ohne Karte: erstes passendes, das aktive bleibt
        assert_eq!(erkennen(&pr, None, None, Some("novatek")), Some(0));
        assert_eq!(erkennen(&pr, Some("Anhänger"), None, Some("novatek")), Some(2));
        assert_eq!(erkennen(&pr, Some("Golf"), None, Some("tesla")), Some(1));
        assert_eq!(erkennen(&pr, None, None, None), None);
        assert_eq!(erkennen(&pr, None, Some("X"), None), None);
    }

    #[test]
    fn wechseln_sichert_und_laedt() {
        let mut e = Einstellungen::default();
        e.ausrichtung.insert("Heck".into(), Ausrichtung { spiegeln: true, ..Default::default() });
        let golf = anlegen(&mut e, "Golf", Some("novatek"));
        assert_eq!(e.profil.as_deref(), Some("Golf"));
        assert!(e.profile[golf].ausrichtung["Heck"].spiegeln);
        // zweites Profil: übernimmt die Werte, eigener Name
        let zwei = anlegen(&mut e, "Golf", None);
        assert_eq!(e.profile[zwei].name, "Golf 2");
        e.meilen = true;
        e.perspektiven.insert("Heck".into(), "Anhänger".into());
        e.profile[golf].layout = "raster".into();
        assert_eq!(wechseln(&mut e, Some(golf)).as_deref(), Some("raster"));
        assert!(!e.meilen);
        assert!(e.perspektiven.is_empty());
        // „Golf 2“ hat seine Werte behalten
        assert!(e.profile[zwei].meilen);
        assert_eq!(e.profile[zwei].perspektiven["Heck"], "Anhänger");
        assert_eq!(wechseln(&mut e, Some(zwei)), None);
        assert!(e.meilen);
        // umbenennen folgt, löschen setzt zurück
        assert!(umbenennen(&mut e, zwei, "Bus"));
        assert!(!umbenennen(&mut e, zwei, "Golf"));
        assert_eq!(e.profil.as_deref(), Some("Bus"));
        loeschen(&mut e, zwei);
        assert_eq!((e.profil.as_deref(), e.profile.len(), e.meilen), (None, 1, true));
    }

    #[test]
    fn kennung_und_zeit() {
        assert_eq!(kartenkennung(Path::new("/media/nutzer/A229 PRO")).as_deref(), Some("A229 PRO"));
        assert_eq!(kartenkennung(Path::new("/")), None);
        assert_eq!(zeitzone_text(60), "UTC+1");
        assert_eq!(zeitzone_text(-210), "UTC-3:30");
        assert_eq!(zeitzone_text(0), "UTC");
        let t = dp_bibliothek::zeit::tag_aus_datum(2026, 3, 14) as f64 * 86_400.0 + 9.0 * 3600.0 + 20.0 * 60.0;
        assert_eq!(utc_iso(t, 60), "2026-03-14T08:20:00Z");
        assert_eq!(utc_iso(t, -300), "2026-03-14T14:20:00Z");
    }

    #[test]
    fn werte_fuer_die_einsendung() {
        let mut e = Einstellungen::default();
        assert!(vorlagenwerte(&e, 0.0).is_empty());
        let i = anlegen(&mut e, "Kombi", None);
        e.profile[i].kamera = "A229".into();
        assert_eq!(vorlagenwerte(&e, 0.0).len(), 2);
        e.profile[i].zeitzone_min = Some(120);
        let w = vorlagenwerte(&e, 7200.0);
        assert_eq!((w["profil"].as_str(), w["zeitzone"].as_str()), ("Kombi", "UTC+2"));
        assert_eq!(w["zeit_utc"], "1970-01-01T00:00:00Z");
    }

    #[test]
    fn kameraart_aus_den_clips() {
        let mut b = dp_bibliothek::demo();
        assert_eq!(kameraart(&b), None);
        for c in &mut b.clips {
            c.analyse.telemetrie_quelle = Some("novatek".into());
        }
        b.clips[0].einordnung.merkmal = "tesla:SavedClips".into();
        assert_eq!(kameraart(&b), Some("novatek"));
        // BlackVue am Dateinamen
        let mut b = dp_bibliothek::demo();
        for (i, c) in b.clips.iter_mut().enumerate() {
            c.quelle = dp_bibliothek::Quelle::Datei(format!("/karte/Record/20261127_16141{i}_NF.mp4").into());
        }
        assert_eq!(kameraart(&b), Some("blackvue"));
    }
}
