//! Einsenden eines Zuschnitts an einen Kanal (Lastenheft L-14). Kanäle sind JSON-Dateien im Ordner
//! `kanaele/` der Einstellungen (siehe `docs/08-Einsendung.md`); nichts wird ohne Klick auf „Senden“ übertragen.

use crate::ansicht::Ausrichtung;
use crate::markierungen::Markierung;
use dc_heuristik::Rolle;
use dp_bibliothek::{Bibliothek, Fahrt, zeit};
use dp_einsendung::gemerkt::{Gemerkt, JeKanal, jetzt};
use dp_einsendung::{AngabeArt, Einsendung, Historie, Kanal, Problem, Status, pruefen};
use dp_l10n::Uebersetzer;
use egui::RichText;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Ordner der Kanalbeschreibungen.
pub fn kanal_ordner() -> Option<PathBuf> {
    crate::pfade::konfig().map(|d| d.join("kanaele"))
}

/// Beispiel für `docs/08-Einsendung.md` und den Knopf „Beispiel anlegen“ – sendet an eine Testadresse.
pub const BEISPIEL: &str = r#"{
  "name": "Beispielkanal (Test)",
  "beschreibung": "Vorlage für eigene Kanäle – sendet an eine Testadresse.",
  "bedingungen": {
    "version": "1",
    "text": "Ich habe das Video selbst aufgenommen und darf es weitergeben.",
    "url": "https://example.org/bedingungen"
  },
  "vorgaben": { "max_dauer_s": 120, "max_mb": 500, "endungen": ["mp4"] },
  "angaben": [
    { "schluessel": "name", "bezeichnung": "Name" },
    { "schluessel": "email", "bezeichnung": "E-Mail", "art": "email", "pflicht": true },
    { "schluessel": "anonym", "bezeichnung": "Anonym veröffentlichen", "art": "ja_nein" },
    { "schluessel": "wuensche", "bezeichnung": "Wünsche", "art": "mehrzeilig" }
  ],
  "ziel": {
    "art": "http",
    "url": "https://example.org/upload",
    "datei_feld": "video",
    "begleitdatei_feld": "telemetrie",
    "felder": {
      "name": "{name}", "email": "{email}", "anonym": "{anonym}", "nachricht": "{wuensche}",
      "ort": "{ort}", "lat": "{lat}", "lon": "{lon}", "datum": "{datum}", "uhrzeit": "{uhrzeit}",
      "perspektive": "{rolle}", "versatz_s": "{versatz_s}"
    }
  }
}
"#;

/// Stand eines Sendevorgangs: gesendete Bytes, gesamt, Ergebnis (wenn fertig).
#[cfg(feature = "online-karte")]
type Sendestand = (u64, u64, Option<Result<dp_einsendung::Quittung, String>>);

