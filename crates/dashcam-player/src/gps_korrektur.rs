//! GPS-Spur: Herkunft zeigen (L-5.4), Bereinigung nachvollziehbar machen (L-5.5) und von Hand korrigieren (L-5.6).
//!
//! Korrekturen gelten je Datei (Schlüssel: Inhalts-Fingerabdruck, [`dp_bibliothek::korrektur_schluessel`]) und
//! liegen im Datenordner (`gps-korrekturen.json`) – nie neben den Videos. Eingestellt wird je Fahrt; beim
//! Übernehmen bekommt jede Datei der Fahrt ihren Teil, danach wird neu eingelesen.

use dc_spur::spur::{Hinweis, Korrektur};
use dp_bibliothek::{Bibliothek, Fahrt, Teil};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct Korrekturen {
    pub alle: BTreeMap<String, Korrektur>,
    pfad: Option<PathBuf>,
}

impl Korrekturen {
    pub fn pfad() -> Option<PathBuf> {
        crate::pfade::daten().map(|d| d.join("gps-korrekturen.json"))
    }

    /// Lesen; ohne Datei leer. `pfad = None`: nur im Speicher.
    pub fn laden(pfad: Option<PathBuf>) -> Self {
        let alle = pfad
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { alle, pfad }
    }

    fn speichern(&self) -> Result<(), String> {
        let Some(p) = &self.pfad else { return Ok(()) };
        schreiben(p, &self.alle).map_err(|e| format!("{}: {e}", p.display()))
    }
}

fn schreiben(p: &Path, alle: &BTreeMap<String, Korrektur>) -> std::io::Result<()> {
    if let Some(o) = p.parent() {
        std::fs::create_dir_all(o)?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(alle).expect("serialisierbar"))?;
    std::fs::rename(tmp, p)
}

/// Alle Teile einer Fahrt mit ihrem Korrektur-Schlüssel (Dateien ohne Fingerabdruck fehlen).
fn teile<'a>(bib: &'a Bibliothek, f: &'a Fahrt) -> impl Iterator<Item = (&'a Teil, String)> + 'a {
    f.spuren
        .iter()
        .flat_map(|s| &s.teile)
        .filter_map(|t| Some((t, dp_bibliothek::korrektur_schluessel(bib.clips[t.clip].inhalt?))))
}

/// Herkunft der Spur einer Fahrt: genutzte Quellen und was die Bereinigung getan hat – übersetzt.
#[derive(Debug, Default, PartialEq)]
pub struct Herkunft {
    pub quellen: Vec<String>,
    pub hinweise: Vec<String>,
    pub von_hand: bool,
}

pub fn quelle_text(tr: &Uebersetzer, q: &str) -> String {
    match q {
        "tesla-sei" => tr.t("eingebettet (Tesla)").to_owned(),
        "novatek" => tr.t("eingebettet (Novatek)").to_owned(),
        "ocr" => tr.t("aus der Einblendung (OCR)").to_owned(),
        "begleitdatei" => tr.t("Begleitdatei").to_owned(),
        anders => anders.to_owned(),
    }
}

fn einheit_text(tr: &Uebersetzer, e: dc_spur::einheit::Einheit) -> String {
    tr.t(e.name()).to_owned()
}

