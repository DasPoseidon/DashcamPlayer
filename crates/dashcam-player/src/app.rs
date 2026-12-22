//! Hauptfenster: Bibliothek (links), Perspektiven (Mitte, frei verschiebbar), Karte/Telemetrie/Ereignisse (rechts),
//! Bedienung und Zeitleiste (unten).

mod einstellungen_seiten;

use crate::einstellungen::Einstellungen;
use crate::farben::fb;
use crate::lesezeichen::Lesezeichenliste;
use crate::wiedergabe::Wiedergabe;
use crate::zeitleiste::{BLAU, GRUEN, ORANGE, ROT};
use crate::{Start, import, karte, texte, zeitleiste, zuschnitt};
use dc_heuristik::Rolle;
use dc_tempolimit::Limit;
use dp_bibliothek::vergleich::Lauf;
use dp_bibliothek::{Bibliothek, HudPunkt, Optionen, Quelle, Speicher, zeit};
use dp_l10n::{Sprache, Uebersetzer};
use egui::{Align2, Color32, FontId, Id, Rect, RichText, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    FrontGross,
    Raster,
    BildImBild,
    /// Front groß, die Heckkamera oben in der Mitte wie ein Innenspiegel: gespiegelt, nur der mittlere Ausschnitt.
    Rueckspiegel,
    /// Eigenes Layout aus den Einstellungen (Index).
    Eigen(usize),
}

/// Wie oft die Bibliotheksordner auf Änderungen geprüft werden.
const BEOBACHTEN_ALLE: std::time::Duration = std::time::Duration::from_secs(20);

enum Nachricht {
    /// Fertige und alle Dateien, was gerade geschieht; `true`: beim Einlesen der Zuschnitte.
    Stand(usize, usize, dp_bibliothek::Taetigkeit, bool),
    /// Fahrten aus dem Zwischenspeicher, solange neue Dateien noch ausgewertet werden.
    Vorschau(Bibliothek),
    Fertig(Bibliothek),
    Abgebrochen,
}

/// Laufendes Einlesen.
struct Einlesen {
    rx: Receiver<Nachricht>,
    /// Fertige und alle Dateien.
    stand: (usize, usize),
    /// Was gerade geschieht (`true`: bei den Zuschnitten).
    taetigkeit: Option<(dp_bibliothek::Taetigkeit, bool)>,
    /// Beginn des Auswertens neuer Dateien (Zeit, dann fertige Dateien) – für die Restzeit. Was aus dem
    /// Zwischenspeicher kommt, ist davor fertig und zählt nicht mit.
    messung: Option<(Instant, usize)>,
    /// Stand der Zuschnitte (fertig, alle), sobald sie eingelesen werden.
    stand_zuschnitte: Option<(usize, usize)>,
    /// Vorschauen werden gezeigt (die Liste stammt aus diesem Einlesen und wird mit jeder weiteren aufgefrischt).
    vorschau: bool,
    /// Fahrt und Stelle behalten (Auffrischen nach Änderungen im Ordner)?
    auffrischen: bool,
    abbrechen: Arc<AtomicBool>,
}

pub struct App {
    tr: Uebersetzer,
    start: Start,
    beginn: Instant,
    bibliothek: Option<Bibliothek>,
    einlesen: Option<Einlesen>,
    wiedergabe: Option<Wiedergabe>,
    layout: Layout,
    /// Name beim Speichern eines eigenen Layouts.
    layout_name_entwurf: String,
    layout_stand: u32,
    /// Von Hand verschobene Perspektiven nach dem Einrasten (L-3.2): relativ zur Fläche, gilt bis zum nächsten
    /// Layoutwechsel.
    raster_rects: Option<Vec<[f32; 4]>>,
    /// Lage der Perspektiven-Fenster im letzten Bild und ob sie seit dem Drücken verändert wurden.
    raster_letzte: Vec<Option<Rect>>,
    raster_bewegt: Vec<bool>,
    /// `--ziehen`: Schritt des eingespielten Ziehens.
    ziehen_schritt: u32,
    /// Größe der Fläche für die Perspektiven beim letzten Anordnen.
    flaeche: Option<Rect>,
    /// Seitenverhältnisse, mit denen die Fenster zuletzt angeordnet wurden – das erste echte Bild kann ein anderes haben.
    aspekte_zuletzt: Vec<f32>,
    /// Eine Perspektive füllt die ganze Videofläche (Doppelklick bzw. Knöpfe in der Titelleiste).
    maximiert: Option<usize>,
    /// Die maximierte Perspektive zeigt das Programmfenster im Vollbild (sonst nur maximiert im Fenster).
    maximiert_vollbild: bool,
    /// Nur die Frontkamera zeigen und dekodieren (Einstellung beim Öffnen, Knopf „Nur Front“).
    nur_front: bool,
    /// Das Programmfenster ist im Vollbild, weil eine Perspektive maximiert ist.
    vollbild: bool,
    /// Das Vergleichsfenster füllt die Programmfläche (Programmfenster im Vollbild).
    vergleich_vollbild: bool,
    /// Perspektiven, die in einem eigenen Programmfenster laufen (L-3.2), statt in der Videofläche.
    eigene_fenster: Vec<Rolle>,
    /// Vergleich in einem eigenen Programmfenster.
    vergleich_eigen: bool,
    tempo: f64,
    foto: Option<Arc<AtomicBool>>,
    meldung: Option<String>,
    /// Hinweis ohne Fehler (z. B. Ergebnis einer Hintergrundarbeit) – eigenes Fenster, nicht unter „Fehler“.
    hinweis: Option<String>,
    einstellungen: Einstellungen,
    /// `None` mit `--ohne-einstellungen`: nichts lesen, nichts schreiben.
    einstellungen_pfad: Option<PathBuf>,
    einstellungen_offen: bool,
    /// Ordner, die das letzte Einlesen ergänzt haben (eingesteckte Karten bzw. die Bibliothek).
    ergaenzt: Vec<PathBuf>,
    /// „nur Speicherkarte“ in der Bibliothek: die eingesteckte Karte ganz einlesen, nur ihre Fahrten zeigen; und ob
    /// so eingelesen ist.
    nur_karte: bool,
    /// Mit „Ordner öffnen …“ geöffnet: nur die Aufnahmen dieses Ordners – keine ergänzten aus Bibliothek oder Karte,
    /// keine Zuschnitte von anderswo.
    nur_ordner: bool,
    ergaenzt_ganz: bool,
    /// Gewählter Bereich im Einstellungsfenster.
    einstellungen_bereich: einstellungen_seiten::Bereich,
    /// Laufender Einrichtungsassistent.
    assistent: Option<einstellungen_seiten::Assistent>,
    /// Fenster „Profile“ (L-19) und der Name im Eingabefeld (Profilindex, Entwurf).
    profile_offen: bool,
    profil_name: Option<(usize, String)>,
    /// Nach dem Einlesen an diese Stelle springen (Kamerazeit) und In/Out darum setzen (Vorschlag zum Nachsichern).
    sprung_nach_einlesen: Option<f64>,
    /// Nach dem Einlesen die Fahrt an dieser Stelle öffnen (Zeit, Zuschnitt), sonst die nächste danach – nach dem
    /// Papierkorb, der die offene Fahrt betraf.
    fahrt_nach_einlesen: Option<Stelle>,
    /// Vom Zuschnitt-Dialog gewünscht: diese Dateien in den Papierkorb, danach dorthin (siehe `fahrt_nach_einlesen`).
    papierkorb_wunsch: Option<(Vec<PathBuf>, Option<Stelle>)>,
    /// Zuletzt eingelesener Ordner.
    ordner: Option<PathBuf>,
    /// Angezeigt wird die Bibliothek (nicht ein einzelner Ordner oder die Demo).
    ist_bibliothek: bool,
    /// Beobachtung der Bibliotheksordner: letzte Prüfung, letzter Stand, laufende Prüfung.
    beobachtet: Option<Instant>,
    stand: Option<u64>,
    stand_lauf: Option<Receiver<u64>>,
    /// Begleitdateien neben die Clips der Bibliothek (L-1.6, Opt-in): noch zu prüfen bzw. laufendes Schreiben.
    begleit_pruefen: bool,
    begleit_lauf: Option<Receiver<dp_import::KartenBericht>>,
    /// Schon versucht (ohne Telemetrie oder mit Fehler) – nicht bei jedem Einlesen erneut.
    begleit_versucht: std::collections::HashSet<PathBuf>,
    /// In- und Out-Punkt (s ab Fahrtbeginn).
    marken: (Option<f64>, Option<f64>),
    zuschnitt: Option<zuschnitt::Dialog>,
    /// Rückfrage „Verwerfen“: Dateien der offenen Aufnahme (Perspektive, Pfad, gewählt) für den Papierkorb.
    verwerfen: Option<Vec<(String, PathBuf, bool)>>,
    videoexport: Option<crate::videoexport::Dialog>,
    /// Proxies erstellen (L-3.6) im Hintergrund.
    #[cfg(feature = "ffmpeg")]
    proxy_lauf: Option<crate::proxies::Lauf>,
    /// Für welche Fahrt die Automatik schon Proxies angestoßen hat.
    #[cfg(feature = "ffmpeg")]
    proxy_auto_fahrt: Option<usize>,
    /// Platz und Zahl der Proxies (für die Einstellungen; `None` = neu zählen).
    proxy_belegt: Option<(u64, usize)>,
    /// Bibliothek filtern: nur dieser Tag (Tage seit 1970), nur gesicherte Fahrten.
    filter: dp_bibliothek::filter::Filter,
    /// Filter „nur im Kartenausschnitt“ (der Ausschnitt kommt jedes Bild aus der Karte).
    filter_ausschnitt: bool,
    /// Fahrten, die die Liste links gerade zeigt (nach den Filtern) – für „Alle Fahrten“ auf der Karte.
    liste: Vec<usize>,
    /// Kalender offen: gezeigter Monat (Jahr, Monat).
    kalender: Option<(i64, i64)>,
    /// Benannte Orte (L-8.3) und der gerade anzulegende (Breite, Länge, Radius, Name).
    orte: crate::benannte_orte::Ortsliste,
    neuer_ort: Option<(f64, f64, f64, String)>,
    /// Start- und Zielorte der Fahrten aus der Offline-Karte.
    ortsnamen: crate::ortsnamen::Ortsnamen,
    kartensuche: import::Kartensuche,
    lesezeichen: Lesezeichenliste,
    /// Notizen zu Fahrten (L-15) und die gerade bearbeitete (Fahrtbeginn, Text).
    fahrtnotizen: crate::notizen::Fahrtnotizen,
    /// GPS-Korrekturen von Hand (L-5.6) und der offene Dialog dazu.
    korrekturen: crate::gps_korrektur::Korrekturen,
    gps_korrektur: Option<crate::gps_korrektur::Dialog>,
    /// Fahrten von Hand getrennt/zusammengeführt (L-8.1).
    eingriffe: crate::eingriffe::Gespeichert,
    notiz_entwurf: Option<(f64, String)>,
    /// Notizen zu Aufnahmen (Gruppen der Dateien aller Perspektiven, L-15.1).
    aufnahmenotizen: crate::notizen::Fahrtnotizen,
    /// Entwurf der Notiz zur Aufnahme: Beginn der Aufnahme (Kamerazeit), Text.
    aufnahme_entwurf: Option<(f64, String)>,
    verworfen: crate::vorschlaege::Verworfen,
    /// Notiz für das nächste Lesezeichen.
    lesezeichen_notiz: String,
    karte: karte::Karte,
    /// Ergebnis von „Was war hier?“ (Fenster offen, solange `Some`).
    durchfahrten: Option<Vec<dp_bibliothek::orte::Durchfahrt>>,
    /// Fenster „Alle Ereignisse“ (L-7.4) und Filter: gesichert, Parkmodus, G-Spitze, starkes Bremsen, Ausweichen.
    ereignisse_offen: bool,
    /// Durchfahrten ortsgleich vergleichen (L-10): Auswahl in „Was war hier?“ und laufender Vergleich.
    vergleich_wahl: Vec<usize>,
    vergleich: Option<VergleichZustand>,
    /// Fehlersuche: mit `DP_VERGLEICH_PROTOKOLL=DATEI.csv` je Bild die Zeiten aller Fahrten im Vergleich.
    vergleich_protokoll: Option<std::io::BufWriter<std::fs::File>>,
    /// Sichtbarer Bereich der Zeitleiste je Fahrt (Index, Ausschnitt).
    ausschnitt: Option<(usize, zeitleiste::Ausschnitt)>,
    /// Erscheinungsbild dieses Laufs (Kommandozeile oder Einstellung) und das zuletzt gesetzte samt Systemthema.
    thema_lauf: crate::farben::Erscheinungsbild,
    thema_angewandt: Option<(crate::farben::Erscheinungsbild, Option<bool>)>,
    /// Größe des Startfensters schon mit dem Bildschirm verglichen?
    fenster_eingepasst: bool,
    systemthema: crate::systemthema::Systemthema,
    /// In der Fahrtenliste zum Vergleich vorgemerkte Fahrten (L-10.3), als Fahrtbeginn – bleibt beim Auffrischen.
    vergleich_fahrten: Vec<(f64, bool)>,
    /// Fahrten mit gemeinsamer Strecke zu einer Fahrt (L-10.8), Ergebnisfenster.
    aehnliche: Option<AehnlicheSuche>,
    vergleich_vorgemerkt_starten: bool,
    /// Tempolimits der gewählten Fahrt (L-11).
    limits: Option<crate::limits::Limits>,
    ereignis_filter: [bool; 5],
    import: Option<import::Dialog>,
    /// Einsendung an Kanäle (L-14): Dialog, gemerkte Angaben, Historie.
    einsenden: Option<crate::einsenden::Dialog>,
    /// Ordner-Ablauf: Ungesichtet → Clips → Eingesendet.
    ablauf: Option<crate::ablauf::Fenster>,
    gemerkt: dp_einsendung::gemerkt::Gemerkt,
    historie: dp_einsendung::Historie,
    /// OCR-Rückfall (L-6.5): Dialog und gelernte Schriften.
    ocr: Option<crate::ocr::Dialog>,
    /// Hupen und Pieptöne der gewählten Fahrt (L-12), im Hintergrund ausgewertet.
    tonsignale: Option<crate::tonsignale::TonSignale>,
    schriften: crate::ocr::Schriften,
    /// Einstellungen (Tesseract an, Pfad, ocrs an, Modelle-Stand), nach denen der Textleser zuletzt gewählt wurde.
    tesseract_fuer: Option<(bool, String, bool, u32)>,
    /// ocrs: Modelle werden geladen (Ergebnis), letzte Meldung, Zähler für neu geladene Modelle.
    #[cfg(feature = "ocrs")]
    ocrs_laden: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    #[cfg(feature = "ocrs")]
    ocrs_meldung: Option<String>,
    #[cfg(feature = "ocrs")]
    ocrs_stand: u32,
    /// Automatischer OCR-Lauf nach dem Einlesen (L-6): Lauf und Zahl der Dateien; `ocr_pruefen`: nach dem nächsten
    /// Einlesen nach Kandidaten suchen.
    #[cfg(feature = "ffmpeg")]
    ocr_auto: Option<(crate::ocr::Lauf, usize)>,
    ocr_pruefen: bool,
    /// Tempolimits für alle Fahrten vorab laden (L-11.3): Abruf mit Stand, und wie viele Gebiete schon gespeichert
    /// sind (GPS-Punkte der Bibliothek, gespeichert, alle).
    #[cfg(feature = "online-karte")]
    limits_vorab: Option<(dc_tempolimit::Abruf, (usize, usize))>,
    #[cfg(feature = "online-karte")]
    limits_stand: Option<(usize, usize, usize)>,
    /// Im nächsten Bild zu dieser Fahrt und Stelle (s ab Fahrtbeginn) wechseln.
    zur_stelle: Option<(usize, f64)>,
    /// Im nächsten Bild neu einlesen und auffrischen (neue Zuschnitte, OCR-Spur, GPS-Korrektur).
    neu_einlesen: bool,
    /// Schmale Ansicht (Telefon im Hochformat): welcher Bereich gerade zu sehen ist.
    bereich: Bereich,
    /// Laden der Offline-Karte (Größe ermitteln, dann laden).
    #[cfg(feature = "online-karte")]
    offline_auftrag: Option<crate::offline::Auftrag>,
    /// Angaben zur geladenen Offline-Karte (neu gelesen, wenn sich die Datei ändert).
    offline_info: Option<(Option<std::time::SystemTime>, Option<crate::offline::Info>)>,
}

/// Bereiche der schmalen Ansicht – dort ist immer nur einer zu sehen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bereich {
    Fahrten,
    Video,
    Karte,
}

/// Unterhalb dieser Breite (Punkte) zeigt der Player die schmale Ansicht.
const SCHMAL_BIS: f32 = 720.0;

/// Einstellungen schreiben; Fehlermeldung zurück.
fn speichern(e: &Einstellungen, pfad: Option<&Path>) -> Option<String> {
    let p = pfad?;
    // die wirksamen Werte gehören dem aktiven Profil
    let mut e = e.clone();
    crate::profile::aktiv_sichern(&mut e);
    e.speichern(p).err().map(|f| format!("{}: {f}", p.display()))
}

/// Layout aus seinem Namen: `front`, `raster`, `bib` oder ein eigenes Layout.
fn layout_aus_name(name: &str, e: &Einstellungen) -> Option<Layout> {
    match name {
        "front" => Some(Layout::FrontGross),
        "raster" => Some(Layout::Raster),
        "bib" => Some(Layout::BildImBild),
        "rueckspiegel" => Some(Layout::Rueckspiegel),
        n => e.eigene_layouts.iter().position(|l| l.name == n).map(Layout::Eigen),
    }
}

/// Name eines Layouts (Gegenstück zu [`layout_aus_name`]).
fn layout_kennung(l: Layout, e: &Einstellungen) -> String {
    match l {
        Layout::FrontGross => "front".into(),
        Layout::Raster => "raster".into(),
        Layout::BildImBild => "bib".into(),
        Layout::Rueckspiegel => "rueckspiegel".into(),
        Layout::Eigen(k) => e.eigene_layouts.get(k).map(|l| l.name.clone()).unwrap_or_default(),
    }
}