/// Laufender Sendevorgang.
#[cfg(feature = "online-karte")]
struct Senden {
    stand: std::sync::Arc<std::sync::Mutex<Sendestand>>,
    abbrechen: std::sync::Arc<std::sync::atomic::AtomicBool>,
    kanal: String,
    /// Original (für die Historie) und tatsächlich gesendete Datei (ggf. die verpixelte Fassung).
    datei: PathBuf,
    gesendet: PathBuf,
    /// Adresse eines neu angelegten wiederaufnehmbaren Uploads, noch nicht gemerkt.
    angelegt: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

pub struct Dialog {
    pub offen: bool,
    kanaele: Vec<Kanal>,
    ladefehler: Vec<String>,
    gewaehlt: usize,
    rolle: Option<Rolle>,
    angaben: BTreeMap<String, String>,
    angaben_fuer: Option<String>,
    meldung: Option<(String, bool)>,
    /// Werte des aktiven Profils für die Vorlagen (`{profil}`, `{kamera}`, `{zeitzone}`, `{zeit_utc}`).
    pub profilwerte: BTreeMap<String, String>,
    #[cfg(feature = "online-karte")]
    senden: Option<Senden>,
    /// Markierungen der Fahrt und Ausrichtung der Perspektiven (vom Aufrufer gesetzt) – für das Verpixeln.
    pub markierungen: Vec<Markierung>,
    pub ausrichtung: BTreeMap<String, Ausrichtung>,
    /// Markierungen vor dem Senden verpixeln (L-14.9).
    verpixeln: bool,
    #[cfg(feature = "ffmpeg")]
    anonym: Option<Anonym>,
}

/// Ordner der verpixelten Fassungen im Zwischenspeicher.
#[cfg(feature = "ffmpeg")]
fn anonym_ordner() -> Option<PathBuf> {
    crate::pfade::cache().map(|c| c.join("einsenden"))
}

/// Ziel der verpixelten Fassung: ein Unterordner je Video, Markierungen und Ausrichtung (ändert sich etwas, gibt es
/// eine neue Fassung), darin die Datei unter dem Namen des Originals.
#[cfg(feature = "ffmpeg")]
fn anonym_ziel(
    ordner: &Path,
    video: &Path,
    markierungen: &[&Markierung],
    ausrichtung: Option<&Ausrichtung>,
) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    video.hash(&mut h);
    serde_json::to_string(&(markierungen, ausrichtung)).unwrap_or_default().hash(&mut h);
    let name = video.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
    ordner.join(format!("{:016x}", h.finish())).join(format!("{name}_anonym.mp4"))
}

/// Erstellen der verpixelten Fassung.
#[cfg(feature = "ffmpeg")]
struct Anonym {
    ziel: PathBuf,
    lauf: dp_export::Lauf,
}

/// Dialog zu oder Ziel gewechselt: nicht im Hintergrund weiterrechnen (halbe Dateien räumt der Export weg).
#[cfg(feature = "ffmpeg")]
impl Drop for Anonym {
    fn drop(&mut self) {
        self.lauf.abbrechen();
    }
}

/// Problem für die Oberfläche.
fn problem_text(tr: &Uebersetzer, p: &Problem) -> String {
    match p {
        Problem::ZuLang { dauer_s, max_s } => {
            tr.tf("Zu lang: {d} (höchstens {m})", &[("d", tr.dauer(*dauer_s)), ("m", tr.dauer(*max_s))])
        }
        Problem::ZuKurz { dauer_s, min_s } => {
            tr.tf("Zu kurz: {d} (mindestens {m})", &[("d", tr.dauer(*dauer_s)), ("m", tr.dauer(*min_s))])
        }
        Problem::ZuGross { mb, max_mb } => {
            tr.tf("Zu groß: {g} MB (höchstens {m} MB)", &[("g", tr.zahl(*mb, 1)), ("m", tr.zahl(*max_mb, 0))])
        }
        Problem::Format { endung, erlaubt } => tr.tf(
            "Format .{e} wird nicht angenommen (erlaubt: {l})",
            &[("e", endung.clone()), ("l", erlaubt.join(", "))],
        ),
        Problem::Fehlt(a) => tr.tf("Angabe fehlt: {a}", &[("a", a.clone())]),
        Problem::EmailUngueltig(a) => tr.tf("Keine gültige E-Mail-Adresse: {a}", &[("a", a.clone())]),
        Problem::BedingungenOffen => tr.t("Bedingungen noch nicht bestätigt").to_owned(),
        Problem::DateiFehlt(p) => tr.tf("Datei fehlt: {p}", &[("p", p.display().to_string())]),
    }
}

