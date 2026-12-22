//! Zuschnitt-Fenster: Ausschnitt [In, Out] der Fahrt je Perspektive verlustfrei in einen Zielordner schneiden,
//! auf Wunsch mit GPS-Begleitdatei. Läuft im Hintergrund; nie in den eingelesenen Ordner ohne Hinweis.

use crate::texte;
use dc_heuristik::Rolle;
use dp_bibliothek::zuschnitt::{self, PlanSpur};
use dp_bibliothek::{Bibliothek, Fahrt};
use dp_l10n::Uebersetzer;
use egui::{Color32, RichText};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Rückmeldung des Arbeitsfadens.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
enum Meldung {
    Fortschritt(f64),
    Fertig {
        rolle: Rolle,
        datei: PathBuf,
        laenge_s: f64,
        luecke: bool,
        zu_kurz: bool,
        /// Beschädigte Pakete, die ausgelassen wurden.
        ausgelassen: usize,
        begleitdatei: bool,
        einbettung: Option<Einbettung>,
    },
    Fehler {
        rolle: Rolle,
        text: String,
    },
    Ende,
}

/// Wie das Einbetten des GPS ins Ergebnis ausging.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
enum Einbettung {
    Punkte(usize),
    /// Am Anfang des Ausschnitts fehlt GPS (die Spur ließe sich dem Bild nicht zuordnen) bzw. es gibt keins.
    KeinGps,
    Fehler(String),
}

/// Ergebniszeile für die Anzeige.
struct Zeile {
    rolle: Rolle,
    /// Dateiname und Länge bzw. Fehlertext.
    text: String,
    begleitdatei: bool,
    einbettung: Option<Einbettung>,
    luecke: bool,
    zu_kurz: bool,
    ausgelassen: usize,
    fehler: bool,
}

/// Eine Datei, die nach dem Schneiden zum Papierkorb angeboten wird.
struct Original {
    rolle: Rolle,
    pfad: PathBuf,
    gewaehlt: bool,
    /// Aus ihr wurde geschnitten (sonst: andere Perspektive derselben Stelle).
    geschnitten: bool,
}

pub struct Dialog {
    pub offen: bool,
    von_s: f64,
    bis_s: f64,
    plan: Vec<PlanSpur>,
    auswahl: Vec<bool>,
    ziel: Option<PathBuf>,
    begleitdatei: bool,
    /// GPS als Novatek-Blöcke ins Ergebnis schreiben.
    gps_einbetten: bool,
    /// Ordner der Bibliothek: nur Originale von dort werden zum Papierkorb angeboten (nie von einer Karte).
    bibliothek: Vec<PathBuf>,
    lauf: Option<Receiver<Meldung>>,
    fortschritt: f64,
    zeilen: Vec<Zeile>,
    /// Vorlage für die Dateinamen (L-13.4) und Offline-Karte für `{ort}`.
    pub vorlage: String,
    karte: Option<PathBuf>,
    /// Statt eines unbekannten Orts (leer: der Platzhalter fällt weg).
    ort_unbekannt: String,
    /// Ort am Beginn des Ausschnitts – erst gesucht, wenn die Vorlage ihn braucht.
    ort: Option<Result<String, OhneOrt>>,
    /// Eigene Namen der Perspektiven (nur zur Anzeige; Dateinamen nehmen die Rolle).
    perspektiven: BTreeMap<String, String>,
    /// Freier Text für `{text}` (z. B. was im Clip passiert).
    pub text: String,
    /// Dateien, aus denen geschnitten wurde (für „Originale in den Papierkorb verschieben“), je mit Auswahl.
    originale: Vec<Original>,
    /// Geschnittene Dateien dieses Dialogs.
    pub ergebnisse: Vec<PathBuf>,
    /// Rückfrage zum Papierkorb offen.
    papierkorb_frage: bool,
    /// Originale liegen im Papierkorb (die Bibliothek muss neu eingelesen werden).
    /// Diese Originale in den Papierkorb – macht der Player: Er schließt vorher die Wiedergabe (Windows lässt offene
    /// Dateien nicht verschieben) und damit auch diesen Dialog.
    pub papierkorb_auftrag: Option<Vec<PathBuf>>,
}

/// Was der Dialog aus den Einstellungen übernimmt.
pub struct Vorgaben {
    pub ziel: Option<PathBuf>,
    pub begleitdatei: bool,
    pub gps_einbetten: bool,
    /// Ordner der Bibliothek (für „Originale in den Papierkorb“).
    pub bibliothek: Vec<PathBuf>,
    /// Vorlage für die Dateinamen.
    pub vorlage: String,
    /// Offline-Karte für `{ort}`.
    pub karte: Option<PathBuf>,
    /// Statt eines unbekannten Orts.
    pub ort_unbekannt: String,
    pub perspektiven: BTreeMap<String, String>,
    /// Beim letzten Zuschnitt abgewählte Perspektiven (Rollen-Namen): bleiben abgewählt.
    pub ohne: Vec<String>,
}

/// Wohin und wie geschrieben wird.
#[cfg_attr(not(feature = "ffmpeg"), allow(dead_code))]
struct Ablage {
    ordner: PathBuf,
    begleit: bool,
    einbetten: bool,
    benennung: Benennung,
}

/// Wie die Ergebnisse heißen: Vorlage, Ort am Beginn und freier Text.
struct Benennung {
    vorlage: String,
    ort: Option<String>,
    ort_unbekannt: String,
    text: String,
}

