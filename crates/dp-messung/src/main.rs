//! `dp-messung` – Spike S1: Wie viele Perspektiven spielt dieses System gleichzeitig flüssig ab?
//!
//! Ablauf: alle Ströme öffnen → Zeit bis zum ersten Bild → Wiedergabe mit Hauptuhr im 60-Hz-Takt (ohne Fenster) →
//! Sprünge an zufällige Stellen → optional reiner Dekodier-Durchsatz. Ausgabe als JSON (stdout).
//!
//! ```text
//! dp-messung [--sekunden 10] [--tempo 1] [--max-breite 1280] [--schnell] [--spruenge 5] [--durchsatz] DATEI…
//! dp-messung --testbild 4 [--groesse 1920x1080] [--fps 30] [--arbeit-ms 0]
//! ```

use dp_wiedergabe::{Dekoder, Fehler, Strom, Testbild, Uhr};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
struct Optionen {
    dateien: Vec<PathBuf>,
    sekunden: f64,
    tempo: f64,
    max_breite: Option<u32>,
    /// Hardware-Dekodierung versuchen.
    hw: bool,
    /// Ohne Deblocking-Filter dekodieren (wie klein gezeigte Perspektiven im Player).
    schnell: bool,
    spruenge: usize,
    durchsatz: bool,
    testbild: usize,
    groesse: (u32, u32),
    fps: f64,
    arbeit_ms: u64,
}

fn optionen() -> Result<Optionen, String> {
    let mut o = Optionen {
        dateien: vec![],
        sekunden: 10.0,
        tempo: 1.0,
        max_breite: None,
        hw: false,
        schnell: false,
        spruenge: 5,
        durchsatz: false,
        testbild: 0,
        groesse: (1920, 1080),
        fps: 30.0,
        arbeit_ms: 0,
    };
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        let mut wert = |name: &str| a.next().ok_or_else(|| format!("{name} braucht einen Wert"));
        match x.as_str() {
            "--sekunden" => o.sekunden = wert(&x)?.parse().map_err(|_| "--sekunden: Zahl")?,
            "--tempo" => o.tempo = wert(&x)?.parse().map_err(|_| "--tempo: Zahl")?,
            "--hw" => o.hw = true,
            "--schnell" => o.schnell = true,
            "--max-breite" => o.max_breite = Some(wert(&x)?.parse().map_err(|_| "--max-breite: Zahl")?),
            "--spruenge" => o.spruenge = wert(&x)?.parse().map_err(|_| "--spruenge: Zahl")?,
            "--durchsatz" => o.durchsatz = true,
            "--testbild" => o.testbild = wert(&x)?.parse().map_err(|_| "--testbild: Anzahl")?,
            "--fps" => o.fps = wert(&x)?.parse().map_err(|_| "--fps: Zahl")?,
            "--arbeit-ms" => o.arbeit_ms = wert(&x)?.parse().map_err(|_| "--arbeit-ms: Zahl")?,
            "--groesse" => {
                let w = wert(&x)?;
                let (b, h) = w.split_once('x').ok_or("--groesse: BREITExHÖHE")?;
                o.groesse = (b.parse().map_err(|_| "--groesse")?, h.parse().map_err(|_| "--groesse")?);
            }
            "-h" | "--hilfe" | "--help" => {
                println!("{}", include_str!("hilfe.txt"));
                std::process::exit(0);
            }
            s if s.starts_with("--") => return Err(format!("unbekannte Option {s}")),
            _ => o.dateien.push(PathBuf::from(x)),
        }
    }
    if o.dateien.is_empty() && o.testbild == 0 {
        return Err("Dateien angeben oder --testbild N (siehe --hilfe)".into());
    }
    Ok(o)
}

type Fabrik = Box<dyn FnOnce() -> Result<Box<dyn Dekoder>, Fehler> + Send>;

fn fabriken(o: &Optionen) -> Result<Vec<(String, Fabrik)>, String> {
    let mut aus: Vec<(String, Fabrik)> = Vec::new();
    for i in 0..o.testbild {
        let (b, h, fps, arbeit) = (o.groesse.0, o.groesse.1, o.fps, o.arbeit_ms);
        let dauer = o.sekunden * o.tempo + 60.0;
        aus.push((
            format!("testbild-{i}"),
            Box::new(move || {
                let mut t = Testbild::neu(b, h, fps, dauer, [80, 90 + (i as u8 * 30), 70]);
                t.arbeit = Duration::from_millis(arbeit);
                Ok(Box::new(t) as Box<dyn Dekoder>)
            }),
        ));
    }
    #[cfg(not(feature = "ffmpeg"))]
    if let Some(p) = o.dateien.first() {
        return Err(format!("{}: ohne Feature „ffmpeg“ gebaut – nur --testbild möglich", p.display()));
    }
    #[cfg(feature = "ffmpeg")]
    for p in &o.dateien {
        let (p2, max, hw, schnell) = (p.clone(), o.max_breite, o.hw, o.schnell);
        aus.push((
            p.display().to_string(),
            Box::new(move || {
                let d = dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_schnell(&p2, max, hw, schnell)?;
                Ok(Box::new(d) as Box<dyn Dekoder>)
            }),
        ));
    }
    Ok(aus)
}