impl App {
    pub fn neu(cc: &eframe::CreationContext<'_>, start: Start) -> Self {
        let einstellungen_pfad = if start.ohne_einstellungen { None } else { Einstellungen::pfad() };
        let erster_start = einstellungen_pfad.as_ref().is_some_and(|p| !p.exists());
        let mut einstellungen = Einstellungen::laden(einstellungen_pfad.as_deref());
        einstellungen.anheben();
        let sprache = start
            .sprache
            .as_deref()
            .or(einstellungen.sprache.as_deref())
            .and_then(Sprache::aus_kuerzel)
            .unwrap_or_else(Sprache::system);
        let mut app = Self {
            tr: Uebersetzer::neu(sprache),
            start: start.clone(),
            beginn: Instant::now(),
            bibliothek: None,
            einlesen: None,
            wiedergabe: None,
            layout_name_entwurf: String::new(),
            // Kommandozeile, sonst das zuletzt gewählte, sonst das Standardlayout des aktiven Profils
            layout: start
                .layout
                .as_deref()
                .and_then(|n| layout_aus_name(n, &einstellungen))
                .or_else(|| layout_aus_name(&einstellungen.letztes_layout, &einstellungen))
                .or_else(|| {
                    crate::profile::aktiv(&einstellungen)
                        .and_then(|i| layout_aus_name(&einstellungen.profile[i].layout, &einstellungen))
                })
                .unwrap_or(Layout::FrontGross),
            layout_stand: 0,
            raster_rects: None,
            raster_letzte: Vec::new(),
            raster_bewegt: Vec::new(),
            ziehen_schritt: 0,
            flaeche: None,
            aspekte_zuletzt: Vec::new(),
            maximiert: None,
            maximiert_vollbild: false,
            nur_front: false,
            vollbild: false,
            vergleich_vollbild: false,
            eigene_fenster: match start.eigenes_fenster.as_deref() {
                Some(n) => Rolle::aus_name(n).into_iter().collect(),
                None => Vec::new(),
            },
            vergleich_eigen: start.eigenes_fenster.as_deref() == Some("vergleich"),
            tempo: 1.0,
            foto: None,
            meldung: None,
            hinweis: None,
            einstellungen,
            einstellungen_pfad,
            einstellungen_offen: false,
            ergaenzt: Vec::new(),
            nur_karte: false,
            nur_ordner: false,
            ergaenzt_ganz: false,
            einstellungen_bereich: einstellungen_seiten::Bereich::Automatiken,
            assistent: None,
            profile_offen: start.fenster.as_deref() == Some("profile"),
            profil_name: None,
            sprung_nach_einlesen: None,
            fahrt_nach_einlesen: None,
            papierkorb_wunsch: None,
            ordner: None,
            ist_bibliothek: false,
            liste: Vec::new(),
            beobachtet: None,
            stand: None,
            stand_lauf: None,
            begleit_pruefen: true,
            begleit_lauf: None,
            begleit_versucht: std::collections::HashSet::new(),
            marken: (None, None),
            zuschnitt: None,
            verwerfen: None,
            videoexport: None,
            #[cfg(feature = "ffmpeg")]
            proxy_lauf: None,
            #[cfg(feature = "ffmpeg")]
            proxy_auto_fahrt: None,
            proxy_belegt: None,
            filter: Default::default(),
            filter_ausschnitt: false,
            kalender: None,
            orte: crate::benannte_orte::Ortsliste::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::benannte_orte::Ortsliste::pfad()
            }),
            neuer_ort: None,
            ortsnamen: Default::default(),
            kartensuche: import::Kartensuche::neu(),
            lesezeichen: Lesezeichenliste::laden(if start.ohne_einstellungen {
                None
            } else {
                Lesezeichenliste::pfad()
            }),
            lesezeichen_notiz: String::new(),
            korrekturen: crate::gps_korrektur::Korrekturen::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::gps_korrektur::Korrekturen::pfad()
            }),
            gps_korrektur: None,
            eingriffe: crate::eingriffe::Gespeichert::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::eingriffe::Gespeichert::pfad()
            }),
            fahrtnotizen: crate::notizen::Fahrtnotizen::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::notizen::Fahrtnotizen::pfad()
            }),
            notiz_entwurf: None,
            aufnahmenotizen: crate::notizen::Fahrtnotizen::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::notizen::Fahrtnotizen::pfad_aufnahmen()
            }),
            aufnahme_entwurf: None,
            verworfen: crate::vorschlaege::Verworfen::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::vorschlaege::Verworfen::pfad()
            }),
            karte: karte::Karte::neu(),
            durchfahrten: None,
            ereignisse_offen: false,
            vergleich_wahl: Vec::new(),
            vergleich: None,
            vergleich_protokoll: std::env::var_os("DP_VERGLEICH_PROTOKOLL")
                .and_then(|p| std::fs::File::create(p).ok())
                .map(std::io::BufWriter::new),
            ausschnitt: None,
            thema_lauf: crate::farben::Erscheinungsbild::System,
            thema_angewandt: None,
            fenster_eingepasst: false,
            systemthema: crate::systemthema::Systemthema::default(),
            vergleich_fahrten: Vec::new(),
            aehnliche: None,
            vergleich_vorgemerkt_starten: false,
            limits: None,
            ereignis_filter: [true; 5],
            import: None,
            #[cfg(feature = "ffmpeg")]
            ocr_auto: None,
            ocr_pruefen: false,
            #[cfg(feature = "online-karte")]
            limits_vorab: None,
            #[cfg(feature = "online-karte")]
            limits_stand: None,
            neu_einlesen: false,
            zur_stelle: None,
            einsenden: (start.fenster.as_deref() == Some("einsenden")).then(crate::einsenden::Dialog::neu),
            ablauf: (start.fenster.as_deref() == Some("ablage")).then(crate::ablauf::Fenster::neu),
            gemerkt: dp_einsendung::gemerkt::Gemerkt::laden(
                crate::pfade::daten().filter(|_| !start.ohne_einstellungen).map(|d| d.join("einsendung-angaben.json")),
            ),
            historie: dp_einsendung::Historie::laden(
                crate::pfade::daten().filter(|_| !start.ohne_einstellungen).map(|d| d.join("einsendungen.json")),
            ),
            ocr: (start.fenster.as_deref() == Some("ocr")).then(crate::ocr::Dialog::neu),
            tonsignale: None,
            tesseract_fuer: None,
            #[cfg(feature = "ocrs")]
            ocrs_laden: None,
            #[cfg(feature = "ocrs")]
            ocrs_meldung: None,
            #[cfg(feature = "ocrs")]
            ocrs_stand: 0,
            schriften: crate::ocr::Schriften::laden(if start.ohne_einstellungen {
                None
            } else {
                crate::ocr::Schriften::pfad()
            }),
            bereich: match start.bereich.as_deref() {
                Some("karte") => Bereich::Karte,
                Some("video") => Bereich::Video,
                Some(_) => Bereich::Fahrten,
                // Wer gleich abspielen lässt (Android-Demo), will das Video sehen
                None if start.abspielen => Bereich::Video,
                None => Bereich::Fahrten,
            },
            #[cfg(feature = "online-karte")]
            offline_auftrag: None,
            offline_info: None,
        };
        app.einstellungen_offen = start.fenster.as_deref().is_some_and(|f| f.starts_with("einstellungen"));
        if let Some(b) = start.fenster.as_deref().and_then(|f| f.strip_prefix("einstellungen:")) {
            app.einstellungen_bereich = einstellungen_seiten::Bereich::aus_kennung(b);
        }
        // Einrichtungsassistent: beim ersten Start alle Bereiche, nach einem Update die mit neuen Einstellungen –
        // nicht für Bildschirmfotos, nicht wenn ein anderes Fenster ausdrücklich verlangt ist (`--fenster …`; der
        // Assistent sperrt sonst die Bedienung des Fensters davor) und ohne Einstellungsdatei (außer ausdrücklich mit
        // `--fenster assistent`)
        let stand = app.einstellungen.assistent_stand;
        if start.fenster.as_deref() == Some("assistent") {
            app.assistent = Some(einstellungen_seiten::Assistent {
                schritte: einstellungen_seiten::Bereich::neu_seit(0),
                schritt: 0,
                erster_start: true,
            });
        } else if app.einstellungen_pfad.is_some()
            && start.bildschirmfoto.is_none()
            && start.fenster.is_none()
            && stand < einstellungen_seiten::ASSISTENT_STAND
        {
            let schritte = einstellungen_seiten::Bereich::neu_seit(if erster_start { 0 } else { stand });
            if !schritte.is_empty() {
                app.assistent = Some(einstellungen_seiten::Assistent { schritte, schritt: 0, erster_start });
            }
        }
        app.ereignisse_offen = start.fenster.as_deref() == Some("ereignisse");
        app.karte.gross = start.fenster.as_deref() == Some("karte");
        if start.fenster.as_deref() == Some("kalender") {
            app.kalender = Some((2026, 11));
            app.orte.alle.push(dp_bibliothek::filter::Ort {
                name: "Demo-Nord".into(),
                lat: 51.51,
                lon: 7.5,
                radius_m: 150.0,
            });
        }
        if start.fenster.as_deref() == Some("import")
            && let Some(k) = start.ordner.as_deref().and_then(dp_import::untersuchen)
        {
            app.import_oeffnen(k);
        }
        // Erscheinungsbild: Kommandozeile (nur für diesen Lauf) oder Einstellung; dem System folgt es laufend
        app.thema_lauf = start
            .thema
            .as_deref()
            .and_then(crate::farben::Erscheinungsbild::aus_text)
            .unwrap_or(app.einstellungen.erscheinungsbild);
        app.thema_lauf.anwenden(&cc.egui_ctx, None);
        app.thema_angewandt = Some((app.thema_lauf, None));
        if app.thema_lauf == crate::farben::Erscheinungsbild::System {
            app.systemthema = crate::systemthema::Systemthema::starten(&cc.egui_ctx);
        }
        app.einstellungen.online_karte |= start.online_karte;
        app.karte.alle |= start.alle_fahrten;
        if let Some(d) = &start.diagramme {
            let d: Vec<&str> = d.split(',').map(str::trim).collect();
            app.einstellungen.diagramme = crate::diagramme::Diagramme {
                tempo: d.contains(&"tempo"),
                g: d.contains(&"g"),
                gaspedal: d.contains(&"gaspedal"),
                lenkung: d.contains(&"lenkung"),
                ..app.einstellungen.diagramme
            };
        }
        app.karte_quelle(&cc.egui_ctx);
        let letzter = app.einstellungen.letzter_ordner.clone().filter(|o| o.is_dir());
        if start.demo {
            let mut d = dp_bibliothek::demo();
            if start.fenster.as_deref() == Some("einsenden") {
                d.fahrten[0].zuschnitt = true;
            }
            if start.fenster.as_deref() == Some("kalender") {
                // ein Zuschnitt der Demo-Fahrt (Bildschirmfotos der Fahrtenliste mit Zuschnitten)
                let mut z = d.fahrten[0].clone();
                z.start_s += 40.0;
                d.anhaengen(
                    dp_bibliothek::Bibliothek { clips: d.clips.clone(), fahrten: vec![z], ..Default::default() },
                    true,
                );
            }
            if matches!(start.fenster.as_deref(), Some("hier" | "vergleich" | "vorgemerkt" | "aehnliche")) {
                // zweite Durchfahrt derselben Strecke am Folgetag, 10 % langsamer
                let mut f = d.fahrten[0].clone();
                f.start_s += 86_400.0 + 3_600.0;
                for p in &mut f.gps {
                    p.t_s *= 1.1;
                    p.kmh = p.kmh.map(|v| v / 1.1);
                }
                d.fahrten.push(f);
            }
            if start.fenster.as_deref() == Some("profile") && start.ohne_einstellungen {
                // Beispielprofile für Bildschirmfotos (werden nicht gespeichert)
                let e = &mut app.einstellungen;
                e.ausrichtung
                    .insert("Heck".into(), crate::ansicht::Ausrichtung { spiegeln: true, drehung: 0, versatz_ms: 200 });
                e.perspektiven.insert("Heck".into(), "Heckscheibe".into());
                let i = crate::profile::anlegen(e, "Kombi", Some("novatek"));
                let p = &mut e.profile[i];
                (p.kamera, p.karte, p.layout, p.zeitzone_min) =
                    ("Viofo A229 Pro".into(), "A229 PRO".into(), "raster".into(), Some(60));
                crate::profile::anlegen(e, "Transporter", Some("tesla"));
                app.profil_wechseln(Some(i));
            }
            app.bibliothek_setzen(d);
        } else if let Some(o) = start.ordner {
            app.ordner_einlesen(o, cc.egui_ctx.clone());
        } else if app.einstellungen.automatik.letzten_ordner_oeffnen {
            if app.hat_bibliothek() {
                app.bibliothek_einlesen(cc.egui_ctx.clone(), false);
            } else if let Some(o) = letzter {
                app.ordner_oeffnen(o, cc.egui_ctx.clone());
            }
        }
        app
    }

    fn bibliothek_setzen(&mut self, b: Bibliothek) {
        self.begleit_pruefen = true;
        self.wiedergabe = None;
        self.ocr_pruefen = true;
        self.profil_erkennen(&b);
        let leer = b.fahrten.is_empty();
        let ziel = self.sprung_nach_einlesen.take().and_then(|z| {
            let i = b.fahrten.iter().position(|f| !f.zuschnitt && f.start_s <= z && z <= f.start_s + f.dauer_s)?;
            Some((i, z - b.fahrten[i].start_s, b.fahrten[i].dauer_s))
        });
        let danach =
            self.fahrt_nach_einlesen.take().and_then(|(z, zuschnitt)| fahrt_an_stelle(&b.fahrten, z, zuschnitt));
        self.bibliothek = Some(b);
        if let Some((i, t)) = danach {
            self.fahrt_waehlen(i, true);
            if t > 0.0
                && let Some(w) = &mut self.wiedergabe
            {
                w.suchen(t);
            }
        } else if let Some((i, t, dauer)) = ziel {
            self.fahrt_waehlen(i, true);
            if let Some(w) = &mut self.wiedergabe {
                w.suchen((t - 10.0).max(0.0));
            }
            self.marken = (Some((t - 10.0).max(0.0)), Some((t + 5.0).min(dauer)));
        } else if !leer {
            self.fahrt_waehlen(0, false);
        }
    }

    /// Rückmeldungen des Vorab-Ladens der Tempolimits abholen.
    #[cfg(feature = "online-karte")]
    fn limits_vorab_pruefen(&mut self) {
        let Some((a, stand)) = &mut self.limits_vorab else { return };
        let mut ende = None;
        while let Ok(m) = a.rx.try_recv() {
            match m {
                dc_tempolimit::Meldung::Fortschritt(n, g) => *stand = (n, g),
                dc_tempolimit::Meldung::Fertig(_, 0, _) => {
                    ende = Some(self.tr.t("Tempolimits für alle Fahrten gespeichert").to_owned())
                }
                dc_tempolimit::Meldung::Fertig(_, fehlend, _) => {
                    ende = Some(self.tr.tn(
                        "{n} Gebiet konnte nicht geladen werden",
                        "{n} Gebiete konnten nicht geladen werden",
                        fehlend,
                    ))
                }
                dc_tempolimit::Meldung::Fehler(e) => ende = Some(e),
            }
        }
        if let Some(m) = ende {
            self.meldung = Some(m);
            self.limits_vorab = None;
            self.limits_stand = None;
        }
    }

    /// Einstellungen: Tempolimits für alle Fahrten der Bibliothek vorab laden (L-11.3), danach auch ohne Netz.
    #[cfg(feature = "online-karte")]
    fn tempolimits_vorab(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr.clone();
        let (Some(b), Some(speicher)) = (&self.bibliothek, crate::pfade::cache().map(|d| d.join("tempolimits"))) else {
            return;
        };
        if !self.einstellungen.tempolimits {
            return;
        }
        let gps: Vec<dc_tempolimit::GpsPunkt> =
            b.fahrten.iter().filter(|f| !f.zuschnitt).flat_map(|f| crate::limits::punkte(&f.gps)).collect();
        if gps.is_empty() {
            return;
        }
        // nur neu zählen, wenn sich die Bibliothek geändert hat (sonst je Bild viele Dateizugriffe)
        if self.limits_stand.is_none_or(|(n, _, _)| n != gps.len()) {
            let (da, alle) = dc_tempolimit::speicherstand(&gps, &speicher);
            self.limits_stand = Some((gps.len(), da, alle));
        }
        let Some((_, da, alle)) = self.limits_stand else { return };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(tr.tf(
                    "Bibliothek: {n} von {m} Gebieten gespeichert",
                    &[("n", da.to_string()), ("m", alle.to_string())],
                ))
                .weak()
                .small(),
            );
            if self.limits_vorab.is_none()
                && da < alle
                && ui
                    .small_button(tr.t("Vorab laden"))
                    .on_hover_text(tr.t("Tempolimits für alle Fahrten jetzt laden – danach auch ohne Netz."))
                    .clicked()
            {
                let ctx = ui.ctx().clone();
                let ua = concat!(
                    "DashcamPlayer/",
                    env!("CARGO_PKG_VERSION"),
                    " (+https://github.com/DasPoseidon/DashcamPlayer)"
                );
                let a = dc_tempolimit::Abruf::starten(&gps, Some(speicher), ua, move || ctx.request_repaint());
                self.limits_vorab = Some((a, (0, alle)));
            }
        });
    }

    /// Automatischer OCR-Lauf nach dem Einlesen (L-6, Standard aus): liest im Hintergrund die Einblendung neuer
    /// Aufnahmen, deren Schrift gelernt ist, und liest danach neu ein (aus dem Zwischenspeicher).
    #[cfg(feature = "ffmpeg")]
    fn ocr_automatisch(&mut self, ctx: &egui::Context) {
        if !self.einstellungen.automatik.ocr_beim_einlesen {
            self.ocr_auto = None;
            return;
        }
        if let Some((l, _)) = &self.ocr_auto {
            let s = l.stand();
            if s.ende {
                self.neu_einlesen |= s.treffer > 0;
                self.ocr_auto = None;
            }
            return;
        }
        // nicht neben einem Einlesen oder dem Lernen der Schrift
        if !self.ocr_pruefen || self.einlesen.is_some() || self.ocr.is_some() {
            return;
        }
        self.ocr_pruefen = false;
        let (Some(b), Some(ziel)) = (&self.bibliothek, crate::ocr::ordner()) else { return };
        let clips = crate::ocr::kandidaten(b, &self.schriften, &ziel);
        if clips.is_empty() {
            return;
        }
        let n = clips.len();
        let region = crate::ocr::region(&b.fahrten);
        let s = &self.schriften;
        let lauf = crate::ocr::Lauf::starten(clips, s.clone(), None, region, ziel, ctx);
        self.ocr_auto = Some((lauf, n));
    }

    /// Profil zu den eingelesenen Aufnahmen erkennen (L-19.2): Kartenkennung, wenn der Ordner eine erkannte
    /// Speicherkarte ist, sonst die Kameraart.
    fn profil_erkennen(&mut self, b: &Bibliothek) {
        let e = &self.einstellungen;
        if !e.automatik.profil_erkennen || e.profile.is_empty() {
            return;
        }
        let karte = self.ordner.as_deref().and_then(|o| {
            let k = self.kartensuche.karten.iter().find(|k| o.starts_with(&k.pfad))?;
            crate::profile::kartenkennung(&k.pfad)
        });
        let art = crate::profile::kameraart(b);
        let neu = crate::profile::erkennen(&e.profile, e.profil.as_deref(), karte.as_deref(), art);
        if let Some(i) = neu
            && crate::profile::aktiv(e) != Some(i)
        {
            let name = e.profile[i].name.clone();
            self.profil_wechseln(Some(i));
            self.hinweis = Some(self.tr.tf("Profil „{p}“ gewählt (erkannt).", &[("p", name)]));
        }
    }

    /// Zu einem Profil wechseln: seine Werte gelten ab jetzt, sein Standardlayout wird gezeigt.
    fn profil_wechseln(&mut self, neu: Option<usize>) {
        let layout = crate::profile::wechseln(&mut self.einstellungen, neu);
        if let Some(l) = layout.and_then(|n| layout_aus_name(&n, &self.einstellungen))
            && l != self.layout
        {
            self.layout = l;
            self.layout_stand += 1;
            self.raster_rects = None;
            self.einstellungen.letztes_layout = layout_kennung(l, &self.einstellungen);
        }
        self.profil_name = None;
        self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
    }

    /// Fahrt `i` öffnen. `gewaehlt`: vom Nutzer ausgewählt (Klick in der Liste, „Ansehen“, Sprung zu einer Stelle) –
    /// nur dann spielt sie mit „sofort abspielen“ gleich los, nicht nach dem Start, Einlesen oder Durchsuchen einer
    /// Speicherkarte.
    fn fahrt_waehlen(&mut self, i: usize, gewaehlt: bool) {
        let Some(b) = &self.bibliothek else { return };
        let mut w = Wiedergabe::neu(
            b,
            i,
            self.einstellungen.hardware_dekodierung,
            crate::proxies::ordner().as_deref(),
            self.einstellungen.aufloesung,
        );
        w.tempo(self.tempo);
        if let Some(z) = self.start.zeit {
            w.suchen(z);
        }
        if self.start.abspielen || (gewaehlt && self.einstellungen.automatik.sofort_abspielen) {
            w.umschalten();
        }
        self.wiedergabe = Some(w);
        self.maximiert = None;
        self.nur_front = self.einstellungen.nur_front || self.start.nur_front;
        self.marken = self.start.marken.map_or((None, None), |(a, b)| (Some(a), Some(b)));
        self.zuschnitt = None;
        self.videoexport = None;
        if self.start.fenster.as_deref() == Some("videoexport")
            && let (Some(b), Some((von, bis))) = (&self.bibliothek, self.start.marken)
        {
            self.videoexport = Some(crate::videoexport::Dialog::neu(
                b,
                &b.fahrten[i],
                von,
                bis,
                crate::videoexport::Vorgaben {
                    wahl: self.einstellungen.videoexport.clone(),
                    ausrichtung: &self.einstellungen.ausrichtung,
                    perspektiven: self.einstellungen.perspektiven.clone(),
                    meilen: self.einstellungen.meilen,
                    karte: self.offline_pfad().filter(|_| self.einstellungen.offline_karte),
                    ton_rolle: self.wiedergabe.as_ref().and_then(|w| {
                        let (r, i) = w.ton_rollen();
                        r.get(i).copied()
                    }),
                },
            ));
        }
        if matches!(self.start.fenster.as_deref(), Some("hier" | "vergleich"))
            && let Some(b) = &self.bibliothek
            && let Some(p) = b.fahrten[i].gps.get(20)
        {
            self.karte.abfrage = Some((p.lat, p.lon, 50.0));
            self.durchfahrten = Some(dp_bibliothek::orte::was_war_hier(b, p.lat, p.lon, 50.0));
        }
        if self.start.fenster.as_deref() == Some("zuschnitt")
            && let (Some(b), Some((von, bis))) = (&self.bibliothek, self.start.marken)
        {
            self.zuschnitt = Some(zuschnitt::Dialog::neu(
                b,
                &b.fahrten[i],
                von,
                bis,
                zuschnitt::Vorgaben {
                    ziel: self.einstellungen.zuschnitt_ziel.clone(),
                    begleitdatei: self.einstellungen.zuschnitt_begleitdatei,
                    gps_einbetten: self.einstellungen.zuschnitt_gps_einbetten,
                    bibliothek: self.papierkorb_ordner(),
                    vorlage: self.einstellungen.zuschnitt_vorlage.clone(),
                    karte: self.offline_pfad(),
                    ort_unbekannt: self.einstellungen.ort_unbekannt.clone(),
                    perspektiven: self.einstellungen.perspektiven.clone(),
                    ohne: self.einstellungen.zuschnitt_ohne.clone(),
                },
            ));
        }
        self.layout_stand += 1;
    }

    /// Einzelnen Ordner (oder eine Karte) anzeigen.
    fn ordner_einlesen(&mut self, ordner: PathBuf, ctx: egui::Context) {
        self.nur_ordner = false;
        self.ordner_lesen(ordner, ctx);
    }

    /// „Ordner öffnen …“: nur die Aufnahmen dieses Ordners.
    fn ordner_oeffnen(&mut self, ordner: PathBuf, ctx: egui::Context) {
        self.nur_ordner = true;
        self.ordner_lesen(ordner, ctx);
    }

    fn ordner_lesen(&mut self, ordner: PathBuf, ctx: egui::Context) {
        self.ordner = Some(ordner.clone());
        self.ist_bibliothek = false;
        self.einstellungen.letzter_ordner = Some(ordner.clone());
        self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
        self.filter.tag = None;
        self.lesen(vec![ordner], ctx, false);
    }

    /// Ordner, die die Fahrten ergänzen (abschaltbar): beim Durchsehen einer Karte die Bibliothek samt „Ungesichtet“
    /// (dorthin verschobene Aufnahmen fehlen sonst in der Fahrt), in der Bibliothek die eingesteckten Karten.
    fn ergaenzung(&self, ordner: &[PathBuf]) -> Vec<PathBuf> {
        if self.nur_ordner && !self.ist_bibliothek {
            return Vec::new();
        }
        if !self.einstellungen.automatik.fahrten_ergaenzen && !self.karte_ganz() {
            return Vec::new();
        }
        let kandidaten: Vec<PathBuf> = if self.ist_bibliothek {
            self.kartensuche.karten.iter().map(|k| k.pfad.clone()).collect()
        } else if ordner.iter().all(|o| self.ist_karte(o)) {
            self.bibliotheks_ordner()
        } else {
            Vec::new()
        };
        // nichts, was schon eingelesen wird (oder es enthält)
        kandidaten.into_iter().filter(|k| !ordner.iter().any(|o| k.starts_with(o) || o.starts_with(k))).collect()
    }

    /// Liegt `o` auf einer erkannten Speicherkarte (oder der im Import-Dialog)?
    fn ist_karte(&self, o: &Path) -> bool {
        self.kartensuche.karten.iter().any(|k| o.starts_with(&k.pfad))
            || self.import.as_ref().is_some_and(|d| o.starts_with(d.karte_pfad()))
    }

    /// Gerade wird eine Speicherkarte durchgesehen (nicht die Bibliothek).
    fn karte_gezeigt(&self) -> bool {
        !self.ist_bibliothek && !self.nur_ordner && self.ordner.as_deref().is_some_and(|o| self.ist_karte(o))
    }

    /// „nur Speicherkarte“ wirkt: Karte durchgesehen, Haken gesetzt. Dann wird die Bibliothek ergänzend gelesen (auch
    /// wenn das Ergänzen sonst aus ist), damit erkennbar ist, was dort schon liegt.
    fn karte_ganz(&self) -> bool {
        self.nur_karte && self.karte_gezeigt()
    }

    /// Alle Bibliotheksordner anzeigen. `auffrischen`: Fahrt und Stelle behalten (nach Änderungen im Ordner).
    fn bibliothek_einlesen(&mut self, ctx: egui::Context, auffrischen: bool) {
        self.ordner = None;
        self.ist_bibliothek = true;
        if !auffrischen {
            self.filter.tag = None;
            self.stand = None;
        }
        self.lesen(self.bibliotheks_ordner(), ctx, auffrischen);
    }

    /// Wie eingelesen wird (aus Einstellungen, Korrekturen und Eingriffen).
    fn optionen(&self) -> Optionen {
        let (einzeln, ohne_unterordner) = self.einstellungen.ablauf_regeln();
        Optionen {
            einzeln,
            ohne_unterordner,
            max_luecke_s: self.einstellungen.max_luecke_s,
            telemetrie: self.einstellungen.automatik.telemetrie_lesen,
            schwellen: self.einstellungen.schwellen,
            ocr_ordner: crate::ocr::ordner(),
            korrekturen: self.korrekturen.alle.clone(),
            eingriffe: self.eingriffe.e.clone(),
            ergaenzung: Vec::new(),
            ergaenzung_ganz: false,
            auslassen: Vec::new(),
            import_ablage: crate::pfade::import_ablage(),
            // Telemetrie nicht kopierter Aufnahmen gehört zur Bibliothek, nicht zu einer Karte oder einem Ordner
            import_telemetrie: self.ist_bibliothek,
        }
    }

    fn lesen(&mut self, ordner: Vec<PathBuf>, ctx: egui::Context, auffrischen: bool) {
        let (tx, rx) = channel();
        let mit_speicher = self.einstellungen.automatik.zwischenspeicher;
        let mut optionen = self.optionen();
        optionen.ergaenzung = self.ergaenzung(&ordner);
        self.ergaenzt = optionen.ergaenzung.clone();
        self.ergaenzt_ganz = self.karte_ganz();
        // Zuschnitte immer für sich – liegen sie in einem eingelesenen Ordner, dort auslassen. Außerhalb der Bibliothek
        // nur die Zuschnitte im geöffneten Ordner selbst
        let mut zuschnitte = self.zuschnitt_ordner();
        if !self.ist_bibliothek {
            zuschnitte.retain(|z| ordner.iter().any(|o| z.starts_with(o)));
        }
        optionen.auslassen.clone_from(&zuschnitte);
        let abbrechen = Arc::new(AtomicBool::new(false));
        let halt = abbrechen.clone();
        std::thread::spawn(move || {
            let speicher =
                crate::pfade::cache().filter(|_| mit_speicher).and_then(|d| Speicher::neu(d.join("analysen")).ok());
            let tx2 = tx.clone();
            let ctx2 = ctx.clone();
            let melden = |zuschnitt: bool| {
                let (tx, ctx) = (tx2.clone(), ctx2.clone());
                move |m: dp_bibliothek::Meldung| {
                    let _ = tx.send(match m {
                        dp_bibliothek::Meldung::Stand { fertig, gesamt, taetigkeit } => {
                            Nachricht::Stand(fertig, gesamt, taetigkeit, zuschnitt)
                        }
                        // Vorschau nur für die eigentlichen Ordner
                        dp_bibliothek::Meldung::Vorschau(_) if zuschnitt => return,
                        dp_bibliothek::Meldung::Vorschau(b) => Nachricht::Vorschau(b),
                    });
                    ctx.request_repaint();
                }
            };
            let ergebnis =
                dp_bibliothek::einlesen_melden(&ordner, speicher.as_ref(), &optionen, &halt, &mut melden(false))
                    .and_then(|mut b| {
                        // die Fahrten schon zeigen, während die Zuschnitte noch eingelesen werden
                        if !zuschnitte.is_empty() {
                            melden(false)(dp_bibliothek::Meldung::Vorschau(b.clone()));
                        }
                        // Zuschnitte getrennt einlesen: sonst landen sie (gleiche Kamerazeit) in der Originalfahrt. Ohne
                        // Ergänzung – sonst würde die eingesteckte Karte hier ein zweites Mal durchsucht (Bericht
                        // 2026-12-16: lange Pause nach „m von m Dateien“) und ihre Dateien kämen zu den Zuschnitten.
                        if !zuschnitte.is_empty() {
                            let ohne = Optionen { ergaenzung: Vec::new(), ergaenzung_ganz: false, ..optionen.clone() };
                            let zb = dp_bibliothek::einlesen_melden(
                                &zuschnitte,
                                speicher.as_ref(),
                                &ohne,
                                &halt,
                                &mut melden(true),
                            )?;
                            b.anhaengen(zb, true);
                        }
                        Some(b)
                    });
            let _ = tx.send(ergebnis.map_or(Nachricht::Abgebrochen, Nachricht::Fertig));
            ctx.request_repaint();
        });
        self.einlesen = Some(Einlesen {
            rx,
            stand: (0, 0),
            taetigkeit: None,
            messung: None,
            stand_zuschnitte: None,
            vorschau: false,
            auffrischen,
            abbrechen,
        });
    }

    /// Bibliotheksordner auf Änderungen prüfen (im Hintergrund, abschaltbar) und bei Bedarf auffrischen.
    fn beobachten(&mut self, ctx: &egui::Context) {
        if !self.ist_bibliothek || !self.einstellungen.automatik.ordner_beobachten || self.einlesen.is_some() {
            return;
        }
        if let Some(rx) = &self.stand_lauf
            && let Ok(neu) = rx.try_recv()
        {
            self.stand_lauf = None;
            let alt = self.stand.replace(neu);
            if alt.is_some_and(|a| a != neu) {
                self.bibliothek_einlesen(ctx.clone(), true);
                return;
            }
        }
        if self.stand_lauf.is_none() && self.beobachtet.is_none_or(|t| t.elapsed() >= BEOBACHTEN_ALLE) {
            self.beobachtet = Some(Instant::now());
            let mut ordner = self.bibliotheks_ordner();
            ordner.extend(self.zuschnitt_ordner());
            let (tx, rx) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(dp_bibliothek::stand(&ordner));
                ctx2.request_repaint();
            });
            self.stand_lauf = Some(rx);
        }
        ctx.request_repaint_after(BEOBACHTEN_ALLE);
    }

    /// Begleitdateien neben die Clips der Bibliotheksordner schreiben (L-1.6) – nur nach Opt-in in den Einstellungen,
    /// im Hintergrund nach dem Einlesen. Nur Front-Videos (bzw. ohne erkennbare Perspektive) mit eingebetteter
    /// Telemetrie, nur wo noch keine Begleitdatei liegt; nie auf Speicherkarten oder außerhalb der Bibliotheksordner.
    fn begleitdateien_schreiben(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.begleit_lauf
            && let Ok(b) = rx.try_recv()
        {
            self.begleit_lauf = None;
            self.begleit_versucht.extend(b.fehler.iter().map(|(p, _)| p.clone()));
            if let Some((p, e)) = b.fehler.first() {
                self.meldung = Some(format!("{}: {e}", p.display()));
            } else if !b.dateien.is_empty() {
                self.hinweis = Some(self.tr.tn(
                    "{n} Begleitdatei neben die Clips geschrieben",
                    "{n} Begleitdateien neben die Clips geschrieben",
                    b.dateien.len(),
                ));
            }
        }
        if !self.einstellungen.begleitdateien_bibliothek {
            // beim Einschalten gleich prüfen
            self.begleit_pruefen = true;
            return;
        }
        if !self.begleit_pruefen || self.begleit_lauf.is_some() || self.einlesen.is_some() || !self.ist_bibliothek {
            return;
        }
        self.begleit_pruefen = false;
        let Some(bib) = &self.bibliothek else { return };
        let karten: Vec<PathBuf> = self.kartensuche.karten.iter().map(|k| k.pfad.clone()).collect();
        let videos = begleit_kandidaten(bib, &self.bibliotheks_ordner(), &karten, &self.begleit_versucht);
        if videos.is_empty() {
            return;
        }
        self.begleit_versucht.extend(videos.iter().cloned());
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let halt = std::sync::atomic::AtomicBool::new(false);
            let _ = tx.send(dp_import::begleitdateien_schreiben(&videos, &halt, &mut |_, _| {}));
            ctx.request_repaint();
        });
        self.begleit_lauf = Some(rx);
    }

    /// Neue Bibliothek nach dem Auffrischen: dieselbe Fahrt an derselben Stelle weiter zeigen.
    fn bibliothek_auffrischen(&mut self, b: Bibliothek) {
        self.begleit_pruefen = true;
        let vorher = self.wiedergabe.as_ref().zip(self.bibliothek.as_ref()).map(|(w, alt)| {
            let f = &alt.fahrten[w.fahrt];
            (
                f.start_s,
                f.zuschnitt,
                f.spuren.iter().map(|s| s.teile.len()).collect::<Vec<_>>(),
                w.zeit(),
                w.uhr.laeuft(),
            )
        });
        let Some((start, zuschnitt, teile, t, lief)) = vorher else {
            self.bibliothek_setzen(b);
            return;
        };
        // gleiche Fahrt: gleicher Beginn und gleiche Art (ein Zuschnitt kann zur selben Zeit beginnen)
        let neu = b.fahrten.iter().position(|f| f.start_s == start && f.zuschnitt == zuschnitt);
        let gleich =
            neu.is_some_and(|j| b.fahrten[j].spuren.iter().map(|s| s.teile.len()).collect::<Vec<_>>() == teile);
        self.bibliothek = Some(b);
        match neu {
            Some(j) if gleich => {
                if let Some(w) = &mut self.wiedergabe {
                    w.fahrt = j;
                }
            }
            Some(j) => {
                let marken = self.marken;
                self.fahrt_waehlen(j, false);
                self.marken = marken;
                if let Some(w) = &mut self.wiedergabe {
                    w.suchen(t);
                    if lief != w.uhr.laeuft() {
                        w.umschalten();
                    }
                }
            }
            None => {
                self.wiedergabe = None;
                if self.bibliothek.as_ref().is_some_and(|b| !b.fahrten.is_empty()) {
                    self.fahrt_waehlen(0, false);
                }
            }
        }
    }

    fn einlesen_pruefen(&mut self) {
        let Some(e) = &mut self.einlesen else { return };
        let mut fertig = None;
        let mut vorschau = None;
        let mut abgebrochen = false;
        while let Ok(n) = e.rx.try_recv() {
            match n {
                Nachricht::Stand(a, b, t, zuschnitt) => {
                    // die Zuschnitte zählen für sich (mit eigener Restzeit)
                    if zuschnitt {
                        if e.stand_zuschnitte.is_none() {
                            e.messung = None;
                        }
                        e.stand_zuschnitte = Some((a, b));
                    } else {
                        e.stand = (a, b);
                    }
                    if e.messung.is_none() && matches!(t, dp_bibliothek::Taetigkeit::Auswerten(..)) {
                        e.messung = Some((Instant::now(), a));
                    }
                    e.taetigkeit = Some((t, zuschnitt));
                }
                Nachricht::Vorschau(b) => vorschau = Some(b),
                Nachricht::Fertig(b) => fertig = Some(b),
                Nachricht::Abgebrochen => abgebrochen = true,
            }
        }
        // schon ausgewertete Fahrten gleich zeigen (nicht beim Auffrischen – da ist die alte Liste noch da – und nicht,
        // wenn danach an eine bestimmte Stelle gesprungen werden soll); weitere Vorschauen und das Ende frischen nur
        // noch auf (die gewählte Fahrt bleibt)
        if let Some(b) = vorschau
            && fertig.is_none()
        {
            if e.vorschau {
                self.bibliothek_auffrischen(b);
            } else if !e.auffrischen && self.sprung_nach_einlesen.is_none() {
                e.vorschau = true;
                e.auffrischen = true;
                self.bibliothek_setzen(b);
            }
        }
        let Some(e) = &self.einlesen else { return };
        let auffrischen = e.auffrischen;
        if abgebrochen {
            self.einlesen = None;
            self.hinweis = Some(if self.einstellungen.automatik.zwischenspeicher {
                self.tr
                    .t("Einlesen abgebrochen. Schon ausgewertete Dateien liegen im Zwischenspeicher – beim nächsten Einlesen geht es dort weiter.")
                    .to_owned()
            } else {
                self.tr.t("Einlesen abgebrochen.").to_owned()
            });
        }
        if let Some(b) = fertig {
            self.einlesen = None;
            if auffrischen {
                self.bibliothek_auffrischen(b);
            } else {
                self.bibliothek_setzen(b);
            }
        }
    }

    fn bildschirmfoto(&mut self, ctx: &egui::Context) {
        let Some(ziel) = self.start.bildschirmfoto.clone() else { return };
        match &self.foto {
            None if self.beginn.elapsed().as_secs_f64() >= self.start.nach_sekunden && self.einlesen.is_none() => {
                let fertig = Arc::new(AtomicBool::new(false));
                let f2 = fertig.clone();
                ctx.request_screenshot(move |bild| {
                    if let Err(e) = png_speichern(&ziel, &bild) {
                        eprintln!("Bildschirmfoto: {e}");
                    }
                    f2.store(true, Ordering::SeqCst);
                });
                self.foto = Some(fertig);
            }
            Some(f) if f.load(Ordering::SeqCst) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            _ => {}
        }
        ctx.request_repaint();
    }

    fn tasten(&mut self, ctx: &egui::Context) {
        let Some(w) = &mut self.wiedergabe else { return };
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let fahrt_start = self.bibliothek.as_ref().map(|b| b.fahrten[w.fahrt].start_s);
        if ctx.input(|i| i.key_pressed(egui::Key::B))
            && let Some(s) = fahrt_start
        {
            let notiz = std::mem::take(&mut self.lesezeichen_notiz);
            if let Err(e) = self.lesezeichen.setzen(s + w.zeit().floor(), &notiz) {
                self.meldung = Some(e);
            }
        }
        // Esc: Vollbild beenden (Vergleich bzw. Perspektive)
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.vergleich_vollbild {
                self.vergleich_vollbild = false;
            } else if self.maximiert.is_some() {
                self.maximiert = None;
                self.layout_stand += 1;
            }
        }
        // M: Ton an/aus
        if ctx.input(|i| i.key_pressed(egui::Key::M)) {
            self.einstellungen.ton = !self.einstellungen.ton;
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
        }
        let (j, k, l) =
            ctx.input(|i| (i.key_pressed(egui::Key::J), i.key_pressed(egui::Key::K), i.key_pressed(egui::Key::L)));
        if k {
            w.umschalten();
        }
        if l {
            // L: abspielen, bei laufender Wiedergabe schneller (bis 16×)
            if w.uhr.laeuft() {
                self.tempo = (self.tempo * 2.0).min(16.0);
                w.tempo(self.tempo);
            } else {
                self.tempo = 1.0;
                w.tempo(1.0);
                w.umschalten();
            }
        }
        if j {
            // J: langsamer; bei 1× und darunter 5 s zurück
            if w.uhr.laeuft() && self.tempo > 1.0 {
                self.tempo = (self.tempo / 2.0).max(1.0);
                w.tempo(self.tempo);
            } else {
                w.suchen((w.zeit() - 5.0).max(0.0));
            }
        }
        let (leer, komma, punkt, links, rechts, marke_in, marke_out) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Comma),
                i.key_pressed(egui::Key::Period),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::I),
                i.key_pressed(egui::Key::O),
            )
        });
        if marke_in {
            self.marken.0 = Some(w.zeit());
        }
        if marke_out {
            self.marken.1 = Some(w.zeit());
        }
        if leer {
            w.umschalten();
        }
        if komma {
            w.bild(-1.0);
        }
        if punkt {
            w.bild(1.0);
        }
        if links || rechts {
            let t = w.zeit() + if rechts { 2.0 } else { -2.0 };
            w.suchen(t.max(0.0));
        }
    }
}