impl Benennung {
    /// Name des Ergebnisses für eine Perspektive; `{original}` ist ihre erste Datei im Ausschnitt.
    fn name(&self, fahrt: &Fahrt, von_s: f64, spur: &PlanSpur) -> String {
        let original = spur.teile.first().and_then(|t| t.pfad.file_stem()).map(|s| s.to_string_lossy());
        zuschnitt::dateiname_aus(
            &self.vorlage,
            &zuschnitt::Namensfelder {
                beginn_s: fahrt.start_s + von_s,
                rolle: spur.rolle,
                ort: self.ort.as_deref(),
                ort_unbekannt: (!self.ort_unbekannt.trim().is_empty()).then_some(self.ort_unbekannt.as_str()),
                text: (!self.text.trim().is_empty()).then_some(self.text.as_str()),
                original: original.as_deref(),
            },
        )
    }
}

/// Ort (aus der Offline-Karte) am GPS-Punkt, der dem Zeitpunkt `t_s` am nächsten liegt.
/// Ort des Ausschnitts: am Anfang, sonst in der Mitte, sonst am Ende (je der GPS-Punkt in höchstens einer Minute
/// Abstand) – am Anfang fehlt GPS öfter, oder die Stelle liegt zwischen den Orten der Karte.
/// Warum kein Ort gefunden wurde – für den Hinweis im Dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OhneOrt {
    KeinGps,
    KeineKarte,
    /// Die Offline-Karte hat hier keine feinen Kacheln (Strecke kam nach dem Laden dazu).
    NichtAbgedeckt,
    NichtsInDerNaehe,
}

/// Ort am Beginn, in der Mitte oder am Ende des Ausschnitts.
fn ort_bei(karte: Option<&Path>, fahrt: &Fahrt, von_s: f64, bis_s: f64) -> Result<String, OhneOrt> {
    let punkte: Vec<&dp_bibliothek::GpsPunkt> = [von_s, (von_s + bis_s) / 2.0, bis_s]
        .into_iter()
        .filter_map(|t_s| {
            fahrt
                .gps
                .iter()
                .filter(|p| (p.t_s - t_s).abs() <= 60.0)
                .min_by(|a, b| (a.t_s - t_s).abs().total_cmp(&(b.t_s - t_s).abs()))
        })
        .collect();
    if punkte.is_empty() {
        return Err(OhneOrt::KeinGps);
    }
    let suche = karte
        .and_then(|k| dp_vektorkarte::pmtiles::Datei::oeffnen(k).ok())
        .and_then(|d| dp_vektorkarte::pmtiles::Archiv::oeffnen(d).ok())
        .map(dp_vektorkarte::ortsnamen::Ortssuche::neu)
        .ok_or(OhneOrt::KeineKarte)?;
    if let Some(o) = punkte.iter().find_map(|p| suche.beschreibung(p.lat, p.lon)) {
        return Ok(o);
    }
    Err(if punkte.iter().any(|p| suche.abgedeckt(p.lat, p.lon)) {
        OhneOrt::NichtsInDerNaehe
    } else {
        OhneOrt::NichtAbgedeckt
    })
}

impl Dialog {
    pub fn neu(bib: &Bibliothek, fahrt: &Fahrt, von_s: f64, bis_s: f64, vorgaben: Vorgaben) -> Self {
        let Vorgaben {
            ziel,
            begleitdatei,
            gps_einbetten,
            bibliothek,
            vorlage,
            karte,
            ort_unbekannt,
            perspektiven,
            ohne,
        } = vorgaben;
        let plan = zuschnitt::planen(bib, fahrt, von_s, bis_s);
        // letzte Auswahl übernehmen – bliebe so nichts übrig, alle
        let mut auswahl: Vec<bool> = plan.iter().map(|s| !ohne.iter().any(|r| r == s.rolle.name())).collect();
        if !auswahl.iter().any(|a| *a) {
            auswahl.fill(true);
        }
        Self {
            offen: true,
            von_s,
            bis_s,
            auswahl,
            plan,
            ziel,
            begleitdatei,
            gps_einbetten,
            bibliothek,
            lauf: None,
            fortschritt: 0.0,
            zeilen: Vec::new(),
            vorlage,
            karte,
            ort_unbekannt,
            ort: None,
            perspektiven,
            text: String::new(),
            originale: Vec::new(),
            ergebnisse: Vec::new(),
            papierkorb_frage: false,
            papierkorb_auftrag: None,
        }
    }

    /// Neue In-/Out-Punkte übernehmen, auch bei offenem Fenster (Bericht 2026-12-16: „Schneiden“ nahm sonst den
    /// alten Ausschnitt). Nicht während geschnitten wird; die Auswahl der Perspektiven bleibt, soweit es sie noch gibt.
    pub fn bereich_setzen(&mut self, bib: &Bibliothek, fahrt: &Fahrt, von_s: f64, bis_s: f64) {
        if self.laeuft() || bis_s <= von_s || (von_s == self.von_s && bis_s == self.bis_s) {
            return;
        }
        let plan = zuschnitt::planen(bib, fahrt, von_s, bis_s);
        let gewaehlt =
            |r: Rolle| self.plan.iter().zip(&self.auswahl).find(|(s, _)| s.rolle == r).is_none_or(|(_, a)| *a);
        self.auswahl = plan.iter().map(|s| gewaehlt(s.rolle)).collect();
        self.plan = plan;
        self.von_s = von_s;
        self.bis_s = bis_s;
        // der Ort hängt am Ausschnitt
        self.ort = None;
    }