/// Wie jede Perspektive tatsächlich dekodiert wird (`software`, `vaapi`, `testbild` …).
fn dekodierung(o: &Optionen) -> Value {
    #[cfg_attr(not(feature = "ffmpeg"), allow(unused_mut))]
    let mut v: Vec<Value> = (0..o.testbild).map(|_| json!("testbild")).collect();
    #[cfg(feature = "ffmpeg")]
    for p in &o.dateien {
        v.push(match dp_wiedergabe::ffmpeg::FfmpegDekoder::oeffnen_mit(p, o.max_breite, o.hw) {
            Ok(d) => json!(dp_wiedergabe::Dekoder::art(&d)),
            Err(e) => json!(format!("fehler: {e}")),
        });
    }
    Value::Array(v)
}

fn perzentil(mut v: Vec<f64>, p: f64) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    Some(v[((v.len() - 1) as f64 * p).round() as usize])
}

fn ms(x: Option<f64>) -> Value {
    x.map_or(Value::Null, |s| json!((s * 1000.0 * 10.0).round() / 10.0))
}

fn rechner() -> Value {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").ok().and_then(|t| {
        t.lines().find(|l| l.starts_with("model name")).map(|l| l.split(':').nth(1).unwrap_or("").trim().to_owned())
    });
    json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "kerne": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        "cpu": cpu,
    })
}

fn main() {
    let o = match optionen() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Fehler: {e}");
            std::process::exit(2);
        }
    };
    match messen(&o) {
        Ok(v) => println!("{}", serde_json::to_string_pretty(&v).expect("JSON")),
        Err(e) => {
            eprintln!("Fehler: {e}");
            std::process::exit(1);
        }
    }
}

