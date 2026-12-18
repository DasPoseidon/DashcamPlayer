//! Ordner-Ablauf: gesicherte Aufnahmen („Ungesichtet“) sichten und schneiden, Clips (Ziel der Zuschnitte) aus dem
//! Player in andere Programme ziehen und danach nach „Eingesendet/<Kanal>“ verschieben. Originale und verworfene
//! Aufnahmen gehen in den Papierkorb des Systems.
//!
//! Dateien bewegt der Player nur, wenn das in den Einstellungen ausdrücklich erlaubt ist, nur auf Klick und nach
//! Rückfrage – und nur zwischen den Ordnern, die der Nutzer selbst gewählt hat.

use crate::einstellungen::Einstellungen;
use crate::herausziehen::{self, Meldung, Ziehfenster};
use crate::texte;
use dp_bibliothek::{Bibliothek, Quelle};
use dp_l10n::Uebersetzer;
use egui::{Color32, RichText};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------------------------------------------
// Dateien

/// Die Datei und ihre Begleitdatei (`.gps.json`), falls vorhanden.
/// Dateien eines Ordners (ohne versteckte und ohne Begleitdateien), nach Namen sortiert; `tief`: mit Unterordnern.
pub fn dateien(ordner: &Path, tief: bool) -> Vec<PathBuf> {
    let mut aus = Vec::new();
    let Ok(lesen) = std::fs::read_dir(ordner) else { return aus };
    for e in lesen.filter_map(Result::ok) {
        let p = e.path();
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        if p.is_dir() {
            if tief {
                aus.extend(dateien(&p, true));
            }
        } else if !p.to_string_lossy().ends_with(dc_begleit::ENDUNG) {
            aus.push(p);
        }
    }
    aus.sort_by(|a, b| dc_heuristik::natuerlich::vergleichen(&a.to_string_lossy(), &b.to_string_lossy()));
    aus
}