impl App {
    /// Vergleichsfenster: die Front-Videos nebeneinander (bis zu vier, 2 × 2), die weiteren ortsgleich zur ersten
    /// (L-10). Ohne Video steht dort nur die Telemetrie (L-10.4).
    fn fenster_vergleich(&mut self, ctx: &egui::Context, tr: &Uebersetzer) {
        let (Some(vz), Some(w), Some(bib)) = (&mut self.vergleich, &self.wiedergabe, &self.bibliothek) else { return };
        if w.fahrt != vz.a_fahrt {
            self.vergleich = None;
            return;
        }
        let t_a = w.zeit();
        let (laeuft, tempo, lautstaerke) = (w.uhr.laeuft(), w.uhr.tempo(), self.einstellungen.lautstaerke);
        // weitere Perspektiven: welche es in einer der Fahrten gibt und welche gewählt sind
        let namen = self.einstellungen.vergleich_perspektiven.clone();
        let eigene_namen = self.einstellungen.perspektiven.clone();
        let mut extra: Vec<Rolle> = Vec::new();
        for p in w.perspektiven.iter().chain(vz.andere.iter().flat_map(|b| b.w.perspektiven.iter())) {
            if p.rolle != Rolle::Front && !extra.contains(&p.rolle) {
                extra.push(p.rolle);
            }
        }
        let gewaehlt: Vec<Rolle> = extra.iter().copied().filter(|r| namen.iter().any(|n| n == r.name())).collect();
        let mut namen_neu: Option<Vec<String>> = None;
        let bilder_laufen = laeuft;
        // bei anderem Tempo nur, wenn eingeschaltet
        let laeuft = laeuft && (self.einstellungen.ton_bei_tempo || (tempo - 1.0).abs() < 0.01);
        let mut zeiten: Vec<Option<f64>> = vec![Some(t_a)];
        // wie jede Fahrt folgt und mit welchem Tempo sie abgespielt wird (L-10.7)
        let mut laeufe: Vec<Option<Lauf>> = vec![None];
        let mut abspieltempi: Vec<Option<f64>> = vec![Some(tempo)];
        // Fehlersuche: eine Zeile je Bild – Zeit der ersten, dann je Fahrt Zeit, Art, Tempo, Sprung
        let mut zeile = self.vergleich_protokoll.as_ref().map(|_| format!("{t_a:.3}"));
        for b in &mut vz.andere {
            b.w.nur_rollen(Some(&gewaehlt));
            b.w.anpassen_setzen(self.einstellungen.aufloesung_anpassen);
            b.w.stroeme_anpassen(bilder_laufen);
            // auch über getrennte Wege und GPS-Lücken: gleichmäßig bis zur nächsten gemeinsamen Stelle
            let folgt = b.v.folgen(t_a);
            let t = folgt.map(|(t, _)| t);
            let faktor = b.v.tempo_b(t_a);
            b.t = t;
            let mut gesucht = false;
            if let Some(tb) = t {
                if (tb - b.letzte_t).abs() > 1.0 || tb < b.letzte_t - 0.05 {
                    b.w.suchen(tb);
                    gesucht = true;
                } else {
                    b.w.uhr_stellen(tb);
                }
                // steht B an der Stelle, während A dort wartet, schweigt sein Ton
                let weiter = tb > b.letzte_t;
                b.letzte_t = tb;
                b.w.aktualisieren_bei(ctx, tb);
                let tempo_b = faktor.filter(|f| *f > 0.01).map_or(tempo, |f| tempo * f);
                b.w.ton_aktualisieren_bei(b.ton, lautstaerke, tb, laeuft && weiter, tempo_b);
            } else {
                b.w.ton_aktualisieren_bei(false, lautstaerke, 0.0, false, tempo);
            }
            if let Some(z) = &mut zeile {
                // dazu die Zeit des Bildes, das die Front-Perspektive tatsächlich zeigt
                let gezeigt = front(&b.w).filter(|p| p.gezeigt >= 0.0).map(|p| p.gezeigt + p.zeitversatz);
                z.push_str(&format!(
                    ";{};{:?};{};{};{}",
                    t.map_or(String::new(), |t| format!("{t:.3}")),
                    folgt.map(|(_, l)| l),
                    faktor.map_or(String::new(), |f| format!("{f:.3}")),
                    gezeigt.map_or(String::new(), |g| format!("{g:.3}")),
                    if gesucht { "sprung" } else { "" }
                ));
            }
            zeiten.push(t);
            laeufe.push(folgt.map(|(_, l)| l));
            abspieltempi.push(faktor.map(|f| f * tempo));
        }
        if let (Some(z), Some(datei)) = (zeile, &mut self.vergleich_protokoll) {
            use std::io::Write;
            let _ = writeln!(datei, "{z}");
        }
        let mut ton_schalten: Option<usize> = None;
        let toene: Vec<bool> = std::iter::once(vz.ton_a).chain(vz.andere.iter().map(|b| b.ton)).collect();
        let meilen = self.einstellungen.meilen;
        let mut sprung = None;
        let mut umschalten = false;
        let mut bilder = 0;
        let mut leiten: Option<usize> = None;
        let mut start_hier = false;
        let spalten = if zeiten.len() > 2 { 2 } else { zeiten.len() };
        let mut offen = true;
        // Vollbild: eigenes Fenster über die ganze Fläche – das normale behält Lage und Größe
        let gross = self.vergleich_vollbild;
        let fenster_id = Id::unique(("vergleich", gross));
        let mut gross_umschalten = false;
        // eigenes Programmfenster (L-3.2): heraus bzw. zurück
        let eigen = self.vergleich_eigen;
        let mut eigen_umschalten = false;
        let mut fenster = egui::Window::new(tr.t("Durchfahrten vergleichen"))
            .id(fenster_id)
            .open(&mut offen)
            .order(egui::Order::Foreground);
        fenster = if gross {
            fenster.fixed_rect(ctx.content_rect().shrink(4.0)).collapsible(false)
        } else {
            fenster
                .pivot(egui::Align2::CENTER_CENTER)
                .default_pos(ctx.content_rect().center())
                .default_size(vec2(900.0, if zeiten.len() > 2 { 640.0 } else { 360.0 }))
        };
        let mut inhalt = |ui: &mut egui::Ui| {
            let hinweis = if gross { tr.t("Vollbild beenden (Esc)") } else { tr.t("Vollbild") };
            if eigen {
                // eigenes Programmfenster: Tasten und Vollbild hier, Schließen holt den Vergleich zurück
                let ctx = ui.ctx();
                let (leer, esc, zu) = ctx.input(|i| {
                    (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::Escape), i.viewport().close_requested())
                });
                umschalten |= leer;
                gross_umschalten |= esc && gross;
                eigen_umschalten |= zu;
                if ctx.input(|i| i.viewport().fullscreen).is_some_and(|v| v != gross) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(gross));
                }
            } else {
                // Knöpfe in der Titelleiste, links neben dem Schließen-Kreuz
                let oben = ui.max_rect().top();
                if let Some(leiste) = ui
                    .ctx()
                    .memory(|m| m.area_rect(fenster_id))
                    .map(|aussen| Rect::from_min_max(aussen.min, pos2(aussen.max.x, oben - 6.0)))
                    .filter(|l| l.height() >= 14.0)
                {
                    let knopf = Rect::from_center_size(
                        pos2(leiste.right() - 46.0, leiste.center().y),
                        vec2(24.0, (leiste.height() - 6.0).min(22.0)),
                    );
                    gross_umschalten = vollbild_knopf(ui, leiste, knopf, gross, hinweis);
                    eigen_umschalten =
                        fenster_knopf(ui, leiste, knopf.translate(vec2(-26.0, 0.0)), tr.t("In eigenem Fenster öffnen"));
                }
            }
            ui.horizontal_wrapped(|ui| {
                // eigene Bedienung – im Vollbild ist die Leiste unten verdeckt
                let text = if w.uhr.laeuft() { tr.t("Pause") } else { tr.t("Abspielen") };
                let abspielen = ui.button(text).on_hover_text(format!(
                    "{}\n{}",
                    tr.t("Leertaste oder Klick ins Bild"),
                    tr.t("Mausrad: Bild für Bild")
                ));
                umschalten |= abspielen.clicked();
                bilder = mausrad_schritte(ui, &abspielen);
                if eigen {
                    gross_umschalten |= ui.selectable_label(gross, tr.t("Vollbild")).on_hover_text(hinweis).clicked();
                    eigen_umschalten |= ui.button(tr.t("Zurück ins Hauptfenster")).clicked();
                }
                ui.label(RichText::new(texte::uhrzeit(bib.fahrten[vz.a_fahrt].start_s + t_a)).weak());
                if !extra.is_empty() {
                    ui.separator();
                    ui.label(tr.t("Weitere Perspektiven"));
                    for r in &extra {
                        let mut an = gewaehlt.contains(r);
                        if ui
                            .toggle_value(&mut an, texte::rolle(tr, *r, &eigene_namen))
                            .on_hover_text(tr.t("Unter jeder Fahrt zusätzlich zeigen – braucht mehr Rechenzeit."))
                            .changed()
                        {
                            let mut n = namen.clone();
                            n.retain(|x| x != r.name());
                            if an {
                                n.push(r.name().to_owned());
                            }
                            namen_neu = Some(n);
                        }
                    }
                }
            });
            let breite = (ui.available_width() - 8.0 * (spalten as f32 - 1.0)) / spalten as f32;
            let mut hoehe = breite * 9.0 / 16.0;
            let im_raster = spalten > 1 && !zeiten.len().is_multiple_of(spalten);
            let klein_hoehe = if gewaehlt.is_empty() {
                0.0
            } else {
                let k = gewaehlt.len() as f32;
                ((breite - 4.0 * (k - 1.0)) / k).min(breite / 2.0) * 9.0 / 16.0 + 4.0
            };
            if gross {
                // im Vollbild: alle Zeilen samt Tempo-Diagramm passen auf die Fläche
                let zeilen = zeiten.len().div_ceil(spalten) as f32;
                let diagramm = if im_raster { 40.0 } else { 230.0 };
                let frei = (ui.available_height() - diagramm) / zeilen - klein_hoehe - 56.0;
                hoehe = hoehe.min(frei).max(80.0);
            }
            let kacheln: Vec<(usize, Option<f64>, &Wiedergabe, Option<f64>)> =
                std::iter::once((vz.a_fahrt, Some(t_a), w, None))
                    .chain(vz.andere.iter().zip(&zeiten[1..]).map(|(b, t)| (b.fahrt, *t, &b.w, Some(b))))
                    .map(|(f, t, w2, b)| (f, t, w2, b.and_then(|b| b.v.unterschied_folgend(t_a))))
                    .collect();
            let jetzt = vz.andere.first().and_then(|b| b.v.strecke(t_a));
            // Tempo über der Strecke (L-10.2): Klick springt an die Stelle
            let kurven: Vec<(&[(f64, f64)], Color32)> = std::iter::once((&vz.kurve_a[..], crate::karte::BLAU))
                .chain(
                    vz.andere
                        .iter()
                        .enumerate()
                        .map(|(k, b)| (&b.kurve[..], VERGLEICH_FARBEN[k % VERGLEICH_FARBEN.len()])),
                )
                .collect();
            // Startpunkt und Tempo über der Strecke: bei ungerader Zahl von Fahrten im freien Feld unten rechts
            // (passt so besser auf einen 16:9-Bildschirm), sonst darunter
            let mut infos = |ui: &mut egui::Ui, d_hoehe: f32| {
                ui.horizontal(|ui| {
                        if let Some(s) = jetzt {
                            ui.label(
                                RichText::new(tr.tf("{m} m ab dem gemeinsamen Punkt", &[("m", tr.zahl(s, 0))])).weak(),
                            );
                        }
                        start_hier = ui
                            .add_enabled(
                                laeufe[1..].iter().any(|l| matches!(l, Some(Lauf::Ortsgleich | Lauf::Gestreckt))),
                                egui::Button::new(tr.t("Hier als Startpunkt")),
                            )
                            .on_hover_text(tr.t(
                                "Die jetzige Stelle wird der gemeinsame Punkt: Zeitabstände und Strecke zählen ab hier. Fahrten, die hier nicht vorbeikommen, fallen heraus.",
                            ))
                            .clicked();
                    });
                if let Some(s) = tempo_diagramm(ui, tr, &kurven, jetzt, meilen, d_hoehe) {
                    sprung = vz.andere.first().and_then(|b| b.v.zeit_a(s));
                }
            };
            let letzte_zeile = kacheln.len().div_ceil(spalten).saturating_sub(1);
            for (zeile_nr, zeile) in kacheln.chunks(spalten).enumerate() {
                ui.horizontal(|ui| {
                        for (k, &(fahrt, t, w2, d)) in zeile.iter().enumerate() {
                            let f = &bib.fahrten[fahrt];
                            let erste = fahrt == vz.a_fahrt && k == 0 && d.is_none() && std::ptr::eq(w2, w);
                            ui.vertical(|ui| {
                                ui.set_width(breite);
                                let mut kopf = t.map_or_else(|| "–".to_owned(), |t| texte::uhrzeit(f.start_s + t));
                                if let Some(h) = t.and_then(|t| hud_bei(&f.hud, t))
                                    && let Some(v) = h.kmh
                                {
                                    let (z, e) = texte::tempo(tr, v, meilen);
                                    kopf.push_str(&format!("  ·  {z} {e}"));
                                }
                                ui.horizontal(|ui| {
                                    let nr = zeile_nr * spalten + k;
                                    let farbe = if nr == 0 {
                                        crate::karte::BLAU
                                    } else {
                                        VERGLEICH_FARBEN[(nr - 1) % VERGLEICH_FARBEN.len()]
                                    };
                                    let (punkt, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                                    ui.painter().circle_filled(punkt.center(), 6.0, farbe);
                                    ui.label(RichText::new(kopf).strong());
                                    if w2.ton_moeglich() {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let mut an = toene[nr];
                                            if ui
                                                .checkbox(&mut an, tr.t("Ton"))
                                                .on_hover_text(tr.t("Ton dieser Fahrt hören"))
                                                .changed()
                                            {
                                                ton_schalten = Some(nr);
                                            }
                                        });
                                    }
                                });
                                let (platz, klick) = ui.allocate_exact_size(vec2(breite, hoehe), egui::Sense::click());
                                umschalten |= klick.clicked();
                                bild_in(ui, platz, front(w2), tr);
                                // weitere Perspektiven klein darunter
                                if !gewaehlt.is_empty() {
                                    let k = gewaehlt.len() as f32;
                                    let bb = ((breite - 4.0 * (k - 1.0)) / k).min(breite / 2.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for r in &gewaehlt {
                                            let (klein, klick) =
                                                ui.allocate_exact_size(vec2(bb, bb * 9.0 / 16.0), egui::Sense::click());
                                            umschalten |= klick.clicked();
                                            let p = w2.perspektiven.iter().find(|p| p.rolle == *r && !p.ruht);
                                            bild_in(ui, klein, p, tr);
                                            let text = if p.is_some() {
                                                texte::rolle(tr, *r, &eigene_namen)
                                            } else {
                                                format!("{} –", texte::rolle(tr, *r, &eigene_namen))
                                            };
                                            ui.painter_at(klein).text(
                                                klein.left_top() + vec2(4.0, 2.0),
                                                egui::Align2::LEFT_TOP,
                                                text,
                                                egui::FontId::proportional(11.0),
                                                Color32::from_gray(220),
                                            );
                                        }
                                    });
                                }
                                if front(w2).is_none() {
                                    ui.painter_at(platz).text(
                                        platz.center(),
                                        egui::Align2::CENTER_CENTER,
                                        tr.t("Kein Video – nur Telemetrie"),
                                        egui::FontId::proportional(14.0),
                                        Color32::from_gray(200),
                                    );
                                }
                                ui.horizontal(|ui| {
                                    let nr = zeile_nr * spalten + k;
                                    if let Some(x) = abspieltempi[nr] {
                                        ui.label(
                                            RichText::new(tr.tf("Wiedergabe {x}×", &[("x", tr.zahl(x, 2))])),
                                        )
                                        .on_hover_text(tr.t(
                                            "Mit diesem Tempo läuft das Video gerade – die erste Fahrt im eingestellten Tempo, die anderen so, dass sie an derselben Stelle sind.",
                                        ));
                                        ui.separator();
                                    }
                                    let lauf = laeufe[nr];
                                    if erste {
                                        ui.label(RichText::new(tr.t("Maßstab · gibt das Tempo vor")).weak());
                                    } else if t.is_none() {
                                        ui.label(RichText::new(tr.t("Diese Fahrt hat diese Stelle nicht.")).weak());
                                    } else if lauf == Some(Lauf::Frei) {
                                        ui.label(RichText::new(tr.t("Keine gemeinsame Strecke")).weak()).on_hover_text(
                                            tr.t("Vor oder nach der gemeinsamen Strecke läuft das Video im selben Tempo wie die erste Fahrt."),
                                        );
                                    } else if lauf == Some(Lauf::Gestreckt) && d.is_none() {
                                        ui.label(RichText::new(tr.t("Ohne GPS")).weak());
                                    } else if let Some(d) = d {
                                        // auf einem anderen Weg zählt der Abstand gleichmäßig bis zur nächsten
                                        // gemeinsamen Stelle
                                        if lauf == Some(Lauf::Ueberbrueckt) {
                                            ui.label(RichText::new(tr.t("Anderer Weg")).weak()).on_hover_text(tr.t(
                                                "Die Fahrten trennen sich hier: Das Video läuft gleichmäßig so, dass beide zugleich an der nächsten gemeinsamen Stelle ankommen.",
                                            ));
                                        } else if lauf == Some(Lauf::Luecke) {
                                            ui.label(RichText::new(tr.t("GPS-Lücke")).weak()).on_hover_text(tr.t(
                                                "Hier fehlt GPS (z. B. im Tunnel): Das Video läuft gleichmäßig so, dass beide zugleich an der nächsten gemeinsamen Stelle ankommen.",
                                            ));
                                        }
                                        let text = if d >= 0.0 {
                                            tr.tf("{d} s langsamer", &[("d", tr.zahl(d, 1))])
                                        } else {
                                            tr.tf("{d} s schneller", &[("d", tr.zahl(-d, 1))])
                                        };
                                        ui.label(
                                            RichText::new(text)
                                                .strong()
                                                .color(crate::farben::fb(ui, if d >= 0.0 { ROT } else { GRUEN })),
                                        )
                                        .on_hover_text(tr.t(
                                            "Zeitabstand zur ersten Fahrt: so viel länger bzw. kürzer hat diese Fahrt vom gemeinsamen Punkt bis hierher gebraucht.",
                                        ));
                                        if lauf == Some(Lauf::Gestreckt) {
                                            ui.label(RichText::new(tr.t("Ohne GPS")).weak()).on_hover_text(tr.t(
                                                "Ohne GPS-Daten ist nicht bekannt, wo die Fahrten sind: Die Videos laufen vom Startpunkt bis zum Ende gleichmäßig gestreckt, so dass beide zugleich ankommen.",
                                            ));
                                        }
                                    }
                                    if !erste
                                        && t.is_some()
                                        && ui
                                            .small_button(tr.t("Tempo vorgeben"))
                                            .on_hover_text(tr.t(
                                                "Diese Fahrt läuft in ihrem eigenen Tempo, die anderen folgen ihr ortsgleich.",
                                            ))
                                            .clicked()
                                    {
                                        leiten = Some(zeile_nr * spalten + k);
                                    }
                                });
                            });
                        }
                        if im_raster && zeile_nr == letzte_zeile {
                            ui.vertical(|ui| {
                                ui.set_width(breite);
                                infos(ui, (hoehe + klein_hoehe - 30.0).max(100.0));
                            });
                        }
                    });
            }
            if !im_raster {
                // im Vollbild bekommt das Diagramm den übrigen Platz
                infos(ui, if gross { (ui.available_height() - 30.0).max(120.0) } else { 120.0 });
            }
            if gross {
                // die ganze Fläche füllen
                ui.allocate_space(ui.available_size());
            }
        };
        if eigen {
            drop(fenster);
            let bauplan = egui::ViewportBuilder::default()
                .with_title(format!("{} – DashcamPlayer", tr.t("Durchfahrten vergleichen")))
                .with_inner_size([1000.0, if zeiten.len() > 2 { 760.0 } else { 520.0 }])
                .with_min_inner_size([400.0, 300.0]);
            ctx.show_viewport_immediate(fenster_viewport("vergleich"), bauplan, |ui, _| {
                egui::CentralPanel::default().show(ui, |ui| inhalt(ui));
            });
        } else {
            fenster.show(ctx, |ui| inhalt(ui));
        }
        if w.uhr.laeuft() {
            ctx.request_repaint();
        }
        if let (Some(t), Some(w)) = (sprung, &mut self.wiedergabe) {
            w.suchen(t);
        }
        if let (true, Some(w)) = (bilder != 0, &mut self.wiedergabe) {
            w.bild(-f64::from(bilder));
        }
        if let (true, Some(w)) = (umschalten, &mut self.wiedergabe) {
            w.umschalten();
        }
        // andere Fahrt gibt das Tempo vor: Vergleich mit ihr als erster neu aufbauen, an derselben Stelle
        if let Some(nr) = leiten
            && let Some(vz) = &self.vergleich
            && let Some(Some(t)) = zeiten.get(nr).copied()
        {
            let mut teile: Vec<(usize, f64)> =
                std::iter::once((vz.a_fahrt, vz.a0)).chain(vz.andere.iter().map(|b| (b.fahrt, b.t0))).collect();
            let neu = teile.remove(nr);
            teile.insert(0, neu);
            let laeuft = self.wiedergabe.as_ref().is_some_and(|w| w.uhr.laeuft());
            if let Some((a, _)) = self.vergleich_starten(teile, false) {
                self.fahrt_waehlen(a, false);
                if let Some(w) = &mut self.wiedergabe {
                    w.suchen(t);
                    if w.uhr.laeuft() != laeuft {
                        w.umschalten();
                    }
                }
            }
            return;
        }
        // eigener Startpunkt: alle Fahrten ab ihrer Zeit an der jetzigen Stelle neu vergleichen
        if start_hier && let Some(vz) = &self.vergleich {
            let teile: Vec<(usize, f64)> = std::iter::once((vz.a_fahrt, t_a))
                .chain(
                    vz.andere
                        .iter()
                        .zip(zeiten[1..].iter().zip(&laeufe[1..]))
                        .filter(|(_, (_, l))| matches!(l, Some(Lauf::Ortsgleich | Lauf::Gestreckt)))
                        .filter_map(|(b, (t, _))| Some((b.fahrt, (*t)?))),
                )
                .collect();
            let (toene_alt, laeuft) = (toene.clone(), self.wiedergabe.as_ref().is_some_and(|w| w.uhr.laeuft()));
            let fahrten_alt: Vec<usize> =
                std::iter::once(vz.a_fahrt).chain(vz.andere.iter().map(|b| b.fahrt)).collect();
            if teile.len() >= 2 && self.vergleich_starten(teile, false).is_some() {
                // Ton je Fahrt übernehmen; die Wiedergabe bleibt an der Stelle
                if let Some(vz) = &mut self.vergleich {
                    let an = |f: usize| fahrten_alt.iter().position(|x| *x == f).is_some_and(|i| toene_alt[i]);
                    vz.ton_a = an(vz.a_fahrt);
                    for b in &mut vz.andere {
                        b.ton = an(b.fahrt);
                    }
                }
                if let Some(w) = &mut self.wiedergabe {
                    w.suchen(t_a);
                    if w.uhr.laeuft() != laeuft {
                        w.umschalten();
                    }
                }
            }
            return;
        }
        if let (Some(nr), Some(vz)) = (ton_schalten, &mut self.vergleich) {
            match nr.checked_sub(1) {
                None => vz.ton_a = !vz.ton_a,
                Some(i) => {
                    if let Some(b) = vz.andere.get_mut(i) {
                        b.ton = !b.ton;
                    }
                }
            }
        }
        if gross_umschalten {
            self.vergleich_vollbild = !self.vergleich_vollbild;
        }
        if eigen_umschalten {
            self.vergleich_eigen = !self.vergleich_eigen;
            self.vergleich_vollbild = false;
        }
        if let Some(n) = namen_neu {
            self.einstellungen.vergleich_perspektiven = n;
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
        }
        if !offen {
            self.vergleich = None;
        }
    }

    /// Fahrten suchen, die große Teile der Strecke von Fahrt `i` in gleicher Richtung fahren (L-10.8).
    fn aehnliche_suchen(&mut self, i: usize) {
        let Some(bib) = &self.bibliothek else { return };
        let f = &bib.fahrten[i];
        // grobe Vorauswahl über die Umrisse (gut 1 km Rand)
        let umriss = |g: &[dp_bibliothek::GpsPunkt]| {
            g.iter().fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |u, p| {
                (u.0.min(p.lat), u.1.max(p.lat), u.2.min(p.lon), u.3.max(p.lon))
            })
        };
        let ua = umriss(&f.gps);
        let rand = 0.01;
        let mut treffer: Vec<(f64, bool, dp_bibliothek::vergleich::Gemeinsam, bool)> = bib
            .fahrten
            .iter()
            .enumerate()
            .filter(|(j, g)| {
                *j != i
                    && g.gps.len() >= 2
                    // zeitgleich (dieselbe Fahrt als Zuschnitt): kein Vergleich
                    && (g.start_s >= f.start_s + f.dauer_s || f.start_s >= g.start_s + g.dauer_s)
            })
            .filter(|(_, g)| {
                let ub = umriss(&g.gps);
                ub.0 <= ua.1 + rand && ua.0 <= ub.1 + rand && ub.2 <= ua.3 + rand && ua.2 <= ub.3 + rand
            })
            .filter_map(|(_, g)| {
                let gm = dp_bibliothek::vergleich::gemeinsame_strecke(&f.gps, &g.gps, VERGLEICH_ABSTAND_M);
                (gm.meter >= AEHNLICH_MIN_M && gm.anteil() >= AEHNLICH_MIN_ANTEIL).then_some((
                    g.start_s,
                    g.zuschnitt,
                    gm,
                    false,
                ))
            })
            .collect();
        treffer.sort_by(|x, y| y.2.meter.total_cmp(&x.2.meter));
        treffer.truncate(AEHNLICH_MAX);
        // die besten vorwählen
        for t in treffer.iter_mut().take(VERGLEICH_MAX - 1) {
            t.3 = true;
        }
        self.aehnliche = Some(AehnlicheSuche { fahrt: (f.start_s, f.zuschnitt), treffer });
    }

    /// Ergebnis der Suche nach Fahrten mit gemeinsamer Strecke: wählen und vergleichen (L-10.8).
    fn fenster_aehnliche(&mut self, ctx: &egui::Context, tr: &Uebersetzer) {
        let (Some(suche), Some(bib)) = (&mut self.aehnliche, &self.bibliothek) else { return };
        let meilen = self.einstellungen.meilen;
        let strecke = |m: f64| {
            if meilen { format!("{} mi", tr.zahl(m / 1609.344, 1)) } else { format!("{} km", tr.zahl(m / 1000.0, 1)) }
        };
        let name = |start: f64, zuschnitt: bool| {
            let mut t = texte::uhrzeit(start);
            if let Some(o) = bib
                .fahrten
                .iter()
                .find(|f| f.start_s == start && f.zuschnitt == zuschnitt)
                .and_then(|f| self.ortsnamen.von_nach(f))
            {
                t.push_str(&format!(" · {o}"));
            }
            t
        };
        let mut offen = true;
        let mut aktion: Option<bool> = None;
        egui::Window::new(tr.t("Fahrten zum Vergleichen"))
            .open(&mut offen)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.label(tr.tf(
                    "Fahrten, die große Teile der Strecke von {f} in gleicher Richtung fahren:",
                    &[("f", name(suche.fahrt.0, suche.fahrt.1))],
                ));
                if suche.treffer.is_empty() {
                    ui.label(RichText::new(tr.t("Keine Fahrt teilt einen großen Teil dieser Strecke.")).weak());
                }
                let n = suche.treffer.iter().filter(|t| t.3).count();
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for t in &mut suche.treffer {
                        ui.horizontal(|ui| {
                            let voll = !t.3 && n + 1 >= VERGLEICH_MAX;
                            ui.add_enabled(!voll, egui::Checkbox::new(&mut t.3, name(t.0, t.1)))
                                .on_disabled_hover_text(tr.t("Höchstens vier Fahrten"));
                            ui.label(
                                RichText::new(tr.tf(
                                    "{s} gemeinsam · {p} %",
                                    &[("s", strecke(t.2.meter)), ("p", tr.zahl(t.2.anteil() * 100.0, 0))],
                                ))
                                .weak(),
                            )
                            .on_hover_text(tr.t(
                                "Gemeinsame Strecke in gleicher Richtung; Anteil an der kürzeren der beiden Fahrten.",
                            ));
                        });
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(n >= 1, egui::Button::new(tr.t("Vergleichen")))
                        .on_hover_text(tr.t("Ortsgleich nebeneinander ab der ersten gemeinsamen Stelle"))
                        .clicked()
                    {
                        aktion = Some(true);
                    }
                    if ui
                        .add_enabled(n >= 1, egui::Button::new(tr.t("Vormerken")))
                        .on_hover_text(tr.t("Diese Fahrt und die gewählten zum Vergleich vormerken"))
                        .clicked()
                    {
                        aktion = Some(false);
                    }
                });
            });
        if let Some(starten) = aktion {
            self.vergleich_fahrten = std::iter::once(suche.fahrt)
                .chain(suche.treffer.iter().filter(|t| t.3).map(|t| (t.0, t.1)))
                .take(VERGLEICH_MAX)
                .collect();
            self.vergleich_vorgemerkt_starten = starten;
            offen = false;
        }
        if !offen {
            self.aehnliche = None;
        }
    }

    /// Vergleich starten: `teile` sind (Fahrt, Bezugszeit s ab Fahrtbeginn); die älteste wird die Hauptwiedergabe und
    /// gibt das Tempo vor – mit `sortieren == false` die erste in `teile`.
    fn vergleich_starten(&mut self, mut teile: Vec<(usize, f64)>, sortieren: bool) -> Option<(usize, f64)> {
        let bib = self.bibliothek.as_ref()?;
        if sortieren {
            teile.sort_by(|x, y| (bib.fahrten[x.0].start_s + x.1).total_cmp(&(bib.fahrten[y.0].start_s + y.1)));
        }
        // mehrere Fahrten gleichzeitig: kleinere Auflösung, nur die im Vergleich gewählten Perspektiven
        let aufloesung = self.einstellungen.aufloesung.kleinere(self.einstellungen.aufloesung_vergleich);
        let (&(a, a0), rest) = teile.split_first()?;
        let andere: Vec<VergleichAndere> = rest
            .iter()
            .filter_map(|&(f, t)| {
                let (fa, fb) = (&bib.fahrten[a], &bib.fahrten[f]);
                // ohne GPS (oder ohne gemeinsamen Punkt darin): bis zum Ende gleichmäßig gestreckt (L-10.7)
                let v = dp_bibliothek::vergleich::Vergleich::neu(&fa.gps, a0, &fb.gps, t).or_else(|| {
                    dp_bibliothek::vergleich::Vergleich::gestreckt(&fa.gps, a0, fa.dauer_s, t, fb.dauer_s)
                })?;
                let mut w = Wiedergabe::neu(
                    bib,
                    f,
                    self.einstellungen.hardware_dekodierung,
                    crate::proxies::ordner().as_deref(),
                    aufloesung,
                );
                w.nur_rollen(Some(&vergleich_rollen(&w, &self.einstellungen.vergleich_perspektiven)));
                w.suchen(t);
                // B über der Strecke von A (ortsgleich) – getrennte Wege bleiben Lücken
                let kurve = v.kurve_b(&bib.fahrten[f].gps);
                Some(VergleichAndere { v, fahrt: f, t0: t, w, letzte_t: t, t: Some(t), kurve, ton: false })
            })
            .collect();
        if andere.is_empty() {
            return None;
        }
        let kurve_a = dp_bibliothek::vergleich::tempo_ueber_strecke(&bib.fahrten[a].gps, a0);
        self.vergleich = Some(VergleichZustand { a_fahrt: a, a0, andere, kurve_a, ton_a: self.einstellungen.ton });
        Some((a, (a0 - 5.0).max(0.0)))
    }

    /// Bezugspunkte für vorgemerkte Fahrten (L-10.3) suchen und den Vergleich starten.
    fn vorgemerkte_vergleichen(&mut self) -> Option<(usize, f64)> {
        let bib = self.bibliothek.as_ref()?;
        let mut fahrten: Vec<usize> = self
            .vergleich_fahrten
            .iter()
            .filter_map(|&(s, z)| bib.fahrten.iter().position(|f| f.start_s == s && f.zuschnitt == z))
            .collect();
        fahrten.sort_by(|x, y| bib.fahrten[*x].start_s.total_cmp(&bib.fahrten[*y].start_s));
        // Bezugspunkte nur unter den Fahrten mit GPS; die ohne laufen ab ihrem Anfang gestreckt mit (L-10.7)
        let mit_gps: Vec<usize> = fahrten.iter().copied().filter(|&i| bib.fahrten[i].gps.len() >= 2).collect();
        let spuren: Vec<&[dp_bibliothek::GpsPunkt]> = mit_gps.iter().map(|&i| bib.fahrten[i].gps.as_slice()).collect();
        let punkte = if mit_gps.len() >= 2 {
            dp_bibliothek::vergleich::bezugspunkte(&spuren, VERGLEICH_ABSTAND_M)
        } else {
            vec![Some(0.0); mit_gps.len()]
        };
        let teile: Vec<(usize, f64)> = fahrten
            .iter()
            .filter_map(|&f| match mit_gps.iter().position(|&i| i == f) {
                Some(k) => Some((f, punkte[k]?)),
                None => Some((f, 0.0)),
            })
            .collect();
        let fehlen = fahrten.len() - teile.len();
        let ergebnis = if teile.len() >= 2 { self.vergleich_starten(teile, true) } else { None };
        if ergebnis.is_none() {
            self.meldung =
                Some(self.tr.t("Die vorgemerkten Fahrten haben keine gemeinsame Strecke (mit GPS).").to_owned());
        } else if fehlen > 0 {
            self.hinweis = Some(self.tr.tn(
                "{n} vorgemerkte Fahrt fährt nicht die Strecke der ersten und fehlt im Vergleich.",
                "{n} vorgemerkte Fahrten fahren nicht die Strecke der ersten und fehlen im Vergleich.",
                fehlen,
            ));
        }
        ergebnis
    }

    fn import_oeffnen(&mut self, k: dp_import::Karte) {
        let e = &self.einstellungen;
        let art = (k.art == dp_import::Kartenart::Tesla).then_some("tesla");
        let kennung = crate::profile::kartenkennung(&k.pfad);
        let erkannt = if e.automatik.profil_erkennen {
            crate::profile::erkennen(&e.profile, e.profil.as_deref(), kennung.as_deref(), art)
        } else {
            None
        };
        let profile = e.profile.iter().map(|p| p.name.clone()).collect();
        let profil = erkannt.or(crate::profile::aktiv(e)).map(|i| e.profile[i].name.clone());
        let mut d = import::Dialog::neu(
            k,
            self.einstellungen.ablauf.ungesichtet.clone(),
            self.einstellungen.import_nur_gesicherte,
            self.einstellungen.import_telemetrie,
        );
        let a = &self.einstellungen.automatik;
        if a.nachsichern_vorschlagen && a.telemetrie_lesen {
            let sg = &self.einstellungen.signale;
            d.suche = Some(import::VorschlagSuche {
                optionen: self.optionen(),
                speicher: crate::pfade::cache().filter(|_| a.zwischenspeicher).map(|d| d.join("analysen")),
                signale: [sg.g_spitze, sg.bremsen, sg.ausweichen],
            });
        }
        d.profile = profile;
        d.profil = profil;
        d.profil_vorher = self.einstellungen.profil.clone();
        // Wo Kopien liegen können (L-2.12): alle Ordner der Bibliothek und der gerade offene Ordner.
        d.bibliothek = self.einstellungen.bibliothek_alle();
        d.bibliothek.extend(self.ordner.iter().cloned());
        d.begleit_erlaubt = self.einstellungen.karte_begleitdateien_erlaubt;
        self.import = Some(d);
    }

    /// Kartensuche und Import-Fenster.
    fn fenster_import(&mut self, ctx: &egui::Context) {
        // ohne Dateizugriff (läuft jedes Bild): alle Ordner der Bibliothek
        let bibliothek = self.einstellungen.bibliothek_alle();
        self.kartensuche.aktualisieren(ctx, self.einstellungen.automatik.karten_erkennen, &bibliothek);
        let tr = self.tr.clone();
        let Some(d) = &mut self.import else { return };
        let wunsch = d.zeigen(ctx, &tr);
        // „Karte durchsehen“, „Ansehen“ und „Bibliothek öffnen“ schließen das Fenster (es geht ja woanders weiter)
        let offen = d.offen && wunsch.is_none();
        let merken = d.karte_merken.then(|| d.kennung.clone()).flatten();
        // im Fenster gewählt (oder beim Öffnen erkannt): wechseln; sonst folgt das Fenster dem aktiven Profil
        let gewaehlt = (d.profil != d.profil_vorher).then(|| d.profil.clone());
        d.profil_vorher = d.profil.clone();
        if gewaehlt.is_none() && d.profil != self.einstellungen.profil {
            d.profil = self.einstellungen.profil.clone();
            d.profil_vorher = d.profil.clone();
        }
        let (ziel, nur, tele) = (d.ziel.clone(), d.nur_gesicherte, d.telemetrie);
        if let Some(p) = gewaehlt {
            let i = p.and_then(|n| self.einstellungen.profile.iter().position(|p| p.name == n));
            self.profil_wechseln(i);
        }
        match wunsch {
            Some(import::Wunsch::Oeffnen(o)) => self.ordner_einlesen(o, ctx.clone()),
            Some(import::Wunsch::Ansehen(o, zeit)) => {
                self.ordner_einlesen(o, ctx.clone());
                self.sprung_nach_einlesen = Some(zeit);
            }
            None => {}
        }
        if !offen {
            // Ziel des Imports ist „Ungesichtet“ (im Dialog änderbar)
            if ziel.is_some() {
                self.einstellungen.ablauf.ungesichtet = ziel;
            }
            self.einstellungen.import_nur_gesicherte = nur;
            self.einstellungen.import_telemetrie = tele;
            if let (Some(k), Some(i)) = (merken, crate::profile::aktiv(&self.einstellungen)) {
                self.einstellungen.profile[i].karte = k;
            }
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
            self.import = None;
        }
    }

    /// Knöpfe der oberen Leiste (in der schmalen Ansicht im Menü).
    fn aktionen_oben(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let tr = self.tr.clone();
        let hat_bibliothek = self.hat_bibliothek();
        let knopf = egui::Button::new(tr.t("Bibliothek")).selected(self.ist_bibliothek);
        if ui
            .add(knopf)
            .on_hover_text(if hat_bibliothek {
                tr.t("Die Bibliothek zeigen: Ungesichtet, Clips und Eingesendet")
            } else {
                tr.t("Ordner der Bibliothek in den Einstellungen festlegen")
            })
            .clicked()
        {
            if hat_bibliothek {
                self.bibliothek_einlesen(ctx.clone(), false);
            } else {
                self.einstellungen_offen = true;
            }
        }
        if ui.button(tr.t("Ordner öffnen …")).clicked()
            && let Some(o) = crate::dialog::ordner()
        {
            self.ordner_oeffnen(o, ctx.clone());
        }
        if ui.button(tr.t("Einstellungen")).clicked() {
            self.einstellungen_offen = !self.einstellungen_offen;
        }
        if ui.add(egui::Button::new(tr.t("Ereignisse")).selected(self.ereignisse_offen)).clicked() {
            self.ereignisse_offen = !self.ereignisse_offen;
        }
        if ui
            .add(egui::Button::new(tr.t("Ablage")).selected(self.ablauf.is_some()))
            .on_hover_text(tr.t("Ungesichtet, Clips und Eingesendet: sichten, herausziehen, ablegen"))
            .clicked()
        {
            self.ablauf = if self.ablauf.is_some() { None } else { Some(crate::ablauf::Fenster::neu()) };
        }
        if ui.button(tr.t("Importieren …")).on_hover_text(tr.t("Ordner einer Speicherkarte wählen")).clicked()
            && let Some(o) = crate::dialog::ordner()
        {
            match dp_import::untersuchen(&o) {
                Some(k) => self.import_oeffnen(k),
                None => self.meldung = Some(tr.t("Dort liegen keine Dashcam-Aufnahmen.").to_owned()),
            }
        }
        let mut neu = None;
        for k in &self.kartensuche.karten {
            let name =
                k.pfad.file_name().map_or_else(|| k.pfad.display().to_string(), |n| n.to_string_lossy().into_owned());
            let text = RichText::new(format!(
                "{}: {name} ({})",
                tr.t("Karte"),
                tr.tn("{n} gesichert", "{n} gesichert", k.gesicherte)
            ))
            .color(fb(ui, ORANGE));
            let aktiv = self.import.as_ref().is_some_and(|d| d.karte() == k.pfad);
            if ui.add_enabled(!aktiv, egui::Button::new(text)).clicked() {
                neu = Some(k.clone());
            }
        }
        if let Some(k) = neu {
            self.import_oeffnen(k);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut s = self.tr.sprache;
            egui::ComboBox::from_id_salt("sprache").selected_text(s.name()).show_ui(ui, |ui| {
                for x in Sprache::ALLE {
                    ui.selectable_value(&mut s, x, x.name());
                }
            });
            if s != self.tr.sprache {
                self.tr = Uebersetzer::neu(s);
                self.einstellungen.sprache = Some(s.kuerzel().to_owned());
                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
            }
            ui.label(tr.t("Sprache"));
            let text = match &self.einstellungen.profil {
                Some(p) => tr.tf("Profil: {p}", &[("p", p.clone())]),
                None => tr.t("Profile").to_owned(),
            };
            if ui
                .add(egui::Button::new(text).selected(self.profile_offen))
                .on_hover_text(tr.t("Fahrzeuge und Kamerasets verwalten"))
                .clicked()
            {
                self.profile_offen = !self.profile_offen;
            }
        });
    }

    /// Rückfrage „Verwerfen“: die offene Aufnahme (alle Perspektiven, je Datei wählbar) in den Papierkorb.
    fn fenster_verwerfen(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.verwerfen else { return };
        let tr = self.tr.clone();
        let mut antwort = None;
        let r = egui::Modal::new(egui::Id::unique("verwerfen")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(RichText::new(tr.t("Diese Dateien in den Papierkorb legen?")).strong());
            for (rolle, p, g) in d.iter_mut() {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                ui.checkbox(g, format!("{rolle}: {name}"));
            }
            ui.label(
                RichText::new(
                    tr.t("Begleitdateien (.gps.json) gehen mit. Aus dem Papierkorb lassen sie sich zurückholen."),
                )
                .weak()
                .small(),
            );
            ui.horizontal(|ui| {
                let etwas = d.iter().any(|(_, _, g)| *g);
                if ui.add_enabled(etwas, egui::Button::new(RichText::new(tr.t("In den Papierkorb")).strong())).clicked()
                {
                    antwort = Some(true);
                }
                if ui.button(tr.t("Abbrechen")).clicked() {
                    antwort = Some(false);
                }
            });
        });
        if r.should_close() && antwort.is_none() {
            antwort = Some(false);
        }
        match antwort {
            Some(true) => {
                let wahl: Vec<PathBuf> = self
                    .verwerfen
                    .take()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(_, _, g)| *g)
                    .map(|(_, p, _)| p)
                    .collect();
                // danach die nächste Fahrt der Liste öffnen (sonst die vorige)
                let danach = self.naechste_fahrt();
                let _ = self.in_papierkorb(&wahl, danach, true);
            }
            Some(false) => self.verwerfen = None,
            None => {}
        }
    }

    /// Beginn der nächsten Fahrt der Liste (sonst der vorigen) – für `fahrt_nach_einlesen`.
    fn naechste_fahrt(&self) -> Option<Stelle> {
        let (w, b) = self.wiedergabe.as_ref().zip(self.bibliothek.as_ref())?;
        let (vorige, naechste) = nachbarn(&self.liste, &b.fahrten, w.fahrt);
        naechste.or(vorige).map(|i| (b.fahrten[i].start_s, b.fahrten[i].zuschnitt))
    }

    /// Dateien in den Papierkorb; `melden`: das Ergebnis als Hinweis bzw. Fehler zeigen. Gehört eine davon zur offenen Fahrt,
    /// wird die Wiedergabe vorher geschlossen – unter Windows lassen sich offene Dateien nicht verschieben – und nach
    /// dem Einlesen `danach` geöffnet.
    fn in_papierkorb(
        &mut self,
        dateien: &[PathBuf],
        danach: Option<(f64, bool)>,
        melden: bool,
    ) -> Result<usize, String> {
        let offen =
            self.wiedergabe.as_ref().zip(self.bibliothek.as_ref()).is_some_and(|(w, b)| {
                crate::ablauf::fahrt_dateien(b, w.fahrt).iter().any(|(_, p)| dateien.contains(p))
            });
        if offen {
            self.fahrt_nach_einlesen = danach;
            self.wiedergabe = None;
        }
        self.neu_einlesen = true;
        let ergebnis = crate::ablauf::papierkorb(dateien).map(|()| dateien.len());
        // Erfolg braucht keinen Hinweis (die Dateien sind aus der Liste verschwunden); nur Fehler melden
        if melden && let Err(e) = &ergebnis {
            self.meldung = Some(e.clone());
        }
        ergebnis
    }

    /// Fenster „Ablage“ (Ordner-Ablauf) und seine Wünsche.
    fn fenster_ablauf(&mut self, ctx: &egui::Context, fenster: &eframe::Frame) {
        let Some(a) = &mut self.ablauf else { return };
        let tr = self.tr.clone();
        let aktionen = a.zeigen(ctx, &tr, &self.einstellungen, self.bibliothek.as_ref());
        let offen = a.offen;
        for x in aktionen {
            match x {
                crate::ablauf::Aktion::Oeffnen(i) => {
                    if self.wiedergabe.as_ref().is_none_or(|w| w.fahrt != i) {
                        self.fahrt_waehlen(i, true);
                    }
                }
                crate::ablauf::Aktion::Einlesen => self.neu_einlesen = true,
                crate::ablauf::Aktion::Papierkorb(dateien) => {
                    let danach = self.naechste_fahrt();
                    let ergebnis = self.in_papierkorb(&dateien, danach, false);
                    if let Some(a) = &mut self.ablauf {
                        a.papierkorb_fertig(ergebnis, &self.einstellungen);
                    }
                }
                crate::ablauf::Aktion::Ziehen(d) => {
                    #[cfg(any(windows, target_os = "macos"))]
                    if let Some(a) = &mut self.ablauf {
                        a.direkt = Some(crate::herausziehen::direkt(fenster, &d, ctx));
                    }
                    #[cfg(not(any(windows, target_os = "macos")))]
                    let _ = (d, fenster);
                }
            }
        }
        if !offen {
            self.ablauf = None;
        }
    }

    /// Fahrtenliste mit Filtern; `gewaehlt` bekommt die angeklickte Fahrt.
    fn bibliothek_liste(&mut self, ui: &mut egui::Ui, gewaehlt: &mut Option<usize>) {
        let tr = self.tr.clone();
        let n = self.bibliothek.as_ref().map_or(0, |b| b.fahrten.len());
        ui.heading(if self.ist_bibliothek {
            tr.t("Bibliothek")
        } else if self.karte_gezeigt() {
            tr.t("Speicherkarte")
        } else if self.ordner.is_some() {
            tr.t("Ordner")
        } else {
            tr.t("Demo")
        });
        if let Some(o) = &self.ordner {
            ui.label(RichText::new(o.display().to_string()).weak().small());
        }
        let mut filter = self.filter.clone();
        // „nur Speicherkarte“: Aufnahmen (Gruppen gleicher Dateien), die nur auf der Karte liegen
        let nur_auf_karte: Option<std::collections::HashSet<usize>> = self.karte_ganz().then(|| {
            self.bibliothek.as_ref().map_or_else(std::collections::HashSet::new, |b| {
                let mut auf_karte = std::collections::HashSet::new();
                let mut woanders = std::collections::HashSet::new();
                for (i, c) in b.clips.iter().enumerate() {
                    let gruppe = c.duplikat_von.unwrap_or(i);
                    match &c.quelle {
                        Quelle::Datei(p) | Quelle::NurTelemetrie(p) if self.ist_karte(p) => auf_karte.insert(gruppe),
                        _ => woanders.insert(gruppe),
                    };
                }
                auf_karte.difference(&woanders).copied().collect()
            })
        });
        if self.filter_ausschnitt {
            filter.ausschnitt = self.karte.ausschnitt;
        }
        let passend: Vec<usize> = self.bibliothek.as_ref().map_or_else(Vec::new, |b| {
            (0..b.fahrten.len())
                .filter(|&i| {
                    let f = &b.fahrten[i];
                    // Texte nur sammeln, wenn Suche oder Schlagwort sie brauchen
                    let brauchen = !filter.text.trim().is_empty() || filter.schlagwort.is_some();
                    let texte = if brauchen { self.fahrt_texte(f) } else { Vec::new() };
                    filter.passt_in(b, f, &texte)
                        && nur_auf_karte.as_ref().is_none_or(|n| {
                            f.spuren
                                .iter()
                                .flat_map(|s| &s.teile)
                                .any(|t| n.contains(&b.clips[t.clip].duplikat_von.unwrap_or(t.clip)))
                        })
                })
                .collect()
        });
        self.liste.clone_from(&passend);
        ui.label(
            RichText::new(if filter.aktiv() {
                tr.tf("{m} von {n} Fahrten", &[("m", passend.len().to_string()), ("n", n.to_string())])
            } else {
                tr.tn("{n} Fahrt", "{n} Fahrten", n)
            })
            .weak(),
        );
        // Duplikate (L-1.4): dieselbe Aufnahme an mehreren Orten – zählt nur einmal, Pfade beim Überfahren
        if let Some(b) = &self.bibliothek
            && b.statistik.duplikate > 0
        {
            let liste: Vec<String> = b
                .clips
                .iter()
                .filter_map(|c| {
                    let erst = b.clips.get(c.duplikat_von?)?;
                    match (&c.quelle, &erst.quelle) {
                        (Quelle::Datei(p), Quelle::Datei(q)) => Some(format!("{}\n  = {}", p.display(), q.display())),
                        _ => None,
                    }
                })
                .take(20)
                .collect();
            let mut hinweis = tr
                .t("Gleicher Inhalt und Name wie eine schon eingelesene Datei – nur einmal in den Fahrten:")
                .to_string();
            for z in &liste {
                hinweis.push('\n');
                hinweis.push_str(z);
            }
            if b.statistik.duplikate > liste.len() {
                hinweis.push_str("\n…");
            }
            ui.label(RichText::new(tr.tn("{n} Duplikat", "{n} Duplikate", b.statistik.duplikate)).weak())
                .on_hover_text(hinweis);
        }
        if self.bibliothek.is_some() {
            self.filter_ui(ui);
        }
        // Zum Vergleich vorgemerkte Fahrten (L-10.3)
        if !self.vergleich_fahrten.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let n = self.vergleich_fahrten.len();
                ui.label(RichText::new(tr.tn("{n} Fahrt vorgemerkt", "{n} Fahrten vorgemerkt", n)).weak());
                if ui
                    .add_enabled(n >= 2, egui::Button::new(tr.t("Vergleichen")))
                    .on_hover_text(tr.t("Ortsgleich nebeneinander ab der ersten gemeinsamen Stelle"))
                    .clicked()
                {
                    self.vergleich_vorgemerkt_starten = true;
                }
                if ui.button(tr.t("Leeren")).clicked() {
                    self.vergleich_fahrten.clear();
                }
            });
        }
        ui.separator();
        let mut eingriff = false;
        let mut aehnliche_zu: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            let Some(b) = &self.bibliothek else {
                ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."));
                return;
            };
            if b.fahrten.is_empty() {
                ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."));
            }
            if !b.fahrten.is_empty() && passend.is_empty() {
                ui.label(RichText::new(tr.t("Keine Fahrt passt zum Filter.")).weak());
            }
            for &i in &passend {
                let f = &b.fahrten[i];
                let aktiv = self.wiedergabe.as_ref().is_some_and(|w| w.fahrt == i);
                let mut text = format!(
                    "{}\n{} · {}",
                    texte::uhrzeit(f.start_s),
                    tr.dauer(f.dauer_s),
                    if Self::nur_gps(f) {
                        tr.t("nur GPS").to_owned()
                    } else {
                        tr.tn("{n} Perspektive", "{n} Perspektiven", f.spuren.len())
                    }
                );
                if f.gesichert() {
                    text.push_str(&format!(" · {}", tr.t("gesichert")));
                }
                if f.zuschnitt {
                    text.push_str(&format!(" · {}", tr.t("Zuschnitt")));
                }
                if let Some(o) = self.ortsnamen.von_nach(f) {
                    text.push('\n');
                    text.push_str(&o);
                }
                let notiz = self.fahrtnotizen.bei(f.start_s);
                if !notiz.is_empty() {
                    // erste Zeile der Notiz, gekürzt
                    let zeile: String = notiz.lines().next().unwrap_or_default().chars().take(60).collect();
                    text.push('\n');
                    text.push_str(&zeile);
                }
                let vorgemerkt = self.vergleich_fahrten.contains(&(f.start_s, f.zuschnitt));
                if vorgemerkt {
                    text.push_str(&format!(" · {}", tr.t("zum Vergleich")));
                }
                let antwort = ui.selectable_label(aktiv, text);
                if antwort.clicked() {
                    *gewaehlt = Some(i);
                }
                // Trennen und Zusammenführen von Hand (L-8.1); Zuschnitte bleiben, wie sie sind
                let trennstelle = self
                    .wiedergabe
                    .as_ref()
                    .filter(|_| aktiv && !f.zuschnitt)
                    .and_then(|w| crate::eingriffe::trennstelle(f, w.zeit()));
                let vorherige = !f.zuschnitt && b.fahrten.iter().any(|g| !g.zuschnitt && g.start_s < f.start_s);
                let von_hand = self.eingriffe.e.zwischen(f.start_s, f.start_s + f.dauer_s);
                antwort.context_menu(|ui| {
                    if let Some(s) = trennstelle
                        && ui.button(tr.tf("Hier trennen (bei {t})", &[("t", tr.dauer(s))])).clicked()
                    {
                        self.eingriffe.e.trennen_bei(f.start_s + s);
                        eingriff = true;
                        ui.close();
                    }
                    if trennstelle.is_none() && aktiv && !f.zuschnitt {
                        ui.label(
                            RichText::new(tr.t("Zum Trennen an die Stelle in einer späteren Datei gehen.")).weak(),
                        );
                    }
                    if vorherige && ui.button(tr.t("Mit der vorherigen Fahrt zusammenführen")).clicked() {
                        self.eingriffe.e.verbinden_bei(f.start_s);
                        eingriff = true;
                        ui.close();
                    }
                    if von_hand && ui.button(tr.t("Trennen/Zusammenführen von Hand aufheben")).clicked() {
                        self.eingriffe.e.aufheben(f.start_s, f.start_s + f.dauer_s);
                        eingriff = true;
                        ui.close();
                    }
                    ui.separator();
                    let mut an = vorgemerkt;
                    let voll = !vorgemerkt && self.vergleich_fahrten.len() >= VERGLEICH_MAX;
                    if ui
                        .add_enabled(!voll, egui::Checkbox::new(&mut an, tr.t("Zum Vergleich vormerken")))
                        .on_disabled_hover_text(tr.t("Höchstens vier Fahrten"))
                        .changed()
                    {
                        if an {
                            self.vergleich_fahrten.push((f.start_s, f.zuschnitt));
                        } else {
                            self.vergleich_fahrten.retain(|x| *x != (f.start_s, f.zuschnitt));
                        }
                        ui.close();
                    }
                    if ui
                        .add_enabled(f.gps.len() >= 2, egui::Button::new(tr.t("Fahrten zum Vergleichen suchen")))
                        .on_hover_text(tr.t("Fahrten, die große Teile dieser Strecke in gleicher Richtung fahren"))
                        .on_disabled_hover_text(tr.t("Diese Fahrt hat kein GPS."))
                        .clicked()
                    {
                        aehnliche_zu = Some(i);
                        ui.close();
                    }
                });
            }
        });
        if let Some(i) = aehnliche_zu {
            self.aehnliche_suchen(i);
        }
        if eingriff {
            if let Err(e) = self.eingriffe.speichern() {
                self.meldung = Some(e);
            }
            self.neu_einlesen = true;
        }
    }

    /// Statusleiste (L-17.2): was gerade im Hintergrund läuft, und die Automatiken – ein Klick pausiert oder
    /// schaltet sie wieder ein.
    /// Proxies für die geöffnete Fahrt oder alle Fahrten im Hintergrund erstellen (L-3.6). `still`: ohne Meldung,
    /// wenn nichts zu tun ist (Automatik).
    #[cfg(feature = "ffmpeg")]
    fn proxies_starten(&mut self, alle: bool, still: bool, ctx: &egui::Context) {
        let (Some(bib), Some(ordner)) = (&self.bibliothek, crate::proxies::ordner()) else { return };
        let clips: Vec<usize> = if alle {
            (0..bib.clips.len()).collect()
        } else {
            self.wiedergabe.as_ref().map(|w| crate::proxies::clips_der_fahrt(bib, w.fahrt)).unwrap_or_default()
        };
        let auftraege = crate::proxies::fehlende(bib, clips, &ordner);
        if auftraege.is_empty() {
            if !still {
                self.hinweis = Some(
                    self.tr.t("Keine Proxies zu erstellen – schon vorhanden oder Aufnahmen klein genug.").to_owned(),
                );
            }
            return;
        }
        self.proxy_lauf = Some(crate::proxies::Lauf::starten(auftraege, Some(ctx.clone())));
    }

    /// Automatik und Ende des Proxy-Laufs.
    #[cfg(feature = "ffmpeg")]
    fn proxies_pruefen(&mut self, ctx: &egui::Context) {
        if self.einstellungen.automatik.proxies_erstellen
            && self.proxy_lauf.is_none()
            && let Some(f) = self.wiedergabe.as_ref().map(|w| w.fahrt)
            && self.proxy_auto_fahrt != Some(f)
        {
            self.proxy_auto_fahrt = Some(f);
            self.proxies_starten(false, true, ctx);
        }
        let Some(l) = &self.proxy_lauf else { return };
        if !l.stand().2 {
            return;
        }
        let fehler = l.fehler();
        if let Some(erster) = fehler.first() {
            self.meldung = Some(self.tr.tf(
                "Proxies: {n} nicht erstellt, z. B. {f}",
                &[("n", fehler.len().to_string()), ("f", erster.clone())],
            ));
        }
        self.proxy_lauf = None;
        self.proxy_belegt = None;
        if let (Some(w), Some(b)) = (&mut self.wiedergabe, &self.bibliothek) {
            w.proxies_auffrischen(b, crate::proxies::ordner().as_deref());
        }
    }

    fn statusleiste(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr.clone();
        let mut geaendert = false;
        ui.horizontal_wrapped(|ui| {
            let arbeit = |ui: &mut egui::Ui, text: String| {
                ui.spinner();
                ui.label(RichText::new(text).small());
                ui.separator();
            };
            if let Some(e) = &self.einlesen {
                let (n, m) = e.stand_zuschnitte.unwrap_or(e.stand);
                let zahl = tr.tf("{n} von {m} Dateien", &[("n", n.to_string()), ("m", m.to_string())]);
                ui.spinner();
                ui.label(
                    RichText::new(if e.stand_zuschnitte.is_some() {
                        tr.tf("Lese Zuschnitte ein … {zahl}", &[("zahl", zahl)])
                    } else {
                        format!("{} {zahl}", tr.t("Lese ein …"))
                    })
                    .small(),
                );
                if let Some(rest) = e.messung.and_then(|(t0, n0)| restzeit_s(t0.elapsed().as_secs_f64(), n0, n, m)) {
                    ui.label(RichText::new(restzeit_text(&tr, rest)).small());
                }
                if let Some((t, _)) = &e.taetigkeit {
                    let was = taetigkeit_text(&tr, t);
                    ui.add(egui::Label::new(RichText::new(was).small().weak()).truncate());
                }
                let halt = e.abbrechen.load(Ordering::Relaxed);
                if ui
                    .add_enabled(!halt, egui::Button::new(RichText::new(tr.t("Abbrechen")).small()))
                    .on_hover_text(tr.t("Angefangene Dateien werden noch fertig ausgewertet; was fertig ist, bleibt im Zwischenspeicher."))
                    .clicked()
                {
                    e.abbrechen.store(true, Ordering::Relaxed);
                }
                ui.separator();
            }
            #[cfg(feature = "ffmpeg")]
            if let Some((l, m)) = &self.ocr_auto {
                let n = l.stand().dateien;
                arbeit(ui, tr.tf("Einblendung lesen {n} von {m}", &[("n", n.to_string()), ("m", m.to_string())]));
            }
            #[cfg(feature = "ffmpeg")]
            if let Some(l) = &self.proxy_lauf {
                let (n, m, _) = l.stand();
                ui.spinner();
                ui.label(
                    RichText::new(tr.tf("Proxies {n} von {m}", &[("n", n.to_string()), ("m", m.to_string())])).small(),
                );
                if ui.button(RichText::new(tr.t("Abbrechen")).small()).clicked() {
                    l.abbrechen();
                }
                ui.separator();
            }
            #[cfg(feature = "online-karte")]
            if let Some((_, (n, m))) = &self.limits_vorab {
                arbeit(ui, tr.tf("Tempolimits vorab {n} von {m}", &[("n", n.to_string()), ("m", m.to_string())]));
            }
            if self.ortsnamen.laeuft() {
                arbeit(
                    ui,
                    tr.tf(
                        "Ortsnamen {n} von {m}",
                        &[("n", self.ortsnamen.fertig.to_string()), ("m", self.ortsnamen.gesamt.to_string())],
                    ),
                );
            }
            if let Some(l) = &self.limits
                && let crate::limits::Zustand::Laedt(n, m) = l.zustand
            {
                arbeit(ui, tr.tf("Tempolimits {n} von {m}", &[("n", n.to_string()), ("m", m.to_string())]));
            }
            if let Some(s) = &mut self.tonsignale {
                let (n, m) = s.stand();
                if n < m {
                    arbeit(ui, tr.tf("Ton auswerten {n} von {m}", &[("n", n.to_string()), ("m", m.to_string())]));
                }
            }
            #[cfg(feature = "online-karte")]
            if let Some(a) = &self.offline_auftrag {
                use crate::offline::Zustand;
                match a.zustand() {
                    Zustand::Ermitteln => arbeit(ui, tr.t("Offline-Karte: Größe wird ermittelt …").to_owned()),
                    Zustand::Laden { bytes, gesamt } => arbeit(
                        ui,
                        tr.tf(
                            "Offline-Karte: {n} von {m} MB",
                            &[("n", tr.zahl(bytes as f64 / 1e6, 1)), ("m", tr.zahl(gesamt as f64 / 1e6, 1))],
                        ),
                    ),
                    _ => {}
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let a = &mut self.einstellungen.automatik;
                for (an, text) in [
                    (&mut a.vorschlaege, tr.t("Vorschläge")),
                    (&mut a.ortsnamen, tr.t("Ortsnamen")),
                    (&mut a.karten_erkennen, tr.t("Speicherkarten")),
                    (&mut a.ordner_beobachten, tr.t("Ordner beobachten")),
                ] {
                    let hinweis = if *an {
                        tr.t("Läuft – klicken zum Pausieren")
                    } else {
                        tr.t("Pausiert – klicken zum Einschalten")
                    };
                    let farbe =
                        if *an { fb(ui, Color32::from_rgb(120, 200, 140)) } else { ui.visuals().weak_text_color() };
                    if ui
                        .add(egui::Button::new(RichText::new(text).small().color(farbe)).frame(false))
                        .on_hover_text(hinweis)
                        .clicked()
                    {
                        *an = !*an;
                        geaendert = true;
                    }
                }
                ui.label(RichText::new(tr.t("Automatiken:")).small().weak());
            });
        });
        if geaendert {
            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
        }
    }

    /// Ordner, die als Zuschnitte eingelesen werden (eigene Einträge, nie mit Fahrten derselben Zeit zusammengelegt):
    /// das Ziel der Zuschnitte („Clips“) und der Ordner „Eingesendet“, wenn sie erscheinen sollen und es sie gibt.
    fn zuschnitt_ordner(&self) -> Vec<PathBuf> {
        let e = &self.einstellungen;
        [e.zuschnitt_ziel.clone(), e.ablauf.eingesendet.clone()]
            .into_iter()
            .flatten()
            .filter(|z| e.zuschnitte_zeigen && z.is_dir())
            .collect()
    }

    /// Ordner der Bibliothek, die als Fahrten eingelesen werden: „Ungesichtet“ und die weiteren Ordner aus früheren
    /// Einstellungen (soweit vorhanden). „Clips“ und „Eingesendet“ liest [`Self::zuschnitt_ordner`] für sich.
    fn bibliotheks_ordner(&self) -> Vec<PathBuf> {
        let e = &self.einstellungen;
        e.ablauf.ungesichtet.iter().chain(&e.weitere_ordner).filter(|o| o.is_dir()).cloned().collect()
    }

    /// Gibt es eine Bibliothek (einen der Ordner)?
    /// Ordner, aus denen Originale nach dem Schneiden in den Papierkorb dürfen: die der Bibliothek (nie eine Karte).
    fn papierkorb_ordner(&self) -> Vec<PathBuf> {
        let mut o = self.bibliotheks_ordner();
        o.extend(self.zuschnitt_ordner());
        o
    }

    fn hat_bibliothek(&self) -> bool {
        !self.bibliotheks_ordner().is_empty() || !self.zuschnitt_ordner().is_empty()
    }

    /// Nach einem Zuschnitt: Liste auffrischen (Fahrt und Stelle bleiben), damit der neue Eintrag erscheint.
    /// Textleser nach den Einstellungen wählen: ocrs, wenn eingeschaltet und seine Modelle da sind, sonst
    /// Tesseract, wenn eingeschaltet und gefunden.
    fn textleser_waehlen(&mut self) {
        #[cfg(feature = "ocrs")]
        if let Some(rx) = &self.ocrs_laden
            && let Ok(r) = rx.try_recv()
        {
            self.ocrs_laden = None;
            self.ocrs_stand += 1;
            self.ocrs_meldung = r.err();
        }
        #[cfg(feature = "ocrs")]
        let (ocrs_an, stand) = (self.einstellungen.ocr_ocrs, self.ocrs_stand);
        #[cfg(not(feature = "ocrs"))]
        let (ocrs_an, stand) = (false, 0);
        let soll = (self.einstellungen.ocr_tesseract, self.einstellungen.ocr_tesseract_pfad.clone(), ocrs_an, stand);
        if self.tesseract_fuer.as_ref() == Some(&soll) {
            return;
        }
        let mut leser = None;
        #[cfg(feature = "ocrs")]
        if soll.2
            && let Some(d) = crate::ocrs_leser::ordner()
            && crate::ocrs_leser::vorhanden(&d)
        {
            match crate::ocrs_leser::Ocrs::laden(&d) {
                Ok(o) => leser = Some(crate::tesseract::Textleser::Ocrs(std::sync::Arc::new(o))),
                Err(e) => self.ocrs_meldung = Some(e),
            }
        }
        if leser.is_none() && soll.0 {
            leser = crate::tesseract::Tesseract::finden(&soll.1).map(crate::tesseract::Textleser::Tesseract);
        }
        self.schriften.textleser = leser;
        self.tesseract_fuer = Some(soll);
    }

    fn auffrischen(&mut self, ctx: &egui::Context) {
        if self.ist_bibliothek {
            self.bibliothek_einlesen(ctx.clone(), true);
        } else if let Some(o) = self.ordner.clone() {
            self.lesen(vec![o], ctx.clone(), true);
        }
    }

    /// Fahrt ohne Video (nur Telemetrie aus Begleitdateien)?
    fn nur_gps(f: &dp_bibliothek::Fahrt) -> bool {
        f.spuren.iter().flat_map(|s| &s.teile).all(|t| t.nur_telemetrie)
    }

    /// Durchsuchbare Texte einer Fahrt: Datum, Notiz der Fahrt und ihrer Lesezeichen, durchfahrene Orte, Ereignisse.
    fn fahrt_texte(&self, f: &dp_bibliothek::Fahrt) -> Vec<String> {
        let mut t = vec![texte::uhrzeit(f.start_s), self.fahrtnotizen.bei(f.start_s).to_owned()];
        t.extend(self.ortsnamen.von_nach(f));
        t.extend(self.lesezeichen.zwischen(f.start_s, f.start_s + f.dauer_s).map(|l| l.notiz.clone()));
        t.extend(self.aufnahmenotizen.zwischen(f.start_s, f.start_s + f.dauer_s).map(|n| n.notiz.clone()));
        t.extend(self.orte.alle.iter().filter(|o| dp_bibliothek::filter::durch_ort(f, o)).map(|o| o.name.clone()));
        t.extend(f.ereignisse.iter().map(|e| texte::ereignis(&self.tr, &e.art)));
        t
    }

    /// Suche, Kalender und weitere Filter über der Fahrtenliste.
    fn filter_ui(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr.clone();
        let Some(b) = &self.bibliothek else { return };
        ui.add(
            egui::TextEdit::singleline(&mut self.filter.text)
                .hint_text(tr.t("Suchen: Datum, Ort, Notiz, #Schlagwort, Ereignis …"))
                .desired_width(f32::INFINITY),
        );
        // Tag: Kalender
        let tage = dp_bibliothek::filter::je_tag(&b.fahrten);
        ui.horizontal(|ui| {
            let text = self
                .filter
                .tag
                .map_or_else(|| tr.t("Alle Tage").to_owned(), |t| texte::uhrzeit(t as f64 * 86_400.0)[..10].to_owned());
            if ui
                .add(egui::Button::new(text).selected(self.kalender.is_some()))
                .on_hover_text(tr.t("Kalender"))
                .clicked()
            {
                self.kalender = match self.kalender {
                    Some(_) => None,
                    None => {
                        let tag = self.filter.tag.or_else(|| tage.keys().next_back().copied()).unwrap_or(0);
                        let (j, m, ..) = zeit::zerlegen(tag as f64 * 86_400.0);
                        Some((j, m))
                    }
                };
            }
            if self.filter.tag.is_some() && ui.small_button(tr.t("Alle Tage")).clicked() {
                self.filter.tag = None;
            }
        });
        if let Some(monat) = &mut self.kalender {
            kalender(ui, &tr, monat, &tage, &mut self.filter.tag);
        }
        let karte_gezeigt = self.karte_gezeigt();
        // Zuschnitte, ungeschnittene Fahrten, Parkaufnahmen (je nur, wenn es sie gibt bzw. der Filter gilt)
        let zuschnitte =
            b.fahrten.iter().any(|f| f.zuschnitt) || self.filter.nur_zuschnitte || self.filter.nur_ungeschnittene;
        let park = self.filter.nur_parkmodus || b.fahrten.iter().any(dp_bibliothek::filter::hat_parkmodus);
        if zuschnitte || park {
            ui.horizontal_wrapped(|ui| {
                let f = &mut self.filter;
                let mut wahl = if f.nur_zuschnitte {
                    1
                } else if f.nur_ungeschnittene {
                    2
                } else if f.nur_parkmodus {
                    3
                } else {
                    0
                };
                ui.radio_value(&mut wahl, 0, tr.t("Alle"));
                if zuschnitte {
                    ui.radio_value(&mut wahl, 1, tr.t("nur Zuschnitte"));
                    ui.radio_value(&mut wahl, 2, tr.t("nur ungeschnittene"));
                }
                if park {
                    ui.radio_value(&mut wahl, 3, tr.t("nur Parkaufnahmen"));
                }
                (f.nur_zuschnitte, f.nur_ungeschnittene, f.nur_parkmodus) = (wahl == 1, wahl == 2, wahl == 3);
            });
        }
        if karte_gezeigt {
            ui.checkbox(&mut self.nur_karte, tr.t("nur Speicherkarte")).on_hover_text(tr.t(
                "Nur Fahrten mit Aufnahmen, die bisher nur auf der Karte liegen – was schon in der Bibliothek ist, wird ausgeblendet.",
            ));
        }
        let offen = self.start.fenster.as_deref() == Some("kalender") || self.filter.schlagwort.is_some();
        // alle Schlagwörter aus Fahrt- und Lesezeichen-Notizen, alphabetisch
        let mut schlagwoerter: Vec<String> = self
            .fahrtnotizen
            .alle
            .iter()
            .map(|n| n.notiz.as_str())
            .chain(self.aufnahmenotizen.alle.iter().map(|n| n.notiz.as_str()))
            .chain(self.lesezeichen.alle.iter().map(|l| l.notiz.as_str()))
            .flat_map(dp_bibliothek::filter::schlagwoerter)
            .collect();
        schlagwoerter.sort();
        schlagwoerter.dedup();
        egui::CollapsingHeader::new(tr.t("Weitere Filter")).id_salt("weitere_filter").default_open(offen).show(
            ui,
            |ui| {
                let gewaehlt = self.filter.ort.as_ref().map(|o| o.name.clone());
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("ort")
                        .selected_text(gewaehlt.clone().unwrap_or_else(|| tr.t("Alle Orte").to_owned()))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.filter.ort, None, tr.t("Alle Orte"));
                            for o in &self.orte.alle {
                                ui.selectable_value(&mut self.filter.ort, Some(o.clone()), &o.name);
                            }
                        });
                    if let Some(name) = &gewaehlt
                        && ui.small_button(tr.t("Ort löschen")).clicked()
                    {
                        self.meldung = self.orte.entfernen(name).err();
                        self.filter.ort = None;
                    }
                });
                if self.orte.alle.is_empty() {
                    ui.label(
                        RichText::new(tr.t("Orte anlegen: Rechtsklick in die Karte, „Als Ort speichern …“."))
                            .weak()
                            .small(),
                    );
                }
                if !schlagwoerter.is_empty() || self.filter.schlagwort.is_some() {
                    egui::ComboBox::from_id_salt("schlagwort")
                        .selected_text(
                            self.filter
                                .schlagwort
                                .as_ref()
                                .map_or(tr.t("Alle Schlagwörter").to_owned(), |s| format!("#{s}")),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.filter.schlagwort, None, tr.t("Alle Schlagwörter"));
                            for s in &schlagwoerter {
                                ui.selectable_value(&mut self.filter.schlagwort, Some(s.clone()), format!("#{s}"));
                            }
                        });
                }
                // Kamera (L-8.4): nur bei mehreren Kameraarten in der Bibliothek, mit den Profilen dazu
                let mut arten: Vec<&str> = self.bibliothek.as_ref().map_or_else(Vec::new, |b| {
                    b.fahrten.iter().map(|f| dp_bibliothek::filter::kameraart_fahrt(b, f)).collect()
                });
                arten.sort_unstable();
                arten.dedup();
                if arten.len() > 1 || self.filter.kamera.is_some() {
                    let text = |a: &str| {
                        let profile: Vec<&str> = self
                            .einstellungen
                            .profile
                            .iter()
                            .filter(|p| p.kameraart == a)
                            .map(|p| p.name.as_str())
                            .collect();
                        let art = crate::profile::art_text(&tr, a);
                        if profile.is_empty() { art } else { format!("{art} ({})", profile.join(", ")) }
                    };
                    let mut kamera = self.filter.kamera.clone();
                    egui::ComboBox::from_id_salt("kamera")
                        .selected_text(kamera.as_deref().map_or_else(|| tr.t("Alle Kameras").to_owned(), text))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut kamera, None, tr.t("Alle Kameras"));
                            for a in &arten {
                                ui.selectable_value(&mut kamera, Some((*a).to_owned()), text(a));
                            }
                        })
                        .response
                        .on_hover_text(tr.t("Kameraart, an den Aufnahmen erkannt; in Klammern die Profile dazu"));
                    self.filter.kamera = kamera;
                }
                ui.checkbox(&mut self.filter_ausschnitt, tr.t("nur im Kartenausschnitt"));
                ui.checkbox(&mut self.filter.mit_ereignis, tr.t("mit Ereignissen"));
                ui.horizontal(|ui| {
                    let mut an = self.filter.tempo_ab_kmh.is_some();
                    if ui.checkbox(&mut an, tr.t("schneller als")).changed() {
                        self.filter.tempo_ab_kmh = an.then_some(100.0);
                    }
                    if let Some(v) = &mut self.filter.tempo_ab_kmh {
                        ui.add(egui::DragValue::new(v).range(10.0..=300.0).speed(1.0).suffix(" km/h"));
                    }
                });
                ui.horizontal(|ui| {
                    let mut an = self.filter.dauer_ab_s.is_some();
                    if ui.checkbox(&mut an, tr.t("länger als")).changed() {
                        self.filter.dauer_ab_s = an.then_some(600.0);
                    }
                    if let Some(d) = &mut self.filter.dauer_ab_s {
                        let mut min = *d / 60.0;
                        if ui.add(egui::DragValue::new(&mut min).range(1.0..=600.0).speed(1.0).suffix(" min")).changed()
                        {
                            *d = min * 60.0;
                        }
                    }
                });
            },
        );
        if (self.filter.aktiv() || self.filter_ausschnitt) && ui.button(tr.t("Filter zurücksetzen")).clicked() {
            self.filter = Default::default();
            self.filter_ausschnitt = false;
        }
    }

    /// Fenster „Ort speichern“ nach Rechtsklick in die Karte.
    fn fenster_ort(&mut self, ctx: &egui::Context) {
        let tr = self.tr.clone();
        let Some((lat, lon, radius, name)) = &mut self.neuer_ort else { return };
        let (mut speichern_, mut abbrechen) = (false, false);
        egui::Window::new(tr.t("Als Ort speichern"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr.t("Name"));
                    let r = ui.text_edit_singleline(name);
                    r.request_focus();
                    speichern_ |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                ui.horizontal(|ui| {
                    ui.label(tr.t("Radius"));
                    ui.add(egui::DragValue::new(radius).range(10.0..=5000.0).speed(5.0).suffix(" m"));
                });
                ui.label(RichText::new(format!("{lat:.5}, {lon:.5}")).weak().small());
                ui.horizontal(|ui| {
                    speichern_ |=
                        ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tr.t("Speichern"))).clicked();
                    abbrechen = ui.button(tr.t("Abbrechen")).clicked();
                });
            });
        if speichern_ && !name.trim().is_empty() {
            let ort = dp_bibliothek::filter::Ort { name: name.clone(), lat: *lat, lon: *lon, radius_m: *radius };
            self.meldung = self.orte.anlegen(ort.clone()).err();
            self.filter.ort = Some(dp_bibliothek::filter::Ort { name: ort.name.trim().to_owned(), ..ort });
            self.neuer_ort = None;
        } else if abbrechen {
            self.neuer_ort = None;
        }
    }

    /// Ort der Offline-Karte (Kommandozeile oder Zwischenspeicher).
    fn offline_pfad(&self) -> Option<PathBuf> {
        self.start.offline_karte.clone().or_else(crate::offline::pfad)
    }

    /// Kachelquelle der Karte nach den Einstellungen wählen.
    fn karte_quelle(&mut self, ctx: &egui::Context) {
        let p = self.offline_pfad().filter(|_| self.einstellungen.offline_karte);
        self.karte.quelle(self.einstellungen.online_karte, p.as_deref(), ctx);
        self.karte.wege_setzen(self.offline_pfad().as_deref());
    }

    /// Angaben zur Offline-Karte (zwischengespeichert, solange sich die Datei nicht ändert).
    fn offline_info(&mut self) -> Option<crate::offline::Info> {
        let p = self.offline_pfad()?;
        let zeit = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        if self.offline_info.as_ref().is_none_or(|(z, _)| *z != zeit) {
            self.offline_info = Some((zeit, zeit.and_then(|_| crate::offline::info(&p))));
        }
        self.offline_info.as_ref().and_then(|(_, i)| i.clone())
    }

    /// Abschnitt „Offline-Karte“ der Einstellungen.
    fn einstellungen_offline(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr.clone();
        ui.heading(tr.t("Offline-Karte"));
        ui.checkbox(&mut self.einstellungen.offline_karte, tr.t("Offline-Karte verwenden, wenn geladen"));
        let info = self.offline_info();
        match &info {
            Some(i) => {
                let mut text = tr.tf(
                    "Geladen: {mb} MB, Kartenstand {stand}",
                    &[
                        ("mb", tr.zahl(i.bytes as f64 / 1e6, 1)),
                        ("stand", i.build.clone().unwrap_or_else(|| "?".into())),
                    ],
                );
                if let (Some(n), Some(r)) = (i.fahrten, i.radius_m) {
                    text.push_str(" · ");
                    text.push_str(
                        &tr.tn("±{km} km um {n} Fahrt", "±{km} km um {n} Fahrten", n as usize)
                            .replace("{km}", &tr.zahl(r / 1000.0, usize::from(r < 1000.0))),
                    );
                }
                ui.horizontal(|ui| {
                    ui.label(text);
                    // Nur die eigene Datei im Zwischenspeicher löschen, nie eine per Kommandozeile angegebene
                    if self.start.offline_karte.is_none()
                        && ui.small_button(tr.t("Löschen")).clicked()
                        && let Some(p) = crate::offline::pfad()
                    {
                        let _ = std::fs::remove_file(p);
                    }
                });
            }
            None => {
                ui.label(RichText::new(tr.t("Keine Offline-Karte geladen.")).weak());
            }
        }
        #[cfg(feature = "online-karte")]
        self.offline_laden_ui(ui);
        #[cfg(not(feature = "online-karte"))]
        ui.label(RichText::new(tr.t("Laden der Offline-Karte ist in dieser Ausgabe nicht enthalten.")).weak().small());
    }

    /// Streifen um die Fahrten laden: erst Größe ermitteln, dann nach Bestätigung laden.
    #[cfg(feature = "online-karte")]
    fn offline_laden_ui(&mut self, ui: &mut egui::Ui) {
        use crate::offline::Zustand;
        let tr = self.tr.clone();
        let fahrten = self.bibliothek.as_ref().map_or(&[][..], |b| &b.fahrten[..]);
        let mit_gps = fahrten.iter().filter(|f| f.gps.len() > 1).count();
        ui.horizontal(|ui| {
            ui.label(tr.t("Streifen um die Fahrten"));
            for r in [500.0, 2000.0, 5000.0] {
                let text = format!("±{} km", tr.zahl(r / 1000.0, usize::from(r < 1000.0)));
                ui.add_enabled_ui(self.offline_auftrag.is_none(), |ui| {
                    ui.selectable_value(&mut self.einstellungen.offline_radius_m, r, text);
                });
            }
        });
        let zustand = self.offline_auftrag.as_ref().map(crate::offline::Auftrag::zustand);
        let mut verwerfen = false;
        match zustand {
            None => {
                let knopf = ui.add_enabled(mit_gps > 0, egui::Button::new(tr.t("Größe ermitteln …")));
                if knopf.clicked()
                    && let Some(ziel) = crate::offline::pfad()
                {
                    let punkte = crate::offline::streckenpunkte(fahrten);
                    self.offline_auftrag = Some(crate::offline::Auftrag::starten(
                        punkte,
                        self.einstellungen.offline_radius_m,
                        mit_gps,
                        ziel,
                        ui.ctx(),
                    ));
                }
                if mit_gps == 0 {
                    ui.label(RichText::new(tr.t("Keine Fahrten mit GPS in der Bibliothek.")).weak().small());
                }
            }
            Some(Zustand::Ermitteln) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr.t("Größe wird ermittelt …"));
                    verwerfen = ui.button(tr.t("Abbrechen")).clicked();
                });
            }
            Some(Zustand::Bereit { kacheln, bytes }) => {
                ui.horizontal(|ui| {
                    ui.label(tr.tf(
                        "{n} Kacheln, etwa {mb} MB",
                        &[("n", kacheln.to_string()), ("mb", tr.zahl(bytes as f64 / 1e6, 1))],
                    ));
                    if ui.button(tr.t("Laden")).clicked()
                        && let Some(a) = &self.offline_auftrag
                    {
                        a.bestaetigen();
                    }
                    verwerfen = ui.button(tr.t("Abbrechen")).clicked();
                });
            }
            Some(Zustand::Laden { bytes, gesamt }) => {
                ui.horizontal(|ui| {
                    let anteil = if gesamt > 0 { bytes as f32 / gesamt as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(anteil).desired_width(220.0).text(format!(
                        "{} / {} MB",
                        tr.zahl(bytes as f64 / 1e6, 1),
                        tr.zahl(gesamt as f64 / 1e6, 1)
                    )));
                    verwerfen = ui.button(tr.t("Abbrechen")).clicked();
                });
            }
            Some(Zustand::Fertig) => verwerfen = true,
            Some(Zustand::Fehler(f)) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}: {f}", tr.t("Fehler"))).color(fb(ui, ROT)));
                    verwerfen = ui.button(tr.t("Schließen")).clicked();
                });
            }
        }
        if verwerfen {
            self.offline_auftrag = None;
        }
        ui.label(
            RichText::new(tr.t("Lädt Kartendaten (OpenStreetMap, Protomaps-Build) für die Umgebung der Fahrten von build.protomaps.com. Dabei wird sichtbar, welche Kartenausschnitte gebraucht werden."))
                .weak()
                .small(),
        );
    }

    /// Fenster „Profile“ (L-19).
    fn fenster_profile(&mut self, ctx: &egui::Context) {
        if !self.profile_offen {
            return;
        }
        let tr = self.tr.clone();
        let mut layouts: Vec<(String, String)> =
            [Layout::FrontGross, Layout::Raster, Layout::BildImBild, Layout::Rueckspiegel]
                .into_iter()
                .map(|l| (layout_kennung(l, &self.einstellungen), layout_name(&tr, l)))
                .collect();
        layouts.extend(self.einstellungen.eigene_layouts.iter().map(|l| (l.name.clone(), l.name.clone())));
        let daten = crate::profile::Fensterdaten {
            layouts,
            rollen: self
                .wiedergabe
                .as_ref()
                .map(|w| w.perspektiven.iter().map(|p| p.rolle).collect())
                .unwrap_or_default(),
            art: self.bibliothek.as_ref().and_then(crate::profile::kameraart),
            uhr: self.bibliothek.as_ref().and_then(dp_bibliothek::zeit::uhrvergleich),
        };
        // das aktive Profil zeigt die wirksamen Werte
        crate::profile::aktiv_sichern(&mut self.einstellungen);
        let vorher = self.einstellungen.clone();
        let mut offen = true;
        let aktion =
            crate::profile::fenster(ctx, &tr, &mut offen, &mut self.einstellungen, &mut self.profil_name, &daten);
        self.profile_offen = offen;
        match aktion {
            Some(crate::profile::Aktion::Wechseln(i)) => self.profil_wechseln(i),
            Some(crate::profile::Aktion::Anlegen) => {
                let i = crate::profile::anlegen(&mut self.einstellungen, tr.t("Neues Profil"), daten.art);
                self.einstellungen.profile[i].layout = layout_kennung(self.layout, &self.einstellungen);
                self.profil_name = None;
                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
            }
            None if self.einstellungen != vorher => {
                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
            }
            None => {}
        }
    }
}