pub fn herkunft(tr: &Uebersetzer, bib: &Bibliothek, f: &Fahrt) -> Herkunft {
    let mut h = Herkunft::default();
    let (mut meer, mut gesprungen, mut verworfen, mut tempo) = (0, 0, 0, 0);
    let mut weitere: Vec<String> = Vec::new();
    for t in f.spuren.iter().flat_map(|s| &s.teile) {
        let a = &bib.clips[t.clip].analyse;
        let Some(s) = a.spur.as_ref().filter(|s| !s.punkte.is_empty()) else { continue };
        let q = quelle_text(tr, a.telemetrie_quelle.as_deref().unwrap_or(&s.quelle));
        if !h.quellen.contains(&q) {
            h.quellen.push(q);
        }
        tempo += s.spruenge.len();
        for x in &s.hinweise {
            let text = match x {
                Hinweis::PositionenImMeer { anzahl } => {
                    meer += anzahl;
                    continue;
                }
                Hinweis::PositionenGesprungen { anzahl } => {
                    gesprungen += anzahl;
                    continue;
                }
                Hinweis::PositionenVonHandVerworfen { anzahl } => {
                    verworfen += anzahl;
                    continue;
                }
                Hinweis::VonHandKorrigiert => {
                    h.von_hand = true;
                    continue;
                }
                Hinweis::Einheit { einheit, herkunft, datei } => {
                    use dc_spur::spur::EinheitHerkunft as H;
                    let wie = match herkunft {
                        H::Erkannt => tr.t("aus den Positionen erkannt"),
                        H::LautDatei => tr.t("laut Datei"),
                        H::Standard => tr.t("angenommen"),
                    };
                    let mut t =
                        tr.tf("Tempo-Einheit {e} ({wie})", &[("e", einheit_text(tr, *einheit)), ("wie", wie.into())]);
                    if let Some(d) = datei.filter(|d| d != einheit) {
                        t.push_str(&format!(" – {}", tr.tf("die Datei sagt {e}", &[("e", einheit_text(tr, d))])));
                    }
                    t
                }
                Hinweis::EinheitVonHand { neu, alt } => tr.tf(
                    "Tempo-Einheit von Hand: {neu} statt {alt}",
                    &[("alt", einheit_text(tr, *alt)), ("neu", einheit_text(tr, *neu))],
                ),
                Hinweis::VonHandSkaliert { faktor } => tr.tf("Tempo von Hand mal {f}", &[("f", tr.zahl(*faktor, 3))]),
                Hinweis::Versatz { ms } => tr.tf("Versatz zum Bild {s} s", &[("s", tr.zahl(*ms as f64 / 1000.0, 1))]),
                Hinweis::TeslaBildgenau => tr.t("bildgenau zum Video (Tesla)").to_owned(),
            };
            if !weitere.contains(&text) {
                weitere.push(text);
            }
        }
    }
    h.hinweise = weitere;
    for (n, einzahl, mehrzahl) in [
        (meer, "{n} Position im Meer verworfen", "{n} Positionen im Meer verworfen"),
        (gesprungen, "{n} springende Position verworfen", "{n} springende Positionen verworfen"),
        (verworfen, "{n} Position von Hand verworfen", "{n} Positionen von Hand verworfen"),
        (tempo, "{n} Tempo-Sprung entfernt", "{n} Tempo-Sprünge entfernt"),
    ] {
        if n > 0 {
            h.hinweise.push(tr.tn(einzahl, mehrzahl, n));
        }
    }
    h
}

/// Einstellungen von Hand für eine Fahrt.
pub struct Dialog {
    /// Fahrtbeginn – der Dialog gehört zu dieser Fahrt.
    pub fahrt_start: f64,
    pub offen: bool,
    einheit: Option<String>,
    faktor: f64,
    versatz_s: f64,
    /// Versatz, der beim Öffnen galt: die Spur der Fahrt ist damit schon verschoben.
    alter_versatz_s: f64,
    /// Positionen verwerfen: Bereiche in Fahrtzeit vor dem Versatz (s).
    bereiche: Vec<(f64, f64)>,
}

impl Dialog {
    pub fn neu(bib: &Bibliothek, f: &Fahrt, k: &Korrekturen) -> Self {
        let mut d = Self {
            fahrt_start: f.start_s,
            offen: true,
            einheit: None,
            faktor: 1.0,
            versatz_s: 0.0,
            alter_versatz_s: 0.0,
            bereiche: Vec::new(),
        };
        let mut erste = true;
        for (t, schluessel) in teile(bib, f) {
            let Some(kor) = k.alle.get(&schluessel) else { continue };
            if erste {
                d.einheit = kor.einheit.clone();
                d.faktor = kor.faktor.unwrap_or(1.0);
                d.versatz_s = kor.versatz_ms.unwrap_or(0) as f64 / 1000.0;
                d.alter_versatz_s = d.versatz_s;
                erste = false;
            }
            for &(a, b) in &kor.positionen_verwerfen {
                d.bereiche.push((t.start_s + a as f64 / 1000.0, t.start_s + b as f64 / 1000.0));
            }
        }
        d.bereiche = zusammenfassen(std::mem::take(&mut d.bereiche));
        d
    }

