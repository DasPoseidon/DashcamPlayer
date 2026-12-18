//! Abruf der Tempolimits über die Overpass-API, je Kartenzelle zwischengespeichert. Nur nach Zustimmung.

use crate::{Strasse, aus_overpass};
use dp_bibliothek::GpsPunkt;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

/// Größe einer Zelle (Grad, ~1 km): nur Zellen, durch die die Fahrt geht, werden geladen – früher waren es 5-km-Zellen
/// mit allen Straßen darin, in Städten mehrere MB je Zelle.
const ZELLE: f64 = 0.01;
/// Rand um jede Zelle (Grad, ~40 m): Straßen knapp außerhalb, die die Zuordnung noch erreicht.
const RAND: f64 = 0.0004;
/// So viele Zellen höchstens in einer Abfrage.
const JE_ABFRAGE: usize = 40;
/// Unterordner des Zwischenspeichers (Zellen dieser Größe; je Zelle eine Overpass-Antwort mit ihren Straßen).
/// „-2“: seit auch Straßen nur mit dem generischen Limit (`maxspeed:type=DE:rural` u. ä.) abgefragt werden.
const ORDNER: &str = "zellen-0.01-2";
/// Zwischengespeicherte Zellen so lange nutzen.
const MAX_ALTER: Duration = Duration::from_secs(30 * 24 * 3600);
const DIENST: &str = "https://overpass-api.de/api/interpreter";
/// Wartezeiten vor erneuten Versuchen (Overpass ist oft kurz überlastet: 429/502/504).
const WIEDERHOLEN_NACH: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(10), Duration::from_secs(30)];
/// Statusseite des Dienstes: sagt nach einem 429, wann wieder ein Platz frei ist.
const STATUS: &str = "https://overpass-api.de/api/status";
/// Länger als so lange nie auf einen freien Platz warten.
const PLATZ_MAX: Duration = Duration::from_secs(120);
/// Pause zwischen zwei Abfragen, damit die Plätze (meist zwei je Adresse) nicht dauerhaft belegt sind.
const ABSTAND: Duration = Duration::from_secs(1);

/// Höchstens eine Abfrage zur Zeit im ganzen Programm (Overpass erlaubt nur wenige gleichzeitige je Adresse; der
/// Abruf der aktuellen Fahrt und „vorab laden“ könnten sonst gleichzeitig fragen).
static EINE_ZUR_ZEIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Aus der Statusseite: wie lange bis zum nächsten freien Platz (`None`: keine Angabe). „N slots available now.“ → 0.
fn wartezeit(status: &str) -> Option<Duration> {
    if status.lines().any(|z| z.trim_end().ends_with("slots available now.") && !z.starts_with("0 ")) {
        return Some(Duration::ZERO);
    }
    status
        .lines()
        .filter_map(|z| {
            let rest = z.split(", in ").nth(1)?;
            rest.trim_end().strip_suffix(" seconds.")?.trim().parse::<u64>().ok()
        })
        .min()
        .map(Duration::from_secs)
}

/// Rückmeldung eines laufenden Abrufs.
pub enum Meldung {
    Fortschritt(usize, usize),
    /// Straßen, Zahl der Zellen, die trotz Wiederholung nicht geladen werden konnten, und ob der Dienst dabei gar
    /// nicht antwortete (keine Verbindung, Zeitüberschreitung) statt überlastet zu melden.
    Fertig(Vec<Strasse>, usize, bool),
    /// Keine einzige Zelle geladen.
    Fehler(String),
}

/// Abruf für eine Spur im Hintergrund.
pub struct Abruf {
    pub rx: Receiver<Meldung>,
}

type Zelle = (i64, i64);

/// Zellen, die die Spur berührt – auch die, deren Rand ein Punkt erreicht.
fn zellen(gps: &[GpsPunkt]) -> BTreeSet<Zelle> {
    let mut z = BTreeSet::new();
    for p in gps {
        for (dlat, dlon) in [(0.0, 0.0), (-RAND, 0.0), (RAND, 0.0), (0.0, -RAND), (0.0, RAND)] {
            z.insert((((p.lat + dlat) / ZELLE).floor() as i64, ((p.lon + dlon) / ZELLE).floor() as i64));
        }
    }
    z
}

/// Rechteck einer Zelle samt Rand: (Süd, West, Nord, Ost).
fn rechteck(z: Zelle) -> (f64, f64, f64, f64) {
    let (s, w) = (z.0 as f64 * ZELLE, z.1 as f64 * ZELLE);
    (s - RAND, w - RAND, s + ZELLE + RAND, w + ZELLE + RAND)
}

fn datei(speicher: &Path, z: Zelle) -> PathBuf {
    speicher.join(ORDNER).join(format!("{}_{}.json", z.0, z.1))
}