/// Kanäle in „Eingesendet“: die Namen der Unterordner.
pub fn kanaele(eingesendet: &Path) -> Vec<String> {
    let mut k: Vec<String> = std::fs::read_dir(eingesendet)
        .map(|l| {
            l.filter_map(Result::ok)
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    k.sort_by(|a, b| dc_heuristik::natuerlich::vergleichen(a, b));
    k
}

/// Taugt `name` als Ordnername eines Kanals (kein Pfad, nichts Störendes)?
pub fn kanal_gueltig(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n != "." && n != ".." && !n.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
}

/// Freier Name im Ordner: `name`, sonst `stamm_2.endung` …
fn frei(ordner: &Path, name: &str) -> PathBuf {
    let p = ordner.join(name);
    if !p.exists() {
        return p;
    }
    let (stamm, endung) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (2..).map(|i| ordner.join(format!("{stamm}_{i}{endung}"))).find(|p| !p.exists()).expect("freier Name")
}

/// Eine Datei verschieben (umbenennen, über Laufwerke hinweg kopieren und Original löschen).
fn eine_verschieben(von: &Path, nach: &Path) -> std::io::Result<()> {
    if std::fs::rename(von, nach).is_ok() {
        return Ok(());
    }
    std::fs::copy(von, nach)?;
    let gleich = std::fs::metadata(von)?.len() == std::fs::metadata(nach)?.len();
    if !gleich {
        let _ = std::fs::remove_file(nach);
        return Err(std::io::Error::other("Kopie unvollständig"));
    }
    std::fs::remove_file(von)
}

/// Dateien samt Begleitdatei in den Ordner `ziel` verschieben (wird angelegt); vorhandene Namen bleiben unberührt.
/// Ergebnis: die neuen Pfade der Dateien.
pub fn verschieben(dateien: &[PathBuf], ziel: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(ziel).map_err(|e| format!("{}: {e}", ziel.display()))?;
    let mut neu = Vec::new();
    for d in dateien {
        let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let nach = frei(ziel, &name);
        eine_verschieben(d, &nach).map_err(|e| format!("{}: {e}", d.display()))?;
        let b = dc_begleit::pfad_fuer(d);
        if b.is_file() {
            let _ = eine_verschieben(&b, &dc_begleit::pfad_fuer(&nach));
        }
        neu.push(nach);
    }
    Ok(neu)
}

/// Dateien samt Begleitdatei in den Papierkorb des Systems legen.
pub fn papierkorb(dateien: &[PathBuf]) -> Result<(), String> {
    // unter Windows hält ein eben beendeter Dekoder die Datei evtl. noch kurz offen („in use by another process“):
    // dann einige Male erneut versuchen, je nur mit dem, was noch da ist
    let bis = std::time::Instant::now() + std::time::Duration::from_secs(if cfg!(windows) { 4 } else { 0 });
    loop {
        let alle: Vec<PathBuf> =
            dateien.iter().flat_map(|d| [d.clone(), dc_begleit::pfad_fuer(d)]).filter(|d| d.is_file()).collect();
        if alle.is_empty() {
            return Ok(());
        }
        #[cfg(not(target_os = "android"))]
        match trash::delete_all(&alle) {
            Ok(()) => return Ok(()),
            Err(_) if std::time::Instant::now() < bis => std::thread::sleep(std::time::Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
        #[cfg(target_os = "android")]
        return Err("Kein Papierkorb auf diesem System".into());
    }
}

/// Dateien (Pfad, Rolle) einer Fahrt.
pub fn fahrt_dateien(bib: &Bibliothek, fahrt: usize) -> Vec<(dc_heuristik::Rolle, PathBuf)> {
    let Some(f) = bib.fahrten.get(fahrt) else { return Vec::new() };
    f.spuren
        .iter()
        .flat_map(|s| s.teile.iter().map(move |t| (s.rolle, t.clip)))
        .filter_map(|(r, c)| match &bib.clips[c].quelle {
            Quelle::Datei(p) | Quelle::NurTelemetrie(p) => Some((r, p.clone())),
            Quelle::Testbild { .. } => None,
        })
        .collect()
}

/// Liegt die Fahrt (ihre erste Datei) im Ordner?
pub fn fahrt_in(bib: &Bibliothek, fahrt: usize, ordner: &Path) -> bool {
    fahrt_dateien(bib, fahrt).first().is_some_and(|(_, p)| p.starts_with(ordner))
}

fn groesse(p: &Path) -> String {
    let b = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) as f64;
    if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else { format!("{:.0} MB", b / 1e6) }
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------
// Fenster

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reiter {
    Ungesichtet,
    Clips,
    Eingesendet,
}

/// Was nach Rückfrage geschieht.
enum Rueckfrage {
    /// Dateien (mit Auswahl) in den Papierkorb.
    Papierkorb(Vec<(String, PathBuf, bool)>),
    /// Clips nach „Eingesendet/<Kanal>“.
    Eingesendet(Vec<PathBuf>, String),
    /// Aus „Eingesendet“ zurück zu den Clips.
    Zurueck(Vec<PathBuf>),
}

/// Wunsch an die App.
pub enum Aktion {
    /// Fahrt öffnen.
    Oeffnen(usize),
    /// Dateien wurden bewegt – neu einlesen.
    Einlesen,
    /// Direkt aus dem Fenster ziehen (Windows, macOS – braucht das Fenster des Players).
    Ziehen(Vec<PathBuf>),
    /// Diese Dateien in den Papierkorb – macht der Player (er schließt vorher die Wiedergabe, wenn sie eine davon
    /// offen hat) und meldet das Ergebnis mit [`Fenster::papierkorb_fertig`].
    Papierkorb(Vec<PathBuf>),
}

pub struct Fenster {
    pub offen: bool,
    reiter: Reiter,
    clips: Vec<(PathBuf, bool)>,
    eingesendet: Vec<(String, Vec<PathBuf>)>,
    gelesen: Option<Instant>,
    kanal: String,
    rueckfrage: Option<Rueckfrage>,
    ziehfenster: Option<Ziehfenster>,
    /// Rückmeldung eines direkten Ziehens (Windows, macOS).
    pub direkt: Option<std::sync::mpsc::Receiver<Meldung>>,
    /// Zuletzt herausgezogene Clips – danach bietet das Fenster an, sie als eingesendet abzulegen.
    gezogen: Vec<PathBuf>,
    meldung: Option<(String, bool)>,
    /// Kanäle der Einsendung (Namen) als Vorschläge.
    bekannte_kanaele: Vec<String>,
}

impl Fenster {
    pub fn neu() -> Self {
        Self {
            offen: true,
            reiter: Reiter::Clips,
            clips: Vec::new(),
            eingesendet: Vec::new(),
            gelesen: None,
            kanal: String::new(),
            rueckfrage: None,
            ziehfenster: None,
            direkt: None,
            gezogen: Vec::new(),
            meldung: None,
            bekannte_kanaele: crate::einsenden::kanal_ordner()
                .map(|o| dp_einsendung::kanaele_laden(&o).0.into_iter().map(|k| k.name).collect())
                .unwrap_or_default(),
        }
    }

    /// Clips und Eingesendetes neu lesen (beim Öffnen, nach Änderungen, alle paar Sekunden).
    fn lesen(&mut self, e: &Einstellungen) {
        let gewaehlt: Vec<PathBuf> = self.clips.iter().filter(|(_, g)| *g).map(|(p, _)| p.clone()).collect();
        self.clips = e
            .zuschnitt_ziel
            .as_deref()
            .map(|o| dateien(o, e.ablauf.clips_unterordner))
            .unwrap_or_default()
            .into_iter()
            .filter(|p| e.ablauf.eingesendet.as_ref().is_none_or(|ein| !p.starts_with(ein)))
            .map(|p| {
                let g = gewaehlt.contains(&p);
                (p, g)
            })
            .collect();
        self.eingesendet = e
            .ablauf
            .eingesendet
            .as_deref()
            .map(|o| {
                let mut k: Vec<(String, Vec<PathBuf>)> =
                    kanaele(o).into_iter().map(|k| (k.clone(), dateien(&o.join(&k), true))).collect();
                if e.ablauf.eingesendet_unterordner {
                    k.retain(|(_, d)| !d.is_empty());
                }
                k
            })
            .unwrap_or_default();
        self.gelesen = Some(Instant::now());
    }

    fn rueckmeldungen(&mut self, tr: &Uebersetzer) {
        let mut ende = false;
        let ms: Vec<Meldung> = self
            .ziehfenster
            .iter()
            .flat_map(|z| z.rx.try_iter())
            .chain(self.direkt.iter().flat_map(|r| r.try_iter()))
            .collect();
        for m in ms {
            match m {
                Meldung::Abgelegt => {
                    self.meldung =
                        Some((tr.t("Abgelegt. Nach dem Hochladen als eingesendet ablegen:").to_owned(), false));
                    ende = true;
                }
                Meldung::Abgebrochen => {}
                Meldung::Geschlossen => ende = true,
                Meldung::Fehler(t) => {
                    self.meldung = Some((
                        format!("{}: {t}", tr.t("Herausziehen nicht möglich – den Clip im Dateimanager zeigen")),
                        true,
                    ));
                    ende = true;
                }
            }
        }
        if ende {
            self.ziehfenster = None;
            self.direkt = None;
        }
    }

    /// Zeichnet das Fenster.
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        e: &Einstellungen,
        bib: Option<&Bibliothek>,
    ) -> Vec<Aktion> {
        let mut aktionen = Vec::new();
        if self.gelesen.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.lesen(e);
        }
        self.rueckmeldungen(tr);
        if self.ziehfenster.is_some() || self.direkt.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let darf = e.ablauf.dateien_bewegen;
        let mut offen = self.offen;
        egui::Window::new(tr.t("Ablage"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_size([640.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (r, t) in [
                        (Reiter::Ungesichtet, tr.t("Ungesichtet")),
                        (Reiter::Clips, tr.t("Clips")),
                        (Reiter::Eingesendet, tr.t("Eingesendet")),
                    ] {
                        ui.selectable_value(&mut self.reiter, r, t);
                    }
                });
                ui.separator();
                if !darf {
                    ui.label(
                        RichText::new(tr.t(
                            "Verschieben und Papierkorb sind aus – in den Einstellungen unter „Ordner-Ablauf“ erlauben.",
                        ))
                        .weak()
                        .small(),
                    );
                }
                if let Some((t, fehler)) = &self.meldung {
                    let farbe = if *fehler { Color32::from_rgb(255, 107, 92) } else { Color32::from_rgb(61, 220, 132) };
                    ui.label(RichText::new(t).color(crate::farben::fb(ui, farbe)));
                }
                if let Some(r) = &mut self.rueckfrage {
                    let mut antwort = None;
                    rueckfrage_zeigen(ui, tr, r, &mut antwort);
                    match antwort {
                        Some(true) => match self.rueckfrage.take().expect("Rückfrage offen") {
                            Rueckfrage::Papierkorb(d) => aktionen.push(Aktion::Papierkorb(
                                d.into_iter().filter(|(_, _, g)| *g).map(|(_, p, _)| p).collect(),
                            )),
                            r => {
                                self.ausfuehren(r, e, tr);
                                aktionen.push(Aktion::Einlesen);
                                self.lesen(e);
                            }
                        },
                        Some(false) => self.rueckfrage = None,
                        None => {}
                    }
                    return;
                }
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| match self.reiter {
                    Reiter::Ungesichtet => self.reiter_ungesichtet(ui, tr, e, bib, darf, &mut aktionen),
                    Reiter::Clips => self.reiter_clips(ui, tr, e, darf, &mut aktionen),
                    Reiter::Eingesendet => self.reiter_eingesendet(ui, tr, e, darf),
                });
            });
        self.offen = offen;
        if !self.offen {
            self.ziehfenster = None;
        }
        aktionen
    }

    fn reiter_ungesichtet(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        e: &Einstellungen,
        bib: Option<&Bibliothek>,
        darf: bool,
        aktionen: &mut Vec<Aktion>,
    ) {
        let Some(ordner) = e.ablauf.ungesichtet.as_deref() else {
            ui.label(RichText::new(tr.t("Kein Ordner „Ungesichtet“ gewählt (Einstellungen, Ordner-Ablauf).")).weak());
            return;
        };
        ui.label(RichText::new(ordner.display().to_string()).weak().small());
        let Some(bib) = bib else { return };
        let fahrten: Vec<usize> = (0..bib.fahrten.len()).filter(|&i| fahrt_in(bib, i, ordner)).collect();
        if fahrten.is_empty() {
            ui.label(RichText::new(tr.t("Keine Aufnahmen – alles gesichtet.")).weak());
            return;
        }
        ui.label(tr.tn("{n} Aufnahme", "{n} Aufnahmen", fahrten.len()));
        egui::Grid::new("ablauf_ungesichtet").num_columns(4).striped(true).show(ui, |ui| {
            for i in fahrten {
                let f = &bib.fahrten[i];
                let d = fahrt_dateien(bib, i);
                ui.label(texte::uhrzeit(f.start_s));
                ui.label(format!("{} · {}", tr.dauer(f.dauer_s), tr.tn("{n} Datei", "{n} Dateien", d.len())));
                if ui.button(tr.t("Öffnen")).clicked() {
                    aktionen.push(Aktion::Oeffnen(i));
                }
                if ui
                    .add_enabled(darf, egui::Button::new(tr.t("Verwerfen …")))
                    .on_hover_text(tr.t("Ungeschnitten in den Papierkorb"))
                    .clicked()
                {
                    self.rueckfrage = Some(Rueckfrage::Papierkorb(
                        d.into_iter().map(|(r, p)| (texte::rolle(tr, r, &e.perspektiven), p, true)).collect(),
                    ));
                }
                ui.end_row();
            }
        });
    }

    fn reiter_clips(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        e: &Einstellungen,
        darf: bool,
        aktionen: &mut Vec<Aktion>,
    ) {
        let Some(ordner) = e.zuschnitt_ziel.as_deref() else {
            ui.label(RichText::new(tr.t("Kein Ordner für Clips gewählt (Ziel der Zuschnitte).")).weak());
            return;
        };
        ui.label(RichText::new(ordner.display().to_string()).weak().small());
        if self.clips.is_empty() {
            ui.label(RichText::new(tr.t("Keine Clips.")).weak());
        }
        let gewaehlt: Vec<PathBuf> = self.clips.iter().filter(|(_, g)| *g).map(|(p, _)| p.clone()).collect();
        // Aktionen für die Auswahl
        ui.horizontal_wrapped(|ui| {
            let text = if gewaehlt.is_empty() {
                tr.t("Clips wählen, dann:").to_owned()
            } else {
                tr.tn("{n} Clip gewählt:", "{n} Clips gewählt:", gewaehlt.len())
            };
            ui.label(text);
            let ziehen = ui
                .add_enabled(
                    !gewaehlt.is_empty() && self.ziehfenster.is_none(),
                    egui::Button::new(tr.t("Herausziehen")).sense(egui::Sense::click_and_drag()),
                )
                .on_hover_text(if herausziehen::DIREKT {
                    tr.t("Mit gedrückter Maustaste in ein anderes Programm ziehen, z. B. in ein Upload-Feld im Browser")
                } else {
                    tr.t("Öffnet ein kleines Fenster, aus dem die Clips in ein anderes Programm gezogen werden, z. B. in ein Upload-Feld im Browser")
                });
            if herausziehen::DIREKT {
                if ziehen.drag_started() {
                    self.gezogen = gewaehlt.clone();
                    aktionen.push(Aktion::Ziehen(gewaehlt.clone()));
                }
            } else if ziehen.clicked() {
                self.gezogen = gewaehlt.clone();
                self.meldung = None;
                self.ziehfenster = Some(herausziehen::fenster(
                    gewaehlt.clone(),
                    herausziehen::Texte {
                        titel: tr.t("Clips herausziehen").to_owned(),
                        hinweis: tr.t("Von hier in das Ziel ziehen:").to_owned(),
                    },
                    ui.ctx(),
                ));
            }
            if let Some(p) = gewaehlt.first()
                && ui.button(tr.t("Im Dateimanager zeigen")).clicked()
            {
                crate::dateimanager::zeigen(p);
            }
        });
        if self.ziehfenster.is_some() {
            ui.label(
                RichText::new(tr.t("Das Fenster „Clips herausziehen“ ist offen – die Clips von dort ziehen.")).weak(),
            );
        }
        // Als eingesendet ablegen
        ui.horizontal_wrapped(|ui| {
            ui.label(tr.t("Eingesendet an"));
            let mut vorschlaege: Vec<String> = e.ablauf.eingesendet.as_deref().map(kanaele).unwrap_or_default();
            for k in &self.bekannte_kanaele {
                if !vorschlaege.contains(k) {
                    vorschlaege.push(k.clone());
                }
            }
            egui::ComboBox::from_id_salt("ablauf_kanal")
                .selected_text(if self.kanal.is_empty() { "…".to_owned() } else { self.kanal.clone() })
                .show_ui(ui, |ui| {
                    for k in &vorschlaege {
                        ui.selectable_value(&mut self.kanal, k.clone(), k);
                    }
                });
            ui.add(egui::TextEdit::singleline(&mut self.kanal).hint_text(tr.t("Kanal")).desired_width(140.0));
            let bereit = darf && !gewaehlt.is_empty() && kanal_gueltig(&self.kanal) && e.ablauf.eingesendet.is_some();
            if ui
                .add_enabled(bereit, egui::Button::new(tr.t("Verschieben …")))
                .on_disabled_hover_text(if e.ablauf.eingesendet.is_none() {
                    tr.t("Erst den Ordner „Eingesendet“ wählen (Einstellungen, Ordner-Ablauf).")
                } else {
                    tr.t("Clips wählen und einen Kanal angeben.")
                })
                .clicked()
            {
                self.rueckfrage = Some(Rueckfrage::Eingesendet(gewaehlt.clone(), self.kanal.trim().to_owned()));
            }
        });
        if !self.gezogen.is_empty() && self.gezogen == gewaehlt && self.meldung.as_ref().is_some_and(|m| !m.1) {
            ui.label(RichText::new(tr.t("Kanal wählen und „Verschieben …“ – erst nach dem Hochladen.")).weak().small());
        }
        ui.separator();
        let alle = !self.clips.is_empty() && self.clips.iter().all(|(_, g)| *g);
        let mut alle_neu = alle;
        if !self.clips.is_empty() && ui.checkbox(&mut alle_neu, tr.t("Alle")).changed() {
            for c in &mut self.clips {
                c.1 = alle_neu;
            }
        }
        for (p, g) in &mut self.clips {
            ui.horizontal(|ui| {
                ui.checkbox(g, name(p));
                ui.label(RichText::new(groesse(p)).weak().small());
            });
        }
    }

    fn reiter_eingesendet(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer, e: &Einstellungen, darf: bool) {
        let Some(ordner) = e.ablauf.eingesendet.as_deref() else {
            ui.label(RichText::new(tr.t("Kein Ordner „Eingesendet“ gewählt (Einstellungen, Ordner-Ablauf).")).weak());
            return;
        };
        ui.label(RichText::new(ordner.display().to_string()).weak().small());
        if self.eingesendet.is_empty() {
            ui.label(RichText::new(tr.t("Noch nichts eingesendet.")).weak());
        }
        let mut zurueck = None;
        for (k, d) in &self.eingesendet {
            egui::CollapsingHeader::new(format!("{k} ({})", d.len())).id_salt(("kanal", k)).show(ui, |ui| {
                for p in d {
                    ui.horizontal(|ui| {
                        ui.label(name(p));
                        if ui.small_button(tr.t("Im Dateimanager zeigen")).clicked() {
                            crate::dateimanager::zeigen(p);
                        }
                        if darf && ui.small_button(tr.t("Zurück zu den Clips …")).clicked() {
                            zurueck = Some(p.clone());
                        }
                    });
                }
            });
        }
        if let Some(p) = zurueck {
            self.rueckfrage = Some(Rueckfrage::Zurueck(vec![p]));
        }
    }

    /// Ergebnis von [`Aktion::Papierkorb`] zeigen und die Liste neu lesen.
    pub fn papierkorb_fertig(&mut self, ergebnis: Result<usize, String>, e: &Einstellungen, tr: &Uebersetzer) {
        self.meldung = Some(match ergebnis {
            Ok(n) => (tr.tn("{n} Datei im Papierkorb.", "{n} Dateien im Papierkorb.", n), false),
            Err(t) => (t, true),
        });
        self.lesen(e);
    }

    fn ausfuehren(&mut self, r: Rueckfrage, e: &Einstellungen, tr: &Uebersetzer) {
        let ergebnis = match r {
            Rueckfrage::Papierkorb(d) => {
                let wahl: Vec<PathBuf> = d.into_iter().filter(|(_, _, g)| *g).map(|(_, p, _)| p).collect();
                papierkorb(&wahl).map(|()| tr.tn("{n} Datei im Papierkorb.", "{n} Dateien im Papierkorb.", wahl.len()))
            }
            Rueckfrage::Eingesendet(d, kanal) => match e.ablauf.eingesendet.as_deref() {
                Some(o) => verschieben(&d, &o.join(&kanal)).map(|n| {
                    self.gezogen.clear();
                    tr.tf("{n} nach „{k}“ verschoben.", &[("n", n.len().to_string()), ("k", kanal.clone())])
                }),
                None => Err(tr.t("Kein Ordner „Eingesendet“ gewählt (Einstellungen, Ordner-Ablauf).").to_owned()),
            },
            Rueckfrage::Zurueck(d) => match e.zuschnitt_ziel.as_deref() {
                Some(o) => verschieben(&d, o).map(|_| tr.t("Zurück bei den Clips.").to_owned()),
                None => Err(tr.t("Kein Ordner für Clips gewählt (Ziel der Zuschnitte).").to_owned()),
            },
        };
        self.meldung = Some(match ergebnis {
            Ok(t) => (t, false),
            Err(t) => (t, true),
        });
    }
}

/// Rückfrage zeigen; `antwort`: Some(true) = ausführen, Some(false) = abbrechen.
fn rueckfrage_zeigen(ui: &mut egui::Ui, tr: &Uebersetzer, r: &mut Rueckfrage, antwort: &mut Option<bool>) {
    let (frage, knopf) = match r {
        Rueckfrage::Papierkorb(d) => {
            ui.label(RichText::new(tr.t("Diese Dateien in den Papierkorb legen?")).strong());
            for (rolle, p, g) in d.iter_mut() {
                ui.checkbox(g, format!("{rolle}: {}", name(p)));
            }
            (
                tr.t("Begleitdateien (.gps.json) gehen mit. Aus dem Papierkorb lassen sie sich zurückholen."),
                tr.t("In den Papierkorb"),
            )
        }
        Rueckfrage::Eingesendet(d, k) => {
            ui.label(RichText::new(tr.tf("Nach „Eingesendet/{k}“ verschieben?", &[("k", k.clone())])).strong());
            for p in d.iter() {
                ui.label(name(p));
            }
            (tr.t("Begleitdateien (.gps.json) gehen mit."), tr.t("Verschieben"))
        }
        Rueckfrage::Zurueck(d) => {
            ui.label(RichText::new(tr.t("Zurück zu den Clips verschieben?")).strong());
            for p in d.iter() {
                ui.label(name(p));
            }
            (tr.t("Begleitdateien (.gps.json) gehen mit."), tr.t("Verschieben"))
        }
    };
    ui.label(RichText::new(frage).weak().small());
    let etwas = match r {
        Rueckfrage::Papierkorb(d) => d.iter().any(|(_, _, g)| *g),
        _ => true,
    };
    ui.horizontal(|ui| {
        if ui.add_enabled(etwas, egui::Button::new(RichText::new(knopf).strong())).clicked() {
            *antwort = Some(true);
        }
        if ui.button(tr.t("Abbrechen")).clicked() {
            *antwort = Some(false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ordner(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("dp-ablauf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn verschieben_mit_begleitdatei() {
        let o = ordner("verschieben");
        let clips = o.join("Clips");
        std::fs::create_dir_all(clips.join("alt")).unwrap();
        std::fs::write(clips.join("a.mp4"), b"a").unwrap();
        std::fs::write(clips.join("a.mp4.gps.json"), b"{}").unwrap();
        std::fs::write(clips.join("b.mov"), b"b").unwrap();
        std::fs::write(clips.join(".versteckt"), b"x").unwrap();
        std::fs::write(clips.join("alt/c.mp4"), b"c").unwrap();
        assert_eq!(dateien(&clips, false), [clips.join("a.mp4"), clips.join("b.mov")]);
        assert_eq!(dateien(&clips, true).len(), 3);
        // schon vorhandener Name im Ziel bleibt unberührt
        let ziel = o.join("Eingesendet/Kanal A");
        std::fs::create_dir_all(&ziel).unwrap();
        std::fs::write(ziel.join("a.mp4"), b"alt").unwrap();
        let neu = verschieben(&[clips.join("a.mp4")], &ziel).unwrap();
        assert_eq!(neu, [ziel.join("a_2.mp4")]);
        assert!(ziel.join("a_2.mp4.gps.json").is_file());
        assert!(!clips.join("a.mp4").exists() && !clips.join("a.mp4.gps.json").exists());
        assert_eq!(std::fs::read(ziel.join("a.mp4")).unwrap(), b"alt");
        assert_eq!(kanaele(&o.join("Eingesendet")), ["Kanal A"]);
        assert!(kanal_gueltig("Kanal A") && !kanal_gueltig("a/b") && !kanal_gueltig(" ") && !kanal_gueltig(".."));
        assert_eq!(frei(&ziel, "a.mp4"), ziel.join("a_3.mp4"));
    }
}