    /// Fenster zeigen. `true` = übernommen (neu einlesen).
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        bib: &Bibliothek,
        f: &Fahrt,
        marken: (Option<f64>, Option<f64>),
        korrekturen: &mut Korrekturen,
    ) -> Result<bool, String> {
        let mut offen = self.offen;
        let mut aktion = None;
        egui::Window::new(tr.t("GPS korrigieren"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                let h = herkunft(tr, bib, f);
                ui.label(tr.tf(
                    "Quelle: {q}",
                    &[("q", if h.quellen.is_empty() { tr.t("keine").to_owned() } else { h.quellen.join(", ") })],
                ));
                if h.hinweise.is_empty() {
                    ui.label(RichText::new(tr.t("Die Bereinigung hat nichts geändert.")).weak());
                }
                for x in &h.hinweise {
                    ui.label(RichText::new(format!("· {x}")).weak());
                }
                ui.separator();
                egui::Grid::new("gps_korrektur").num_columns(2).show(ui, |ui| {
                    ui.label(tr.t("Tempo-Einheit"));
                    let gewaehlt =
                        self.einheit.as_deref().map_or_else(|| tr.t("wie erkannt").to_owned(), |e| tr.t(e).to_owned());
                    egui::ComboBox::from_id_salt("gps_einheit").selected_text(gewaehlt).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.einheit, None, tr.t("wie erkannt"));
                        for e in dc_spur::einheit::Einheit::ALLE {
                            ui.selectable_value(&mut self.einheit, Some(e.name().to_owned()), tr.t(e.name()));
                        }
                    });
                    ui.end_row();
                    ui.label(tr.t("Tempo mal"));
                    ui.add(egui::DragValue::new(&mut self.faktor).range(0.1..=10.0).speed(0.01).max_decimals(3))
                        .on_hover_text(tr.t("Zeigt der Tacho z. B. 50, die Spur aber 55: 50/55 = 0,909"));
                    ui.end_row();
                    ui.label(tr.t("Versatz zum Bild"));
                    ui.add(egui::DragValue::new(&mut self.versatz_s).range(-30.0..=30.0).speed(0.05).suffix(" s"))
                        .on_hover_text(
                            tr.t("Positiv: die GPS-Werte kommen später als das Bild und werden nach vorn gezogen."),
                        );
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.label(tr.t("Positionen verwerfen (falsche Orte; das Tempo bleibt)"));
                let mut weg = None;
                for (i, &(a, b)) in self.bereiche.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (a, b) = (a - self.alter_versatz_s, b - self.alter_versatz_s);
                        ui.label(format!("{} – {}", tr.dauer(a.max(0.0)), tr.dauer(b.max(0.0))));
                        if ui.small_button(tr.t("Entfernen")).clicked() {
                            weg = Some(i);
                        }
                    });
                }
                if let Some(i) = weg {
                    self.bereiche.remove(i);
                }
                let bereich = match marken {
                    (Some(a), Some(b)) if b > a => Some((a, b)),
                    _ => None,
                };
                if ui
                    .add_enabled(bereich.is_some(), egui::Button::new(tr.t("Von In bis Out verwerfen")))
                    .on_disabled_hover_text(tr.t("Erst In und Out in der Zeitleiste setzen."))
                    .clicked()
                    && let Some((a, b)) = bereich
                {
                    self.bereiche.push((a + self.alter_versatz_s, b + self.alter_versatz_s));
                    self.bereiche = zusammenfassen(std::mem::take(&mut self.bereiche));
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr.t("Anwenden")).on_hover_text(tr.t("Speichert und liest neu ein.")).clicked() {
                        aktion = Some(false);
                    }
                    if ui.button(tr.t("Alles zurücksetzen")).clicked() {
                        aktion = Some(true);
                    }
                });
            });
        self.offen = offen;
        let Some(zuruecksetzen) = aktion else { return Ok(false) };
        if zuruecksetzen {
            *self = Self { offen: true, ..Self::neu(bib, f, &Korrekturen::default()) };
        }
        self.anwenden(bib, f, korrekturen);
        self.offen = false;
        korrekturen.speichern().map(|()| true)
    }

    /// Je Datei der Fahrt die Korrektur setzen (leer: entfernen); Punkte von anderer Hand bleiben.
    fn anwenden(&self, bib: &Bibliothek, f: &Fahrt, korrekturen: &mut Korrekturen) {
        let versatz_ms = (self.versatz_s * 1000.0).round() as i64;
        let rand = self.versatz_s.abs() + 1.0;
        for (t, schluessel) in teile(bib, f) {
            let mut k = korrekturen.alle.get(&schluessel).cloned().unwrap_or_default();
            k.einheit = self.einheit.clone();
            k.faktor = ((self.faktor - 1.0).abs() > 1e-6).then_some(self.faktor);
            k.versatz_ms = (versatz_ms != 0).then_some(versatz_ms);
            k.positionen_verwerfen = self
                .bereiche
                .iter()
                .filter(|&&(a, b)| b > t.start_s - rand && a < t.start_s + t.dauer_s + rand)
                .map(|&(a, b)| (((a - t.start_s) * 1000.0).round() as i64, ((b - t.start_s) * 1000.0).round() as i64))
                .collect();
            if k.ist_leer() && k.punkte.is_empty() && k.bereiche.is_empty() {
                korrekturen.alle.remove(&schluessel);
            } else {
                korrekturen.alle.insert(schluessel, k);
            }
        }
    }
}