/// Monatskalender: Tage mit Fahrten hervorgehoben, Klick wählt den Tag (noch einmal: alle Tage).
fn kalender(
    ui: &mut egui::Ui,
    tr: &Uebersetzer,
    monat: &mut (i64, i64),
    tage: &std::collections::BTreeMap<i64, usize>,
    gewaehlt: &mut Option<i64>,
) {
    const MONATE: [&str; 12] = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ];
    const WOCHENTAGE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
    let (j, m) = *monat;
    ui.horizontal(|ui| {
        if ui.small_button("‹").on_hover_text(tr.t("Voriger Monat")).clicked() {
            *monat = if m == 1 { (j - 1, 12) } else { (j, m - 1) };
        }
        ui.label(RichText::new(format!("{} {j}", tr.t(MONATE[(m - 1) as usize]))).strong());
        if ui.small_button("›").on_hover_text(tr.t("Nächster Monat")).clicked() {
            *monat = if m == 12 { (j + 1, 1) } else { (j, m + 1) };
        }
    });
    let erster = zeit::tag_aus_datum(j, m, 1);
    let versatz = zeit::wochentag(erster);
    egui::Grid::new("kalender").spacing(vec2(2.0, 2.0)).min_col_width(26.0).show(ui, |ui| {
        for w in WOCHENTAGE {
            ui.label(RichText::new(tr.t(w)).small().weak());
        }
        ui.end_row();
        for _ in 0..versatz {
            ui.label("");
        }
        for d in 0..zeit::tage_im_monat(j, m) {
            let tag = erster + d;
            let n = tage.get(&tag).copied().unwrap_or(0);
            let mut knopf = egui::Button::new(RichText::new((d + 1).to_string()).small())
                .min_size(vec2(26.0, 20.0))
                .selected(*gewaehlt == Some(tag));
            if n > 0 && *gewaehlt != Some(tag) {
                knopf = knopf.fill(crate::farben::je(
                    ui.visuals().dark_mode,
                    Color32::from_rgb(30, 70, 110),
                    Color32::from_rgb(196, 220, 245),
                ));
            }
            let r = ui.add_enabled(n > 0, knopf);
            if r.clicked() {
                *gewaehlt = if *gewaehlt == Some(tag) { None } else { Some(tag) };
            }
            if n > 0 {
                r.on_hover_text(tr.tn("{n} Fahrt", "{n} Fahrten", n));
            }
            if (versatz + d) % 7 == 6 {
                ui.end_row();
            }
        }
    });
}