    fn benennung(&mut self, fahrt: &Fahrt) -> Benennung {
        if self.vorlage.contains("{ort}") && self.ort.is_none() {
            self.ort = Some(ort_bei(self.karte.as_deref(), fahrt, self.von_s, self.bis_s));
        }
        Benennung {
            vorlage: self.vorlage.clone(),
            ort: self.ort.clone().and_then(Result::ok),
            ort_unbekannt: self.ort_unbekannt.clone(),
            text: self.text.clone(),
        }
    }

    pub fn laeuft(&self) -> bool {
        self.lauf.is_some()
    }

    /// Zielordner, Begleitdatei- und Einbetten-Wahl – zum Merken in den Einstellungen.
    pub fn wahl(&self) -> (Option<&Path>, bool, bool) {
        (self.ziel.as_deref(), self.begleitdatei, self.gps_einbetten)
    }

    /// Abgewählte Perspektiven für den nächsten Zuschnitt: die bisherigen `ohne` für Perspektiven, die es hier nicht
    /// gab, und die hier abgewählten.
    pub fn ohne(&self, bisher: &[String]) -> Vec<String> {
        let hier = |r: &str| self.plan.iter().any(|s| s.rolle.name() == r);
        let mut aus: Vec<String> = bisher.iter().filter(|r| !hier(r)).cloned().collect();
        aus.extend(self.plan.iter().zip(&self.auswahl).filter(|(_, a)| !**a).map(|(s, _)| s.rolle.name().to_owned()));
        aus
    }

    fn pruefen(&mut self) {
        let Some(rx) = &self.lauf else { return };
        let mut ende = false;
        while let Ok(m) = rx.try_recv() {
            match m {
                Meldung::Fortschritt(f) => self.fortschritt = f,
                Meldung::Fertig { rolle, datei, laenge_s, luecke, zu_kurz, ausgelassen, begleitdatei, einbettung } => {
                    let name = datei.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.ergebnisse.push(datei);
                    self.zeilen.push(Zeile {
                        rolle,
                        text: format!("{name} ({laenge_s:.1} s)"),
                        begleitdatei,
                        einbettung,
                        luecke,
                        zu_kurz,
                        ausgelassen,
                        fehler: false,
                    });
                }
                Meldung::Fehler { rolle, text } => self.zeilen.push(Zeile {
                    rolle,
                    text,
                    begleitdatei: false,
                    einbettung: None,
                    luecke: false,
                    zu_kurz: false,
                    ausgelassen: 0,
                    fehler: true,
                }),
                Meldung::Ende => ende = true,
            }
        }
        if ende {
            self.lauf = None;
            self.fortschritt = 1.0;
        }
    }