/// Inhalt einer zwischengespeicherten Zelle und ob sie noch frisch ist (jünger als [`MAX_ALTER`]).
fn gespeichert(d: &Path) -> Option<(String, bool)> {
    let alt = std::fs::metadata(d).ok()?.modified().ok()?;
    let frisch = SystemTime::now().duration_since(alt).is_ok_and(|a| a < MAX_ALTER);
    Some((std::fs::read_to_string(d).ok()?, frisch))
}

/// Wie viele Zellen der Spuren schon frisch im Zwischenspeicher liegen: (gespeichert, alle) – für „offline vorab
/// laden“ (L-11.3).
pub fn speicherstand(gps: &[GpsPunkt], speicher: &Path) -> (usize, usize) {
    let z = zellen(gps);
    let da = z.iter().filter(|z| gespeichert(&datei(speicher, **z)).is_some_and(|(_, frisch)| frisch)).count();
    (da, z.len())
}

/// Eine Abfrage für mehrere Zellen; nebeneinanderliegende Zellen einer Reihe werden zu einem Rechteck.
fn abfrage(zellen: &[Zelle]) -> String {
    let mut reihen: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for z in zellen {
        reihen.entry(z.0).or_default().push(z.1);
    }
    let mut teile = String::new();
    for (lat, mut lons) in reihen {
        lons.sort_unstable();
        let mut i = 0;
        while i < lons.len() {
            let mut j = i;
            while j + 1 < lons.len() && lons[j + 1] == lons[j] + 1 {
                j += 1;
            }
            let (s, w, _, _) = rechteck((lat, lons[i]));
            let (_, _, n, o) = rechteck((lat, lons[j]));
            let bbox = format!("({s:.4},{w:.4},{n:.4},{o:.4})");
            for k in crate::LIMIT_SCHLUESSEL {
                teile.push_str(&format!("way[\"highway\"][\"{k}\"]{bbox};"));
            }
            i = j + 1;
        }
    }
    format!("[out:json][timeout:120];({teile});out tags geom;")
}

/// Wege einer Overpass-Antwort (Kennung → Element).
fn wege(text: &str) -> Result<Vec<(i64, Value)>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let elemente = v.get("elements").and_then(Value::as_array).ok_or("keine „elements“")?;
    Ok(elemente
        .iter()
        .filter(|e| e.get("type").and_then(Value::as_str) == Some("way"))
        .filter_map(|e| Some((e.get("id")?.as_i64()?, e.clone())))
        .collect())
}

/// Berührt der Weg das Rechteck der Zelle (nach seinen Punkten)?
fn beruehrt(weg: &Value, z: Zelle) -> bool {
    let (s, w, n, o) = rechteck(z);
    let Some(g) = weg.get("geometry").and_then(Value::as_array) else { return false };
    let punkte: Vec<(f64, f64)> =
        g.iter().filter_map(|p| Some((p.get("lat")?.as_f64()?, p.get("lon")?.as_f64()?))).collect();
    let (mut ms, mut mw, mut mn, mut mo) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (la, lo) in &punkte {
        (ms, mw, mn, mo) = (ms.min(*la), mw.min(*lo), mn.max(*la), mo.max(*lo));
    }
    !punkte.is_empty() && ms <= n && mn >= s && mw <= o && mo >= w
}

/// Antwort einer Abfrage auf ihre Zellen aufteilen (je Zelle eine Antwort im Overpass-Format).
fn aufteilen(wege: &[(i64, Value)], zellen: &[Zelle]) -> Vec<(Zelle, String)> {
    zellen
        .iter()
        .map(|z| {
            let darin: Vec<&Value> = wege.iter().filter(|(_, w)| beruehrt(w, *z)).map(|(_, w)| w).collect();
            (*z, serde_json::json!({ "elements": darin }).to_string())
        })
        .collect()
}

impl Abruf {
    /// Startet den Abruf. `speicher`: Ordner für den Zwischenspeicher; `user_agent`: Kennung der Anwendung.
    /// `nachricht` wird nach jedem Schritt aufgerufen (Neuzeichnen anstoßen).
    pub fn starten(
        gps: &[GpsPunkt],
        speicher: Option<PathBuf>,
        user_agent: &str,
        nachricht: impl Fn() + Send + 'static,
    ) -> Self {
        Self::starten_bei(DIENST, gps, speicher, user_agent, nachricht)
    }