fn png_speichern(ziel: &std::path::Path, bild: &egui::ColorImage) -> Result<(), String> {
    let datei = std::fs::File::create(ziel).map_err(|e| format!("{}: {e}", ziel.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(datei), bild.width() as u32, bild.height() as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(bild.as_raw()).map_err(|e| e.to_string())
}

/// Wählbare Wiedergabe-Tempi.
const TEMPI: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 16.0];

/// Mausrad über `r`: ganze Schritte nach oben (+) bzw. unten (−). Ein Rastschritt eines Mausrads ist einer; das
/// feine Scrollen eines Touchpads wird gesammelt. Das Scrollen geht dann nicht an die Fläche darunter.
fn mausrad_schritte(ui: &egui::Ui, r: &egui::Response) -> i32 {
    /// So viele Punkte Scrollen (Touchpad) sind ein Schritt.
    const PUNKTE: f32 = 25.0;
    if !r.hovered() {
        return 0;
    }
    let (zeilen, punkte) = ui.input(|i| {
        let (mut z, mut p) = (0.0f32, 0.0f32);
        for e in &i.raw.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = e {
                match unit {
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => z += delta.y,
                    egui::MouseWheelUnit::Point => p += delta.y,
                }
            }
        }
        (z, p)
    });
    if zeilen == 0.0 && punkte == 0.0 {
        return 0;
    }
    ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    let id = r.id.with("mausrad");
    let summe: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0) + zeilen * PUNKTE + punkte;
    let n = (summe / PUNKTE).trunc() as i32;
    ui.data_mut(|d| d.insert_temp(id, summe - n as f32 * PUNKTE));
    n
}

/// Ton an/aus und Lautstärke (L-3); `true`, wenn sich die Einstellung geändert hat.
fn ton_regler(ui: &mut egui::Ui, tr: &Uebersetzer, w: &mut Wiedergabe, e: &mut Einstellungen) -> bool {
    if !w.ton_moeglich() {
        return false;
    }
    let mut hinweis = tr.t("Ton an/aus (Taste M)").to_string();
    if let Some(f) = w.ton_fehler() {
        hinweis = format!("{hinweis}\n{}: {f}", tr.t("Keine Tonausgabe"));
    }
    let ton_knopf = ui.toggle_value(&mut e.ton, tr.t("Ton")).on_hover_text(hinweis);
    let mut geaendert = ton_knopf.changed();
    let r = ui
        .add_enabled(e.ton, egui::Slider::new(&mut e.lautstaerke, 0.0..=1.0).show_value(false))
        .on_hover_text(tr.t("Lautstärke"));
    geaendert |= r.drag_stopped() || (r.changed() && !r.dragged());
    // Mausrad über dem Ton bzw. der Lautstärke: in Schritten von 5 %
    let n = mausrad_schritte(ui, &r.union(ton_knopf));
    if n != 0 && e.ton {
        e.lautstaerke = ((e.lautstaerke + n as f32 * 0.05) * 20.0).round().clamp(0.0, 20.0) / 20.0;
        geaendert = true;
    }
    // Perspektive mit Ton (L-3.7), nur wenn es eine Wahl gibt
    let (rollen, wahl) = w.ton_rollen();
    if rollen.len() > 1 && e.ton {
        let mut neu = wahl;
        egui::ComboBox::from_id_salt("ton-perspektive")
            .selected_text(texte::rolle(tr, rollen[wahl], &e.perspektiven))
            .show_ui(ui, |ui| {
                for (i, r) in rollen.iter().enumerate() {
                    ui.selectable_value(&mut neu, i, texte::rolle(tr, *r, &e.perspektiven));
                }
            })
            .response
            .on_hover_text(tr.t("Ton dieser Perspektive"));
        w.ton_waehlen(neu);
    }
    geaendert
}

fn layout_name(tr: &Uebersetzer, l: Layout) -> String {
    match l {
        Layout::FrontGross => tr.t("Front groß").to_owned(),
        Layout::Raster => tr.t("Raster").to_owned(),
        Layout::BildImBild => tr.t("Bild im Bild").to_owned(),
        Layout::Rueckspiegel => tr.t("Rückspiegel").to_owned(),
        Layout::Eigen(_) => tr.t("Eigenes Layout").to_owned(),
    }
}

/// Höchstens so viele Durchfahrten nebeneinander (L-10.1).
const VERGLEICH_MAX: usize = 4;
/// So nah müssen sich zwei Fahrten kommen, um als dieselbe Strecke zu gelten (m).
const VERGLEICH_ABSTAND_M: f64 = 30.0;
/// „Fahrten zum Vergleichen suchen“ (L-10.8): mindestens so viel gemeinsame Strecke (m) …
const AEHNLICH_MIN_M: f64 = 500.0;
/// … und dieser Anteil an der kürzeren Fahrt; höchstens so viele Treffer.
const AEHNLICH_MIN_ANTEIL: f64 = 0.2;
const AEHNLICH_MAX: usize = 50;

/// Fahrten mit gemeinsamer Strecke zu einer Fahrt (L-10.8).
struct AehnlicheSuche {
    /// Die Fahrt, zu der gesucht wurde (Beginn, Zuschnitt).
    fahrt: (f64, bool),
    /// Treffer: Beginn, Zuschnitt, gemeinsame Strecke, zum Vergleich gewählt – längste gemeinsame Strecke zuerst.
    treffer: Vec<(f64, bool, dp_bibliothek::vergleich::Gemeinsam, bool)>,
}

/// Laufender Vergleich: die erste Durchfahrt ist die Hauptwiedergabe, die anderen folgen ortsgleich.
struct VergleichZustand {
    a_fahrt: usize,
    /// Bezugszeit der ersten Fahrt (s ab Fahrtbeginn).
    a0: f64,
    andere: Vec<VergleichAndere>,
    /// Tempo über der Strecke ab dem gemeinsamen Punkt (m, km/h) der ersten Fahrt.
    kurve_a: Vec<(f64, f64)>,
    /// Ton der ersten Fahrt (die weiteren je Fahrt).
    ton_a: bool,
}

struct VergleichAndere {
    v: dp_bibliothek::vergleich::Vergleich,
    fahrt: usize,
    /// Bezugszeit dieser Fahrt (s ab Fahrtbeginn).
    t0: f64,
    w: Wiedergabe,
    letzte_t: f64,
    /// Ortsgleiche Zeit im letzten Bild; `None`, wenn die Fahrt die Stelle nicht hat.
    t: Option<f64>,
    kurve: Vec<(f64, f64)>,
    /// Ton dieser Fahrt hören (ortsgleich zur ersten).
    ton: bool,
}

/// Farben der weiteren Fahrten im Vergleich (Karte und Kachel); die erste ist blau wie der eigene Pfeil.
const VERGLEICH_FARBEN: [Color32; 3] =
    [Color32::from_rgb(245, 124, 0), Color32::from_rgb(142, 36, 170), Color32::from_rgb(0, 137, 123)];

/// Tempo über der Strecke mehrerer Durchfahrten (m ab dem gemeinsamen Punkt, km/h) im Bereich, den alle haben;
/// senkrechte Linie an der jetzigen Stelle. Gibt bei Klick die Strecke (m) zurück. `hoehe`: Höhe der Kurvenfläche.
fn tempo_diagramm(
    ui: &mut egui::Ui,
    tr: &Uebersetzer,
    kurven: &[(&[(f64, f64)], Color32)],
    jetzt: Option<f64>,
    meilen: bool,
    hoehe: f32,
) -> Option<f64> {
    let ohne_leere = || kurven.iter().filter(|(k, _)| !k.is_empty());
    let von = ohne_leere().map(|(k, _)| k[0].0).fold(f64::MIN, f64::max);
    let bis = ohne_leere().map(|(k, _)| k[k.len() - 1].0).fold(f64::MAX, f64::min);
    if ohne_leere().count() < 2 || bis - von < 10.0 {
        return None;
    }
    let faktor = if meilen { 0.621_371 } else { 1.0 };
    let max = ohne_leere()
        .flat_map(|(k, _)| k.iter().filter(|(s, _)| (von..=bis).contains(s)).map(|(_, v)| v * faktor))
        .fold(20.0_f64, f64::max);
    let oben = (max / 20.0).ceil() * 20.0;
    ui.add_space(4.0);
    ui.label(RichText::new(tr.t("Tempo über der Strecke")).strong());
    let (rect, antwort) = ui.allocate_exact_size(vec2(ui.available_width(), hoehe), egui::Sense::click());
    let p = ui.painter_at(rect);
    let v = ui.visuals();
    p.rect_filled(rect, 4.0, v.extreme_bg_color);
    let innen = rect.shrink2(vec2(36.0, 8.0));
    let x = |s: f64| innen.left() + ((s - von) / (bis - von)) as f32 * innen.width();
    let y = |kmh: f64| innen.bottom() - (kmh * faktor / oben) as f32 * innen.height();
    let schwach = v.weak_text_color();
    let schrift = egui::FontId::proportional(10.0);
    let mut stufe = 0.0;
    while stufe <= oben {
        let yy = innen.bottom() - (stufe / oben) as f32 * innen.height();
        p.line_segment(
            [egui::pos2(innen.left(), yy), egui::pos2(innen.right(), yy)],
            (0.5, schwach.gamma_multiply(0.4)),
        );
        p.text(
            egui::pos2(rect.left() + 4.0, yy),
            egui::Align2::LEFT_CENTER,
            format!("{stufe:.0}"),
            schrift.clone(),
            schwach,
        );
        stufe += if oben > 100.0 { 40.0 } else { 20.0 };
    }
    let einheit = if meilen { "mph" } else { "km/h" };
    p.text(rect.right_top() + vec2(-4.0, 2.0), egui::Align2::RIGHT_TOP, einheit, schrift.clone(), schwach);
    let laenge =
        |m: f64| if m.abs() >= 1000.0 { format!("{} km", tr.zahl(m / 1000.0, 1)) } else { format!("{m:.0} m") };
    p.text(
        egui::pos2(innen.left(), rect.bottom() - 2.0),
        egui::Align2::LEFT_BOTTOM,
        laenge(von),
        schrift.clone(),
        schwach,
    );
    p.text(egui::pos2(innen.right(), rect.bottom() - 2.0), egui::Align2::RIGHT_BOTTOM, laenge(bis), schrift, schwach);
    // Sprünge in der Strecke (getrennte Wege, GPS-Lücken) nicht überbrücken
    let luecke = ((bis - von) / 100.0).max(500.0);
    for (k, farbe) in kurven {
        let strich = (1.5, crate::farben::fb(ui, *farbe));
        let mut punkte: Vec<egui::Pos2> = Vec::new();
        let mut vorher: Option<f64> = None;
        for &(s, kmh) in k.iter().filter(|(s, _)| (von..=bis).contains(s)) {
            if vorher.is_some_and(|v| s - v > luecke) {
                p.add(egui::Shape::line(std::mem::take(&mut punkte), strich));
            }
            vorher = Some(s);
            punkte.push(egui::pos2(x(s), y(kmh)));
        }
        p.add(egui::Shape::line(punkte, strich));
    }
    if let Some(s) = jetzt.filter(|s| (von..=bis).contains(s)) {
        p.line_segment([egui::pos2(x(s), innen.top()), egui::pos2(x(s), innen.bottom())], (1.0, v.strong_text_color()));
    }
    let klick = antwort.clicked().then(|| antwort.interact_pointer_pos()).flatten()?;
    Some(von + f64::from((klick.x - innen.left()) / innen.width()).clamp(0.0, 1.0) * (bis - von))
}

/// Videos, neben die eine Begleitdatei gehört (L-1.6): Front-Videos in den Bibliotheksordnern (nicht auf einer
/// Karte), deren GPS-Spur aus dem Video selbst stammt, ohne Begleitdatei daneben und noch nicht versucht.
fn begleit_kandidaten(
    bib: &Bibliothek,
    ordner: &[PathBuf],
    karten: &[PathBuf],
    versucht: &std::collections::HashSet<PathBuf>,
) -> Vec<PathBuf> {
    bib.clips
        .iter()
        .filter(|c| c.duplikat_von.is_none() && c.rolle == Rolle::Front)
        .filter(|c| c.analyse.spur.as_ref().is_some_and(|s| s.quelle != "begleitdatei" && s.quelle != "ocr"))
        .filter_map(|c| match &c.quelle {
            dp_bibliothek::Quelle::Datei(p) => Some(p.clone()),
            _ => None,
        })
        .filter(|p| ordner.iter().any(|o| p.starts_with(o)) && !karten.iter().any(|k| p.starts_with(k)))
        .filter(|p| !dc_begleit::pfad_fuer(p).exists() && !versucht.contains(p))
        .collect()
}

/// Front-Perspektive (sonst die erste) einer Wiedergabe.
/// Perspektiven einer Wiedergabe, die im Vergleich außer dem Frontbild laufen sollen.
/// Vorige und nächste Fahrt zu `aktuell` unter den Fahrten `liste` (Indizes in `fahrten`), nach der Startzeit.
/// Stelle in der Bibliothek: Zeit (Unix-Sekunden) und ob in einem Zuschnitt.
type Stelle = (f64, bool);

/// Die Fahrt (gleicher Art: Zuschnitt oder nicht), die die Zeit `z` enthält, mit der Stelle darin; sonst die erste
/// danach (Stelle 0).
fn fahrt_an_stelle(fahrten: &[dp_bibliothek::Fahrt], z: f64, zuschnitt: bool) -> Option<(usize, f64)> {
    let art = || fahrten.iter().enumerate().filter(move |(_, f)| f.zuschnitt == zuschnitt);
    art().find(|(_, f)| f.start_s <= z && z <= f.start_s + f.dauer_s).map(|(i, f)| (i, z - f.start_s)).or_else(|| {
        art().filter(|(_, f)| f.start_s > z).min_by(|a, b| a.1.start_s.total_cmp(&b.1.start_s)).map(|(i, _)| (i, 0.0))
    })
}

/// Ausschnitt aus In/Out: Fehlt eine Marke, gilt der Anfang bzw. das Ende der Fahrt. Ohne Marken (oder Out vor In)
/// kein Ausschnitt.
fn ausschnitt(marken: (Option<f64>, Option<f64>), dauer_s: f64) -> Option<(f64, f64)> {
    let (a, b) = match marken {
        (None, None) => return None,
        (a, b) => (a.unwrap_or(0.0), b.unwrap_or(dauer_s)),
    };
    (b > a).then_some((a, b))
}

fn nachbarn(liste: &[usize], fahrten: &[dp_bibliothek::Fahrt], aktuell: usize) -> (Option<usize>, Option<usize>) {
    let Some(jetzt) = fahrten.get(aktuell).map(|f| (f.start_s, aktuell)) else { return (None, None) };
    let schluessel = |i: usize| (fahrten[i].start_s, i);
    let kleiner = |a: (f64, usize), b: (f64, usize)| a.0 < b.0 || (a.0 == b.0 && a.1 < b.1);
    let mut vorige: Option<usize> = None;
    let mut naechste: Option<usize> = None;
    for &i in liste.iter().filter(|&&i| i != aktuell && i < fahrten.len()) {
        let k = schluessel(i);
        if kleiner(k, jetzt) && vorige.is_none_or(|v| kleiner(schluessel(v), k)) {
            vorige = Some(i);
        }
        if kleiner(jetzt, k) && naechste.is_none_or(|n| kleiner(k, schluessel(n))) {
            naechste = Some(i);
        }
    }
    (vorige, naechste)
}

/// Die Perspektive für „Nur Front“: die Frontkamera, sonst die erste.
fn vorn_rolle(w: &Wiedergabe) -> Rolle {
    w.perspektiven.iter().map(|p| p.rolle).find(|r| *r == Rolle::Front).unwrap_or(w.perspektiven[0].rolle)
}

fn vergleich_rollen(w: &Wiedergabe, namen: &[String]) -> Vec<Rolle> {
    w.perspektiven.iter().map(|p| p.rolle).filter(|r| namen.iter().any(|n| n == r.name())).collect()
}

/// Knopf mit vier Ecken nach außen (Vollbild) bzw. nach innen (zurück) in `r`, über `flaeche` gelegt. `true` bei Klick.
fn vollbild_knopf(ui: &mut egui::Ui, flaeche: Rect, r: Rect, an: bool, hinweis: &str) -> bool {
    // eigene Kind-Ebene: `put` verschiebt sonst den Layout-Cursor; darf außerhalb des Inhalts liegen (Titelleiste)
    let mut ebene = ui.new_child(egui::UiBuilder::new().max_rect(flaeche));
    ebene.set_clip_rect(flaeche);
    let ui = &mut ebene;
    let geklickt = ui.put(r, egui::Button::new("").frame_when_inactive(false)).on_hover_text(hinweis).clicked();
    let strich = egui::Stroke::new(1.5, ui.visuals().text_color());
    let mi = r.center();
    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (c, rx, ry) = if an {
            (mi + vec2(sx, sy) * 2.0, vec2(sx * 4.0, 0.0), vec2(0.0, sy * 4.0))
        } else {
            (mi + vec2(sx, sy) * 6.0, vec2(-sx * 4.0, 0.0), vec2(0.0, -sy * 4.0))
        };
        ui.painter().line_segment([c, c + rx], strich);
        ui.painter().line_segment([c, c + ry], strich);
    }
    geklickt
}

/// Knopf „Im Fenster maximieren“ (ein Rechteck) bzw. „zurück“ (zwei versetzte Rechtecke) in der Titelleiste, wie
/// [`vollbild_knopf`].
fn maximieren_knopf(ui: &mut egui::Ui, flaeche: Rect, r: Rect, an: bool, hinweis: &str) -> bool {
    let mut ebene = ui.new_child(egui::UiBuilder::new().max_rect(flaeche));
    ebene.set_clip_rect(flaeche);
    let ui = &mut ebene;
    let geklickt = ui.put(r, egui::Button::new("").frame_when_inactive(false)).on_hover_text(hinweis).clicked();
    let strich = egui::Stroke::new(1.5, ui.visuals().text_color());
    let mi = r.center();
    let p = ui.painter();
    if an {
        p.rect_stroke(
            Rect::from_center_size(mi + vec2(-2.0, 2.0), vec2(9.0, 8.0)),
            0.0,
            strich,
            egui::StrokeKind::Middle,
        );
        p.line_segment([mi + vec2(0.5, -5.0), mi + vec2(6.5, -5.0)], strich);
        p.line_segment([mi + vec2(6.5, -5.0), mi + vec2(6.5, 1.0)], strich);
    } else {
        p.rect_stroke(Rect::from_center_size(mi, vec2(13.0, 11.0)), 0.0, strich, egui::StrokeKind::Middle);
        p.line_segment([mi + vec2(-6.5, -3.0), mi + vec2(6.5, -3.0)], strich);
    }
    geklickt
}

/// Knopf „In eigenem Fenster öffnen“ (Fenster mit Pfeil nach rechts oben) in der Titelleiste, wie
/// [`vollbild_knopf`].
fn fenster_knopf(ui: &mut egui::Ui, flaeche: Rect, r: Rect, hinweis: &str) -> bool {
    let mut ebene = ui.new_child(egui::UiBuilder::new().max_rect(flaeche));
    ebene.set_clip_rect(flaeche);
    let ui = &mut ebene;
    let geklickt = ui.put(r, egui::Button::new("").frame_when_inactive(false)).on_hover_text(hinweis).clicked();
    let strich = egui::Stroke::new(1.5, ui.visuals().text_color());
    let mi = r.center();
    let p = ui.painter();
    // Fenster unten links, oben rechts offen
    let (l, o, re, u) = (mi.x - 7.0, mi.y - 5.0, mi.x + 6.0, mi.y + 7.0);
    p.line_segment([pos2(l, o), pos2(mi.x - 1.0, o)], strich);
    p.line_segment([pos2(l, o), pos2(l, u)], strich);
    p.line_segment([pos2(l, u), pos2(re, u)], strich);
    p.line_segment([pos2(re, u), pos2(re, mi.y + 1.0)], strich);
    // Pfeil hinaus
    let spitze = pos2(mi.x + 7.0, mi.y - 7.0);
    p.line_segment([pos2(mi.x - 2.0, mi.y + 2.0), spitze], strich);
    p.line_segment([spitze, spitze + vec2(-5.0, 0.0)], strich);
    p.line_segment([spitze, spitze + vec2(0.0, 5.0)], strich);
    geklickt
}

/// Id des eigenen Programmfensters einer Perspektive bzw. des Vergleichs.
fn fenster_viewport(name: &str) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("eigenes_fenster", name))
}

/// Gemeinsames für eigene Programmfenster: Leertaste spielt oder hält an, Doppelklick schaltet das Vollbild, Esc
/// beendet es. Gibt zurück, ob das Fenster geschlossen werden soll und ob die Wiedergabe umzuschalten ist.
fn fenster_tasten(ui: &egui::Ui, doppelklick: bool) -> (bool, bool) {
    let ctx = ui.ctx();
    let voll = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);
    let (leer, esc, zu) = ctx
        .input(|i| (i.key_pressed(egui::Key::Space), i.key_pressed(egui::Key::Escape), i.viewport().close_requested()));
    if doppelklick || (esc && voll) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!voll));
    }
    (zu, leer)
}

/// Eine Perspektive in ihrem eigenen Programmfenster (L-3.2): Bild mit Zoom, HUD; Klick hält an, Doppelklick
/// schaltet Vollbild; Schließen holt sie zurück in die Videofläche.
fn eigenes_fenster(
    ctx: &egui::Context,
    tr: &Uebersetzer,
    titel: &str,
    p: &mut crate::wiedergabe::Perspektive,
    a: crate::ansicht::Ausrichtung,
    aus: Rect,
    hud: Option<(&HudPunkt, &Uebersetzer, bool, Option<Limit>)>,
) -> Vec<PerspektivAktion> {
    let mut aktionen = Vec::new();
    let asp = a.aspekt(p.seitenverhaeltnis) * aus.width() / aus.height();
    let groesse = vec2(720.0, 720.0 / asp.max(0.2));
    let bauplan = egui::ViewportBuilder::default()
        .with_title(format!("{titel} – DashcamPlayer"))
        .with_inner_size(groesse)
        .with_min_inner_size([160.0, 90.0]);
    ctx.show_viewport_immediate(fenster_viewport(p.rolle.name()), bauplan, |ui, _| {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| {
            let rect = ui.max_rect();
            let antwort = ui.allocate_rect(rect, egui::Sense::click_and_drag());
            let (zu, leer) = fenster_tasten(ui, antwort.double_clicked());
            if zu {
                aktionen.push(PerspektivAktion::EigenesFenster);
            }
            if antwort.clicked() || leer {
                aktionen.push(PerspektivAktion::Umschalten);
            }
            antwort.context_menu(|ui| {
                if ui.button(tr.t("Zurück ins Hauptfenster")).clicked() {
                    aktionen.push(PerspektivAktion::EigenesFenster);
                    ui.close();
                }
                if ui.add_enabled(p.zoom > 1.0, egui::Button::new(tr.t("Zoom zurücksetzen"))).clicked() {
                    aktionen.push(PerspektivAktion::ZoomZurueck);
                    ui.close();
                }
            });
            if p.luecke {
                anzeige_melden(ui, p, rect.width() * ui.ctx().pixels_per_point());
                luecke_zeichnen(&ui.painter_at(rect), rect, tr);
                return;
            }
            let Some(tx) = &p.textur else {
                anzeige_melden(ui, p, rect.width() * ui.ctx().pixels_per_point());
                let text = match &p.strom {
                    Err(e) => format!("{}: {e}", tr.t("Fehler")),
                    Ok(_) => "…".to_owned(),
                };
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(16.0),
                    Color32::GRAY,
                );
                return;
            };
            let b = rect.width().min(rect.height() * asp);
            let bild = Rect::from_center_size(rect.center(), vec2(b, b / asp));
            if let Some((m, stufen)) = crate::zoom_eingabe(ui, rect, &antwort) {
                let neu = (p.zoom * 2f32.powf(stufen as f32)).clamp(1.0, 8.0);
                let um = m - bild.center();
                p.versatz = (p.versatz - um) * (neu / p.zoom) + um;
                p.zoom = neu;
            }
            if antwort.dragged() && p.zoom > 1.0 {
                p.versatz += antwort.drag_delta();
            }
            let rand = bild.size() * (p.zoom - 1.0) / 2.0;
            p.versatz = if p.zoom <= 1.0 { egui::Vec2::ZERO } else { p.versatz.clamp(-rand, rand) };
            let gezoomt = Rect::from_center_size(bild.center() + p.versatz, bild.size() * p.zoom);
            a.zeichnen_ausschnitt(&ui.painter_at(bild), tx.id(), gezoomt, aus);
            anzeige_melden(ui, p, a.texturbreite_px(gezoomt, aus, ui.ctx().pixels_per_point()));
            if let Some((h, tr, meilen, limit)) = hud {
                hud_zeichnen(ui, bild, h, tr, meilen, limit);
            }
        });
    });
    aktionen
}

fn front(w: &Wiedergabe) -> Option<&crate::wiedergabe::Perspektive> {
    w.perspektiven.iter().find(|p| p.rolle == Rolle::Front).or(w.perspektiven.first())
}

/// Bild einer Perspektive in `platz` einpassen und zeichnen.
/// Gezeigte Breite einer Perspektive melden (Pixel der ganzen Bildbreite) – nicht aus einem minimierten Fenster.
fn anzeige_melden(ui: &egui::Ui, p: &crate::wiedergabe::Perspektive, px: f32) {
    if ui.ctx().input(|i| i.viewport().minimized) != Some(true) {
        p.anzeige_melden(px);
    }
}

/// Statt eines alten Bildes: Hinweis, dass es zu dieser Zeit keine Aufnahme dieser Perspektive gibt.
fn luecke_zeichnen(painter: &egui::Painter, rect: Rect, tr: &Uebersetzer) {
    painter.rect_filled(rect, 4.0, Color32::BLACK);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        tr.t("Keine Aufnahme an dieser Stelle"),
        FontId::proportional(14.0),
        Color32::GRAY,
    );
}

fn bild_in(ui: &egui::Ui, platz: Rect, p: Option<&crate::wiedergabe::Perspektive>, tr: &Uebersetzer) {
    let painter = ui.painter_at(platz);
    painter.rect_filled(platz, 4.0, Color32::BLACK);
    let Some(p) = p else { return };
    let a = p.seitenverhaeltnis;
    let b = platz.width().min(platz.height() * a);
    // gezeigte Größe melden (danach richtet sich die Dekodierbreite), auch solange noch kein Bild da ist
    anzeige_melden(ui, p, b * ui.ctx().pixels_per_point());
    if p.luecke {
        luecke_zeichnen(&painter, platz, tr);
        return;
    }
    if let Some(tx) = &p.textur {
        let bild = Rect::from_center_size(platz.center(), vec2(b, b / a));
        painter.image(tx.id(), bild, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// Was im Kontextmenü einer Perspektive gewählt wurde.
enum PerspektivAktion {
    /// Einfacher Klick ins Bild: Wiedergabe anhalten oder fortsetzen.
    Umschalten,
    /// Maximieren mit Vollbild des Programmfensters (Doppelklick) bzw. zurück.
    Maximieren,
    /// Nur in der Videofläche maximieren, ohne Vollbild, bzw. zurück.
    ImFenster,
    /// In ein eigenes Programmfenster heraus bzw. zurück in die Videofläche.
    EigenesFenster,
    ZoomZurueck,
    Spiegeln(bool),
    Drehen,
    /// Zeitversatz in ms; `true` = fertig eingestellt (speichern).
    Versatz(i32, bool),
    /// Rückspiegel: Streifen der Heckkamera um so viel (Anteil der Bildhöhe) nach unten; `true` = fertig (speichern).
    Ausschnitt(f32, bool),
    Standbild,
    Gesamtbild,
}

/// Platz, den ein Fenster außer dem Bild braucht (Titelleiste, Rahmen, Innenabstand) – gemessen mit egui 0.38.
const FENSTER_EXTRA: egui::Vec2 = vec2(14.0, 48.0);

/// Raster zum Einrasten: so viele Teile je Richtung der Fläche (L-3.2).
const RASTER_TEILE: f32 = 24.0;

/// Fensterrahmen an das Raster der Fläche ziehen (Ecken auf die nächsten Rasterlinien, mindestens ein Feld groß).
fn einrasten(r: Rect, flaeche: Rect) -> Rect {
    let feld = flaeche.size() / RASTER_TEILE;
    let x = |v: f32| flaeche.min.x + ((v - flaeche.min.x) / feld.x).round() * feld.x;
    let y = |v: f32| flaeche.min.y + ((v - flaeche.min.y) / feld.y).round() * feld.y;
    let min = pos2(x(r.min.x), y(r.min.y));
    let max = pos2(x(r.max.x).max(min.x + feld.x), y(r.max.y).max(min.y + feld.y));
    Rect::from_min_max(min, max).intersect(flaeche)
}

fn relativ(r: Rect, flaeche: Rect) -> [f32; 4] {
    let (m, g) = (flaeche.min, flaeche.size());
    [(r.min.x - m.x) / g.x, (r.min.y - m.y) / g.y, r.width() / g.x, r.height() / g.y]
}

fn absolut(r: [f32; 4], flaeche: Rect) -> Rect {
    let (m, g) = (flaeche.min, flaeche.size());
    Rect::from_min_size(pos2(m.x + r[0] * g.x, m.y + r[1] * g.y), vec2(r[2] * g.x, r[3] * g.y))
}

/// Größtes Bild mit Seitenverhältnis `a` (Breite/Höhe), das samt Fensterrahmen in `platz` passt;
/// Ergebnis ist die Größe des **Inhalts**.
fn einpassen(platz: egui::Vec2, a: f32) -> egui::Vec2 {
    let frei = (platz - FENSTER_EXTRA).max(vec2(40.0, 30.0));
    let b = frei.x.min(frei.y * a);
    vec2(b, b / a)
}

/// Lage der Perspektiven-Fenster je Layout. `aspekte` = Seitenverhältnis je Perspektive (Dashcams meist 16:9);
/// geliefert wird je Fenster das Rechteck des **Inhalts** (Außenmaß: + `FENSTER_EXTRA`). `heck`: welche Perspektive
/// die Heckkamera ist (für „Rückspiegel“; ihr Seitenverhältnis in `aspekte` ist schon das des Ausschnitts).
fn layout_rects(layout: Layout, aspekte: &[f32], flaeche: Rect, heck: Option<usize>) -> Vec<Rect> {
    let r = flaeche.shrink(6.0);
    let abstand = 6.0;
    let n = aspekte.len();
    // breit genug für den Streifen des Rückspiegels (16:9 × 3)
    let a = |i: usize| aspekte[i].clamp(0.2, 6.0);
    match (layout, n) {
        (_, 0) => vec![],
        (_, 1) => {
            vec![Rect::from_min_size(r.min, einpassen(r.size(), a(0)))]
        }
        (Layout::FrontGross, _) => {
            let rest = n - 1;
            // Variante A: Front links (höchstens 72 % der Breite), übrige rechts daneben untereinander
            let a_front = einpassen(vec2(r.width() * 0.72, r.height()), a(0));
            let a_links = r.left() + a_front.x + FENSTER_EXTRA.x + abstand;
            let a_spalte = vec2(r.right() - a_links, (r.height() - abstand * (rest as f32 - 1.0)) / rest as f32);
            // Variante B: Front oben über die ganze Breite, übrige in einer Reihe darunter
            let b_zeile_h = (r.height() * 0.3).max(80.0);
            let b_front = einpassen(vec2(r.width(), r.height() - b_zeile_h - abstand), a(0));
            let b_zelle = vec2((r.width() - abstand * (rest as f32 - 1.0)) / rest as f32, b_zeile_h);
            let flaeche_a =
                a_front.x * a_front.y + (1..n).map(|i| einpassen(a_spalte, a(i))).map(|g| g.x * g.y).sum::<f32>() * 0.5;
            let flaeche_b =
                b_front.x * b_front.y + (1..n).map(|i| einpassen(b_zelle, a(i))).map(|g| g.x * g.y).sum::<f32>() * 0.5;
            if flaeche_a >= flaeche_b {
                let mut v = vec![Rect::from_min_size(r.min, a_front)];
                let mut y = r.top();
                for i in 1..n {
                    let g = einpassen(a_spalte, a(i));
                    v.push(Rect::from_min_size(pos2(a_links, y), g));
                    y += g.y + FENSTER_EXTRA.y + abstand;
                }
                v
            } else {
                let mut v = vec![Rect::from_min_size(r.min, b_front)];
                let oben = r.top() + b_front.y + FENSTER_EXTRA.y + abstand;
                let zeile = vec2(b_zelle.x, r.bottom() - oben);
                let mut x = r.left();
                for i in 1..n {
                    let g = einpassen(zeile, a(i));
                    v.push(Rect::from_min_size(pos2(x, oben), g));
                    x += g.x + FENSTER_EXTRA.x + abstand;
                }
                v
            }
        }
        // eigene Layouts: Perspektiven, die das Layout nicht kennt, kommen wie im Raster
        (Layout::Raster | Layout::Eigen(_), _) => {
            // Spaltenzahl so wählen, dass die Bilder zusammen am größten sind
            let mittel = aspekte.iter().sum::<f32>() / n as f32;
            let zelle = |spalten: usize| {
                let zeilen = n.div_ceil(spalten);
                vec2(
                    (r.width() - abstand * (spalten - 1) as f32) / spalten as f32,
                    (r.height() - abstand * (zeilen - 1) as f32) / zeilen as f32,
                )
            };
            let spalten = (1..=n)
                .max_by(|x, y| {
                    let fx = einpassen(zelle(*x), mittel);
                    let fy = einpassen(zelle(*y), mittel);
                    (fx.x * fx.y).total_cmp(&(fy.x * fy.y))
                })
                .unwrap_or(1);
            // Zeilen dicht packen: Schritt = tatsächliche Fenstergröße, nicht die Zelle
            let schritt = einpassen(zelle(spalten), mittel) + FENSTER_EXTRA + vec2(abstand, abstand);
            (0..n)
                .map(|i| {
                    let ecke =
                        pos2(r.left() + (i % spalten) as f32 * schritt.x, r.top() + (i / spalten) as f32 * schritt.y);
                    Rect::from_min_size(ecke, einpassen(zelle(spalten), a(i)))
                })
                .collect()
        }
        (Layout::Rueckspiegel, _) => {
            let Some(h) = heck.filter(|h| *h > 0 && *h < n) else {
                return layout_rects(Layout::BildImBild, aspekte, flaeche, None);
            };
            let gross = einpassen(r.size(), a(0));
            let haupt = Rect::from_min_size(r.min, gross);
            let innen = Rect::from_min_size(haupt.min, gross + FENSTER_EXTRA).shrink(10.0);
            let mut v = vec![haupt; n];
            // Spiegel oben in der Mitte: ein breiter, flacher Streifen
            let sp = einpassen(vec2(gross.x * 0.6, gross.y * 0.3) + FENSTER_EXTRA, a(h));
            let mitte = innen.center().x;
            v[h] = Rect::from_min_size(pos2(mitte - (sp.x + FENSTER_EXTRA.x) / 2.0, innen.top() + 30.0), sp);
            // übrige klein in die Ecken, erst unten
            for (j, i) in (1..n).filter(|i| *i != h).enumerate() {
                let k = einpassen(vec2(gross.x * 0.25, gross.y * 0.3) + FENSTER_EXTRA, a(i));
                let g = k + FENSTER_EXTRA;
                let ecke = match j % 4 {
                    0 => pos2(innen.right() - g.x, innen.bottom() - g.y),
                    1 => pos2(innen.left(), innen.bottom() - g.y),
                    2 => pos2(innen.right() - g.x, innen.top() + 30.0),
                    _ => pos2(innen.left(), innen.top() + 30.0),
                };
                v[i] = Rect::from_min_size(ecke, k);
            }
            v
        }
        (Layout::BildImBild, _) => {
            let gross = einpassen(r.size(), a(0));
            let haupt = Rect::from_min_size(r.min, gross);
            let k = |i: usize| einpassen(vec2(gross.x * 0.3, gross.y * 0.34) + FENSTER_EXTRA, a(i));
            let innen = Rect::from_min_size(haupt.min, gross + FENSTER_EXTRA).shrink(10.0);
            let mut v = vec![haupt];
            for i in 1..n {
                let g = k(i) + FENSTER_EXTRA;
                let ecke = match (i - 1) % 4 {
                    0 => pos2(innen.right() - g.x, innen.top() + 30.0),
                    1 => pos2(innen.left(), innen.top() + 30.0),
                    2 => pos2(innen.right() - g.x, innen.bottom() - g.y),
                    _ => pos2(innen.left(), innen.bottom() - g.y),
                };
                v.push(Rect::from_min_size(ecke, k(i)));
            }
            v
        }
    }
}

fn hud_bei(hud: &[HudPunkt], t: f64) -> Option<&HudPunkt> {
    let i = hud.partition_point(|h| h.t_s <= t);
    i.checked_sub(1).map(|j| &hud[j]).filter(|h| t - h.t_s < 1.5)
}

fn hud_zeichnen(ui: &egui::Ui, rect: Rect, h: &HudPunkt, tr: &Uebersetzer, meilen: bool, limit: Option<Limit>) {
    let p = ui.painter_at(rect);
    // erst messen, dann den Kasten so breit wie sein Inhalt (nur Tempo: kleiner Kasten)
    let tempo = h.kmh.map(|v| {
        let (zahl, einheit) = texte::tempo(tr, v, meilen);
        (
            v,
            p.layout_no_wrap(zahl, FontId::proportional(28.0), Color32::WHITE),
            p.layout_no_wrap(einheit.to_owned(), FontId::proportional(12.0), Color32::LIGHT_GRAY),
        )
    });
    let mut teile = Vec::new();
    if let Some(g) = &h.gang {
        teile.push(format!("{} {g}", tr.t("Gang")));
    }
    if let Some(l) = h.lenkwinkel {
        teile.push(format!("{} {}°", tr.t("Lenkung"), tr.zahl(l, 0)));
    }
    if h.bremse {
        teile.push(tr.t("Bremse").to_owned());
    }
    let rest = (!teile.is_empty())
        .then(|| p.layout_no_wrap(teile.join("  ·  "), FontId::proportional(13.0), Color32::LIGHT_GRAY));
    let mut breite = 12.0;
    if let Some((_, z, e)) = &tempo {
        breite += z.size().x + 4.0 + e.size().x + 14.0 + if limit.is_some() { 36.0 } else { 0.0 };
    }
    if h.gang.is_some() {
        breite += 52.0;
    }
    match &rest {
        Some(r) => breite += r.size().x + 12.0,
        None => breite -= 2.0,
    }
    if tempo.is_none() && rest.is_none() && h.gang.is_none() {
        return;
    }
    let kasten = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.bottom() - 58.0),
        vec2((rect.width() - 20.0).min(breite).max(0.0), 48.0),
    );
    p.rect_filled(kasten, 10.0, Color32::from_black_alpha(190));
    let mut x = kasten.left() + 12.0;
    if let Some((v, zahl, einheit)) = tempo {
        let w = zahl.size().x;
        p.galley(pos2(x, kasten.center().y - zahl.size().y / 2.0), zahl, Color32::WHITE);
        x += w + 4.0;
        let w = einheit.size().x;
        p.galley(pos2(x, kasten.center().y + 6.0 - einheit.size().y / 2.0), einheit, Color32::LIGHT_GRAY);
        x += w + 10.0;
        // Tempolimit als Verkehrsschild (L-11.1)
        if let Some(l) = limit {
            let mitte = pos2(x + 15.0, kasten.center().y);
            match l {
                Limit::Kmh(g) => {
                    let ueber = v > g;
                    p.circle(mitte, 15.0, Color32::WHITE, egui::Stroke::new(4.0, Color32::from_rgb(208, 33, 42)));
                    let zahl = if meilen { (g * 0.621_371).round() } else { g.round() };
                    p.text(
                        mitte,
                        Align2::CENTER_CENTER,
                        format!("{zahl}"),
                        FontId::proportional(13.0),
                        Color32::from_gray(20),
                    );
                    if ueber {
                        p.circle_stroke(mitte, 19.0, egui::Stroke::new(2.0, Color32::from_rgb(255, 107, 92)));
                    }
                }
                Limit::Unbegrenzt => {
                    // Ende aller Beschränkungen: weiß mit grauen Schrägstrichen
                    p.circle(mitte, 15.0, Color32::WHITE, egui::Stroke::new(1.0, Color32::GRAY));
                    for k in [-5.0, 0.0, 5.0] {
                        p.line_segment(
                            [mitte + vec2(-9.0 + k, 9.0 + k), mitte + vec2(9.0 + k, -9.0 + k)],
                            egui::Stroke::new(1.5, Color32::GRAY),
                        );
                    }
                }
            }
            x += 36.0;
        }
        x += 4.0;
    }
    let pfeil = |x: f32, links: bool, an: bool| {
        let c = if an { Color32::from_rgb(61, 220, 132) } else { Color32::from_rgb(57, 65, 75) };
        let y = kasten.center().y;
        let s = if links { -1.0 } else { 1.0 };
        p.add(egui::Shape::convex_polygon(
            vec![pos2(x + 9.0 + s * 9.0, y), pos2(x + 9.0 - s * 3.0, y - 9.0), pos2(x + 9.0 - s * 3.0, y + 9.0)],
            c,
            egui::Stroke::NONE,
        ));
    };
    if h.gang.is_some() {
        pfeil(x, true, h.blinker_links);
        pfeil(x + 22.0, false, h.blinker_rechts);
        x += 52.0;
    }
    if let Some(r) = rest {
        p.galley(pos2(x, kasten.center().y - r.size().y / 2.0), r, Color32::LIGHT_GRAY);
    }
}

/// Ist das Startfenster größer als der Bildschirm (z. B. 1440 × 900 auf 1280 × 800), es maximieren – sonst ragt es
/// unten und rechts hinaus.
fn fenster_einpassen(app: &mut App, ctx: &egui::Context) {
    if app.fenster_eingepasst || app.start.fenstergroesse.is_some() {
        return;
    }
    let (bildschirm, fenster) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect));
    let (Some(b), Some(f)) = (bildschirm, fenster) else { return };
    app.fenster_eingepasst = true;
    if f.width() > b.x || f.height() > b.y {
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
    }
}