    /// Zeichnet das Fenster. `fahrt` ist die Fahrt, aus der geschnitten wird; `quelle` der eingelesene Ordner.
    pub fn zeigen(&mut self, ctx: &egui::Context, tr: &Uebersetzer, fahrt: &Fahrt, quelle: Option<&Path>) {
        self.pruefen();
        if self.laeuft() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut offen = self.offen;
        egui::Window::new(tr.t("Zuschnitt speichern"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            // oben verankert: wächst der Inhalt (Ergebniszeilen), springen die Knöpfe nicht nach oben
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(crate::farben::oben_mittig(ctx))
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{}: {} – {} ({})",
                    tr.t("Ausschnitt"),
                    texte::uhrzeit(fahrt.start_s + self.von_s),
                    texte::uhrzeit(fahrt.start_s + self.bis_s),
                    tr.dauer(self.bis_s - self.von_s)
                ));
                ui.label(
                    RichText::new(tr.t("Verlustfrei: Der Schnitt beginnt am Schlüsselbild vor dem In-Punkt."))
                        .weak()
                        .small(),
                );
                ui.separator();
                if self.plan.is_empty() {
                    ui.label(
                        RichText::new(tr.t("Im Ausschnitt liegt kein Videomaterial."))
                            .color(crate::farben::fb(ui, Color32::from_rgb(255, 107, 92))),
                    );
                    return;
                }
                ui.label(RichText::new(tr.t("Perspektiven")).strong());
                for (s, an) in self.plan.iter().zip(self.auswahl.iter_mut()) {
                    let mut text = format!(
                        "{} · {}",
                        texte::rolle(tr, s.rolle, &self.perspektiven),
                        tr.tn("{n} Datei", "{n} Dateien", s.teile.len())
                    );
                    if s.luecke {
                        text.push_str(&format!(" · {}", tr.t("mit Lücke")));
                    }
                    ui.add_enabled(self.lauf.is_none(), egui::Checkbox::new(an, text))
                        .on_hover_text(tr.t("Die Auswahl gilt auch für den nächsten Zuschnitt."));
                }
                ui.add_space(6.0);
                ui.label(RichText::new(tr.t("Zielordner")).strong());
                ui.horizontal(|ui| {
                    ui.label(
                        self.ziel
                            .as_ref()
                            .map_or_else(|| tr.t("nicht gewählt").to_owned(), |p| p.display().to_string()),
                    );
                    if ui.add_enabled(self.lauf.is_none(), egui::Button::new(tr.t("Wählen …"))).clicked()
                        && let Some(p) = crate::dialog::ordner()
                    {
                        self.ziel = Some(p);
                    }
                });
                if let (Some(z), Some(q)) = (&self.ziel, quelle)
                    && z.starts_with(q)
                {
                    ui.label(
                        RichText::new(
                            tr.t("Achtung: Das Ziel liegt im eingelesenen Ordner (evtl. der Speicherkarte)."),
                        )
                        .color(crate::farben::fb(ui, Color32::from_rgb(255, 138, 0))),
                    );
                }
                ui.horizontal(|ui| {
                    ui.label(tr.t("Dateiname"));
                    ui.add_enabled(
                        self.lauf.is_none(),
                        egui::TextEdit::singleline(&mut self.vorlage).desired_width(240.0),
                    )
                    .on_hover_text(format!(
                        "{}: {}",
                        tr.t("Platzhalter"),
                        zuschnitt::PLATZHALTER.join(" ")
                    ));
                    if self.vorlage != zuschnitt::VORLAGE
                        && ui.small_button(tr.t("Standard")).on_hover_text(zuschnitt::VORLAGE).clicked()
                    {
                        self.vorlage = zuschnitt::VORLAGE.to_owned();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr.t("Freier Text"));
                    ui.add_enabled(
                        self.lauf.is_none(),
                        egui::TextEdit::singleline(&mut self.text).desired_width(240.0),
                    )
                    .on_hover_text(tr.t("Für den Platzhalter {text} der Vorlage"));
                    if !self.vorlage.contains("{text}")
                        && ui
                            .small_button(tr.t("{text} anhängen"))
                            .on_hover_text(tr.t("Den freien Text in den Dateinamen aufnehmen"))
                            .clicked()
                    {
                        self.vorlage = format!("{}_{{text}}", self.vorlage.trim_end_matches(['_', ' ']));
                    }
                });
                if let Some(s) = self.plan.iter().zip(&self.auswahl).find(|(_, a)| **a).map(|(s, _)| s.clone()) {
                    let b = self.benennung(fahrt);
                    let mut text = format!("{}: {}", tr.t("z. B."), b.name(fahrt, self.von_s, &s));
                    if self.vorlage.contains("{ort}")
                        && let Some(Err(grund)) = self.ort
                    {
                        let warum = match grund {
                            OhneOrt::KeinGps => tr.t("Ort unbekannt – an dieser Stelle gibt es kein GPS"),
                            OhneOrt::KeineKarte => {
                                tr.t("Ort unbekannt – braucht die Offline-Karte (Einstellungen, Karte)")
                            }
                            OhneOrt::NichtAbgedeckt => tr.t(
                                "Ort unbekannt – die Offline-Karte deckt diese Strecke nicht ab; in den Einstellungen unter Karte die Offline-Karte neu laden",
                            ),
                            OhneOrt::NichtsInDerNaehe => tr.t("Ort unbekannt – kein Ort in der Nähe in der Offline-Karte"),
                        };
                        text.push_str(&format!(" ({warum})"));
                    }
                    ui.label(RichText::new(text).weak().small());
                }
                ui.add_enabled(
                    self.lauf.is_none(),
                    egui::Checkbox::new(&mut self.begleitdatei, tr.t("GPS-Begleitdatei mitschreiben (.gps.json)")),
                );
                ui.add_enabled(
                    self.lauf.is_none(),
                    egui::Checkbox::new(&mut self.gps_einbetten, tr.t("GPS-Daten ins Video einbetten")),
                )
                .on_hover_text(tr.t("Wie bei Viofo- und Novatek-Kameras: ein GPS-Block je Sekunde hinter den Videodaten. Player überspringen ihn; dashcam-core und exiftool lesen ihn. Das Video selbst bleibt unverändert."));
                ui.add_space(6.0);
                let bereit = self.ziel.is_some() && self.auswahl.iter().any(|a| *a) && self.lauf.is_none();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            bereit && cfg!(feature = "ffmpeg"),
                            egui::Button::new(RichText::new(tr.t("Schneiden")).strong()),
                        )
                        .clicked()
                    {
                        self.starten(fahrt, ctx.clone());
                    }
                    if !cfg!(feature = "ffmpeg") {
                        ui.label(
                            RichText::new(tr.t("Zuschnitt braucht FFmpeg – in diesem Build nicht enthalten.")).weak(),
                        );
                    }
                });
                if self.lauf.is_some() || !self.zeilen.is_empty() {
                    ui.add(egui::ProgressBar::new(self.fortschritt as f32).show_percentage());
                }
                for z in &self.zeilen {
                    let mut text = format!("{}: {}", texte::rolle(tr, z.rolle, &self.perspektiven), z.text);
                    if z.begleitdatei {
                        text.push_str(" + .gps.json");
                    }
                    match &z.einbettung {
                        Some(Einbettung::Punkte(_)) => text.push_str(&format!(" + {}", tr.t("GPS im Video"))),
                        Some(Einbettung::KeinGps) => {
                            text.push_str(&format!(" · {}", tr.t("GPS nicht eingebettet: fehlt am Anfang des Ausschnitts")))
                        }
                        Some(Einbettung::Fehler(e)) => {
                            text.push_str(&format!(" · {}", tr.tf("GPS nicht eingebettet: {fehler}", &[("fehler", e.clone())])))
                        }
                        None => {}
                    }
                    if z.luecke {
                        text.push_str(&format!(" · {}", tr.t("Lücke im Material")));
                    }
                    if z.zu_kurz {
                        text.push_str(&format!(
                            " · {}",
                            tr.t("kürzer als gewünscht – Quelle nicht vollständig lesbar?")
                        ));
                    }
                    if z.ausgelassen > 0 {
                        text.push_str(&format!(
                            " · {}",
                            tr.tn(
                                "{n} beschädigtes Paket ausgelassen",
                                "{n} beschädigte Pakete ausgelassen",
                                z.ausgelassen
                            )
                        ));
                    }
                    let farbe = if z.fehler || z.zu_kurz || matches!(z.einbettung, Some(Einbettung::Fehler(_))) {
                        Color32::from_rgb(255, 107, 92)
                    } else {
                        Color32::from_rgb(61, 220, 132)
                    };
                    ui.label(RichText::new(text).color(crate::farben::fb(ui, farbe)));
                }
                self.originale_zeigen(ui, tr);
            });
        if self.laeuft() {
            offen = true;
        }
        self.offen = offen;
    }

    /// Nach dem Schneiden: die Originale (aus der Bibliothek) auf Wunsch in den Papierkorb – je Datei wählbar, mit
    /// Rückfrage.
    fn originale_zeigen(&mut self, ui: &mut egui::Ui, tr: &Uebersetzer) {
        if self.originale.is_empty() || self.lauf.is_some() || self.ergebnisse.is_empty() {
            return;
        }
        ui.separator();
        ui.label(RichText::new(tr.t("Originale in den Papierkorb verschieben")).strong());
        ui.label(
            RichText::new(tr.t("Die Dateien, aus denen geschnitten wurde. Was nicht mehr gebraucht wird:"))
                .weak()
                .small(),
        );
        for o in &mut self.originale {
            let name = o.pfad.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut text = format!("{}: {name}", texte::rolle(tr, o.rolle, &self.perspektiven));
            if !o.geschnitten {
                text = format!("{text} ({})", tr.t("nicht geschnitten"));
            }
            ui.add_enabled(!self.papierkorb_frage, egui::Checkbox::new(&mut o.gewaehlt, text));
        }
        let gewaehlt: Vec<PathBuf> = self.originale.iter().filter(|o| o.gewaehlt).map(|o| o.pfad.clone()).collect();
        if !self.papierkorb_frage {
            if ui.add_enabled(!gewaehlt.is_empty(), egui::Button::new(tr.t("In den Papierkorb …"))).clicked() {
                self.papierkorb_frage = true;
            }
        } else {
            ui.label(tr.tn(
                "{n} Datei wirklich in den Papierkorb legen?",
                "{n} Dateien wirklich in den Papierkorb legen?",
                gewaehlt.len(),
            ));
            ui.horizontal(|ui| {
                if ui.button(RichText::new(tr.t("In den Papierkorb")).strong()).clicked() {
                    self.papierkorb_auftrag = Some(gewaehlt.clone());
                    self.papierkorb_frage = false;
                }
                if ui.button(tr.t("Abbrechen")).clicked() {
                    self.papierkorb_frage = false;
                }
            });
        }
    }

    fn starten(&mut self, fahrt: &Fahrt, ctx: egui::Context) {
        let Some(ordner) = self.ziel.clone() else { return };
        let auftraege: Vec<PlanSpur> =
            self.plan.iter().zip(&self.auswahl).filter(|(_, a)| **a).map(|(s, _)| s.clone()).collect();
        let (tx, rx) = channel();
        let fahrt = fahrt.clone();
        let ablage = Ablage {
            ordner,
            begleit: self.begleitdatei,
            einbetten: self.gps_einbetten,
            benennung: self.benennung(&fahrt),
        };
        let von = self.von_s;
        // nach dem Schneiden zum Papierkorb angeboten: die Dateien, aus denen geschnitten wird, und die der übrigen
        // Perspektiven derselben Stelle (nicht mitgeschnitten, werden meist auch nicht mehr gebraucht) – nur aus der
        // Bibliothek; alle vorgewählt
        let mut originale: Vec<Original> = Vec::new();
        for (s, &geschnitten) in self.plan.iter().zip(&self.auswahl) {
            for t in &s.teile {
                if self.bibliothek.iter().any(|b| t.pfad.starts_with(b)) && !originale.iter().any(|o| o.pfad == t.pfad)
                {
                    originale.push(Original { rolle: s.rolle, pfad: t.pfad.clone(), gewaehlt: true, geschnitten });
                }
            }
        }
        self.originale = originale;
        self.zeilen.clear();
        self.fortschritt = 0.0;
        self.lauf = Some(rx);
        std::thread::spawn(move || {
            ausfuehren(&auftraege, &fahrt, von, &ablage, &tx);
            let _ = tx.send(Meldung::Ende);
            ctx.request_repaint();
        });
    }
}