fn messen(o: &Optionen) -> Result<Value, String> {
    // 1) Öffnen und erstes Bild
    let start = Instant::now();
    let mut stroeme = Vec::new();
    for (name, fabrik) in fabriken(o)? {
        let mut s = Strom::starten(fabrik).map_err(|e| format!("{name}: {e}"))?;
        // gemessen wird der reine Durchsatz: kein Springen nach vorn, wenn der Dekoder zurückfällt
        s.nachholen = false;
        stroeme.push((name, s));
    }
    let geoeffnet = start.elapsed().as_secs_f64();
    let mut erstes = vec![None; stroeme.len()];
    while erstes.iter().any(Option::is_none) && start.elapsed() < Duration::from_secs(30) {
        for (i, (_, s)) in stroeme.iter_mut().enumerate() {
            if erstes[i].is_none() && s.bild_fuer(0.0).is_some() {
                erstes[i] = Some(start.elapsed().as_secs_f64());
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let dauer = stroeme.iter().map(|(_, s)| s.info().dauer_s).fold(f64::INFINITY, f64::min);
    for (_, s) in &mut stroeme {
        s.statistik = Default::default();
    }

    // 2) Wiedergabe im 60-Hz-Takt
    let takt = Duration::from_secs_f64(1.0 / 60.0);
    let mut uhr = Uhr::neu(dauer);
    uhr.tempo_setzen(o.tempo, 0.0);
    let wand0 = Instant::now();
    uhr.abspielen(0.0);
    let mut verzug: Vec<Vec<f64>> = vec![vec![]; stroeme.len()];
    let mut naechster = Instant::now();
    let mut takte = 0u64;
    while wand0.elapsed().as_secs_f64() < o.sekunden && !uhr.am_ende(wand0.elapsed().as_secs_f64()) {
        let t = uhr.zeit(wand0.elapsed().as_secs_f64());
        takte += 1;
        for (i, (_, s)) in stroeme.iter_mut().enumerate() {
            if let Some(b) = s.bild_fuer(t) {
                verzug[i].push((t - b.zeit_s).max(0.0));
            }
        }
        naechster += takt;
        if let Some(rest) = naechster.checked_duration_since(Instant::now()) {
            std::thread::sleep(rest);
        }
    }
    let gespielt_s = uhr.zeit(wand0.elapsed().as_secs_f64());
    let wiedergabe: Vec<Value> = stroeme
        .iter()
        .zip(&verzug)
        .map(|((name, s), v)| {
            let st = s.statistik;
            let soll = gespielt_s * s.info().bilder_je_s;
            json!({
                "strom": name, "breite": s.info().breite, "hoehe": s.info().hoehe, "bilder_je_s": s.info().bilder_je_s,
                "gezeigt": st.gezeigt, "verworfen": st.verworfen, "haenger": st.haenger,
                "verworfen_anteil": if soll > 0.0 { st.verworfen as f64 / soll } else { 0.0 },
                // Anteil der 60-Hz-Takte, in denen ein fälliges Bild fehlte
                "haenger_anteil": if takte > 0 { st.haenger as f64 / takte as f64 } else { 0.0 },
                "verzug_ms_p95": ms(perzentil(v.clone(), 0.95)), "verzug_ms_max": ms(perzentil(v.clone(), 1.0)),
                "fehler": s.fehler.as_ref().map(|e| e.0.clone()),
            })
        })
        .collect();

    // 3) Sprünge: Zeit, bis alle Perspektiven ein Bild an der Zielstelle zeigen
    let mut sprungzeiten = Vec::new();
    let mut zufall: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..o.spruenge {
        zufall ^= zufall << 13;
        zufall ^= zufall >> 7;
        zufall ^= zufall << 17;
        let ziel = (zufall % 1000) as f64 / 1000.0 * (dauer - 1.0).max(0.0);
        let t0 = Instant::now();
        for (_, s) in &mut stroeme {
            s.suchen(ziel);
        }
        loop {
            for (_, s) in &mut stroeme {
                s.bild_fuer(ziel);
            }
            if stroeme.iter().all(|(_, s)| !s.sprung_offen()) || t0.elapsed() > Duration::from_secs(10) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        sprungzeiten.push(t0.elapsed().as_secs_f64());
    }
    drop(stroeme);

    // 4) Durchsatz: jede Datei so schnell wie möglich dekodieren (alle gleichzeitig)
    let durchsatz = if o.durchsatz {
        let faeden: Vec<_> = fabriken(o)?
            .into_iter()
            .map(|(name, fabrik)| {
                let sek = o.sekunden;
                std::thread::spawn(move || {
                    let mut d = fabrik()?;
                    let fps = d.info().bilder_je_s;
                    let t0 = Instant::now();
                    let mut n = 0u64;
                    let mut letzte = 0.0;
                    while let Some(b) = d.naechstes()? {
                        n += 1;
                        letzte = b.zeit_s;
                        if letzte >= sek {
                            break;
                        }
                    }
                    let wand = t0.elapsed().as_secs_f64();
                    Ok::<Value, Fehler>(json!({"strom": name, "bilder": n, "sekunden_inhalt": letzte,
                        "bilder_je_s": n as f64 / wand, "vielfaches_echtzeit": if wand > 0.0 { letzte / wand } else { 0.0 },
                        "soll_bilder_je_s": fps}))
                })
            })
            .collect();
        Some(
            faeden
                .into_iter()
                .map(|f| f.join().expect("Faden").unwrap_or_else(|e| json!({"fehler": e.0})))
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };

    let anteil_max = |feld: &str| wiedergabe.iter().filter_map(|w| w[feld].as_f64()).fold(0.0, f64::max);
    let (verworfen_max, haenger_max) = (anteil_max("verworfen_anteil"), anteil_max("haenger_anteil"));
    let sprung_max = perzentil(sprungzeiten.clone(), 1.0);
    Ok(json!({
        "werkzeug": concat!("dp-messung ", env!("CARGO_PKG_VERSION")),
        "rechner": rechner(),
        "einstellungen": {"sekunden": o.sekunden, "tempo": o.tempo, "max_breite": o.max_breite, "schnell": o.schnell, "spruenge": o.spruenge, "hw": o.hw},
        "dekodierung": dekodierung(o),
        "oeffnen_ms": ms(Some(geoeffnet)),
        "erstes_bild_ms": erstes.iter().map(|x| ms(*x)).collect::<Vec<_>>(),
        "wiedergabe": wiedergabe,
        "sprung_ms_median": ms(perzentil(sprungzeiten.clone(), 0.5)),
        "sprung_ms_max": ms(sprung_max),
        "durchsatz": durchsatz,
        // Ziele laut Lastenheft N-1/N-3: verworfene Bilder und Hänger je < 1 %, Sprung < 300 ms
        "bewertung": {
            "fluessig": verworfen_max < 0.01 && haenger_max < 0.01,
            "sprung_unter_300ms": sprung_max.is_some_and(|s| s < 0.3),
        },
    }))
}