/// Bereiche sortieren und überlappende (oder fast anstoßende) zusammenlegen.
fn zusammenfassen(mut b: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    b.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut aus: Vec<(f64, f64)> = Vec::new();
    for (a, e) in b {
        match aus.last_mut() {
            Some(l) if a <= l.1 + 0.6 => l.1 = l.1.max(e),
            _ => aus.push((a, e)),
        }
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bereiche_zusammenfassen() {
        assert_eq!(zusammenfassen(vec![(5.0, 8.0), (0.0, 2.0), (1.5, 3.0), (8.5, 9.0)]), [(0.0, 3.0), (5.0, 9.0)]);
    }

    /// Fahrt aus zwei Dateien: Bereich über die Grenze landet anteilig in beiden, Zurücksetzen entfernt alles.
    #[test]
    fn je_datei_anwenden_und_wieder_lesen() {
        let mut bib = dp_bibliothek::demo();
        for (i, c) in bib.clips.iter_mut().enumerate() {
            c.inhalt = Some(100 + i as u64);
        }
        let f = bib.fahrten[0].clone();
        let mut k = Korrekturen::default();
        let mut d = Dialog::neu(&bib, &f, &k);
        d.versatz_s = 1.5;
        d.einheit = Some("mph".into());
        d.bereiche = vec![(10.0, 20.0)];
        d.anwenden(&bib, &f, &mut k);
        let anzahl = teile(&bib, &f).count();
        assert_eq!(k.alle.len(), anzahl);
        let (t, s) = teile(&bib, &f).next().unwrap();
        let kor = &k.alle[&s];
        assert_eq!(kor.versatz_ms, Some(1500));
        assert_eq!(
            kor.positionen_verwerfen,
            [(((10.0 - t.start_s) * 1000.0) as i64, ((20.0 - t.start_s) * 1000.0) as i64)]
        );
        // wieder öffnen: dieselben Werte
        let d2 = Dialog::neu(&bib, &f, &k);
        assert_eq!((d2.versatz_s, d2.alter_versatz_s, d2.einheit.as_deref()), (1.5, 1.5, Some("mph")));
        assert_eq!(d2.bereiche, [(10.0, 20.0)]);
        // zurücksetzen
        let leer = Dialog::neu(&bib, &f, &Korrekturen::default());
        leer.anwenden(&bib, &f, &mut k);
        assert!(k.alle.is_empty());
    }
}