/// Freier Dateiname: `name.mp4`, sonst `name_2.mp4`, `name_3.mp4` …
fn frei(ordner: &Path, name: &str) -> PathBuf {
    let p = ordner.join(name);
    if !p.exists() {
        return p;
    }
    let (basis, endung) = name.rsplit_once('.').unwrap_or((name, "mp4"));
    (2..).map(|i| ordner.join(format!("{basis}_{i}.{endung}"))).find(|p| !p.exists()).expect("freier Name")
}

/// Alle Perspektiven am selben Schlüsselbild beginnen lassen (vom Nutzer gemeldet: Heck mit Schlüsselbildern alle 1 s,
/// Front alle 0,5 s – die Zuschnitte waren verschieden lang). Gesucht wird das späteste Bild vor dem In-Punkt, das in
/// allen Perspektiven ein Schlüsselbild ist; der Beginn rückt dafür höchstens nach vorn, nie hinter den In-Punkt.
#[cfg(feature = "ffmpeg")]
fn gleicher_beginn(auftraege: &[PlanSpur]) -> Vec<PlanSpur> {
    let mut aus = auftraege.to_vec();
    if aus.len() < 2 {
        return aus;
    }
    // Beginn (s ab Fahrtbeginn) je Perspektive, wenn ab `ziel` geschnitten wird
    let beginn = |t: &zuschnitt::PlanTeil, ziel: f64| -> Option<f64> {
        let lokal = ziel - t.datei_start_s;
        if lokal <= 0.05 {
            return Some(t.datei_start_s);
        }
        dp_schnitt::schluesselbild_vor(&t.pfad, lokal).ok().map(|k| t.datei_start_s + k)
    };
    let mut ziel = f64::INFINITY;
    for s in &aus {
        let t = &s.teile[0];
        let Some(b) = beginn(t, t.datei_start_s + t.in_s) else { return aus };
        ziel = ziel.min(b);
    }
    let mut je: Vec<f64> = Vec::new();
    for _ in 0..8 {
        let Some(neu) = aus.iter().map(|s| beginn(&s.teile[0], ziel + 0.002)).collect::<Option<Vec<f64>>>() else {
            return aus;
        };
        let kleinstes = neu.iter().copied().fold(f64::INFINITY, f64::min);
        let fertig = neu.iter().all(|b| (b - kleinstes).abs() < 0.02) || (kleinstes - ziel).abs() < 1e-6;
        (je, ziel) = (neu, kleinstes);
        if fertig {
            break;
        }
    }
    for (s, b) in aus.iter_mut().zip(je) {
        let t = &mut s.teile[0];
        let lokal = b - t.datei_start_s;
        // knapp hinter dem Schlüsselbild, damit Runden nicht auf das vorige fällt
        t.in_s = if lokal <= 0.05 { 0.0 } else { (lokal + 0.002).min(t.in_s) };
        t.ganz = t.in_s <= 0.05 && t.out_s >= t.dauer_s - 0.05;
    }
    aus
}