/// Automatische Werte für die Vorlagen.
fn werte(fahrt: &Fahrt, bib: &Bibliothek, rolle: Rolle, ort: Option<String>) -> BTreeMap<String, String> {
    let (j, mo, t, h, mi, s) = zeit::zerlegen(fahrt.start_s);
    let mut w = BTreeMap::new();
    w.insert("datum".into(), format!("{j:04}-{mo:02}-{t:02}"));
    w.insert("uhrzeit".into(), format!("{h:02}:{mi:02}:{s:02}"));
    w.insert("dauer_s".into(), format!("{:.1}", fahrt.dauer_s));
    w.insert("rolle".into(), rolle.name().to_owned());
    w.insert("ort".into(), ort.unwrap_or_default());
    if let Some(p) = fahrt.gps.first() {
        w.insert("lat".into(), format!("{:.6}", p.lat));
        w.insert("lon".into(), format!("{:.6}", p.lon));
    }
    // Versatz des Zuschnitts in der Originalfahrt (s)
    if let Some(o) =
        bib.fahrten.iter().find(|o| !o.zuschnitt && o.start_s <= fahrt.start_s && fahrt.start_s < o.start_s + o.dauer_s)
    {
        w.insert("versatz_s".into(), format!("{:.1}", fahrt.start_s - o.start_s));
    }
    w
}

impl Dialog {
    pub fn neu() -> Self {
        let (kanaele, ladefehler) = kanal_ordner().map(|o| dp_einsendung::kanaele_laden(&o)).unwrap_or_default();
        Self {
            offen: true,
            kanaele,
            ladefehler,
            gewaehlt: 0,
            rolle: None,
            angaben: BTreeMap::new(),
            angaben_fuer: None,
            meldung: None,
            profilwerte: BTreeMap::new(),
            #[cfg(feature = "online-karte")]
            senden: None,
            markierungen: Vec::new(),
            ausrichtung: BTreeMap::new(),
            verpixeln: true,
            #[cfg(feature = "ffmpeg")]
            anonym: None,
        }
    }

    fn neu_laden(&mut self) {
        let (k, f) = kanal_ordner().map(|o| dp_einsendung::kanaele_laden(&o)).unwrap_or_default();
        (self.kanaele, self.ladefehler) = (k, f);
        self.gewaehlt = self.gewaehlt.min(self.kanaele.len().saturating_sub(1));
        self.angaben_fuer = None;
    }