    /// Wie `starten`, aber mit anderer Adresse des Dienstes (Tests).
    fn starten_bei(
        dienst: &'static str,
        gps: &[GpsPunkt],
        speicher: Option<PathBuf>,
        user_agent: &str,
        nachricht: impl Fn() + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let zellen: Vec<Zelle> = zellen(gps).into_iter().collect();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent(user_agent)
            .timeout_global(Some(Duration::from_secs(150)))
            .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into();
        std::thread::spawn(move || {
            let n = zellen.len();
            let mut alle: HashMap<i64, Value> = HashMap::new();
            let (mut fehlend, mut letzter_fehler) = (0, String::new());
            let mut fertig = 0;
            let aufnehmen = |text: &str, alle: &mut HashMap<i64, Value>| match wege(text) {
                Ok(w) => {
                    alle.extend(w);
                    true
                }
                Err(_) => false,
            };
            // erst der Zwischenspeicher; was fehlt oder alt ist, kommt in die Abfragen
            let mut laden: Vec<(Zelle, Option<String>)> = Vec::new();
            for z in &zellen {
                match speicher.as_ref().and_then(|s| gespeichert(&datei(s, *z))) {
                    Some((t, true)) if aufnehmen(&t, &mut alle) => fertig += 1,
                    Some((t, _)) => laden.push((*z, Some(t))),
                    None => laden.push((*z, None)),
                }
            }
            let _ = tx.send(Meldung::Fortschritt(fertig, n));
            nachricht();
            // antwortet der Dienst gar nicht (Zeitüberschreitung, keine Verbindung), die übrigen Abfragen nicht auch
            // noch minutenlang versuchen
            let mut dienst_aus = false;
            for stapel in laden.chunks(JE_ABFRAGE) {
                let zs: Vec<Zelle> = stapel.iter().map(|(z, _)| *z).collect();
                let mut antwort = Err(ureq::Error::ConnectionFailed);
                if !dienst_aus {
                    let q = abfrage(&zs);
                    let holen = || {
                        let _eine = EINE_ZUR_ZEIT.lock().unwrap_or_else(|e| e.into_inner());
                        agent
                            .post(dienst)
                            .send_form([("data", q.as_str())])
                            .and_then(|mut a| a.body_mut().with_config().limit(200_000_000).read_to_string())
                    };
                    antwort = holen();
                    // überlastet (429/5xx): bis zu dreimal mit wachsender Pause; keine Antwort: nur ein zweites Mal
                    for (k, pause) in WIEDERHOLEN_NACH.into_iter().enumerate() {
                        let ueberlastet = matches!(antwort, Err(ureq::Error::StatusCode(_)));
                        if antwort.is_ok() || (!ueberlastet && k >= 1) {
                            break;
                        }
                        // 429: zu viele Abfragen dieser Adresse – so lange warten, wie die Statusseite sagt
                        let pause = if matches!(antwort, Err(ureq::Error::StatusCode(429))) {
                            agent
                                .get(STATUS)
                                .call()
                                .and_then(|mut a| a.body_mut().read_to_string())
                                .ok()
                                .and_then(|t| wartezeit(&t))
                                .map_or(pause, |w| (w + Duration::from_secs(1)).clamp(pause, PLATZ_MAX))
                        } else {
                            pause
                        };
                        std::thread::sleep(pause);
                        antwort = holen();
                    }
                }
                match antwort.map_err(|e| e.to_string()).and_then(|t| wege(&t)) {
                    Ok(w) => {
                        for (z, text) in aufteilen(&w, &zs) {
                            if let Some(d) = speicher.as_ref().map(|s| datei(s, z))
                                && let Some(o) = d.parent()
                                && std::fs::create_dir_all(o).is_ok()
                            {
                                let _ = std::fs::write(&d, text);
                            }
                        }
                        alle.extend(w);
                    }
                    Err(e) => {
                        dienst_aus |= !e.contains("status");
                        // ältere Fassung nehmen, sonst auslassen
                        for (_, alt) in stapel {
                            if !alt.as_deref().is_some_and(|t| aufnehmen(t, &mut alle)) {
                                fehlend += 1;
                                letzter_fehler = e.clone();
                            }
                        }
                    }
                }
                fertig += stapel.len();
                let _ = tx.send(Meldung::Fortschritt(fertig, n));
                nachricht();
                if !dienst_aus {
                    std::thread::sleep(ABSTAND);
                }
            }
            let text = serde_json::json!({ "elements": alle.into_values().collect::<Vec<_>>() }).to_string();
            let strassen = aus_overpass(&text).unwrap_or_default();
            let _ = tx.send(if fehlend > 0 && fehlend == n {
                Meldung::Fehler(letzter_fehler)
            } else {
                Meldung::Fertig(strassen, fehlend, dienst_aus)
            });
            nachricht();
        });
        Self { rx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zellen_und_abfrage() {
        let g: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt { t_s: i as f64, lat: 51.49 + i as f64 * 0.0003, lon: 7.485, kmh: None, kurs: None })
            .collect();
        // 51,49 … 51,5197 bei 7,485: mit Rand die Reihen 5148–5152, Spalte 748
        let z = zellen(&g);
        assert_eq!(z, (5148..=5152).map(|r| (r, 748)).collect(), "{z:?}");
        // eine Abfrage; nebeneinanderliegende Zellen einer Reihe als ein Rechteck
        let q = abfrage(&[(5149, 748), (5149, 749), (5150, 748)]);
        assert!(q.contains("(51.4896,7.4796,51.5004,7.5004)"), "{q}");
        assert!(q.contains("(51.4996,7.4796,51.5104,7.4904)"), "{q}");
        assert_eq!(q.matches("way[").count(), 2 * crate::LIMIT_SCHLUESSEL.len(), "{q}");
        assert!(q.starts_with("[out:json]") && q.ends_with("out tags geom;"));
    }

    #[test]
    fn speicherstand_und_alte_zellen() {
        let d = std::env::temp_dir().join(format!("dp-tempolimit-speicher-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let g: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt { t_s: i as f64, lat: 51.49 + i as f64 * 0.0003, lon: 7.485, kmh: None, kurs: None })
            .collect();
        assert_eq!(speicherstand(&g, &d), (0, 5));
        let z = *zellen(&g).iter().next().unwrap();
        std::fs::create_dir_all(datei(&d, z).parent().unwrap()).unwrap();
        std::fs::write(datei(&d, z), "{}").unwrap();
        assert_eq!(speicherstand(&g, &d), (1, 5));
        // zu alt: zählt nicht als gespeichert, wird aber noch gelesen
        let f = std::fs::File::options().write(true).open(datei(&d, z)).unwrap();
        f.set_modified(SystemTime::now() - MAX_ALTER - Duration::from_secs(60)).unwrap();
        assert_eq!(speicherstand(&g, &d), (0, 5));
        assert_eq!(gespeichert(&datei(&d, z)), Some(("{}".into(), false)));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn keine_verbindung_ist_nicht_ueberlastet() {
        let d = std::env::temp_dir().join(format!("dp-tempolimit-ohne-netz-{}", std::process::id()));
        let g: Vec<GpsPunkt> = (0..100)
            .map(|i| GpsPunkt { t_s: i as f64, lat: 51.49 + i as f64 * 0.0003, lon: 7.485, kmh: None, kurs: None })
            .collect();
        // eine Zelle liegt frisch im Zwischenspeicher, die übrigen vier müssten geladen werden
        let z = *zellen(&g).iter().next().unwrap();
        std::fs::create_dir_all(datei(&d, z).parent().unwrap()).unwrap();
        std::fs::write(datei(&d, z), r#"{"elements":[]}"#).unwrap();
        // Port 9 (discard) ist lokal geschlossen: keine Verbindung, keine Statusantwort
        let a = Abruf::starten_bei("http://127.0.0.1:9/api/interpreter", &g, Some(d.clone()), "test", || {});
        let ende = a.rx.iter().find(|m| !matches!(m, Meldung::Fortschritt(..)));
        assert!(matches!(ende, Some(Meldung::Fertig(_, 4, true))), "falsches Ende");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn wartezeit_aus_dem_status() {
        let belegt = "Connected as: 1234\nCurrent time: 2026-12-06T10:00:00Z\nAnnounced endpoint: none\n\
            Rate limit: 2\nSlot available after: 2026-12-06T10:00:14Z, in 14 seconds.\n\
            Slot available after: 2026-12-06T10:00:40Z, in 40 seconds.\nCurrently running queries (pid, space limit, \
            time limit, start time):\n";
        assert_eq!(wartezeit(belegt), Some(Duration::from_secs(14)));
        let frei = "Connected as: 1234\nRate limit: 2\n2 slots available now.\n";
        assert_eq!(wartezeit(frei), Some(Duration::ZERO));
        assert_eq!(wartezeit("Rate limit: 2\n"), None);
    }

    #[test]
    fn antwort_auf_zellen_aufteilen() {
        let antwort = r#"{"elements":[
            {"type":"way","id":1,"tags":{"highway":"primary","maxspeed":"50"},
             "geometry":[{"lat":51.4950,"lon":7.4850},{"lat":51.4990,"lon":7.4850}]},
            {"type":"way","id":2,"tags":{"highway":"primary","maxspeed":"70"},
             "geometry":[{"lat":51.4990,"lon":7.4850},{"lat":51.5050,"lon":7.4850}]}]}"#;
        let w = wege(antwort).unwrap();
        let teile = aufteilen(&w, &[(5149, 748), (5150, 748), (5160, 748)]);
        let ids = |t: &str| wege(t).unwrap().into_iter().map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(ids(&teile[0].1), [1, 2], "Weg 2 reicht in die Zelle hinein");
        assert_eq!(ids(&teile[1].1), [2]);
        assert!(ids(&teile[2].1).is_empty(), "leere Zelle wird trotzdem gespeichert");
        assert_eq!(aus_overpass(&teile[0].1).unwrap().len(), 2);
    }
}