#[cfg(feature = "ffmpeg")]
fn ausfuehren(auftraege: &[PlanSpur], fahrt: &Fahrt, von: f64, ablage: &Ablage, tx: &Sender<Meldung>) {
    let auftraege = &gleicher_beginn(auftraege)[..];
    let Ablage { ordner, begleit, einbetten, benennung } = ablage;
    let (begleit, einbetten) = (*begleit, *einbetten);
    if let Err(e) = std::fs::create_dir_all(ordner) {
        for s in auftraege {
            let _ = tx.send(Meldung::Fehler { rolle: s.rolle, text: format!("{}: {e}", ordner.display()) });
        }
        return;
    }
    let n = auftraege.len() as f64;
    for (k, s) in auftraege.iter().enumerate() {
        let ziel = frei(ordner, &benennung.name(fahrt, von, s));
        let teile: Vec<dp_schnitt::Teil> = s
            .teile
            .iter()
            .map(|t| dp_schnitt::Teil {
                pfad: t.pfad.clone(),
                in_s: t.in_s,
                out_s: t.out_s,
                dauer_s: Some(t.dauer_s),
                ganz: t.ganz,
            })
            .collect();
        let tx2 = tx.clone();
        match dp_schnitt::schneiden(&teile, &ziel, &mut |f| drop(tx2.send(Meldung::Fortschritt((k as f64 + f) / n)))) {
            Ok(e) => {
                let beginn = s.teile[0].datei_start_s + e.start_s;
                let name = ziel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let b = if begleit { zuschnitt::begleitdatei(fahrt, beginn, e.laenge_s, &name) } else { None };
                let geschrieben =
                    b.is_some_and(|b| std::fs::write(dc_begleit::pfad_fuer(&ziel), b.schreiben()).is_ok());
                let einbettung = einbetten.then(|| {
                    let punkte = zuschnitt::gps_zum_einbetten(fahrt, beginn, e.laenge_s);
                    if punkte.is_empty() {
                        Einbettung::KeinGps
                    } else {
                        dc_format::novatek::einbetten(&ziel, &punkte)
                            .map_or_else(Einbettung::Fehler, Einbettung::Punkte)
                    }
                });
                let _ = tx.send(Meldung::Fertig {
                    rolle: s.rolle,
                    datei: ziel,
                    laenge_s: e.laenge_s,
                    luecke: s.luecke,
                    zu_kurz: !e.zu_kurz.is_empty(),
                    ausgelassen: e.ausgelassen,
                    begleitdatei: geschrieben,
                    einbettung,
                });
            }
            Err(e) => {
                let _ = tx.send(Meldung::Fehler { rolle: s.rolle, text: e.to_string() });
            }
        }
    }
}

#[cfg(not(feature = "ffmpeg"))]
fn ausfuehren(auftraege: &[PlanSpur], _: &Fahrt, _: f64, ablage: &Ablage, tx: &Sender<Meldung>) {
    let ordner = &ablage.ordner;
    for s in auftraege {
        let _ = tx.send(Meldung::Fehler {
            rolle: s.rolle,
            text: format!("{}: ohne FFmpeg gebaut", frei(ordner, "x.mp4").display()),
        });
    }
}

#[cfg(all(test, feature = "ffmpeg"))]
mod tests {
    use super::*;