    /// Zeigt den Dialog für den Zuschnitt `fahrt`. `ort`: Ortsangabe (aus der Offline-Karte).
    #[allow(clippy::too_many_arguments)]
    pub fn zeigen(
        &mut self,
        ctx: &egui::Context,
        tr: &Uebersetzer,
        fahrt: &Fahrt,
        bib: &Bibliothek,
        ort: Option<String>,
        gemerkt: &mut Gemerkt,
        historie: &mut Historie,
    ) {
        let mut offen = self.offen;
        egui::Window::new(tr.t("Einsenden"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .default_width(520.0)
            .vscroll(true)
            .max_height((ctx.content_rect().height() - 80.0).max(200.0))
            .show(ctx, |ui| self.inhalt(ui, tr, fahrt, bib, ort, gemerkt, historie));
        self.offen = offen;
    }

    #[allow(clippy::too_many_arguments)]
    fn inhalt(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        fahrt: &Fahrt,
        bib: &Bibliothek,
        ort: Option<String>,
        gemerkt: &mut Gemerkt,
        historie: &mut Historie,
    ) {
        let fb = |ui: &egui::Ui, c| crate::farben::fb(ui, c);
        for f in &self.ladefehler {
            ui.label(RichText::new(f).color(fb(ui, crate::zeitleiste::ROT)).small());
        }
        if self.kanaele.is_empty() {
            ui.label(
                tr.t("Noch keine Kanäle eingerichtet. Ein Kanal ist eine Beschreibungsdatei (JSON) in diesem Ordner:"),
            );
            if let Some(o) = kanal_ordner() {
                ui.label(RichText::new(o.display().to_string()).monospace());
                ui.horizontal(|ui| {
                    if ui.button(tr.t("Beispiel anlegen")).clicked() {
                        let ergebnis = std::fs::create_dir_all(&o)
                            .and_then(|()| std::fs::write(o.join("beispiel.json"), BEISPIEL));
                        self.meldung = ergebnis.err().map(|e| (e.to_string(), true));
                        self.neu_laden();
                    }
                    if ui.button(tr.t("Neu laden")).clicked() {
                        self.neu_laden();
                    }
                });
            }
            self.meldung_zeigen(ui);
            return;
        }
        // Kanal und Perspektive
        ui.horizontal(|ui| {
            ui.label(tr.t("Kanal"));
            egui::ComboBox::from_id_salt("kanal").selected_text(&self.kanaele[self.gewaehlt].name).show_ui(ui, |ui| {
                for (i, k) in self.kanaele.iter().enumerate() {
                    ui.selectable_value(&mut self.gewaehlt, i, &k.name);
                }
            });
            if ui.small_button(tr.t("Neu laden")).clicked() {
                self.neu_laden();
            }
        });
        let rollen: Vec<Rolle> = fahrt.spuren.iter().map(|s| s.rolle).collect();
        let rolle = self.rolle.filter(|r| rollen.contains(r)).or(rollen.first().copied());
        let Some(rolle) = rolle else { return };
        self.rolle = Some(rolle);
        ui.horizontal(|ui| {
            ui.label(tr.t("Perspektive"));
            for r in &rollen {
                ui.selectable_value(&mut self.rolle, Some(*r), tr.t(r.name()));
            }
        });
        let k = self.kanaele[self.gewaehlt].clone();
        if !k.beschreibung.is_empty() {
            ui.label(RichText::new(&k.beschreibung).weak());
        }
        // Gemerkte Angaben übernehmen, wenn der Kanal gewechselt hat
        if self.angaben_fuer.as_deref() != Some(&k.name) {
            self.angaben = gemerkt.kanal(&k.name).angaben;
            self.angaben_fuer = Some(k.name.clone());
        }
        let mut je = gemerkt.kanal(&k.name);
        // Bedingungen (L-14.4)
        if let Some(b) = &k.bedingungen {
            ui.separator();
            ui.label(RichText::new(tr.t("Bedingungen des Kanals")).strong());
            if !b.text.is_empty() {
                ui.label(&b.text);
            }
            if let Some(u) = &b.url {
                ui.hyperlink_to(tr.t("Vollständige Bedingungen"), u);
            }
            let mut ok = je.bestaetigt.as_ref().is_some_and(|(v, _)| *v == b.version);
            if ui
                .checkbox(&mut ok, tr.tf("Gelesen und einverstanden (Fassung {v})", &[("v", b.version.clone())]))
                .changed()
            {
                je.bestaetigt = ok.then(|| (b.version.clone(), jetzt()));
                gemerkt.setzen(&k.name, je.clone());
                self.meldung = gemerkt.speichern().err().map(|e| (e, true));
            }
        }
        // Angaben (L-14.6)
        if !k.angaben.is_empty() {
            ui.separator();
            egui::Grid::new("angaben").num_columns(2).show(ui, |ui| {
                for a in &k.angaben {
                    ui.label(if a.pflicht { format!("{} *", a.bezeichnung) } else { a.bezeichnung.clone() });
                    let w = self.angaben.entry(a.schluessel.clone()).or_default();
                    match a.art {
                        AngabeArt::Text | AngabeArt::Email => {
                            ui.add(egui::TextEdit::singleline(w).desired_width(300.0));
                        }
                        AngabeArt::Mehrzeilig => {
                            ui.add(egui::TextEdit::multiline(w).desired_rows(3).desired_width(300.0));
                        }
                        AngabeArt::JaNein => {
                            let mut an = w == "ja";
                            if ui.checkbox(&mut an, "").changed() {
                                *w = if an { "ja" } else { "nein" }.into();
                            }
                        }
                        AngabeArt::Auswahl => {
                            egui::ComboBox::from_id_salt(&a.schluessel).selected_text(w.clone()).show_ui(ui, |ui| {
                                for v in &a.werte {
                                    ui.selectable_value(w, v.clone(), v);
                                }
                            });
                        }
                    }
                    ui.end_row();
                }
            });
        }
        // Was gesendet wird
        let Some(spur) = fahrt.spuren.iter().find(|s| s.rolle == rolle) else { return };
        let Some(teil) = spur.teile.first() else { return };
        let dp_bibliothek::Quelle::Datei(video) = &bib.clips[teil.clip].quelle else {
            ui.label(tr.t("Diese Perspektive hat keine Videodatei."));
            return;
        };
        let begleit = dc_begleit::pfad_fuer(video);
        let mut werte = werte(fahrt, bib, rolle, ort);
        werte.extend(self.profilwerte.clone());
        werte.extend(self.angaben.clone());
        werte.insert("datei".into(), video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        werte.insert("kanal".into(), k.name.clone());
        ui.separator();
        ui.label(RichText::new(video.display().to_string()).monospace().small());
        // Verpixeln (L-14.9): Markierungen dieser Perspektive im Clip
        let (von_s, bis_s) = (teil.start_s, teil.start_s + teil.dauer_s);
        let n = crate::videoexport::markierungen_im_ausschnitt(fahrt, rolle, von_s, bis_s, &self.markierungen);
        let mut bereit = true;
        let mut gesendet_wird = video.clone();
        if n > 0 {
            ui.checkbox(
                &mut self.verpixeln,
                tr.tn("{n} Markierung verpixeln (neu kodiert)", "{n} Markierungen verpixeln (neu kodiert)", n),
            )
            .on_hover_text(
                tr.t("Die Perspektive wird dafür im Zwischenspeicher neu kodiert und diese Fassung gesendet. Eingebettete Telemetrie geht dabei verloren."),
            );
            if self.verpixeln {
                (bereit, gesendet_wird) = self.anonym_zeigen(ui, tr, bib, fahrt, rolle, (von_s, bis_s), video);
            }
        }
        let e = Einsendung {
            video: gesendet_wird.clone(),
            begleitdatei: begleit.is_file().then_some(begleit),
            dauer_s: teil.dauer_s,
            werte: werte.clone(),
        };
        if e.begleitdatei.is_some() && k.telemetrie {
            ui.label(RichText::new(tr.t("Telemetrie (Begleitdatei) wird mitgesendet.")).weak().small());
        }
        let mut probleme =
            if bereit { pruefen(&k, &e, je.bestaetigt.as_ref().map(|(v, _)| v.as_str())) } else { Vec::new() };
        for p in &probleme {
            ui.label(RichText::new(problem_text(tr, p)).color(fb(ui, crate::zeitleiste::ORANGE)));
        }
        if !bereit {
            // Senden erst mit der verpixelten Fassung
            probleme.push(Problem::DateiFehlt(gesendet_wird.clone()));
        }
        if historie.schon_gesendet(&k.name, video) {
            ui.label(
                RichText::new(tr.t("Schon einmal an diesen Kanal gesendet.")).color(fb(ui, crate::zeitleiste::ORANGE)),
            );
        }
        // Senden (L-14.8: nur auf Klick)
        let angaben_merken = |gemerkt: &mut Gemerkt, je: &mut JeKanal, angaben: &BTreeMap<String, String>| {
            je.angaben = angaben.clone();
            gemerkt.setzen(&k.name, je.clone());
            gemerkt.speichern().err()
        };
        if let Some(adresse) = k.mailto(&werte) {
            if ui.add_enabled(probleme.is_empty(), egui::Button::new(tr.t("E-Mail-Programm öffnen"))).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(adresse));
                let f = angaben_merken(gemerkt, &mut je, &self.angaben);
                let h = historie.hinzufuegen(dp_einsendung::Eintrag {
                    zeit: jetzt(),
                    kanal: k.name.clone(),
                    datei: video.clone(),
                    status: Status::EmailGeoeffnet,
                    quittung: String::new(),
                });
                self.meldung = f.or(h.err()).map(|x| (x, true)).or_else(|| {
                    Some((
                        tr.t("Bitte das Video im E-Mail-Programm anhängen:").to_owned()
                            + " "
                            + &e.video.display().to_string(),
                        false,
                    ))
                });
            }
        } else {
            self.http_senden(ui, tr, &k, &e, video, &probleme, gemerkt, &mut je, historie);
        }
        self.meldung_zeigen(ui);
        // Historie (L-14.7)
        egui::CollapsingHeader::new(tr.t("Bisherige Einsendungen")).id_salt("historie").show(ui, |ui| {
            if historie.eintraege.is_empty() {
                ui.label(RichText::new(tr.t("Noch keine.")).weak());
            }
            for e in historie.eintraege.iter().rev().take(30) {
                let status = match e.status {
                    Status::Gesendet => tr.t("gesendet"),
                    Status::Fehler => tr.t("Fehler"),
                    Status::Abgebrochen => tr.t("abgebrochen"),
                    Status::EmailGeoeffnet => tr.t("E-Mail geöffnet"),
                };
                let datei = e.datei.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(format!("{} · {} · {datei} · {status}", crate::texte::uhrzeit(e.zeit as f64), e.kanal));
                if !e.quittung.is_empty() {
                    ui.label(RichText::new(&e.quittung).weak().small());
                }
            }
        });
    }

    /// Verpixelte Fassung zeigen bzw. erstellen. Liefert, ob sie fertig ist, und die zu sendende Datei.
    #[cfg(feature = "ffmpeg")]
    #[allow(clippy::too_many_arguments)]
    fn anonym_zeigen(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        bib: &Bibliothek,
        fahrt: &Fahrt,
        rolle: Rolle,
        ausschnitt: (f64, f64),
        video: &Path,
    ) -> (bool, PathBuf) {
        let Some(ordner) = anonym_ordner() else {
            ui.label(
                RichText::new(tr.t("Kein Zwischenspeicher gefunden."))
                    .color(crate::farben::fb(ui, crate::zeitleiste::ROT)),
            );
            return (false, video.to_owned());
        };
        let eigene: Vec<&Markierung> = self.markierungen.iter().filter(|m| m.rolle == rolle.name()).collect();
        let ziel = anonym_ziel(&ordner, video, &eigene, self.ausrichtung.get(rolle.name()));
        // Lauf für ein anderes Ziel (Perspektive oder Markierungen geändert): abbrechen
        if self.anonym.as_ref().is_some_and(|a| a.ziel != ziel) {
            self.anonym = None;
        }
        if let Some(a) = &self.anonym {
            let (anteil, stand) = a.lauf.stand();
            match stand {
                dp_export::Stand::Laeuft => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::ProgressBar::new(anteil)
                                .desired_width(300.0)
                                .text(tr.t("Verpixelte Fassung wird erstellt …")),
                        );
                        if ui.button(tr.t("Abbrechen")).clicked() {
                            a.lauf.abbrechen();
                        }
                    });
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    return (false, ziel);
                }
                dp_export::Stand::Fertig(_) => self.anonym = None,
                dp_export::Stand::Fehler(f) => {
                    self.meldung = Some((f, true));
                    self.anonym = None;
                }
                dp_export::Stand::Abgebrochen => self.anonym = None,
            }
        }
        if ziel.is_file() {
            ui.label(RichText::new(tr.t("Gesendet wird die verpixelte Fassung:")).weak().small());
            ui.label(RichText::new(ziel.display().to_string()).monospace().small());
            return (true, ziel);
        }
        if ui.button(tr.t("Verpixelte Fassung erstellen")).clicked() {
            // nur die jeweils letzte Fassung behalten
            if let Ok(rd) = std::fs::read_dir(&ordner) {
                for e in rd.flatten() {
                    if ziel.parent() != Some(e.path().as_path()) {
                        let _ = std::fs::remove_dir_all(e.path());
                    }
                }
            }
            let auftrag = ziel.parent().map(std::fs::create_dir_all).transpose().ok().and_then(|_| {
                crate::videoexport::anonym_auftrag(
                    bib,
                    fahrt,
                    rolle,
                    ausschnitt,
                    &self.ausrichtung,
                    &self.markierungen,
                    ziel.clone(),
                )
            });
            match auftrag {
                Some(a) => {
                    self.meldung = None;
                    self.anonym = Some(Anonym { ziel: ziel.clone(), lauf: dp_export::Lauf::starten(a) });
                }
                None => self.meldung = Some((tr.t("Verpixeln ist hier nicht möglich.").to_owned(), true)),
            }
        }
        (false, ziel)
    }

    #[cfg(not(feature = "ffmpeg"))]
    #[allow(clippy::too_many_arguments)]
    fn anonym_zeigen(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        _: &Bibliothek,
        _: &Fahrt,
        _: Rolle,
        _: (f64, f64),
        video: &Path,
    ) -> (bool, PathBuf) {
        ui.label(RichText::new(tr.t("Verpixeln ist in dieser Ausgabe nicht enthalten.")).weak());
        (false, video.to_owned())
    }

    fn meldung_zeigen(&self, ui: &mut egui::Ui) {
        if let Some((m, fehler)) = &self.meldung {
            let c = if *fehler { crate::zeitleiste::ROT } else { crate::zeitleiste::GRUEN };
            ui.label(RichText::new(m).color(crate::farben::fb(ui, c)));
        }
    }

    #[cfg(feature = "online-karte")]
    #[allow(clippy::too_many_arguments)]
    fn http_senden(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        k: &Kanal,
        e: &Einsendung,
        original: &Path,
        probleme: &[Problem],
        gemerkt: &mut Gemerkt,
        je: &mut JeKanal,
        historie: &mut Historie,
    ) {
        use std::sync::atomic::Ordering;
        let tus = matches!(k.ziel, dp_einsendung::Ziel::Tus { .. });
        match &self.senden {
            None => {
                // angefangener Upload derselben Datei an diesen Kanal (L-14.8)
                let offen = historie.offen_fuer(&k.name, &e.video).filter(|_| tus).map(|o| (o.url.clone(), o.zeit));
                let mut fortsetzen = None;
                ui.horizontal(|ui| {
                    let text = if offen.is_some() { tr.t("Fortsetzen") } else { tr.t("Senden") };
                    if ui.add_enabled(probleme.is_empty(), egui::Button::new(RichText::new(text).strong())).clicked() {
                        fortsetzen = Some(offen.as_ref().map(|o| o.0.clone()));
                    }
                    if let Some((_, zeit)) = &offen {
                        ui.label(
                            RichText::new(tr.tf(
                                "Angefangen {zeit} – geht an der abgebrochenen Stelle weiter.",
                                &[("zeit", crate::texte::uhrzeit(*zeit as f64))],
                            ))
                            .weak()
                            .small(),
                        );
                        if ui.small_button(tr.t("Neu beginnen")).clicked()
                            && let Err(f) = historie.offen_entfernen(&k.name, &e.video)
                        {
                            self.meldung = Some((f, true));
                        }
                    }
                });
                if let Some(fortsetzen) = fortsetzen {
                    je.angaben = self.angaben.clone();
                    gemerkt.setzen(&k.name, je.clone());
                    self.meldung = gemerkt.speichern().err().map(|x| (x, true));
                    let stand = std::sync::Arc::new(std::sync::Mutex::new((0, 0, None)));
                    let abbrechen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    let angelegt = std::sync::Arc::new(std::sync::Mutex::new(None));
                    let (st, ab, an, kanal, einsendung, ctx) =
                        (stand.clone(), abbrechen.clone(), angelegt.clone(), k.clone(), e.clone(), ui.ctx().clone());
                    std::thread::spawn(move || {
                        let mut melden = |f: dp_einsendung::Fortschritt| {
                            if let Ok(mut s) = st.lock() {
                                (s.0, s.1) = (f.bytes, f.gesamt);
                            }
                            ctx.request_repaint();
                        };
                        let mut merken = |o: &str| {
                            if let Ok(mut a) = an.lock() {
                                *a = Some(o.to_owned());
                            }
                            ctx.request_repaint();
                        };
                        let r = dp_einsendung::senden_mit(
                            &kanal,
                            &einsendung,
                            crate::karte::USER_AGENT,
                            &ab,
                            &mut melden,
                            fortsetzen.as_deref(),
                            &mut merken,
                        );
                        if let Ok(mut s) = st.lock() {
                            s.2 = Some(r);
                        }
                        ctx.request_repaint();
                    });
                    self.senden = Some(Senden {
                        stand,
                        abbrechen,
                        kanal: k.name.clone(),
                        datei: original.to_owned(),
                        gesendet: e.video.clone(),
                        angelegt,
                    });
                }
            }
            Some(s) => {
                // neu angelegten Upload sofort merken, damit ein Abbruch (auch ein Absturz) fortgesetzt werden kann
                if let Some(o) = s.angelegt.lock().ok().and_then(|mut a| a.take())
                    && let Err(f) = historie.offen_merken(&s.kanal, &s.gesendet, &o)
                {
                    self.meldung = Some((f, true));
                }
                let (bytes, gesamt, ergebnis) = s.stand.lock().map(|x| (x.0, x.1, x.2.clone())).unwrap_or_default();
                match ergebnis {
                    None => {
                        ui.horizontal(|ui| {
                            let anteil = if gesamt > 0 { bytes as f32 / gesamt as f32 } else { 0.0 };
                            ui.add(egui::ProgressBar::new(anteil).desired_width(300.0).text(format!(
                                "{} / {} MB",
                                tr.zahl(bytes as f64 / 1e6, 1),
                                tr.zahl(gesamt as f64 / 1e6, 1)
                            )));
                            if ui.button(tr.t("Abbrechen")).clicked() {
                                s.abbrechen.store(true, Ordering::Relaxed);
                            }
                        });
                    }
                    Some(r) => {
                        let abgebrochen = s.abbrechen.load(Ordering::Relaxed);
                        let (status, quittung) = match &r {
                            Ok(q) => (Status::Gesendet, q.text.clone()),
                            Err(_) if abgebrochen => (Status::Abgebrochen, String::new()),
                            Err(f) => (Status::Fehler, f.clone()),
                        };
                        let eintrag = dp_einsendung::Eintrag {
                            zeit: jetzt(),
                            kanal: s.kanal.clone(),
                            datei: s.datei.clone(),
                            status,
                            quittung: quittung.clone(),
                        };
                        let mut h = historie.hinzufuegen(eintrag).err();
                        if status == Status::Gesendet {
                            h = h.or(historie.offen_entfernen(&s.kanal, &s.gesendet).err());
                        }
                        let fortsetzbar = tus && historie.offen_fuer(&s.kanal, &s.gesendet).is_some();
                        self.meldung = Some(match (status, h) {
                            (_, Some(f)) => (f, true),
                            (Status::Gesendet, None) => (format!("{} {quittung}", tr.t("Gesendet.")), false),
                            (Status::Abgebrochen, None) if fortsetzbar => {
                                (tr.t("Abgebrochen – „Fortsetzen“ macht an dieser Stelle weiter.").to_owned(), true)
                            }
                            (Status::Abgebrochen, None) => {
                                (tr.t("Abgebrochen – erneut senden ist jederzeit möglich.").to_owned(), true)
                            }
                            (_, None) => (quittung, true),
                        });
                        self.senden = None;
                    }
                }
            }
        }
    }

    #[cfg(not(feature = "online-karte"))]
    #[allow(clippy::too_many_arguments)]
    fn http_senden(
        &mut self,
        ui: &mut egui::Ui,
        tr: &Uebersetzer,
        _: &Kanal,
        _: &Einsendung,
        _: &Path,
        _: &[Problem],
        _: &mut Gemerkt,
        _: &mut JeKanal,
        _: &mut Historie,
    ) {
        ui.label(RichText::new(tr.t("Senden ist in dieser Ausgabe nicht enthalten.")).weak());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn beispiel_ist_gueltig() {
        let k: dp_einsendung::Kanal = serde_json::from_str(super::BEISPIEL).unwrap();
        assert!(k.bedingungen.is_some() && k.angaben.len() == 4);
    }
}