impl eframe::App for App {
    /// `--ziehen`: Maus drücken, in zehn Schritten ziehen, loslassen – je ein Schritt pro Bild.
    fn raw_input_hook(&mut self, ctx: &egui::Context, eingabe: &mut egui::RawInput) {
        let Some([x, y, dx, dy]) = self.start.ziehen else { return };
        if self.beginn.elapsed().as_secs_f64() < 1.0 || self.ziehen_schritt > 13 {
            return;
        }
        let k = self.ziehen_schritt;
        let bei = |s: u32| {
            let f = (s.saturating_sub(1)).min(10) as f32 / 10.0;
            pos2(x + dx * f, y + dy * f)
        };
        let knopf = |pos, gedrueckt| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: gedrueckt,
            modifiers: egui::Modifiers::NONE,
        };
        eingabe.events.push(egui::Event::PointerMoved(bei(k)));
        match k {
            1 => eingabe.events.push(knopf(bei(k), true)),
            12 => eingabe.events.push(knopf(bei(k), false)),
            _ => {}
        }
        self.ziehen_schritt += 1;
        ctx.request_repaint();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Thema wechseln, sobald Einstellung oder System es verlangen
        let system =
            (self.thema_lauf == crate::farben::Erscheinungsbild::System).then(|| self.systemthema.dunkel()).flatten();
        if self.thema_angewandt != Some((self.thema_lauf, system)) {
            self.thema_lauf.anwenden(ui.ctx(), system);
            self.thema_angewandt = Some((self.thema_lauf, system));
        }
        let ctx = ui.ctx().clone();
        fenster_einpassen(self, &ctx);
        self.einlesen_pruefen();
        if let Some((j, t)) = self.zur_stelle.take() {
            self.fahrt_waehlen(j, true);
            if let Some(w) = &mut self.wiedergabe {
                w.suchen(t);
            }
        }
        // Karte eingesteckt oder entfernt (bzw. erst jetzt erkannt): Fahrten neu ergänzen
        if self.einlesen.is_none() && self.bibliothek.is_some() {
            let ordner =
                if self.ist_bibliothek { self.bibliotheks_ordner() } else { self.ordner.iter().cloned().collect() };
            if !ordner.is_empty()
                && (self.ergaenzung(&ordner) != self.ergaenzt || self.karte_ganz() != self.ergaenzt_ganz)
            {
                self.neu_einlesen = true;
            }
        }
        if std::mem::take(&mut self.neu_einlesen) && self.einlesen.is_none() {
            self.auffrischen(&ctx);
        }
        self.textleser_waehlen();
        #[cfg(feature = "ffmpeg")]
        self.ocr_automatisch(&ctx);
        #[cfg(feature = "ffmpeg")]
        self.proxies_pruefen(&ctx);
        #[cfg(feature = "online-karte")]
        self.limits_vorab_pruefen();
        self.tasten(&ctx);
        // maximierte Perspektive: Programmfenster im Vollbild, sonst wieder wie vorher
        if self.vergleich.is_none() {
            self.vergleich_vollbild = false;
        }
        let vollbild = (self.maximiert.is_some() && self.maximiert_vollbild && self.vergleich.is_none())
            || (self.vergleich_vollbild && !self.vergleich_eigen);
        if vollbild != self.vollbild {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(vollbild));
            self.vollbild = vollbild;
        }
        if let Some(w) = &mut self.wiedergabe {
            w.zeitversatz_setzen(&self.einstellungen.ausrichtung);
            // im Vergleich läuft das Video nur dort: nur die dort gezeigten Perspektiven dekodieren
            let rollen = match &self.vergleich {
                Some(_) => Some(vergleich_rollen(w, &self.einstellungen.vergleich_perspektiven)),
                // „Nur Front“: die übrigen gar nicht erst dekodieren (eigene Programmfenster laufen weiter)
                None if self.nur_front && w.perspektiven.len() > 1 => {
                    let vorn = vorn_rolle(w);
                    Some(
                        w.perspektiven
                            .iter()
                            .map(|p| p.rolle)
                            .filter(|r| *r == vorn || self.eigene_fenster.contains(r))
                            .collect(),
                    )
                }
                None => None,
            };
            w.nur_rollen(rollen.as_deref());
            // im Vergleich laufen mehrere Fahrten gleichzeitig: höchstens die Auflösung für den Vergleich
            let mut aufloesung = self.einstellungen.aufloesung;
            if self.vergleich.is_some() {
                aufloesung = aufloesung.kleinere(self.einstellungen.aufloesung_vergleich);
            }
            w.aufloesung_setzen(aufloesung);
            w.proxies_waehlen(self.einstellungen.proxy_modus, self.maximiert);
            // Auflösung nach der gezeigten Größe, Ungezeigtes ruht – nicht, solange Fenster alle Bilder brauchen
            w.anpassen_setzen(
                self.einstellungen.aufloesung_anpassen && self.ocr.is_none() && self.videoexport.is_none(),
            );
            w.stroeme_anpassen(w.uhr.laeuft());
            w.aktualisieren(&ctx);
            // im Vergleich je Fahrt schaltbar
            let ton = self.vergleich.as_ref().map_or(self.einstellungen.ton, |v| v.ton_a);
            let tempo = w.uhr.tempo();
            if self.einstellungen.ton_bei_tempo || (tempo - 1.0).abs() < 0.01 {
                w.ton_aktualisieren(ton, self.einstellungen.lautstaerke);
            } else {
                // bei anderem Tempo still, das Gerät bleibt offen
                let t = w.zeit();
                w.ton_aktualisieren_bei(ton, self.einstellungen.lautstaerke, t, false, tempo);
            }
            if w.uhr.laeuft() {
                ctx.request_repaint();
            }
        }
        self.bildschirmfoto(&ctx);
        self.fenster_einstellungen(&ctx);
        self.fenster_profile(&ctx);
        self.fenster_import(&ctx);
        self.fenster_ort(&ctx);
        self.fenster_ablauf(&ctx, frame);
        self.fenster_verwerfen(&ctx);
        if let Some((dateien, danach)) = self.papierkorb_wunsch.take() {
            let _ = self.in_papierkorb(&dateien, danach, true);
        }
        self.beobachten(&ctx);
        self.begleitdateien_schreiben(&ctx);
        // Kachelquelle (auch: Stil der Offline-Karte, wenn das System zwischen hell und dunkel wechselt)
        self.karte_quelle(&ctx);
        let karte = self.offline_pfad().filter(|_| self.einstellungen.automatik.ortsnamen);
        let fahrten = self.bibliothek.as_ref().map_or(&[][..], |b| &b.fahrten[..]);
        self.ortsnamen.aktualisieren(karte.as_deref(), fahrten, &ctx);
        let tr = self.tr.clone();

        let breite = ui.max_rect().width();
        let schmal = breite < SCHMAL_BIS;
        // Nichts zum Abspielen: in der schmalen Ansicht die Fahrtenliste zeigen
        if self.wiedergabe.is_none() {
            self.bereich = Bereich::Fahrten;
        }

        // ---- oben
        egui::Panel::top("oben").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("DashcamPlayer").strong().size(16.0).color(fb(ui, Color32::from_rgb(74, 163, 255))),
                );
                ui.separator();
                if schmal {
                    for (b, text) in [
                        (Bereich::Fahrten, tr.t("Fahrten")),
                        (Bereich::Video, tr.t("Video")),
                        (Bereich::Karte, tr.t("Karte")),
                    ] {
                        let frei = b == Bereich::Fahrten || self.wiedergabe.is_some();
                        if ui.add_enabled(frei, egui::Button::new(text).selected(self.bereich == b)).clicked() {
                            self.bereich = b;
                        }
                    }
                    ui.menu_button(tr.t("Menü"), |ui| self.aktionen_oben(ui, &ctx));
                } else {
                    self.aktionen_oben(ui, &ctx);
                }
            });
        });

        // ---- ganz unten: Statusleiste
        egui::Panel::bottom("status").show(ui, |ui| self.statusleiste(ui));

        // ---- links: Bibliothek
        let mut gewaehlt = None;
        let bibliothek_panel = if schmal {
            egui::Panel::left("bibliothek").exact_size(breite).resizable(false)
        } else {
            egui::Panel::left("bibliothek").default_size(260.0).resizable(true)
        };
        if !schmal || self.bereich == Bereich::Fahrten {
            bibliothek_panel.show(ui, |ui| {
                self.bibliothek_liste(ui, &mut gewaehlt);
            });
        }
        if let Some(i) = gewaehlt {
            self.fahrt_waehlen(i, true);
            if schmal {
                self.bereich = Bereich::Video;
            }
        }
        if schmal && self.bereich == Bereich::Fahrten {
            return;
        }

        let offline_karte = self.offline_pfad().filter(|_| self.einstellungen.offline_karte);
        let Some(bib) = &self.bibliothek else {
            egui::CentralPanel::default_margins().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(tr.t("Keine Fahrten. Ordner mit Dashcam-Videos öffnen oder die Demo starten."))
                });
            });
            return;
        };
        // für den Zuschnitt (Originale in den Papierkorb)
        let bibliothek_ordner = self.papierkorb_ordner();
        let Some(w) = &mut self.wiedergabe else {
            egui::CentralPanel::default_margins().show(ui, |_| {});
            return;
        };
        let fahrt = &bib.fahrten[w.fahrt];
        let t = w.zeit();
        // Tempolimits: aus Datei (--tempolimits) oder – nach Zustimmung – aus dem Netz
        let toleranz = self.einstellungen.toleranz_kmh;
        let netz = self.einstellungen.tempolimits && karte::ONLINE;
        if self.start.tempolimits.is_none() && !netz {
            self.limits = None;
        } else if self.limits.as_ref().is_none_or(|l| l.fahrt_start != fahrt.start_s) && !fahrt.gps.is_empty() {
            self.limits = match &self.start.tempolimits {
                Some(p) => Some(crate::limits::Limits::aus_datei(fahrt, p, toleranz)),
                #[cfg(feature = "online-karte")]
                None => Some(crate::limits::Limits::abrufen(fahrt, &ctx)),
                #[cfg(not(feature = "online-karte"))]
                None => None,
            };
        }
        if let Some(l) = &mut self.limits {
            l.pruefen(fahrt, toleranz);
        }
        let limit_jetzt = self.limits.as_ref().and_then(|l| l.bei(fahrt, t));
        // Ton auswerten (laute Stellen, Hupen) – nur wenn Vorschläge und eines der Ton-Signale an sind
        if self.einstellungen.automatik.vorschlaege && self.einstellungen.signale.ton() && cfg!(feature = "ffmpeg") {
            let dateien = w.ton_dateien();
            if !dateien.is_empty() && self.tonsignale.as_ref().is_none_or(|s| s.dateien != dateien) {
                let ordner =
                    if self.einstellungen.automatik.zwischenspeicher { crate::tonsignale::ordner() } else { None };
                self.tonsignale = Some(crate::tonsignale::TonSignale::starten(dateien, ordner, &ctx));
            }
        } else {
            self.tonsignale = None;
        }

        // ---- rechts: Karte, Telemetrie, Ereignisse
        let mut sprung = None;
        // In der schmalen Ansicht zuerst die untere Leiste, damit sie unter der Karte die ganze Breite bekommt
        for runde in 0..3 {
            if runde == 1 {
                let seite = if schmal {
                    egui::Panel::right("seite").exact_size(breite).resizable(false)
                } else {
                    egui::Panel::right("seite").default_size(340.0).resizable(true)
                };
                let seite_zeigen = !schmal || self.bereich == Bereich::Karte;
                if seite_zeigen {
                    seite.show(ui, |ui| {
                        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                            // Zuschnitt: Verweis auf das Original (L-13.5)
                            if fahrt.zuschnitt {
                                let original = bib.fahrten.iter().position(|o| {
                                    !o.zuschnitt && o.start_s <= fahrt.start_s && fahrt.start_s < o.start_s + o.dauer_s
                                });
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(tr.t("Zuschnitt")).strong());
                                    if let Some(j) = original
                                        && ui.small_button(tr.t("Original zeigen")).clicked()
                                    {
                                        self.zur_stelle = Some((j, fahrt.start_s - bib.fahrten[j].start_s + t));
                                    }
                                    if ui.small_button(tr.t("Einsenden …")).on_hover_text(tr.t("An einen Kanal senden")).clicked() {
                                        self.einsenden = Some(crate::einsenden::Dialog::neu());
                                    }
                                });
                            }
                            ui.heading(tr.t("Strecke"));
                            // ohne GPS: aus der Einblendung im Bild lesen (OCR-Rückfall, L-6.5)
                            if fahrt.gps.is_empty()
                                && self.ocr.is_none()
                                && ui
                                    .button(tr.t("GPS aus der Einblendung lesen …"))
                                    .on_hover_text(tr.t(
                                        "Für Kameras, die Tempo und Position nur ins Bild schreiben: liest die Einblendung (OCR).",
                                    ))
                                    .clicked()
                            {
                                self.ocr = Some(crate::ocr::Dialog::neu());
                            }
                            // Positionen der verglichenen Fahrten (L-10)
                            self.karte.weitere = self
                                .vergleich
                                .iter()
                                .flat_map(|vz| vz.andere.iter().enumerate())
                                .filter_map(|(k, b)| {
                                    let g = &bib.fahrten[b.fahrt].gps;
                                    let tb = b.t?;
                                    let (lat, lon) = karte::position(g, tb)?;
                                    Some(karte::Weitere {
                                        lat,
                                        lon,
                                        richtung: karte::richtung(g, tb),
                                        farbe: VERGLEICH_FARBEN[k % VERGLEICH_FARBEN.len()],
                                    })
                                })
                                .collect();
                            // zwischen zwei Clips wird die Spur nicht gefüllt
                            self.karte.luecken.clone_from(&fahrt.luecken);
                            // Tempoüberschreitungen (L-11)
                            self.karte.ueber = self
                                .limits
                                .as_ref()
                                .map(|l| l.ueber().iter().map(|u| (u.von_s, u.bis_s)).collect())
                                .unwrap_or_default();
                            // Alle Fahrten der Liste (nur neu ausdünnen, wenn sich die Liste ändert)
                            if self.karte.alle {
                                use std::hash::{Hash, Hasher};
                                let mut h = std::collections::hash_map::DefaultHasher::new();
                                for &i in &self.liste {
                                    let f = &bib.fahrten[i];
                                    (i, f.gps.len(), f.start_s.to_bits()).hash(&mut h);
                                }
                                let k = h.finish();
                                if self.karte.uebersicht_veraltet(k) {
                                    let strecken = self
                                        .liste
                                        .iter()
                                        .filter_map(|&i| {
                                            let f = &bib.fahrten[i];
                                            karte::Uebersicht::neu(i, f.start_s, &f.gps)
                                        })
                                        .collect();
                                    self.karte.uebersicht_setzen(k, strecken);
                                }
                            }
                            // vergrößert: Karte im eigenen Fenster, hier nur ein Hinweis
                            let aktion = if self.karte.gross {
                                if ui
                                    .small_button(tr.t("Zurück in die Seitenleiste"))
                                    .on_hover_text(tr.t("Die Karte ist in einem eigenen Fenster."))
                                    .clicked()
                                {
                                    self.karte.gross = false;
                                }
                                let mut offen = true;
                                let flaeche = ui.ctx().content_rect();
                                let aktion = egui::Window::new(tr.t("Karte"))
                                    .id(Id::unique("karte_gross"))
                                    .open(&mut offen)
                                    .order(egui::Order::Foreground)
                                    .default_size(flaeche.size() * vec2(0.6, 0.65))
                                    .default_pos(flaeche.left_top() + flaeche.size() * vec2(0.2, 0.12))
                                    .resizable(true)
                                    .collapsible(false)
                                    .show(ui.ctx(), |ui| self.karte.zeichnen(ui, &tr, &fahrt.gps, t))
                                    .and_then(|r| r.inner)
                                    .unwrap_or_default();
                                if !offen {
                                    self.karte.gross = false;
                                }
                                aktion
                            } else {
                                self.karte.zeichnen(ui, &tr, &fahrt.gps, t)
                            };
                            if let Some(z) = aktion.sprung {
                                sprung = Some(z);
                            }
                            if let Some(z) = aktion.fahrt {
                                self.zur_stelle = Some(z);
                            }
                            if let Some((la, lo, r)) = aktion.was_war_hier {
                                self.durchfahrten = Some(dp_bibliothek::orte::was_war_hier(bib, la, lo, r));
                            }
                            // Export der Strecke (ganze Fahrt oder In/Out-Ausschnitt)
                            let bereich = ausschnitt(self.marken, fahrt.dauer_s).unwrap_or((0.0, fahrt.dauer_s));
                            ui.horizontal(|ui| {
                                ui.label(tr.t("Export"));
                                let hinweis = if bereich == (0.0, fahrt.dauer_s) {
                                    tr.t("Ganze Fahrt")
                                } else {
                                    tr.t("Nur der In/Out-Ausschnitt")
                                };
                                for (name, endung) in [("GPX", "gpx"), ("KML", "kml"), ("CSV", "csv")] {
                                    if ui
                                        .add_enabled(!fahrt.gps.is_empty(), egui::Button::new(name).small())
                                        .on_hover_text(hinweis)
                                        .clicked()
                                        && let Some(ziel) = crate::dialog::speichern(
                                            name,
                                            endung,
                                            &format!(
                                                "{}_Fahrt.{endung}",
                                                dp_bibliothek::zeit::dateiname(fahrt.start_s + bereich.0)
                                            ),
                                        )
                                    {
                                        use dp_bibliothek::export;
                                        let titel = texte::uhrzeit(fahrt.start_s + bereich.0);
                                        let inhalt = match endung {
                                            "gpx" => export::gpx(fahrt, bereich.0, bereich.1, &titel),
                                            "kml" => export::kml(fahrt, bereich.0, bereich.1, &titel),
                                            _ => export::csv(fahrt, bereich.0, bereich.1),
                                        };
                                        if let Err(e) = std::fs::write(&ziel, inhalt) {
                                            self.meldung = Some(format!("{}: {e}", ziel.display()));
                                        }
                                    }
                                }
                            });
                            // Herkunft der Spur (L-5.4/5.5) und Korrektur von Hand (L-5.6)
                            if !fahrt.gps.is_empty() {
                                let h = crate::gps_korrektur::herkunft(&tr, bib, fahrt);
                                ui.horizontal_wrapped(|ui| {
                                    let mut text = tr.tf("GPS: {q}", &[("q", h.quellen.join(", "))]);
                                    if h.von_hand {
                                        text.push_str(&format!(" · {}", tr.t("von Hand korrigiert")));
                                    }
                                    let mut l = ui.label(RichText::new(text).weak());
                                    if !h.hinweise.is_empty() {
                                        l = l.on_hover_text(h.hinweise.join("\n"));
                                    }
                                    let _ = l;
                                    let echt = bib.clips.iter().any(|c| c.inhalt.is_some());
                                    if ui
                                        .add_enabled(echt, egui::Button::new(tr.t("Korrigieren …")).small())
                                        .on_hover_text(tr.t("Einheit, Versatz und falsche Positionen von Hand korrigieren"))
                                        .clicked()
                                    {
                                        self.gps_korrektur =
                                            Some(crate::gps_korrektur::Dialog::neu(bib, fahrt, &self.korrekturen));
                                    }
                                });
                            }
                            if let Some((la, lo, r)) = aktion.ort_anlegen {
                    self.neuer_ort = Some((la, lo, r, String::new()));
                }
                if aktion.zustimmen {
                                self.einstellungen.online_karte = true;
                                self.karte.quelle(true, offline_karte.as_deref(), ui.ctx());
                                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                            }
                            ui.add_space(8.0);
                            ui.heading(tr.t("Telemetrie"));
                            if let Some(h) = hud_bei(&fahrt.hud, t) {
                                egui::Grid::new("telemetrie").num_columns(2).show(ui, |ui| {
                                    if let Some(v) = h.kmh {
                                        ui.label(tr.t("Tempo"));
                                        let (z, e) = texte::tempo(&tr, v, self.einstellungen.meilen);
                                        ui.label(format!("{z} {e}"));
                                        ui.end_row();
                                    }
                                    if self.limits.is_some() {
                                        ui.label(tr.t("Erlaubt"));
                                        ui.label(match limit_jetzt {
                                            Some(Limit::Kmh(g)) => {
                                                let (z, e) = texte::tempo(&tr, g, self.einstellungen.meilen);
                                                format!("{z} {e}")
                                            }
                                            Some(Limit::Unbegrenzt) => tr.t("unbegrenzt").to_owned(),
                                            None => "–".to_owned(),
                                        });
                                        ui.end_row();
                                    }
                                    if let Some(g) = &h.gang {
                                        ui.label(tr.t("Gang"));
                                        ui.label(g);
                                        ui.end_row();
                                        ui.label(tr.t("Blinker"));
                                        ui.label(match (h.blinker_links, h.blinker_rechts) {
                                            (true, _) => tr.t("links"),
                                            (_, true) => tr.t("rechts"),
                                            _ => tr.t("aus"),
                                        });
                                        ui.end_row();
                                        ui.label(tr.t("Bremse"));
                                        ui.label(if h.bremse { tr.t("an") } else { tr.t("aus") });
                                        ui.end_row();
                                    }
                                    if let Some(a) = &h.autopilot {
                                        ui.label(tr.t("Autopilot"));
                                        ui.label(tr.t(a));
                                        ui.end_row();
                                    }
                                });
                            } else {
                                ui.label(RichText::new("–").weak());
                            }
                            // Stand der Tempolimits und Hinweis auf die Datenqualität (L-11.3)
                            if let Some(l) = &self.limits {
                                use crate::limits::Zustand;
                                let text = match &l.zustand {
                                    Zustand::Laedt(n, g) => tr.tf(
                                        "Tempolimits werden geladen … {n}/{g}",
                                        &[("n", n.to_string()), ("g", g.to_string())],
                                    ),
                                    Zustand::Fehler(e) => tr.tf("Tempolimits nicht verfügbar: {e}", &[("e", e.clone())]),
                                    Zustand::Fertig { fehlend, ohne_antwort, .. } => {
                                        let mut t = format!(
                                            "{} · {}",
                                            tr.tf(
                                                "Tempolimits für {p} % der Strecke (OpenStreetMap, können fehlen oder veraltet sein)",
                                                &[("p", tr.zahl(l.abdeckung().unwrap_or(0.0) * 100.0, 0))],
                                            ),
                                            tr.tn("{n} Überschreitung", "{n} Überschreitungen", l.ueber().len())
                                        );
                                        if *fehlend > 0 && *ohne_antwort {
                                            t.push_str(" · ");
                                            t.push_str(&tr.tn(
                                                "{n} Bereich nicht geladen (keine Verbindung zum Dienst) – Fahrt später neu öffnen",
                                                "{n} Bereiche nicht geladen (keine Verbindung zum Dienst) – Fahrt später neu öffnen",
                                                *fehlend,
                                            ));
                                        } else if *fehlend > 0 {
                                            t.push_str(" · ");
                                            t.push_str(&tr.tn(
                                                "{n} Bereich nicht geladen (Dienst überlastet) – Fahrt später neu öffnen",
                                                "{n} Bereiche nicht geladen (Dienst überlastet) – Fahrt später neu öffnen",
                                                *fehlend,
                                            ));
                                        }
                                        t
                                    }
                                };
                                ui.label(RichText::new(text).weak().small());
                            }
                            // Vorschläge (L-12): übernehmen → Lesezeichen, verwerfen → dauerhaft weg
                            if self.einstellungen.automatik.vorschlaege {
                                use crate::vorschlaege::{Art as VArt, kandidaten};
                                ui.add_space(8.0);
                                ui.heading(tr.t("Vorschläge"));
                                let lz: Vec<f64> = self.lesezeichen.alle.iter().map(|l| l.zeit_s).collect();
                                let ueber = self.limits.as_ref().map(|l| l.ueber().to_vec()).unwrap_or_default();
                                let ton = match &mut self.tonsignale {
                                    Some(s) => s.stellen(&self.einstellungen.signale.ton_schwellen).to_vec(),
                                    None => Vec::new(),
                                };
                                let liste =
                                    kandidaten(fahrt, &self.einstellungen.signale, &ueber, &ton, &self.verworfen, &lz);
                                if liste.is_empty() {
                                    ui.label(RichText::new(tr.t("Keine Vorschläge.")).weak());
                                }
                                for k in &liste {
                                    let text = match &k.art {
                                        VArt::Ereignis(a) => texte::ereignis(&tr, a),
                                        VArt::Ueberschreitung { um_kmh, limit_kmh } => tr.tf(
                                            "{um} km/h zu schnell (erlaubt {g})",
                                            &[("um", tr.zahl(*um_kmh, 0)), ("g", tr.zahl(*limit_kmh, 0))],
                                        ),
                                        VArt::Ton(dc_analyse::ton::TonArt::Hupe { dauer_s }) => tr.tf(
                                            "Hupe oder Signalton ({s} s)",
                                            &[("s", tr.zahl(f64::from(*dauer_s), 1))],
                                        ),
                                        VArt::Ton(dc_analyse::ton::TonArt::Piep { anzahl, .. }) => tr.tn(
                                            "Piepton der Dashcam – vermutlich gesichert",
                                            "{n} Pieptöne der Dashcam – vermutlich gesichert",
                                            usize::from(*anzahl),
                                        ),
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .add(egui::Button::new(format!("{}  {text}", tr.dauer(k.t_s))).frame(false))
                                            .on_hover_text(tr.t("An die Stelle springen"))
                                            .clicked()
                                        {
                                            sprung = Some((k.t_s - 3.0).max(0.0));
                                        }
                                        if ui
                                            .small_button(tr.t("Übernehmen"))
                                            .on_hover_text(tr.t("Als Lesezeichen behalten"))
                                            .clicked()
                                            && let Err(e) = self.lesezeichen.setzen(fahrt.start_s + k.t_s.floor(), &text)
                                        {
                                            self.meldung = Some(e);
                                        }
                                        if ui.small_button(tr.t("In/Out")).clicked() {
                                            self.marken =
                                                (Some((k.t_s - 10.0).max(0.0)), Some((k.t_s + 5.0).min(fahrt.dauer_s)));
                                            sprung = Some((k.t_s - 3.0).max(0.0));
                                        }
                                        if ui.small_button(tr.t("Verwerfen")).clicked()
                                            && let Err(e) = self.verworfen.hinzufuegen(fahrt.start_s + k.t_s)
                                        {
                                            self.meldung = Some(e);
                                        }
                                    });
                                }
                            }
                            // Notiz zur Fahrt (L-15), Schlagwörter mit „#“
                            ui.add_space(8.0);
                            ui.heading(tr.t("Notiz zur Fahrt"));
                            if self.notiz_entwurf.as_ref().is_none_or(|(s, _)| *s != fahrt.start_s) {
                                self.notiz_entwurf = Some((fahrt.start_s, self.fahrtnotizen.bei(fahrt.start_s).to_owned()));
                            }
                            if let Some((start, entwurf)) = &mut self.notiz_entwurf {
                                let r = ui.add(
                                    egui::TextEdit::multiline(entwurf)
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY)
                                        .hint_text(tr.t("Notiz, #Schlagwörter")),
                                );
                                if r.lost_focus()
                                    && entwurf.trim() != self.fahrtnotizen.bei(*start)
                                    && let Err(e) = self.fahrtnotizen.setzen(*start, entwurf)
                                {
                                    self.meldung = Some(e);
                                }
                                let woerter = dp_bibliothek::filter::schlagwoerter(entwurf);
                                if !woerter.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        for w in woerter {
                                            if ui
                                                .small_button(format!("#{w}"))
                                                .on_hover_text(tr.t("Alle Fahrten mit diesem Schlagwort"))
                                                .clicked()
                                            {
                                                self.filter.schlagwort = Some(w);
                                            }
                                        }
                                    });
                                }
                            }
                            // Notiz zur Aufnahme (Gruppe der Dateien aller Perspektiven, L-15.1) an der Wiedergabezeit
                            if let Some((von, bis)) = fahrt.aufnahme_bei(t) {
                                let start = fahrt.start_s + von;
                                let id = egui::Id::unique("aufnahme_notiz");
                                let fokus = ui.memory(|m| m.has_focus(id));
                                // beim Weiterspielen in die nächste Aufnahme erst den alten Entwurf sichern, beim
                                // Tippen bleibt die Aufnahme stehen
                                if !fokus && self.aufnahme_entwurf.as_ref().is_none_or(|(s, _)| *s != start) {
                                    if let Some((alt, text)) = self.aufnahme_entwurf.take()
                                        && text.trim() != self.aufnahmenotizen.bei(alt)
                                        && let Err(e) = self.aufnahmenotizen.setzen(alt, &text)
                                    {
                                        self.meldung = Some(e);
                                    }
                                    self.aufnahme_entwurf = Some((start, self.aufnahmenotizen.bei(start).to_owned()));
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.heading(tr.t("Notiz zur Aufnahme"));
                                    ui.label(
                                        RichText::new(format!("{} – {}", tr.dauer(von), tr.dauer(bis))).weak(),
                                    )
                                    .on_hover_text(tr.t("Alle Perspektiven dieses Abschnitts der Fahrt"));
                                });
                                if let Some((start, entwurf)) = &mut self.aufnahme_entwurf {
                                    let r = ui.add(
                                        egui::TextEdit::multiline(entwurf)
                                            .id(id)
                                            .desired_rows(1)
                                            .desired_width(f32::INFINITY)
                                            .hint_text(tr.t("Notiz, #Schlagwörter")),
                                    );
                                    if r.lost_focus()
                                        && entwurf.trim() != self.aufnahmenotizen.bei(*start)
                                        && let Err(e) = self.aufnahmenotizen.setzen(*start, entwurf)
                                    {
                                        self.meldung = Some(e);
                                    }
                                }
                            }
                            ui.add_space(8.0);
                            ui.heading(tr.t("Lesezeichen"));
                            let mut weg = None;
                            let mut leer = true;
                            for l in self.lesezeichen.zwischen(fahrt.start_s, fahrt.start_s + fahrt.dauer_s) {
                                leer = false;
                                let rel = l.zeit_s - fahrt.start_s;
                                ui.horizontal(|ui| {
                                    if ui.small_button(tr.t("Entfernen")).clicked() {
                                        weg = Some(l.zeit_s);
                                    }
                                    let text = if l.notiz.is_empty() {
                                        tr.dauer(rel)
                                    } else {
                                        format!("{}  {}", tr.dauer(rel), l.notiz)
                                    };
                                    if ui
                                        .add(egui::Button::new(RichText::new(text).color(fb(ui, zeitleiste::LESEZEICHEN))).frame(false))
                                        .clicked()
                                    {
                                        sprung = Some((rel - 3.0).max(0.0));
                                    }
                                });
                            }
                            if leer {
                                ui.label(RichText::new(tr.t("Keine Lesezeichen – Taste B setzt eins.")).weak());
                            }
                            if (!self.lesezeichen.alle.is_empty()
                                || !self.fahrtnotizen.alle.is_empty()
                                || !self.aufnahmenotizen.alle.is_empty())
                                && ui
                                    .small_button(tr.t("Alle Notizen und Lesezeichen als CSV …"))
                                    .on_hover_text(tr.t("Über alle Fahrten, mit Schlagwörtern"))
                                    .clicked()
                                && let Some(ziel) =
                                    crate::dialog::speichern("CSV", "csv", "DashcamPlayer-Notizen.csv")
                                && let Err(e) = std::fs::write(
                                    &ziel,
                                    crate::notizen::csv(
                                        &self.fahrtnotizen.alle,
                                        &self.aufnahmenotizen.alle,
                                        &self.lesezeichen.alle,
                                    ),
                                )
                            {
                                self.meldung = Some(format!("{}: {e}", ziel.display()));
                            }
                            if let Some(z) = weg
                                && let Err(e) = self.lesezeichen.entfernen(z)
                            {
                                self.meldung = Some(e);
                            }
                            ui.add_space(8.0);
                            ui.heading(tr.t("Ereignisse"));
                            if fahrt.ereignisse.is_empty() {
                                ui.label(RichText::new(tr.t("Keine Ereignisse")).weak());
                            }
                            for e in &fahrt.ereignisse {
                                let farbe = match e.art {
                                    dp_bibliothek::FahrtEreignisArt::Gesichert(_)
                                    | dp_bibliothek::FahrtEreignisArt::Parkmodus => fb(ui, ORANGE),
                                    dp_bibliothek::FahrtEreignisArt::StarkesBremsen { .. } => fb(ui, ROT),
                                    _ => ui.visuals().strong_text_color(),
                                };
                                let zeit = match e.bereich {
                                    Some((von, bis)) => format!("{}–{}", tr.dauer(von), tr.dauer(bis)),
                                    None => tr.dauer(e.t_s),
                                };
                                let text = format!("{zeit}  {}", texte::fahrt_ereignis(&tr, e));
                                ui.horizontal(|ui| {
                                    let hinweis = match e.bereich {
                                        Some(_) => tr.t("Hinspringen und In- und Out-Punkt um die gesicherten Dateien setzen"),
                                        None => tr.t("Hinspringen und In- und Out-Punkt um das Ereignis setzen (10 s davor bis 5 s danach)"),
                                    };
                                    if ui.small_button(tr.t("In/Out")).on_hover_text(hinweis).clicked() {
                                        self.marken = match e.bereich {
                                            Some((von, bis)) => (Some(von.max(0.0)), Some(bis.min(fahrt.dauer_s))),
                                            None => (Some((e.t_s - 10.0).max(0.0)), Some((e.t_s + 5.0).min(fahrt.dauer_s))),
                                        };
                                        sprung = Some(match e.bereich {
                                            Some((von, _)) => von,
                                            None => (e.t_s - 3.0).max(0.0),
                                        });
                                    }
                                    if ui
                                        .add(egui::Button::new(RichText::new(text).color(farbe)).frame(false))
                                        .on_hover_text(tr.t("An die Stelle springen"))
                                        .clicked()
                                    {
                                        sprung = Some(if e.bereich.is_some() { e.t_s } else { (e.t_s - 3.0).max(0.0) });
                                    }
                                });
                            }
                        });
                    });
                }
            }
            if (runde == 0 && schmal) || (runde == 2 && !schmal) {
                // ---- unten: Bedienung und Zeitleiste
                let karte_fuer_namen = self.start.offline_karte.clone().or_else(crate::offline::pfad);
                // vorige/nächste Fahrt der Liste (nach den Filtern), zeitlich
                let (vorige, naechste) = nachbarn(&self.liste, &bib.fahrten, w.fahrt);
                egui::Panel::bottom("unten").show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        // alle so hoch wie „Abspielen“: beim Umbrechen setzt egui frühere, niedrigere Knöpfe an die
                        // Oberkante der Zeile (Bericht 2026-12-16)
                        let hoehe = vec2(0.0, 28.0);
                        if ui
                            .add_enabled(vorige.is_some(), egui::Button::new(tr.t("Vorige Fahrt")).min_size(hoehe))
                            .on_hover_text(tr.t("Die Fahrt davor öffnen (in der Liste, mit den Filtern)"))
                            .clicked()
                            && let Some(j) = vorige
                        {
                            self.zur_stelle = Some((j, 0.0));
                        }
                        if ui
                            .add(egui::Button::new("‹ 1").min_size(hoehe))
                            .on_hover_text(tr.t("Ein Bild zurück"))
                            .clicked()
                        {
                            w.bild(-1.0);
                        }
                        let spielt = w.uhr.laeuft();
                        let knopf = egui::Button::new(
                            RichText::new(if spielt { tr.t("Pause") } else { tr.t("Abspielen") })
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(BLAU)
                        .min_size(vec2(96.0, 28.0));
                        let abspielen = ui.add(knopf).on_hover_text(tr.t("Mausrad: Bild für Bild"));
                        if abspielen.clicked() {
                            w.umschalten();
                        }
                        // Mausrad über „Abspielen“: Bild für Bild (nach unten vor, nach oben zurück)
                        let n = mausrad_schritte(ui, &abspielen);
                        if n != 0 {
                            w.bild(-f64::from(n));
                        }
                        if ui
                            .add(egui::Button::new("1 ›").min_size(hoehe))
                            .on_hover_text(tr.t("Ein Bild vor"))
                            .clicked()
                        {
                            w.bild(1.0);
                        }
                        if ui
                            .add_enabled(naechste.is_some(), egui::Button::new(tr.t("Nächste Fahrt")).min_size(hoehe))
                            .on_hover_text(tr.t("Die Fahrt danach öffnen (in der Liste, mit den Filtern)"))
                            .clicked()
                            && let Some(j) = naechste
                        {
                            self.zur_stelle = Some((j, 0.0));
                        }
                        ui.label(tr.t("Tempo"));
                        let tempo_wahl = egui::ComboBox::from_id_salt("tempo")
                            .selected_text(format!("{}×", tr.zahl(self.tempo, if self.tempo < 1.0 { 2 } else { 0 })))
                            .show_ui(ui, |ui| {
                                for x in TEMPI {
                                    if ui
                                        .selectable_label(
                                            self.tempo == x,
                                            format!("{}×", tr.zahl(x, if x < 1.0 { 2 } else { 0 })),
                                        )
                                        .clicked()
                                    {
                                        self.tempo = x;
                                        w.tempo(x);
                                    }
                                }
                            });
                        // Mausrad über dem Tempo: eine Stufe schneller bzw. langsamer
                        let n = mausrad_schritte(ui, &tempo_wahl.response);
                        if n != 0 {
                            let jetzt = TEMPI.iter().position(|&x| x >= self.tempo).unwrap_or(TEMPI.len() - 1);
                            let x = TEMPI[(jetzt as i32 + n).clamp(0, TEMPI.len() as i32 - 1) as usize];
                            self.tempo = x;
                            w.tempo(x);
                        }
                        if ton_regler(ui, &tr, w, &mut self.einstellungen) {
                            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                        }
                        ui.separator();
                        ui.label(RichText::new(texte::uhrzeit(fahrt.start_s + t)).strong());
                        // Ortszeit der Kamera (L-18.4), mit der Zeitzone aus dem Profil
                        let zone = crate::profile::aktiv(&self.einstellungen)
                            .and_then(|i| self.einstellungen.profile[i].zeitzone_min)
                            .map(|z| format!(" ({})", crate::profile::zeitzone_text(z)))
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!(
                                "{}{zone}  ·  {} / {}",
                                tr.t("Kamerazeit"),
                                tr.dauer(t),
                                tr.dauer(fahrt.dauer_s)
                            ))
                            .weak(),
                        )
                        .on_hover_text(tr.t("Uhrzeit, wie die Kamera sie aufgezeichnet hat (Ortszeit der Kamera). Die Zeitzone stellst du im Profil ein."));
                        // Datei, die gerade läuft (Front, sonst die erste Perspektive) – Klick zeigt sie im Dateimanager
                        let haupt = w.perspektiven.iter().position(|p| p.rolle == Rolle::Front).unwrap_or(0);
                        if let Some((d, _)) = w.datei_bei(haupt, t) {
                            ui.separator();
                            let name = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            if ui
                                .add(egui::Button::new(RichText::new(name).small()).frame(false))
                                .on_hover_text(tr.tf("{pfad} – klicken: im Dateimanager zeigen", &[("pfad", d.display().to_string())]))
                                .clicked()
                            {
                                crate::dateimanager::zeigen(&d);
                            }
                        }
                        ui.separator();
                        ui.label(tr.t("Layout"));
                        let vorher = self.layout;
                        let eigene: Vec<String> =
                            self.einstellungen.eigene_layouts.iter().map(|l| l.name.clone()).collect();
                        let titel = match self.layout {
                            Layout::Eigen(k) => eigene.get(k).cloned().unwrap_or_default(),
                            l => layout_name(&tr, l),
                        };
                        // Auswahl, eigenes Layout speichern und löschen in einem Menü; es bleibt beim Tippen offen
                        let mut loeschen = None;
                        egui::ComboBox::from_id_salt("layout")
                            .selected_text(titel)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show_ui(ui, |ui| {
                                for l in [Layout::FrontGross, Layout::Raster, Layout::BildImBild, Layout::Rueckspiegel] {
                                    if ui.selectable_value(&mut self.layout, l, layout_name(&tr, l)).clicked() {
                                        ui.close();
                                    }
                                }
                                if !eigene.is_empty() {
                                    ui.separator();
                                }
                                for (k, name) in eigene.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        if ui.selectable_value(&mut self.layout, Layout::Eigen(k), name).clicked() {
                                            ui.close();
                                        }
                                        if ui
                                            .small_button(tr.t("Löschen"))
                                            .on_hover_text(tr.t("Dieses eigene Layout löschen"))
                                            .clicked()
                                        {
                                            loeschen = Some(k);
                                        }
                                    });
                                }
                                // eigenes Layout speichern: Lage der Bilder, wie sie gerade auf dem Schirm stehen
                                ui.separator();
                                ui.label(tr.t("Aktuelle Anordnung der Perspektiven als eigenes Layout speichern"));
                                ui.horizontal(|ui| {
                                    let r = ui.add(
                                        egui::TextEdit::singleline(&mut self.layout_name_entwurf)
                                            .hint_text(tr.t("Name des Layouts"))
                                            .desired_width(160.0),
                                    );
                                    let name = self.layout_name_entwurf.trim().to_owned();
                                    let los = ui
                                        .add_enabled(!name.is_empty(), egui::Button::new(tr.t("Speichern")))
                                        .clicked()
                                        || (r.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                            && !name.is_empty());
                                    if los && let Some(flaeche) = self.flaeche {
                                        let bilder: Vec<(&str, Rect)> = w
                                            .perspektiven
                                            .iter()
                                            .enumerate()
                                            .filter_map(|(i, p)| {
                                                let id = Id::unique(("perspektive", i, self.layout_stand));
                                                let fenster = ui.ctx().memory(|m| m.area_rect(id))?;
                                                // Fensterrahmen abziehen: gespeichert wird die Bildfläche
                                                Some((
                                                    p.rolle.name(),
                                                    Rect::from_min_size(fenster.min, fenster.size() - FENSTER_EXTRA),
                                                ))
                                            })
                                            .collect();
                                        let neu = crate::ansicht::EigenesLayout::aus(&name, &bilder, flaeche);
                                        let liste = &mut self.einstellungen.eigene_layouts;
                                        let k = match liste.iter().position(|l| l.name == neu.name) {
                                            Some(k) => {
                                                liste[k] = neu;
                                                k
                                            }
                                            None => {
                                                liste.push(neu);
                                                liste.len() - 1
                                            }
                                        };
                                        self.layout = Layout::Eigen(k);
                                        self.layout_name_entwurf.clear();
                                        self.meldung =
                                            speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                                        ui.close();
                                    }
                                });
                            });
                        if let Some(k) = loeschen {
                            self.einstellungen.eigene_layouts.remove(k);
                            self.layout = match self.layout {
                                Layout::Eigen(j) if j == k => Layout::FrontGross,
                                Layout::Eigen(j) if j > k => Layout::Eigen(j - 1),
                                l => l,
                            };
                            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                        }
                        if w.perspektiven.len() > 1
                            && ui
                                .selectable_label(self.nur_front, tr.t("Nur Front"))
                                .on_hover_text(tr.t("Nur die Frontkamera zeigen; die übrigen Perspektiven ruhen"))
                                .clicked()
                        {
                            self.nur_front = !self.nur_front;
                            self.layout_stand += 1;
                            self.raster_rects = None;
                        }
                        if self.layout != vorher {
                            self.layout_stand += 1;
                            self.raster_rects = None;
                            // für den nächsten Start merken (nicht bei Layouts von der Kommandozeile)
                            self.einstellungen.letztes_layout = layout_kennung(self.layout, &self.einstellungen);
                            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                        }
                    });
                    ui.add_space(2.0);
                    // In/Out-Punkte und Zuschnitt
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(tr.t("In"))
                            .on_hover_text(tr.t("In-Punkt an die aktuelle Stelle setzen (Taste I)"))
                            .clicked()
                        {
                            self.marken.0 = Some(t);
                        }
                        ui.label(self.marken.0.map_or_else(|| "–".to_owned(), |m| tr.dauer(m)));
                        if ui
                            .button(tr.t("Out"))
                            .on_hover_text(tr.t("Out-Punkt an die aktuelle Stelle setzen (Taste O)"))
                            .clicked()
                        {
                            self.marken.1 = Some(t);
                        }
                        ui.label(self.marken.1.map_or_else(|| "–".to_owned(), |m| tr.dauer(m)));
                        let bereich = ausschnitt(self.marken, fahrt.dauer_s);
                        if ui
                            .add_enabled(
                                bereich.is_some() && self.zuschnitt.is_none(),
                                egui::Button::new(tr.t("Zuschnitt …")),
                            )
                            .on_disabled_hover_text(tr.t("Erst In- oder Out-Punkt setzen (Out nach In); der andere gilt dann am Anfang bzw. Ende der Fahrt."))
                            .clicked()
                            && let Some((a, b)) = bereich
                        {
                            let d = zuschnitt::Dialog::neu(
                                bib,
                                fahrt,
                                a,
                                b,
                                zuschnitt::Vorgaben {
                                    ziel: self.einstellungen.zuschnitt_ziel.clone(),
                                    begleitdatei: self.einstellungen.zuschnitt_begleitdatei,
                                    gps_einbetten: self.einstellungen.zuschnitt_gps_einbetten,
                                    bibliothek: bibliothek_ordner.clone(),
                                    vorlage: self.einstellungen.zuschnitt_vorlage.clone(),
                                    karte: karte_fuer_namen.clone(),
                                    ort_unbekannt: self.einstellungen.ort_unbekannt.clone(),
                                    perspektiven: self.einstellungen.perspektiven.clone(),
                                    ohne: self.einstellungen.zuschnitt_ohne.clone(),
                                },
                            );
                            self.zuschnitt = Some(d);
                        }
                        if ui
                            .add_enabled(
                                bereich.is_some() && self.videoexport.is_none(),
                                egui::Button::new(tr.t("Video exportieren …")),
                            )
                            .on_hover_text(tr.t("Ausschnitt neu kodiert, mit Einblendungen und mehreren Perspektiven"))
                            .on_disabled_hover_text(tr.t("Erst In- oder Out-Punkt setzen (Out nach In); der andere gilt dann am Anfang bzw. Ende der Fahrt."))
                            .clicked()
                            && let Some((a, b)) = bereich
                        {
                            self.videoexport = Some(crate::videoexport::Dialog::neu(
                                bib,
                                fahrt,
                                a,
                                b,
                                crate::videoexport::Vorgaben {
                                    wahl: self.einstellungen.videoexport.clone(),
                                    ausrichtung: &self.einstellungen.ausrichtung,
                                                    perspektiven: self.einstellungen.perspektiven.clone(),
                                    meilen: self.einstellungen.meilen,
                                    karte: karte_fuer_namen.clone().filter(|_| self.einstellungen.offline_karte),
                                    ton_rolle: {
                                        let (r, i) = w.ton_rollen();
                                        r.get(i).copied()
                                    },
                                },
                            ));
                        }
                        if self.marken != (None, None) && ui.button(tr.t("Marken löschen")).clicked() {
                            self.marken = (None, None);
                        }
                        // ganze Aufnahme (alle Perspektiven) in den Papierkorb – nur Dateien aus der Bibliothek
                        let verwerfbar: Vec<(String, PathBuf, bool)> = crate::ablauf::fahrt_dateien(bib, w.fahrt)
                            .into_iter()
                            .filter(|(_, p)| bibliothek_ordner.iter().any(|b| p.starts_with(b)))
                            .map(|(r, p)| (texte::rolle(&tr, r, &self.einstellungen.perspektiven), p, true))
                            .collect();
                        if ui
                            .add_enabled(!verwerfbar.is_empty() && self.verwerfen.is_none(), egui::Button::new(tr.t("Verwerfen …")))
                            .on_hover_text(tr.t("Die ganze Aufnahme mit allen Perspektiven in den Papierkorb – mit Rückfrage"))
                            .on_disabled_hover_text(tr.t("Nur für Aufnahmen aus der Bibliothek (nicht von der Karte)."))
                            .clicked()
                        {
                            self.verwerfen = Some(verwerfbar);
                        }
                        ui.separator();
                        ui.add(
                            egui::TextEdit::singleline(&mut self.lesezeichen_notiz)
                                .hint_text(tr.t("Notiz"))
                                .desired_width(160.0),
                        );
                        if ui
                            .button(tr.t("Lesezeichen setzen"))
                            .on_hover_text(tr.t("Lesezeichen an der aktuellen Stelle (Taste B)"))
                            .clicked()
                        {
                            let notiz = std::mem::take(&mut self.lesezeichen_notiz);
                            if let Err(e) = self.lesezeichen.setzen(fahrt.start_s + t.floor(), &notiz) {
                                self.meldung = Some(e);
                            }
                        }
                    });
                    ui.add_space(2.0);
                    let lz: Vec<f64> = self
                        .lesezeichen
                        .zwischen(fahrt.start_s, fahrt.start_s + fahrt.dauer_s)
                        .map(|l| l.zeit_s - fahrt.start_s)
                        .collect();
                    let ueber: Vec<(f64, f64)> = self
                        .limits
                        .as_ref()
                        .map(|l| l.ueber().iter().map(|u| (u.von_s, u.bis_s)).collect())
                        .unwrap_or_default();
                    // Ausschnitt je Fahrt (eine neue Fahrt beginnt ganz)
                    let dauer = fahrt.dauer_s.max(0.001);
                    let aus = match &mut self.ausschnitt {
                        Some((f, a)) if *f == w.fahrt && a.bis <= dauer + 1e-6 => a,
                        sonst => {
                            let a = match self.start.zeitleiste.take() {
                                Some((von, bis)) => zeitleiste::Ausschnitt::bereich(von, bis, dauer),
                                None => zeitleiste::Ausschnitt::ganz(dauer),
                            };
                            &mut sonst.insert((w.fahrt, a)).1
                        }
                    };
                    if let Some(z) = zeitleiste::zeichnen(ui, &tr, fahrt, t, &mut self.marken, &lz, &ueber, aus) {
                        sprung = Some(z);
                    }
                    zeitleiste::uebersicht(ui, &tr, aus, dauer, t);
                    // Diagramme (L-4.4), zuschaltbar
                    ui.horizontal(|ui| {
                        if crate::diagramme::auswahl(ui, &tr, &mut self.einstellungen.diagramme, fahrt) {
                            self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                        }
                    });
                    let erlaubt = self.limits.as_ref().map(|l| l.verlauf(fahrt)).unwrap_or_default();
                    let e = crate::diagramme::zeichnen(
                        ui,
                        &tr,
                        &mut self.einstellungen.diagramme,
                        fahrt,
                        t,
                        &erlaubt,
                        self.einstellungen.meilen,
                        aus,
                    );
                    if let Some(z) = e.sprung {
                        sprung = Some(z);
                    }
                    if e.hoehe_geaendert {
                        self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                    }
                    ui.add_space(6.0);
                });
            }
        }
        if let Some(d) = &mut self.einsenden {
            let ort = self.ortsnamen.von_nach(fahrt);
            d.profilwerte = crate::profile::vorlagenwerte(&self.einstellungen, fahrt.start_s);
            d.zeigen(&ctx, &tr, fahrt, bib, ort, &mut self.gemerkt, &mut self.historie);
            if !d.offen {
                self.einsenden = None;
            }
        }
        if let Some(d) = &mut self.ocr {
            // alle Perspektiven: gezeigtes Bild und Datei mit Zeit (zum Lesen in voller Auflösung); für
            // Bildschirmfotos ein Beispielbild
            let quellen: Vec<crate::ocr::OcrQuelle> = if self.start.fenster.as_deref() == Some("ocr") {
                vec![crate::ocr::OcrQuelle {
                    rolle: Rolle::Front,
                    bild: Some(crate::ocr::beispielbild()),
                    datei: None,
                    erwartet_s: None,
                }]
            } else {
                let t = w.zeit();
                w.perspektiven
                    .iter()
                    .enumerate()
                    .map(|(i, p)| crate::ocr::OcrQuelle {
                        rolle: p.rolle,
                        bild: p.letztes.clone(),
                        datei: w.datei_bei(i, t),
                        erwartet_s: Some(fahrt.start_s + t),
                    })
                    .collect()
            };
            // Dateien der Hauptperspektive dieser Fahrt, mit den anderen Perspektiven derselben Aufnahme
            let spur = fahrt.spuren.iter().find(|s| s.rolle == Rolle::Front).or(fahrt.spuren.first());
            let clips: Vec<crate::ocr::OcrClip> = spur
                .map(|s| {
                    s.teile
                        .iter()
                        .filter_map(|t| match &bib.clips[t.clip].quelle {
                            dp_bibliothek::Quelle::Datei(p) => Some(crate::ocr::OcrClip {
                                pfad: p.clone(),
                                dauer_s: t.dauer_s,
                                bezug_s: bib.clips[t.clip].start_s,
                                andere: crate::ocr::geschwister(bib, t.clip),
                            }),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            if d.alle.is_none() {
                d.alle = Some(
                    crate::ocr::ordner().map(|o| crate::ocr::kandidaten(bib, &self.schriften, &o)).unwrap_or_default(),
                );
            }
            let region = crate::ocr::region(&bib.fahrten);
            if let Some(crate::ocr::Wunsch::Auffrischen) =
                d.zeigen(&ctx, &tr, &quellen, &mut self.schriften, &region, &clips)
            {
                self.neu_einlesen = true;
            }
            if !d.offen {
                self.ocr = None;
            }
        }
        // --fenster gps: Korrektur-Dialog der ersten Fahrt
        if self.start.fenster.as_deref() == Some("gps") {
            self.start.fenster = None;
            self.gps_korrektur = Some(crate::gps_korrektur::Dialog::neu(bib, fahrt, &self.korrekturen));
        }
        if let Some(d) = &mut self.gps_korrektur {
            if d.fahrt_start != fahrt.start_s {
                d.offen = false;
            } else {
                match d.zeigen(&ctx, &tr, bib, fahrt, self.marken, &mut self.korrekturen) {
                    Ok(true) => self.neu_einlesen = true,
                    Ok(false) => {}
                    Err(e) => self.meldung = Some(e),
                }
            }
            if !d.offen {
                self.gps_korrektur = None;
            }
        }
        if let Some(d) = &mut self.zuschnitt {
            if let Some((a, b)) = ausschnitt(self.marken, fahrt.dauer_s) {
                d.bereich_setzen(bib, fahrt, a, b);
            }
            d.zeigen(&ctx, &tr, fahrt, self.ordner.as_deref());
            if let Some(dateien) = d.papierkorb_auftrag.take() {
                // die Wiedergabe schließt dafür (und mit ihr dieser Dialog); danach weiter hinter dem Ausschnitt
                let ende = ausschnitt(self.marken, fahrt.dauer_s).map_or_else(|| w.zeit(), |(_, b)| b);
                self.papierkorb_wunsch = Some((dateien, Some((fahrt.start_s + ende, fahrt.zuschnitt))));
                d.offen = false;
            }
            if !d.offen {
                let (ziel, begleit, einbetten) = d.wahl();
                self.einstellungen.zuschnitt_ziel = ziel.map(Path::to_path_buf);
                self.einstellungen.zuschnitt_begleitdatei = begleit;
                self.einstellungen.zuschnitt_gps_einbetten = einbetten;
                self.einstellungen.zuschnitt_vorlage = d.vorlage.clone();
                self.einstellungen.zuschnitt_ohne = d.ohne(&self.einstellungen.zuschnitt_ohne);
                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                self.neu_einlesen = self.einstellungen.zuschnitte_zeigen;
                self.zuschnitt = None;
            }
        }
        if let Some(d) = &mut self.videoexport {
            let bilder: Vec<(Rolle, &dp_wiedergabe::Bild)> =
                w.perspektiven.iter().filter_map(|p| Some((p.rolle, p.letztes.as_ref()?))).collect();
            d.zeigen(&ctx, &tr, &bilder, w.zeit(), self.ordner.as_deref());
            if !d.offen {
                self.einstellungen.videoexport = d.wahl().clone();
                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                self.videoexport = None;
            }
        }
        if let Some(z) = sprung {
            w.suchen(z);
        }

        // ---- Mitte: Perspektiven (in der schmalen Ansicht nur im Bereich „Video“)
        if schmal && self.bereich == Bereich::Karte {
            egui::CentralPanel::default_margins().show(ui, |_| {});
        } else if self.vergleich.is_some() {
            // im Vergleich läuft das Video nur dort
            let mut beenden = false;
            egui::CentralPanel::default_margins().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() / 3.0);
                        ui.label(
                            RichText::new(tr.t("Das Video läuft im Fenster „Durchfahrten vergleichen“."))
                                .weak()
                                .size(16.0),
                        );
                        ui.add_space(8.0);
                        // Fenster verloren (anderer Bildschirm, verdeckt)? Zurückholen
                        if self.vergleich_eigen && ui.button(tr.t("Zurück ins Hauptfenster")).clicked() {
                            self.vergleich_eigen = false;
                            self.vergleich_vollbild = false;
                        }
                        beenden = ui.button(tr.t("Vergleich beenden")).clicked();
                    });
                });
            });
            if beenden {
                self.vergleich = None;
            }
        } else {
            egui::CentralPanel::default_margins().show(ui, |ui| {
                let flaeche = ui.max_rect();
                // Fläche anders groß (erstes Bild, Fenster vergrößert)? Dann neu anordnen – egui übernimmt die
                // Startlage eines Fensters nur einmal.
                if self.flaeche.is_none_or(|f| (f.size() - flaeche.size()).length() > 1.0) {
                    self.flaeche = Some(flaeche);
                    self.layout_stand += 1;
                }
                let ausrichtungen = self.einstellungen.ausrichtung.clone();
                let ausr = |r: Rolle| ausrichtungen.get(r.name()).copied().unwrap_or_default();
                // Rückspiegel: die Heckkamera gespiegelt und nur ein breiter Streifen (verschiebbar)
                let spiegel = self.layout == Layout::Rueckspiegel;
                let heck = w.perspektiven.iter().position(|p| p.rolle == Rolle::Heck);
                let rs_oben = self.einstellungen.rueckspiegel_oben;
                let gezeigt = |r: Rolle| {
                    let a = ausr(r);
                    if spiegel && r == Rolle::Heck {
                        (crate::ansicht::Ausrichtung { spiegeln: true, ..a }, crate::ansicht::rueckspiegel(rs_oben))
                    } else {
                        (a, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)))
                    }
                };
                let aspekte: Vec<f32> = w
                    .perspektiven
                    .iter()
                    .map(|p| {
                        let (a, aus) = gezeigt(p.rolle);
                        a.aspekt(p.seitenverhaeltnis) * aus.width() / aus.height()
                    })
                    .collect();
                let gleich = |a: &[f32], b: &[f32]| {
                    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x / y - 1.0).abs() < 0.02)
                };
                if !gleich(&aspekte, &self.aspekte_zuletzt) {
                    if !self.aspekte_zuletzt.is_empty() {
                        self.layout_stand += 1;
                    }
                    self.aspekte_zuletzt.clone_from(&aspekte);
                }
                // Perspektiven in eigenen Programmfenstern fehlen in der Videofläche; die übrigen teilen sich den Platz
                let eigen: Vec<bool> = w.perspektiven.iter().map(|p| self.eigene_fenster.contains(&p.rolle)).collect();
                // „Nur Front“: die übrigen Perspektiven bleiben verborgen (in eigenen Fenstern nicht)
                let vorn = (self.nur_front && w.perspektiven.len() > 1).then(|| vorn_rolle(w));
                let versteckt: Vec<bool> = w
                    .perspektiven
                    .iter()
                    .zip(&eigen)
                    .map(|(p, e)| !e && vorn.is_some_and(|v| v != p.rolle))
                    .collect();
                let drin: Vec<usize> = (0..aspekte.len()).filter(|i| !eigen[*i] && !versteckt[*i]).collect();
                let aspekte_drin: Vec<f32> = drin.iter().map(|&i| aspekte[i]).collect();
                let heck_drin = heck.and_then(|h| drin.iter().position(|&i| i == h));
                let rects_drin: Vec<Rect> = match self.maximiert.filter(|m| drin.contains(m)) {
                    // maximiert: diese Perspektive über die ganze Fläche, die übrigen bleiben verborgen
                    Some(m) => {
                        let einzeln = layout_rects(self.layout, &aspekte[m..=m], flaeche, None)[0];
                        drin.iter().map(|_| einzeln).collect()
                    }
                    None => {
                        let mut v = layout_rects(self.layout, &aspekte_drin, flaeche, heck_drin);
                        if let Layout::Eigen(k) = self.layout
                            && let Some(l) = self.einstellungen.eigene_layouts.get(k)
                        {
                            for (r, &i) in v.iter_mut().zip(&drin) {
                                if let Some(b) = l.bild(w.perspektiven[i].rolle.name(), flaeche) {
                                    *r = b;
                                }
                            }
                        }
                        if let Some(rr) = self.raster_rects.as_ref().filter(|rr| rr.len() == v.len()) {
                            v = rr.iter().map(|r| absolut(*r, flaeche)).collect();
                        }
                        v
                    }
                };
                // je Perspektive die Lage in der Videofläche; in einem eigenen Fenster ohne
                let mut rects: Vec<Option<Rect>> = vec![None; aspekte.len()];
                for (&i, r) in drin.iter().zip(&rects_drin) {
                    rects[i] = Some(*r);
                }
                let soll = rects_drin.clone();
                let mut aktionen: Vec<(usize, PerspektivAktion)> = Vec::new();
                let meilen = self.einstellungen.meilen;
                let perspektiven = self.einstellungen.perspektiven.clone();
                // Datei, die jede Perspektive gerade zeigt (Kontextmenü: im Dateimanager zeigen)
                let dateien: Vec<Option<std::path::PathBuf>> =
                    (0..w.perspektiven.len()).map(|i| w.datei_bei(i, t).map(|d| d.0)).collect();
                let maximiert = self.maximiert.filter(|m| drin.contains(m));
                for (i, (p, r)) in w.perspektiven.iter_mut().zip(rects).enumerate() {
                    if maximiert.is_some_and(|m| m != i) || versteckt[i] {
                        continue;
                    }
                    let Some(r) = r else {
                        // eigenes Programmfenster
                        let titel = texte::rolle(&tr, p.rolle, &perspektiven);
                        let (a, aus) = (ausr(p.rolle), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
                        let hud = (p.rolle == Rolle::Front).then(|| hud_bei(&fahrt.hud, t)).flatten();
                        let hud = hud.map(|h| (h, &tr, meilen, limit_jetzt));
                        for e in eigenes_fenster(&ctx, &tr, &titel, p, a, aus, hud) {
                            aktionen.push((i, e));
                        }
                        continue;
                    };
                    let mut titel = texte::rolle(&tr, p.rolle, &perspektiven);
                    if p.proxy {
                        titel = format!("{titel} · {}", tr.t("Proxy"));
                    }
                    let fenster_id = Id::unique(("perspektive", i, self.layout_stand));
                    egui::Window::new(titel)
                        .id(fenster_id)
                        .default_rect(Rect::from_min_size(r.min, r.size() + FENSTER_EXTRA))
                        .constrain_to(flaeche)
                        .collapsible(false)
                        .resizable(true)
                        .show(&ctx, |ui| {
                            let platz = ui.available_size();
                            let (rect, antwort) = ui.allocate_exact_size(platz, egui::Sense::click_and_drag());
                            // Klick hält an oder spielt weiter (ein Doppelklick schaltet zweimal – bleibt also, wie
                            // es war – und maximiert)
                            if antwort.clicked() {
                                aktionen.push((i, PerspektivAktion::Umschalten));
                            }
                            if antwort.double_clicked() {
                                aktionen.push((i, PerspektivAktion::Maximieren));
                            }
                            let a = ausr(p.rolle);
                            // Nur ein Klick außerhalb schließt: sonst schlösse schon der Klick ins Feld „Zeitversatz“
                            // das Menü, und ein Wert ließe sich nicht eintippen (D-16.5). Die Knöpfe schließen selbst.
                            egui::Popup::context_menu(&antwort)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                let mut sp = a.spiegeln;
                                if ui.checkbox(&mut sp, tr.t("Spiegeln")).changed() {
                                    aktionen.push((i, PerspektivAktion::Spiegeln(sp)));
                                }
                                if ui.button(tr.t("Um 90° drehen")).clicked() {
                                    aktionen.push((i, PerspektivAktion::Drehen));
                                    ui.close();
                                }
                                ui.horizontal(|ui| {
                                    ui.label(tr.t("Zeitversatz"));
                                    let mut ms = a.versatz_ms;
                                    let r = ui
                                        .add(
                                            egui::DragValue::new(&mut ms)
                                                .range(-10_000..=10_000)
                                                .speed(5)
                                                .suffix(" ms"),
                                        )
                                        .on_hover_text(tr.t(
                                            "Verschiebt Bild und Ton dieser Perspektive gegen die anderen (positiv: später). Gilt für alle Fahrten mit dieser Perspektive.",
                                        ));
                                    if r.changed() || r.drag_stopped() || r.lost_focus() {
                                        let fertig = !r.dragged();
                                        aktionen.push((i, PerspektivAktion::Versatz(ms, fertig)));
                                    }
                                    if a.versatz_ms != 0 && ui.small_button(tr.t("Zurücksetzen")).clicked() {
                                        aktionen.push((i, PerspektivAktion::Versatz(0, true)));
                                    }
                                });
                                if ui.add_enabled(p.zoom > 1.0, egui::Button::new(tr.t("Zoom zurücksetzen"))).clicked()
                                {
                                    aktionen.push((i, PerspektivAktion::ZoomZurueck));
                                    ui.close();
                                }
                                if maximiert.is_some() {
                                    if ui.button(tr.t("Alle Perspektiven zeigen")).clicked() {
                                        aktionen.push((i, PerspektivAktion::Maximieren));
                                        ui.close();
                                    }
                                } else {
                                    if ui.button(tr.t("Im Fenster maximieren")).clicked() {
                                        aktionen.push((i, PerspektivAktion::ImFenster));
                                        ui.close();
                                    }
                                    if ui.button(tr.t("Vollbild")).clicked() {
                                        aktionen.push((i, PerspektivAktion::Maximieren));
                                        ui.close();
                                    }
                                }
                                if ui.button(tr.t("In eigenem Fenster öffnen")).clicked() {
                                    aktionen.push((i, PerspektivAktion::EigenesFenster));
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .add_enabled(p.letztes.is_some(), egui::Button::new(tr.t("Standbild speichern …")))
                                    .clicked()
                                {
                                    aktionen.push((i, PerspektivAktion::Standbild));
                                    ui.close();
                                }
                                if ui.button(tr.t("Ganze Ansicht als Bild …")).clicked() {
                                    aktionen.push((i, PerspektivAktion::Gesamtbild));
                                    ui.close();
                                }
                                if let Some(d) = &dateien[i] {
                                    ui.separator();
                                    ui.label(RichText::new(d.file_name().unwrap_or_default().to_string_lossy()).weak().small())
                                        .on_hover_text(d.display().to_string());
                                    if ui.button(tr.t("Im Dateimanager zeigen")).clicked() {
                                        crate::dateimanager::zeigen(d);
                                        ui.close();
                                    }
                                }
                            });
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 4.0, Color32::BLACK);
                            if p.textur.is_none() {
                                // noch kein Bild: die Fläche als gezeigte Größe melden
                                anzeige_melden(ui, p, rect.width() * ui.ctx().pixels_per_point());
                            }
                            match (&p.textur, &p.strom) {
                                _ if p.luecke => {
                                    anzeige_melden(ui, p, rect.width() * ui.ctx().pixels_per_point());
                                    luecke_zeichnen(&painter, rect, &tr);
                                }
                                (Some(tx), _) => {
                                    let (a, aus) = gezeigt(p.rolle);
                                    let asp = aspekte[i];
                                    let mut b = rect.width();
                                    let mut h = b / asp;
                                    if h > rect.height() {
                                        h = rect.height();
                                        b = h * asp;
                                    }
                                    let bild = Rect::from_center_size(rect.center(), vec2(b, h));
                                    // Zoom: Mausrad um den Zeiger, Ziehen verschiebt (L-3.5)
                                    if let Some((m, stufen)) = crate::zoom_eingabe(ui, rect, &antwort) {
                                        let neu = (p.zoom * 2f32.powf(stufen as f32)).clamp(1.0, 8.0);
                                        let um = m - bild.center();
                                        p.versatz = (p.versatz - um) * (neu / p.zoom) + um;
                                        p.zoom = neu;
                                    }
                                    if antwort.dragged() && p.zoom > 1.0 {
                                        p.versatz += antwort.drag_delta();
                                    } else if spiegel && p.rolle == Rolle::Heck && p.zoom <= 1.0 && bild.height() > 0.0 {
                                        // Rückspiegel: Ziehen schiebt den Streifen nach oben bzw. unten (wie das Bild
                                        // unter der Maus)
                                        if antwort.hovered() || antwort.dragged() {
                                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                                        }
                                        if antwort.dragged() {
                                            let um = -antwort.drag_delta().y / bild.height() * aus.height();
                                            aktionen.push((i, PerspektivAktion::Ausschnitt(um, false)));
                                        }
                                        if antwort.drag_stopped() {
                                            aktionen.push((i, PerspektivAktion::Ausschnitt(0.0, true)));
                                        }
                                    }
                                    let rand = bild.size() * (p.zoom - 1.0) / 2.0;
                                    p.versatz = p.versatz.clamp(-rand, rand);
                                    if p.zoom <= 1.0 {
                                        p.versatz = egui::Vec2::ZERO;
                                    }
                                    let gezoomt =
                                        Rect::from_center_size(bild.center() + p.versatz, bild.size() * p.zoom);
                                    a.zeichnen_ausschnitt(&ui.painter_at(bild), tx.id(), gezoomt, aus);
                                    anzeige_melden(ui, p, a.texturbreite_px(gezoomt, aus, ui.ctx().pixels_per_point()));
                                    if p.rolle == Rolle::Front
                                        && let Some(h) = hud_bei(&fahrt.hud, t)
                                    {
                                        hud_zeichnen(ui, bild, h, &tr, meilen, limit_jetzt);
                                    }
                                }
                                (None, Err(e)) => {
                                    painter.text(
                                        rect.center(),
                                        Align2::CENTER_CENTER,
                                        format!("{}: {e}", tr.t("Fehler")),
                                        FontId::proportional(13.0),
                                        ROT,
                                    );
                                }
                                (None, Ok(_)) => {
                                    painter.text(
                                        rect.center(),
                                        Align2::CENTER_CENTER,
                                        "…",
                                        FontId::proportional(20.0),
                                        Color32::GRAY,
                                    );
                                }
                            }
                            // Vollbild-Knopf rechts in der Titelleiste (wie Doppelklick); Lage des Fensters aus dem
                            // letzten Bild
                            let leiste = ui.ctx().memory(|m| m.area_rect(fenster_id)).map(|aussen| {
                                Rect::from_min_max(aussen.min, pos2(aussen.max.x, rect.top() - 6.0))
                            });
                            let an = maximiert == Some(i) && self.maximiert_vollbild;
                            let im_fenster = maximiert == Some(i) && !self.maximiert_vollbild;
                            let hinweis = if an {
                                tr.t("Vollbild beenden (Esc)")
                            } else {
                                tr.t("Vollbild (Doppelklick ins Bild)")
                            };
                            if let Some(leiste) = leiste.filter(|l| l.height() >= 14.0) {
                                let knopf = Rect::from_center_size(
                                    pos2(leiste.right() - 20.0, leiste.center().y),
                                    vec2(24.0, (leiste.height() - 6.0).min(22.0)),
                                );
                                if vollbild_knopf(ui, leiste, knopf, an, hinweis) {
                                    aktionen.push((i, PerspektivAktion::Maximieren));
                                }
                                let hinweis_fenster = if im_fenster {
                                    tr.t("Alle Perspektiven zeigen (Esc)")
                                } else {
                                    tr.t("Im Fenster maximieren")
                                };
                                if maximieren_knopf(ui, leiste, knopf.translate(vec2(-26.0, 0.0)), im_fenster, hinweis_fenster)
                                {
                                    aktionen.push((i, PerspektivAktion::ImFenster));
                                }
                                if fenster_knopf(ui, leiste, knopf.translate(vec2(-52.0, 0.0)), tr.t("In eigenem Fenster öffnen")) {
                                    aktionen.push((i, PerspektivAktion::EigenesFenster));
                                }
                            }
                        });
                }
                // Einrasten (L-3.2): Fenster, die sich bei gedrückter Maus verändert haben, nach dem Loslassen ans Raster
                let ist: Vec<Option<Rect>> = drin
                    .iter()
                    .map(|&i| ctx.memory(|m| m.area_rect(Id::unique(("perspektive", i, self.layout_stand)))))
                    .collect();
                // Kleine Fenster über einem größeren (Bild im Bild) bleiben oben – ein Klick ins große Bild hebt sonst
                // dieses nach vorn und verdeckt sie
                let mut nach_groesse: Vec<(usize, Rect)> =
                    ist.iter().enumerate().filter_map(|(i, r)| Some((i, (*r)?))).collect();
                nach_groesse.sort_by(|a, b| b.1.area().total_cmp(&a.1.area()));
                for (k, &(i, r)) in nach_groesse.iter().enumerate() {
                    let ueber_groesserem =
                        nach_groesse[..k].iter().any(|(_, g)| g.intersect(r).area() > 0.5 * r.area());
                    if ueber_groesserem {
                        let id = Id::unique(("perspektive", drin[i], self.layout_stand));
                        ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, id));
                    }
                }
                let unten = ctx.input(|i| i.pointer.any_down());
                self.raster_bewegt.resize(ist.len(), false);
                for (i, a) in ist.iter().enumerate() {
                    if unten
                        && let (Some(a), Some(Some(b))) = (a, self.raster_letzte.get(i))
                        && ((a.min - b.min).length() > 0.5 || (a.size() - b.size()).length() > 0.5)
                    {
                        self.raster_bewegt[i] = true;
                    }
                }
                self.raster_letzte.clone_from(&ist);
                if !unten && self.raster_bewegt.iter().any(|b| *b) {
                    if self.einstellungen.einrasten && maximiert.is_none() {
                        let neu: Vec<[f32; 4]> = ist
                            .iter()
                            .zip(&self.raster_bewegt)
                            .zip(&soll)
                            .map(|((a, bewegt), s)| {
                                let innen = match a {
                                    Some(a) => {
                                        let aussen = if *bewegt { einrasten(*a, flaeche) } else { *a };
                                        Rect::from_min_size(
                                            aussen.min,
                                            (aussen.size() - FENSTER_EXTRA).max(vec2(40.0, 30.0)),
                                        )
                                    }
                                    None => *s,
                                };
                                relativ(innen, flaeche)
                            })
                            .collect();
                        self.raster_rects = Some(neu);
                        self.layout_stand += 1;
                        ctx.request_repaint();
                    }
                    self.raster_bewegt.fill(false);
                }
                for (i, aktion) in aktionen {
                    let p = &w.perspektiven[i];
                    let name = p.rolle.name().to_owned();
                    let mut a = ausr(p.rolle);
                    match aktion {
                        PerspektivAktion::Umschalten => {
                            w.umschalten();
                            continue;
                        }
                        PerspektivAktion::Maximieren | PerspektivAktion::ImFenster => {
                            // Vollbild ↔ im Fenster wechselt direkt; dieselbe Art noch einmal zeigt wieder alle
                            let vollbild = matches!(aktion, PerspektivAktion::Maximieren);
                            let gleich = self.maximiert == Some(i) && self.maximiert_vollbild == vollbild;
                            self.maximiert = if gleich || (self.maximiert.is_some() && self.maximiert != Some(i)) {
                                None
                            } else {
                                Some(i)
                            };
                            self.maximiert_vollbild = vollbild;
                            self.layout_stand += 1;
                            continue;
                        }
                        PerspektivAktion::EigenesFenster => {
                            // heraus in ein eigenes Programmfenster bzw. zurück in die Videofläche
                            let r = p.rolle;
                            if self.eigene_fenster.contains(&r) {
                                self.eigene_fenster.retain(|x| *x != r);
                            } else {
                                self.eigene_fenster.push(r);
                            }
                            self.maximiert = None;
                            self.raster_rects = None;
                            self.layout_stand += 1;
                            continue;
                        }
                        PerspektivAktion::ZoomZurueck => {
                            let p = &mut w.perspektiven[i];
                            p.zoom = 1.0;
                            p.versatz = egui::Vec2::ZERO;
                            continue;
                        }
                        PerspektivAktion::Spiegeln(sp) => a.spiegeln = sp,
                        PerspektivAktion::Drehen => a.drehung = (a.drehung + 1) % 4,
                        PerspektivAktion::Ausschnitt(um, fertig) => {
                            let o = &mut self.einstellungen.rueckspiegel_oben;
                            *o = (*o + um).clamp(0.0, 2.0 / 3.0);
                            if fertig {
                                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                            }
                            continue;
                        }
                        PerspektivAktion::Versatz(ms, fertig) => {
                            a.versatz_ms = ms;
                            self.einstellungen.ausrichtung.insert(name, a);
                            if fertig {
                                self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                            }
                            continue;
                        }
                        PerspektivAktion::Standbild => {
                            // in voller Auflösung, auch wenn die Perspektive gerade verkleinert läuft
                            if let Some(b) = &w.standbild(i)
                                && let Some(ziel) = crate::dialog::speichern(
                                    "PNG",
                                    "png",
                                    &format!(
                                        "{}_{}.png",
                                        dp_bibliothek::zeit::dateiname(fahrt.start_s + b.zeit_s),
                                        name.replace(' ', "-")
                                    ),
                                )
                            {
                                let (bb, bh, px) = a.anwenden(b.breite as usize, b.hoehe as usize, &b.rgba);
                                let img = egui::ColorImage::from_rgba_unmultiplied([bb, bh], &px);
                                if let Err(e) = png_speichern(&ziel, &img) {
                                    self.meldung = Some(e);
                                }
                            }
                            continue;
                        }
                        PerspektivAktion::Gesamtbild => {
                            if let Some(ziel) = crate::dialog::speichern(
                                "PNG",
                                "png",
                                &format!("{}_Ansicht.png", dp_bibliothek::zeit::dateiname(fahrt.start_s + t)),
                            ) {
                                ctx.request_screenshot(move |bild| {
                                    if let Err(e) = png_speichern(&ziel, &bild) {
                                        eprintln!("Bild der Ansicht: {e}");
                                    }
                                });
                            }
                            continue;
                        }
                    }
                    self.einstellungen.ausrichtung.insert(name, a);
                    self.meldung = speichern(&self.einstellungen, self.einstellungen_pfad.as_deref());
                    self.layout_stand += 1;
                }
            });
        }
        // „Was war hier?“
        let mut wechsel = None;
        let mut vergleich_neu: Option<Vec<(usize, f64)>> = None;
        let mut aehnliche_neu: Option<usize> = None;
        // --fenster vergleich: die ersten beiden Durchfahrten einmal vergleichen
        if self.start.fenster.as_deref() == Some("vergleich")
            && self.vergleich.is_none()
            && let Some(l) = self.durchfahrten.as_ref().filter(|l| l.len() >= 2)
        {
            self.start.fenster = None;
            vergleich_neu = Some(l.iter().take(2).map(|d| (d.fahrt, d.t_s)).collect());
        }
        // --fenster aehnliche: Fahrten mit gemeinsamer Strecke zur geöffneten suchen
        if self.start.fenster.as_deref() == Some("aehnliche") {
            self.start.fenster = None;
            aehnliche_neu = Some(w.fahrt);
        }
        // --fenster vorgemerkt: alle Fahrten (höchstens vier) vormerken und vergleichen
        if self.start.fenster.as_deref() == Some("vorgemerkt") {
            self.start.fenster = None;
            self.vergleich_fahrten = bib.fahrten.iter().take(VERGLEICH_MAX).map(|f| (f.start_s, f.zuschnitt)).collect();
            self.vergleich_vorgemerkt_starten = true;
        }
        if let Some(liste) = &self.durchfahrten {
            let mut offen = true;
            let aktuell = w.fahrt;
            egui::Window::new(tr.t("Was war hier?"))
                .open(&mut offen)
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::LEFT_TOP)
                .default_pos(pos2(290.0, 60.0))
                .collapsible(false)
                .default_width(380.0)
                .show(&ctx, |ui| {
                    if let Some((_, _, r)) = self.karte.abfrage {
                        ui.label(tr.tf("Durchfahrten im Umkreis von {r} m", &[("r", tr.zahl(r, 0))]));
                    }
                    if liste.is_empty() {
                        ui.label(RichText::new(tr.t("Keine Durchfahrten.")).weak());
                    }
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        for (k, d) in liste.iter().enumerate() {
                            let mut text = texte::uhrzeit(d.zeit_s);
                            if let Some(r) = d.richtung {
                                text.push_str(&format!(" · {}", texte::himmelsrichtung(&tr, r)));
                            }
                            if let Some(v) = d.kmh {
                                let (z, e) = texte::tempo(&tr, v, self.einstellungen.meilen);
                                text.push_str(&format!(" · {z} {e}"));
                            }
                            if d.fahrt == aktuell {
                                text.push_str(&format!(" · {}", tr.t("diese Fahrt")));
                            }
                            ui.horizontal(|ui| {
                                let mut an = self.vergleich_wahl.contains(&k);
                                if ui
                                    .checkbox(&mut an, "")
                                    .on_hover_text(tr.t("Für den Vergleich wählen (zwei bis vier)"))
                                    .changed()
                                {
                                    if an {
                                        self.vergleich_wahl.push(k);
                                        if self.vergleich_wahl.len() > VERGLEICH_MAX {
                                            self.vergleich_wahl.remove(0);
                                        }
                                    } else {
                                        self.vergleich_wahl.retain(|x| *x != k);
                                    }
                                }
                                if ui.selectable_label(false, text).on_hover_text(tr.t("Zur Stelle springen")).clicked()
                                {
                                    wechsel = Some((d.fahrt, (d.t_s - 3.0).max(0.0)));
                                }
                            });
                        }
                    });
                    let genug = self.vergleich_wahl.len() >= 2 && self.vergleich_wahl.iter().all(|k| *k < liste.len());
                    if ui
                        .add_enabled(genug, egui::Button::new(tr.t("Vergleichen")))
                        .on_hover_text(tr.t("Die Durchfahrten nebeneinander, ortsgleich synchron"))
                        .clicked()
                    {
                        vergleich_neu =
                            Some(self.vergleich_wahl.iter().map(|&k| (liste[k].fahrt, liste[k].t_s)).collect());
                    }
                });
            if !offen {
                self.durchfahrten = None;
                self.karte.abfrage = None;
                self.vergleich_wahl.clear();
            }
        }
        // Alle Ereignisse der Bibliothek (L-7.4)
        if self.ereignisse_offen {
            use dp_bibliothek::FahrtEreignisArt as A;
            let art = |a: &A| match a {
                A::Gesichert(_) => 0,
                A::Parkmodus => 1,
                A::GSpitze { .. } => 2,
                A::StarkesBremsen { .. } => 3,
                A::Ausweichen { .. } => 4,
            };
            let mut alle: Vec<(usize, &dp_bibliothek::FahrtEreignis, f64)> = bib
                .fahrten
                .iter()
                .enumerate()
                .flat_map(|(i, f)| f.ereignisse.iter().map(move |e| (i, e, f.start_s + e.t_s)))
                .filter(|(_, e, _)| self.ereignis_filter[art(&e.art)])
                .collect();
            alle.sort_by(|a, b| b.2.total_cmp(&a.2));
            let mut offen = true;
            egui::Window::new(tr.t("Alle Ereignisse"))
                .open(&mut offen)
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::LEFT_TOP)
                .default_pos(pos2(290.0, 60.0))
                .default_size(vec2(440.0, 420.0))
                .show(&ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, name) in
                            ["gesichert", "Parkmodus", "G-Kraft-Spitze", "starkes Bremsen", "Ausweichbewegung"]
                                .into_iter()
                                .enumerate()
                        {
                            ui.checkbox(&mut self.ereignis_filter[i], tr.t(name));
                        }
                    });
                    ui.label(RichText::new(tr.tn("{n} Ereignis", "{n} Ereignisse", alle.len())).weak());
                    ui.separator();
                    let zeile = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(
                        ui,
                        zeile,
                        alle.len(),
                        |ui, bereich| {
                            for (f, e, zeit) in &alle[bereich] {
                                let farbe = match art(&e.art) {
                                    0 | 1 => fb(ui, ORANGE),
                                    3 => fb(ui, ROT),
                                    _ => ui.visuals().strong_text_color(),
                                };
                                let text = format!("{}  {}", texte::uhrzeit(*zeit), texte::fahrt_ereignis(&tr, e));
                                if ui.add(egui::Button::new(RichText::new(text).color(farbe)).frame(false)).clicked() {
                                    wechsel =
                                        Some((*f, if e.bereich.is_some() { e.t_s } else { (e.t_s - 3.0).max(0.0) }));
                                }
                            }
                        },
                    );
                });
            self.ereignisse_offen = offen;
        }
        // Vergleich starten: A (ältere Durchfahrt) wird die Hauptwiedergabe, B folgt
        if let Some(i) = aehnliche_neu {
            self.aehnliche_suchen(i);
        }
        if let Some(teile) = vergleich_neu
            && let Some(z) = self.vergleich_starten(teile, true)
        {
            wechsel = Some(z);
        }
        if std::mem::take(&mut self.vergleich_vorgemerkt_starten)
            && let Some(z) = self.vorgemerkte_vergleichen()
        {
            wechsel = Some(z);
        }
        if let Some((f, z)) = wechsel {
            if self.wiedergabe.as_ref().is_none_or(|w| w.fahrt != f) {
                self.fahrt_waehlen(f, true);
            }
            if let Some(w) = &mut self.wiedergabe {
                w.suchen(z);
            }
        }

        self.fenster_vergleich(&ctx, &tr);
        self.fenster_aehnliche(&ctx, &tr);
        for (feld, titel) in [(&mut self.meldung, tr.t("Fehler")), (&mut self.hinweis, tr.t("Hinweis"))] {
            if let Some(m) = feld.clone() {
                egui::Window::new(titel).order(egui::Order::Foreground).collapsible(false).show(&ctx, |ui| {
                    ui.label(m);
                    if ui.button(tr.t("Schließen")).clicked() {
                        *feld = None;
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Begleitdateien neben Clips der Bibliothek (L-1.6): ein Novatek-Video mit GPS bekommt eine, danach nicht noch
    /// einmal; ein Ordner außerhalb der Bibliothek bzw. auf einer Karte bleibt unberührt.
    #[test]
    fn begleitdateien_neben_clips() {
        let d = std::env::temp_dir().join(format!("dp-begleit-bib-{}", std::process::id()));
        let ordner = d.join("bibliothek");
        std::fs::create_dir_all(&ordner).unwrap();
        let quelle = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/novatek_a119s.mp4");
        let video = ordner.join("2026_1128_174103_0001F.MP4");
        std::fs::copy(&quelle, &video).unwrap();
        let lesen = || dp_bibliothek::einlesen(&ordner, None, &dp_bibliothek::Optionen::default(), &mut |_, _| {});
        let bib = lesen();
        let leer = std::collections::HashSet::new();
        assert!(begleit_kandidaten(&bib, &[d.join("anderswo")], &[], &leer).is_empty());
        assert!(
            begleit_kandidaten(&bib, std::slice::from_ref(&ordner), std::slice::from_ref(&ordner), &leer).is_empty()
        );
        let v = begleit_kandidaten(&bib, std::slice::from_ref(&ordner), &[], &leer);
        assert_eq!(v, std::slice::from_ref(&video));
        let b = dp_import::begleitdateien_schreiben(&v, &std::sync::atomic::AtomicBool::new(false), &mut |_, _| {});
        assert_eq!(b.dateien, [dc_begleit::pfad_fuer(&video)]);
        // mit Begleitdatei: nichts mehr zu tun
        assert!(begleit_kandidaten(&lesen(), std::slice::from_ref(&ordner), &[], &leer).is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rueckspiegel_oben_mittig() {
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        let r = layout_rects(Layout::Rueckspiegel, &[16.0 / 9.0, 16.0 / 9.0 * 3.0, 16.0 / 9.0], f, Some(1));
        let front = Rect::from_min_size(r[0].min, r[0].size() + FENSTER_EXTRA);
        let mitte = r[1].min.x + (r[1].width() + FENSTER_EXTRA.x) / 2.0;
        assert!((mitte - front.center().x).abs() < 1.0, "{r:?}");
        assert!(r[1].top() < front.center().y && r[2].top() > front.center().y, "{r:?}");
        // ohne Heckkamera wie Bild im Bild
        let ohne = layout_rects(Layout::Rueckspiegel, &[16.0 / 9.0; 2], f, None);
        assert_eq!(ohne, layout_rects(Layout::BildImBild, &[16.0 / 9.0; 2], f, None));
    }

    #[test]
    fn raster_mit_drei_nimmt_zwei_spalten() {
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(830.0, 770.0));
        let r = layout_rects(Layout::Raster, &[16.0 / 9.0; 3], f, None);
        assert!(r[1].left() > r[0].right(), "zweite Perspektive rechts neben der ersten: {r:?}");
    }

    #[test]
    fn front_gross_hohe_flaeche_legt_uebrige_darunter() {
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(830.0, 770.0));
        let r = layout_rects(Layout::FrontGross, &[16.0 / 9.0; 3], f, None);
        assert!(r[0].width() > 700.0, "{:?}", r[0]);
        assert!(r[1].top() > r[0].bottom() && r[2].left() > r[1].right(), "{r:?}");
    }

    #[test]
    fn front_gross_nutzt_die_breite() {
        // 16:9 auf 1000×600: die Front ist breit, nicht hochkant
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        let r = layout_rects(Layout::FrontGross, &[16.0 / 9.0; 3], f, None);
        assert!(r[0].width() > 600.0, "{:?}", r[0]);
        assert!(r[0].width() > r[0].height());
    }

    #[test]
    fn layouts_liegen_in_der_flaeche() {
        let f = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 600.0));
        for l in [Layout::FrontGross, Layout::Raster, Layout::BildImBild, Layout::Rueckspiegel] {
            for n in 1..=6 {
                for aspekt in [16.0 / 9.0, 4.0 / 3.0] {
                    let r = layout_rects(l, &vec![aspekt; n], f, (n > 1).then_some(n - 1));
                    assert_eq!(r.len(), n);
                    // ganzes Fenster (Inhalt + Rahmen) liegt in der Fläche, Inhalt hat das Seitenverhältnis
                    for x in &r {
                        let fenster = Rect::from_min_size(x.min, x.size() + FENSTER_EXTRA);
                        assert!(f.expand(0.5).contains_rect(fenster), "{l:?} {n} {aspekt}: {fenster:?}");
                        assert!((x.width() / x.height() - aspekt).abs() < 0.01);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod uebersetzung {
    /// Jeder Text, der im Player über `t("…")`/`tf("…")` übersetzt wird, braucht einen Eintrag in `en.po`.
    #[test]
    fn alle_texte_im_englischen_katalog() {
        let katalog = dp_l10n::po_lesen(include_str!("../../dp-l10n/po/en.po"));
        let quellen = [
            include_str!("app.rs"),
            include_str!("app/einstellungen_seiten.rs"),
            include_str!("texte.rs"),
            include_str!("karte.rs"),
            include_str!("zeitleiste.rs"),
            include_str!("zuschnitt.rs"),
            include_str!("import.rs"),
            include_str!("lesezeichen.rs"),
            include_str!("offline.rs"),
            include_str!("ortsnamen.rs"),
            include_str!("ocr.rs"),
            include_str!("einsenden.rs"),
            include_str!("vorschlaege.rs"),
            include_str!("limits.rs"),
            include_str!("notizen.rs"),
            include_str!("gps_korrektur.rs"),
            include_str!("eingriffe.rs"),
            include_str!("tonsignale.rs"),
            include_str!("profile.rs"),
            include_str!("diagramme.rs"),
            include_str!("ablauf.rs"),
            include_str!("lib.rs"),
        ];
        let mut fehlend = Vec::new();
        for q in quellen {
            let mut texte = Vec::new();
            for muster in ["tr.t(\"", "tr.tf(\"", "tr.tn(\""] {
                for teil in q.split(muster).skip(1) {
                    let Some(ende) = teil.find('"') else { continue };
                    texte.push(&teil[..ende]);
                    // `tn` hat zwei Formen: ("{n} Fahrt", "{n} Fahrten", n)
                    if muster == "tr.tn(\""
                        && let Some(rest) = teil[ende..].strip_prefix("\", \"")
                        && let Some(e2) = rest.find('"')
                    {
                        texte.push(&rest[..e2]);
                    }
                }
            }
            for text in texte {
                if !text.is_empty() && !katalog.contains_key(text) && !fehlend.contains(&text) {
                    fehlend.push(text);
                }
            }
        }
        assert!(fehlend.is_empty(), "fehlt in en.po: {fehlend:?}");
    }

    /// Jedes Zeichen in Texten (Katalog und Zeichenketten im Quelltext) muss die Standardschrift haben – sonst
    /// erscheint ein leeres Kästchen (Bericht 2026-12-02: „→“ in der Fahrtenliste).
    #[test]
    fn alle_zeichen_in_der_schrift() {
        let mut texte: Vec<String> = Vec::new();
        for (k, v) in dp_l10n::po_lesen(include_str!("../../dp-l10n/po/en.po")) {
            texte.push(k);
            texte.push(v);
        }
        let quellen = [
            include_str!("app.rs"),
            include_str!("app/einstellungen_seiten.rs"),
            include_str!("texte.rs"),
            include_str!("karte.rs"),
            include_str!("zeitleiste.rs"),
            include_str!("zuschnitt.rs"),
            include_str!("import.rs"),
            include_str!("offline.rs"),
            include_str!("ortsnamen.rs"),
            include_str!("ocr.rs"),
            include_str!("einsenden.rs"),
            include_str!("farben.rs"),
        ];
        for q in quellen {
            // nur Programmcode, keine Tests (deren Meldungen erscheinen nicht in der Oberfläche)
            let ende = ["#[cfg(test)]", "#[cfg(all(test"].iter().filter_map(|m| q.find(m)).min().unwrap_or(q.len());
            let q = &q[..ende];
            for zeile in q.lines() {
                let code = zeile.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                let code = code.split(" // ").next().unwrap_or(code);
                // Inhalte der Zeichenketten: jeder zweite Teil zwischen Anführungszeichen
                texte.extend(code.split('"').skip(1).step_by(2).map(str::to_owned));
            }
        }
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let mut fehlend: Vec<char> = Vec::new();
        ctx.fonts_mut(|f| {
            for c in texte.iter().flat_map(|t| t.chars()).filter(|c| !c.is_ascii()) {
                if !f.has_glyph(&egui::FontId::proportional(14.0), c) && !fehlend.contains(&c) {
                    fehlend.push(c);
                }
            }
        });
        assert!(fehlend.is_empty(), "fehlt in der Standardschrift: {fehlend:?}");
    }
}

#[cfg(test)]
mod raster {
    use super::*;

    #[test]
    fn einrasten_auf_das_raster() {
        let f = Rect::from_min_size(pos2(100.0, 50.0), vec2(960.0, 480.0)); // Feld 40 × 20
        let r = einrasten(Rect::from_min_max(pos2(118.0, 61.0), pos2(437.0, 309.0)), f);
        assert_eq!(r, Rect::from_min_max(pos2(100.0, 70.0), pos2(420.0, 310.0)));
        // nie kleiner als ein Feld, nie über die Fläche hinaus
        let klein = einrasten(Rect::from_min_max(pos2(1000.0, 60.0), pos2(1005.0, 62.0)), f);
        assert_eq!(klein.size(), vec2(40.0, 20.0));
        assert!(f.contains_rect(einrasten(Rect::from_min_max(pos2(900.0, 400.0), pos2(1200.0, 700.0)), f)));
        let rel = relativ(r, f);
        assert!((absolut(rel, f).min - r.min).length() < 1e-3 && (absolut(rel, f).size() - r.size()).length() < 1e-3);
    }
}

/// Was das Einlesen gerade tut, als Text für die Statuszeile.
fn taetigkeit_text(tr: &Uebersetzer, t: &dp_bibliothek::Taetigkeit) -> String {
    use dp_bibliothek::{Schritt, Taetigkeit};
    match t {
        Taetigkeit::Suchen => tr.t("Sucht Videos in den Ordnern …").to_owned(),
        Taetigkeit::Ergaenzen(ordner) => tr.tf(
            "Sucht dazugehörige Aufnahmen in {ordner} …",
            &[("ordner", ordner.iter().map(|o| o.display().to_string()).collect::<Vec<_>>().join(", "))],
        ),
        Taetigkeit::Zwischenspeicher => tr.t("Sieht im Zwischenspeicher nach, was schon ausgewertet ist …").to_owned(),
        Taetigkeit::Auswerten(datei, s) => {
            let d = [("datei", datei.clone())];
            match s {
                Schritt::Zwischenspeicher | Schritt::Oeffnen => tr.tf("{datei}: Aufbau des Videos wird gelesen", &d),
                Schritt::Telemetrie => tr.tf("{datei}: GPS und Sensoren werden ausgelesen", &d),
            }
        }
        Taetigkeit::Zuordnen => tr.t("Ordnet Begleitdateien, Einblendungen und Sicherungen zu …").to_owned(),
        Taetigkeit::Fahrten => tr.t("Bildet die Fahrten …").to_owned(),
    }
}

/// Geschätzte Restzeit des Einlesens (s): aus dem Tempo seit Beginn des Auswertens (`vergangen_s` seit damals,
/// `n0` Dateien waren da schon fertig), wenn es genug zum Schätzen gibt (2 s und 2 Dateien).
fn restzeit_s(vergangen_s: f64, n0: usize, n: usize, m: usize) -> Option<f64> {
    let geschafft = n.checked_sub(n0)?;
    (vergangen_s >= 2.0 && geschafft >= 2 && n < m).then(|| (m - n) as f64 * vergangen_s / geschafft as f64)
}

/// „noch etwa …“: unter einer Minute in 5 s, darüber in Minuten (aufgerundet).
fn restzeit_text(tr: &Uebersetzer, s: f64) -> String {
    if s < 60.0 {
        let n = ((s / 5.0).ceil() * 5.0).max(5.0) as usize;
        tr.tf("noch etwa {n} s", &[("n", n.to_string())])
    } else {
        let n = (s / 60.0).ceil() as usize;
        tr.tf("noch etwa {n} min", &[("n", n.to_string())])
    }
}

#[cfg(test)]
mod restzeit_tests {
    use super::*;

    #[test]
    fn ausschnitt_mit_einer_marke() {
        assert_eq!(super::ausschnitt((Some(10.0), None), 60.0), Some((10.0, 60.0)));
        assert_eq!(super::ausschnitt((None, Some(20.0)), 60.0), Some((0.0, 20.0)));
        assert_eq!(super::ausschnitt((Some(10.0), Some(20.0)), 60.0), Some((10.0, 20.0)));
        assert_eq!(super::ausschnitt((Some(30.0), Some(20.0)), 60.0), None);
        assert_eq!(super::ausschnitt((None, None), 60.0), None);
    }

    #[test]
    fn restzeit_aus_dem_tempo() {
        // zu früh oder zu wenig: keine Schätzung
        assert_eq!(restzeit_s(1.0, 0, 10, 100), None);
        assert_eq!(restzeit_s(5.0, 10, 11, 100), None);
        assert_eq!(restzeit_s(5.0, 0, 100, 100), None);
        // 150 aus dem Zwischenspeicher, dann 30 neue in 10 s: 120 übrig → 40 s
        assert_eq!(restzeit_s(10.0, 150, 180, 300), Some(40.0));
        let tr = Uebersetzer::neu(dp_l10n::Sprache::De);
        assert_eq!(restzeit_text(&tr, 40.0), "noch etwa 40 s");
        assert_eq!(restzeit_text(&tr, 41.0), "noch etwa 45 s");
        assert_eq!(restzeit_text(&tr, 0.4), "noch etwa 5 s");
        assert_eq!(restzeit_text(&tr, 61.0), "noch etwa 2 min");
    }
}

#[cfg(test)]
mod mausrad_tests {
    use super::mausrad_schritte;

    /// Ein Bild mit einem Knopf, über dem die Maus steht; liefert die Schritte des Mausrads.
    fn bild(ctx: &egui::Context, ereignisse: Vec<egui::Event>) -> i32 {
        let mut n = 0;
        let mut eingabe = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))),
            ..Default::default()
        };
        eingabe.events.push(egui::Event::PointerMoved(egui::pos2(30.0, 15.0)));
        eingabe.events.extend(ereignisse);
        ctx.run_ui(eingabe, |ui| {
            let r = ui.button("Abspielen");
            n = mausrad_schritte(ui, &r);
        })
        .textures_delta
        .clear();
        n
    }

    fn rad(unit: egui::MouseWheelUnit, y: f32) -> egui::Event {
        egui::Event::MouseWheel {
            unit,
            delta: egui::vec2(0.0, y),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        }
    }

    #[test]
    fn rastschritte_und_touchpad() {
        let ctx = egui::Context::default();
        bild(&ctx, Vec::new());
        // Mausrad: je Rastschritt einer, oben +, unten −
        assert_eq!(bild(&ctx, vec![rad(egui::MouseWheelUnit::Line, 1.0)]), 1);
        assert_eq!(bild(&ctx, vec![rad(egui::MouseWheelUnit::Line, -3.0)]), -3);
        // Touchpad: kleine Beträge sammeln sich zu einem Schritt
        let mut summe = 0;
        for _ in 0..10 {
            summe += bild(&ctx, vec![rad(egui::MouseWheelUnit::Point, -5.0)]);
        }
        assert_eq!(summe, -2);
        assert_eq!(bild(&ctx, Vec::new()), 0);
    }
}

#[cfg(test)]
mod nachbar_tests {
    use super::nachbarn;

    #[test]
    fn vorige_und_naechste_fahrt_nach_zeit_und_filter() {
        let f = |s: f64| dp_bibliothek::Fahrt {
            start_s: s,
            dauer_s: 60.0,
            spuren: Vec::new(),
            luecken: Vec::new(),
            gps: Vec::new(),
            hud: Vec::new(),
            ereignisse: Vec::new(),
            zuschnitt: false,
        };
        // Reihenfolge in der Bibliothek nicht nach Zeit; Fahrt 3 fällt durch den Filter
        let fahrten = vec![f(300.0), f(100.0), f(200.0), f(250.0)];
        let liste = vec![0, 1, 2];
        assert_eq!(nachbarn(&liste, &fahrten, 2), (Some(1), Some(0)));
        assert_eq!(nachbarn(&liste, &fahrten, 1), (None, Some(2)));
        assert_eq!(nachbarn(&liste, &fahrten, 0), (Some(2), None));
        // aktuelle Fahrt nicht in der Liste (weggefiltert): trotzdem die zeitlichen Nachbarn
        assert_eq!(nachbarn(&liste, &fahrten, 3), (Some(2), Some(0)));
    }

    #[test]
    fn nach_dem_papierkorb_an_der_stelle_oder_danach() {
        let f = |s: f64, zuschnitt: bool| dp_bibliothek::Fahrt {
            start_s: s,
            dauer_s: 60.0,
            spuren: Vec::new(),
            luecken: Vec::new(),
            gps: Vec::new(),
            hud: Vec::new(),
            ereignisse: Vec::new(),
            zuschnitt,
        };
        // der Rest der Fahrt hinter dem Ausschnitt (ab 130) und ein Zuschnitt, der zur selben Zeit beginnt
        let fahrten = vec![f(400.0, false), f(130.0, true), f(130.0, false), f(300.0, false)];
        assert_eq!(fahrten_stelle(&fahrten, 150.0, false), Some((2, 20.0)));
        assert_eq!(fahrten_stelle(&fahrten, 150.0, true), Some((1, 20.0)));
        // die Stelle liegt in keiner Fahrt mehr: die nächste danach, von vorn
        assert_eq!(fahrten_stelle(&fahrten, 200.0, false), Some((3, 0.0)));
        assert_eq!(fahrten_stelle(&fahrten, 500.0, false), None);
    }

    fn fahrten_stelle(fahrten: &[dp_bibliothek::Fahrt], z: f64, zuschnitt: bool) -> Option<(usize, f64)> {
        super::fahrt_an_stelle(fahrten, z, zuschnitt)
    }
}