    /// Front mit Schlüsselbildern alle 0,5 s, Heck alle 1 s: beide Zuschnitte beginnen am selben Bild und sind
    /// gleich lang. Braucht das ffmpeg-Programm für die Testdateien (sonst übersprungen).
    #[test]
    fn perspektiven_gleich_lang() {
        let d = std::env::temp_dir().join(format!("dp-zuschnitt-gop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (ordner, ziel) = (d.join("karte"), d.join("ziel"));
        std::fs::create_dir_all(&ordner).unwrap();
        for (rolle, gop) in [("front", "15"), ("back", "30")] {
            let ok = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=30:duration=6"])
                .args(["-c:v", "libx264", "-g", gop, "-keyint_min", gop, "-sc_threshold", "0", "-pix_fmt", "yuv420p"])
                .arg(ordner.join(format!("2026-11-28_17-42-06-{rolle}.mp4")))
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                eprintln!("ffmpeg fehlt – übersprungen");
                return;
            }
        }
        let bib = dp_bibliothek::einlesen(&ordner, None, &dp_bibliothek::Optionen::default(), &mut |_, _| {});
        let fahrt = &bib.fahrten[0];
        let plan = zuschnitt::planen(&bib, fahrt, 2.7, 4.5);
        assert_eq!(plan.len(), 2);
        let einzeln: Vec<f64> =
            plan.iter().map(|s| dp_schnitt::schluesselbild_vor(&s.teile[0].pfad, s.teile[0].in_s).unwrap()).collect();
        assert!((einzeln[0] - 2.5).abs() < 0.02 && (einzeln[1] - 2.0).abs() < 0.02, "{einzeln:?}");
        let (tx, rx) = channel();
        let benennung = Benennung {
            vorlage: zuschnitt::VORLAGE.into(),
            ort: None,
            ort_unbekannt: zuschnitt::ORT_UNBEKANNT.into(),
            text: String::new(),
        };
        ausfuehren(&plan, fahrt, 2.7, &Ablage { ordner: ziel, begleit: false, einbetten: false, benennung }, &tx);
        drop(tx);
        let laengen: Vec<f64> = rx
            .iter()
            .filter_map(|m| match m {
                Meldung::Fertig { laenge_s, .. } => Some(laenge_s),
                Meldung::Fehler { text, .. } => panic!("{text}"),
                _ => None,
            })
            .collect();
        assert_eq!(laengen.len(), 2);
        assert!((laengen[0] - laengen[1]).abs() < 0.05 && laengen[0] >= 2.5 - 0.05, "{laengen:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn einlesen_planen_schneiden() {
        let quelle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tesla_h264.mp4");
        let d = std::env::temp_dir().join(format!("dp-zuschnitt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (ordner, ziel) = (d.join("karte"), d.join("ziel"));
        std::fs::create_dir_all(&ordner).unwrap();
        // zwei aufeinanderfolgende 3-s-Clips derselben Fahrt
        std::fs::copy(&quelle, ordner.join("2026-11-28_17-42-06-front.mp4")).unwrap();
        std::fs::copy(&quelle, ordner.join("2026-11-28_17-42-09-front.mp4")).unwrap();
        let bib = dp_bibliothek::einlesen(&ordner, None, &dp_bibliothek::Optionen::default(), &mut |_, _| {});
        assert_eq!(bib.fahrten.len(), 1);
        let fahrt = &bib.fahrten[0];
        let plan = zuschnitt::planen(&bib, fahrt, 1.5, 4.5);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].teile.len(), 2, "über die Dateigrenze");

        let (tx, rx) = channel();
        let standard = || Benennung {
            vorlage: zuschnitt::VORLAGE.into(),
            ort: None,
            ort_unbekannt: zuschnitt::ORT_UNBEKANNT.into(),
            text: String::new(),
        };
        let ablage = |begleit, benennung| Ablage { ordner: ziel.clone(), begleit, einbetten: true, benennung };
        ausfuehren(&plan, fahrt, 1.5, &ablage(true, standard()), &tx);
        drop(tx);
        let fertig: Vec<_> = rx
            .iter()
            .filter_map(|m| match m {
                Meldung::Fertig { datei, laenge_s, begleitdatei, zu_kurz, einbettung, .. } => {
                    Some((datei, laenge_s, begleitdatei, zu_kurz, einbettung))
                }
                Meldung::Fehler { text, .. } => panic!("{text}"),
                _ => None,
            })
            .collect();
        assert_eq!(fertig.len(), 1);
        let (datei, laenge, begleit, zu_kurz, einbettung) = &fertig[0];
        assert_eq!(datei.file_name().unwrap(), "2026-11-28_17-42-07_Front.mp4");
        assert!(*laenge >= 3.0 - 0.05, "Schlüsselbild bei 1 s → mindestens 1..4,5 s: {laenge}");
        assert!(*begleit && !zu_kurz);
        let b =
            dc_begleit::Begleitdatei::lesen(&std::fs::read_to_string(dc_begleit::pfad_fuer(datei)).unwrap()).unwrap();
        assert!(!b.points.is_empty());
        assert_eq!(b.zeitbezug.as_deref(), Some("clip"));
        // GPS steckt auch im Video und lässt sich dort wieder lesen
        let Some(Einbettung::Punkte(n)) = einbettung else { panic!("nicht eingebettet: {einbettung:?}") };
        assert!(*n >= 3, "ein Punkt je Sekunde: {n}");
        let inhalt = std::fs::read(datei).unwrap();
        assert_eq!(inhalt.windows(8).filter(|w| w == b"freeGPS ").count(), *n);
        assert_eq!(dp_bibliothek::analysieren(datei, false).dauer_s.map(|d| (d - *laenge).abs() < 0.1), Some(true));
        // Quelle unverändert, nichts in den Quellordner geschrieben
        assert_eq!(std::fs::read_dir(&ordner).unwrap().count(), 2);
        // zweiter Lauf: freier Name statt Überschreiben
        let (tx, rx) = channel();
        ausfuehren(&plan, fahrt, 1.5, &ablage(false, standard()), &tx);
        drop(tx);
        assert!(rx.iter().any(|m| matches!(m, Meldung::Fertig { ref datei, .. } if datei.file_name().unwrap() == "2026-11-28_17-42-07_Front_2.mp4")));
        // eigene Vorlage mit Ort
        let (tx, rx) = channel();
        let eigene = Benennung { vorlage: "{ort}_{zeit}".into(), ort: Some("Am See".into()), ..standard() };
        ausfuehren(&plan, fahrt, 1.5, &ablage(false, eigene), &tx);
        drop(tx);
        assert!(rx.iter().any(
            |m| matches!(m, Meldung::Fertig { ref datei, .. } if datei.file_name().unwrap() == "Am-See_17-42-07.mp4")
        ));
        // Name der ersten Originaldatei im Ausschnitt
        let (tx, rx) = channel();
        let original = Benennung { vorlage: "{original}_{perspektive}".into(), ..standard() };
        ausfuehren(&plan, fahrt, 1.5, &ablage(false, original), &tx);
        drop(tx);
        let erste = plan[0].teile[0].pfad.file_stem().unwrap().to_string_lossy().into_owned();
        assert!(rx.iter().any(|m| matches!(m, Meldung::Fertig { ref datei, .. } if datei.file_name().unwrap().to_string_lossy() == format!("{erste}_Front.mp4"))));
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(test)]
mod bereich_tests {
    use super::*;

    /// Neue In-/Out-Punkte bei offenem Fenster gelten für das nächste „Schneiden“; die abgewählte Perspektive bleibt
    /// abgewählt.
    #[test]
    fn neue_marken_bei_offenem_fenster() {
        let quelle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tesla_h264.mp4");
        let ordner = std::env::temp_dir().join(format!("dp-zuschnitt-bereich-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&ordner);
        std::fs::create_dir_all(&ordner).unwrap();
        // zwei Perspektiven, je zwei aufeinanderfolgende 3-s-Clips
        for (zeit, rolle) in [("17-42-06", "front"), ("17-42-06", "back"), ("17-42-09", "front"), ("17-42-09", "back")]
        {
            std::fs::copy(&quelle, ordner.join(format!("2026-11-28_{zeit}-{rolle}.mp4"))).unwrap();
        }
        let bib = dp_bibliothek::einlesen(&ordner, None, &dp_bibliothek::Optionen::default(), &mut |_, _| {});
        std::fs::remove_dir_all(&ordner).unwrap();
        let fahrt = &bib.fahrten[0];
        let vorgaben_neu = || Vorgaben {
            ziel: None,
            begleitdatei: true,
            gps_einbetten: true,
            bibliothek: Vec::new(),
            vorlage: zuschnitt::VORLAGE.into(),
            karte: None,
            ort_unbekannt: String::new(),
            perspektiven: BTreeMap::new(),
            ohne: Vec::new(),
        };
        let mut d = Dialog::neu(&bib, fahrt, 0.5, 2.0, vorgaben_neu());
        assert!(d.plan.len() > 1, "Demo mit mehreren Perspektiven");
        d.auswahl[1] = false;
        let abgewaehlt = d.plan[1].rolle;
        d.bereich_setzen(&bib, fahrt, 1.5, 4.5);
        assert_eq!((d.von_s, d.bis_s), (1.5, 4.5));
        assert!(d.plan.iter().all(|s| s.teile.len() == 2), "jetzt über die Dateigrenze");
        assert!(d.plan.iter().all(|s| s.teile.iter().all(|t| t.out_s > t.in_s)));
        let i = d.plan.iter().position(|s| s.rolle == abgewaehlt).unwrap();
        assert!(!d.auswahl[i]);
        assert_eq!(d.auswahl.iter().filter(|a| !**a).count(), 1);
        // ungültig (Out vor In): bleibt beim letzten Ausschnitt
        d.bereich_setzen(&bib, fahrt, 5.0, 4.0);
        assert_eq!((d.von_s, d.bis_s), (1.5, 4.5));
        // die Auswahl gilt beim nächsten Zuschnitt (eine früher abgewählte Perspektive, die es hier nicht gibt,
        // bleibt gemerkt)
        let ohne = d.ohne(&["Links".to_owned(), abgewaehlt.name().to_owned()]);
        assert_eq!(ohne, vec!["Links".to_owned(), abgewaehlt.name().to_owned()]);
        let naechster = Dialog::neu(&bib, fahrt, 0.5, 2.0, Vorgaben { ohne: ohne.clone(), ..vorgaben_neu() });
        let i = naechster.plan.iter().position(|s| s.rolle == abgewaehlt).unwrap();
        assert!(!naechster.auswahl[i] && naechster.auswahl.iter().filter(|a| **a).count() == naechster.plan.len() - 1);
        // alles abgewählt: dann doch alle
        let rollen: Vec<String> = d.plan.iter().map(|s| s.rolle.name().to_owned()).collect();
        let alle = Dialog::neu(&bib, fahrt, 0.5, 2.0, Vorgaben { ohne: rollen, ..vorgaben_neu() });
        assert!(alle.auswahl.iter().all(|a| *a));
    }
}
