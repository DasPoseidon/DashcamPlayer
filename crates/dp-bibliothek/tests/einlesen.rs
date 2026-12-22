use dc_format::ereignis::{Grund, Sicherung};
use dc_heuristik::Rolle;
use dp_bibliothek::*;
use std::path::PathBuf;

fn testdatei(name: &str) -> PathBuf {
    PathBuf::from(format!("{}/../../testdaten/{name}", env!("CARGO_MANIFEST_DIR")))
}

fn ordner(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("dp-bibliothek-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn viofo_karte_mit_speicher() {
    let k = ordner("viofo");
    let movie = k.join("DCIM/Movie");
    std::fs::create_dir_all(movie.join("RO")).unwrap();
    for (ziel, quelle) in [
        (movie.join("2026_0314_092650_0001F.MP4"), "novatek_a119s.mp4"),
        (movie.join("2026_0314_092650_0001R.MP4"), "novatek_a119s.mp4"),
        (movie.join("RO/2026_0314_092655_0002F.MP4"), "novatek_a119s.mp4"),
        (movie.join("2026_0314_110000_0003F.MP4"), "novatek_a119s.mp4"),
    ] {
        std::fs::copy(testdatei(quelle), ziel).unwrap();
    }
    let speicher = Speicher::neu(ordner("speicher")).unwrap();
    let mut schritte = 0;
    let b = einlesen(&k, Some(&speicher), &Optionen::default(), &mut |_, _| schritte += 1);
    assert_eq!(schritte, 4);
    // vier Kopien derselben Testdatei, gleichzeitig ausgewertet: wie oft der Speicher schon trifft, hängt von der
    // Reihenfolge der Fäden ab; der zweite Lauf unten holt alles aus dem Speicher
    assert_eq!(b.statistik.neu_ausgewertet + b.statistik.aus_speicher, 4);
    assert!(b.statistik.neu_ausgewertet >= 1);
    assert_eq!(b.fahrten.len(), 2);
    let f = &b.fahrten[0];
    assert_eq!(f.spuren.iter().map(|s| s.rolle).collect::<Vec<_>>(), [Rolle::Front, Rolle::Heck]);
    assert_eq!(f.spuren[0].teile.len(), 2);
    assert!(f.gesichert());
    assert!(!f.gps.is_empty());
    assert!(!f.hud.is_empty());
    // GPS-Zeit gegen die Kamerauhr (Dateiname 09:26:50, die Testdatei hat dieselbe Zeit als UTC)
    let u = zeit::uhrvergleich(&b).unwrap();
    assert_eq!(u.zeitzone_min, 0);
    // in den eingelesenen Ordner wurde nichts geschrieben
    let mut alle = Vec::new();
    for e in walk(&k) {
        alle.push(e);
    }
    assert_eq!(alle.len(), 4, "{alle:?}");
    // zweites Einlesen kommt aus dem Speicher – auch nach dem Umbenennen
    std::fs::rename(movie.join("2026_0314_110000_0003F.MP4"), movie.join("2026_0314_110000_0009F.MP4")).unwrap();
    let b2 = einlesen(&k, Some(&speicher), &Optionen::default(), &mut |_, _| {});
    assert_eq!(b2.statistik.aus_speicher, 4, "{:?}", b2.statistik);
    assert_eq!(b2.fahrten.len(), 2);
}

fn walk(p: &std::path::Path) -> Vec<PathBuf> {
    let mut aus = Vec::new();
    for e in std::fs::read_dir(p).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { aus.extend(walk(&p)) } else { aus.push(p) }
    }
    aus
}

#[test]
fn tesla_gesichert_mit_grund() {
    let k = ordner("tesla");
    let ev = k.join("TeslaCam/SavedClips/2026-11-28_17-42-09");
    std::fs::create_dir_all(&ev).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), ev.join("2026-11-28_17-42-06-front.mp4")).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), ev.join("2026-11-28_17-42-06-back.mp4")).unwrap();
    std::fs::write(
        ev.join("event.json"),
        r#"{"timestamp":"2026-11-28T17:42:08","reason":"user_interaction_honk","est_lat":"51.5","est_lon":"7.5"}"#,
    )
    .unwrap();
    let b = einlesen(&k, None, &Optionen::default(), &mut |_, _| {});
    assert_eq!(b.clips.len(), 2);
    assert!(b.clips.iter().all(|c| c.einordnung.sicherung == Sicherung::Gesichert));
    let front = b.clips.iter().find(|c| c.rolle == Rolle::Front).unwrap();
    assert_eq!(front.analyse.telemetrie_quelle.as_deref(), Some("tesla-sei"));
    // Nebenperspektive: nur Medieninfo
    assert!(b.clips.iter().find(|c| c.rolle == Rolle::Heck).unwrap().analyse.telemetrie_quelle.is_none());
    let f = &b.fahrten[0];
    let g: Vec<_> = f.ereignisse.iter().filter(|e| matches!(e.art, FahrtEreignisArt::Gesichert(_))).collect();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].art, FahrtEreignisArt::Gesichert(Some(Grund::Hupe)));
    assert!((g[0].t_s - 2.0).abs() < 1e-9, "{}", g[0].t_s);
    assert_eq!(g[0].bereich, None, "Auslösezeit bekannt");
    assert!(f.hud.iter().any(|h| h.blinker_links));
    // Diagramme (L-4.4): Gaspedal und G-Kraft aus den Tesla-Daten
    assert!(f.hud.iter().all(|h| h.gaspedal.is_some() && h.g.is_some_and(|g| g >= 0.0)));
    assert!(f.hud.iter().any(|h| h.g.unwrap() > 0.0));
    assert!(f.ereignisse.iter().any(|e| matches!(e.art, FahrtEreignisArt::StarkesBremsen { .. })));

    // Telemetrie abgeschaltet: nur Medieninfo, Sicherung und Grund bleiben
    let ohne = einlesen(&k, None, &Optionen { telemetrie: false, ..Optionen::default() }, &mut |_, _| {});
    assert!(ohne.clips.iter().all(|c| c.analyse.telemetrie_quelle.is_none() && c.analyse.dauer_s.is_some()));
    assert!(ohne.fahrten[0].gps.is_empty() && ohne.fahrten[0].hud.is_empty());
    assert!(ohne.fahrten[0].gesichert());
}

#[test]
fn demo_hat_eine_fahrt() {
    let d = demo();
    assert_eq!(d.fahrten.len(), 1);
    assert_eq!(d.fahrten[0].spuren.len(), 3);
}

#[test]
fn aufnahme_zur_zeit() {
    let mut f = demo().fahrten.remove(0);
    // Front in zwei Minuten-Dateien, Heck um eine Sekunde versetzt, dazwischen bei 120–130 s eine Lücke
    let teil = |start_s, dauer_s| Teil { clip: 0, start_s, dauer_s, nur_telemetrie: false };
    f.spuren[0].teile = vec![teil(0.0, 60.0), teil(60.0, 60.0)];
    f.spuren[1].teile = vec![teil(1.0, 60.0), teil(61.0, 59.0), teil(130.0, 10.0)];
    f.spuren.truncate(2);
    assert_eq!(f.aufnahme_bei(30.0), Some((0.0, 61.0)));
    assert_eq!(f.aufnahme_bei(60.5), Some((1.0, 120.0)));
    assert_eq!(f.aufnahme_bei(125.0), None);
    assert_eq!(f.aufnahme_bei(135.0), Some((130.0, 140.0)));
    // „Nächster Clip“ / „Voriger Clip“: Anfänge 0, 60 (Heck 61 gehört dazu), 130
    assert_eq!(f.clip_sprung(30.0, true), Some(60.0));
    assert_eq!(f.clip_sprung(60.0, true), Some(130.0), "61 s ist dieselbe Aufnahme");
    assert_eq!(f.clip_sprung(135.0, true), None);
    assert_eq!(f.clip_sprung(70.0, false), Some(60.0), "an den Beginn der laufenden");
    assert_eq!(f.clip_sprung(61.0, false), Some(0.0), "gerade erst begonnen: die vorige");
    assert_eq!(f.clip_sprung(1.0, false), None);
}

#[test]
fn mehrere_ordner_und_stand() {
    let k = std::env::temp_dir().join(format!("dp-mehrere-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&k);
    let (a, b) = (k.join("a"), k.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), a.join("2026-11-28_17-42-06-front.mp4")).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), b.join("2026-11-29_08-00-00-front.mp4")).unwrap();
    let opt = Optionen { telemetrie: false, ..Optionen::default() };
    let beide = einlesen_ordner(&[a.clone(), b.clone()], None, &opt, &mut |_, _| {});
    assert_eq!((beide.clips.len(), beide.fahrten.len()), (2, 2));
    // Ordner im Ordner: keine doppelten Dateien
    let doppelt = einlesen_ordner(&[k.clone(), a.clone()], None, &opt, &mut |_, _| {});
    assert_eq!(doppelt.clips.len(), 2);
    // Stand ändert sich mit neuen Dateien, sonst nicht
    let s1 = stand(&[a.clone(), b.clone()]);
    assert_eq!(s1, stand(&[a.clone(), b.clone()]));
    std::fs::copy(testdatei("tesla_h264.mp4"), b.join("2026-11-29_08-00-03-front.mp4")).unwrap();
    assert_ne!(s1, stand(&[a, b]));
    std::fs::remove_dir_all(k).unwrap();
}

/// Zuschnitte (L-13): eigener Ordner, eigene Fahrten neben der Originalfahrt; Rolle und Zeit aus dem Namen, GPS aus
/// der Begleitdatei, wenn das Video keines mehr hat.
#[test]
fn zuschnitte_als_eigene_fahrten() {
    let k = ordner("zuschnitte");
    let (orig, schnitt) = (k.join("bibliothek"), k.join("zuschnitte"));
    std::fs::create_dir_all(&orig).unwrap();
    std::fs::create_dir_all(&schnitt).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), orig.join("2026-11-28_17-42-06-front.mp4")).unwrap();
    // so benennt der Zuschnitt seine Ergebnisse
    for r in ["Front", "Heck"] {
        std::fs::copy(testdatei("tesla_h264.mp4"), schnitt.join(format!("2026-11-28_17-42-07_{r}.mp4"))).unwrap();
    }
    let opt = Optionen { telemetrie: false, ..Optionen::default() };
    let mut bib = einlesen_ordner(std::slice::from_ref(&orig), None, &opt, &mut |_, _| {});
    let zs = einlesen_ordner(std::slice::from_ref(&schnitt), None, &opt, &mut |_, _| {});
    assert_eq!(zs.fahrten.len(), 1);
    let rollen: Vec<Rolle> = zs.fahrten[0].spuren.iter().map(|s| s.rolle).collect();
    assert_eq!(rollen, [Rolle::Front, Rolle::Heck]);
    bib.anhaengen(zs, true);
    assert_eq!(bib.fahrten.len(), 2, "nicht mit der Originalfahrt zusammengelegt");
    assert_eq!(bib.fahrten.iter().filter(|f| f.zuschnitt).count(), 1);
    // Clip-Nummern zeigen auf die richtigen Dateien
    let z = bib.fahrten.iter().find(|f| f.zuschnitt).unwrap();
    for s in &z.spuren {
        assert!(bib.clips[s.teile[0].clip].name.contains("_17-42-07_"));
    }
    // Begleitdatei liefert das GPS, wenn das Video keines hat
    let video = schnitt.join("2026-11-28_17-42-07_Front.mp4");
    let b = zuschnitt::begleitdatei(&demo().fahrten[0], 10.0, 20.0, "x").unwrap();
    std::fs::write(dc_begleit::pfad_fuer(&video), b.schreiben()).unwrap();
    let mut a = DateiAnalyse::default();
    begleitdatei_ergaenzen(&mut a, &video, None, None);
    assert!(a.spur.as_ref().is_some_and(|s| s.punkte.len() > 50), "Spur aus der Begleitdatei");
    std::fs::remove_dir_all(k).unwrap();
}

/// Duplikate (L-1.4): dieselbe Aufnahme in zwei Ordnern (Kopie mit neuer Änderungszeit) zählt nur einmal.
#[test]
fn duplikate_erkennen() {
    let k = ordner("duplikate");
    let (a, b) = (k.join("karte"), k.join("sicherung"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let name = "2026-11-28_17-42-06-front.mp4";
    std::fs::copy(testdatei("tesla_h264.mp4"), a.join(name)).unwrap();
    std::fs::copy(testdatei("tesla_h264.mp4"), b.join(name)).unwrap();
    let alt = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options().write(true).open(b.join(name)).unwrap().set_modified(alt).unwrap();
    assert_ne!(schluessel(&a.join(name)), schluessel(&b.join(name)));
    assert_eq!(inhalt(&a.join(name)), inhalt(&b.join(name)));
    let opt = Optionen { telemetrie: false, ..Optionen::default() };
    let bib = einlesen_ordner(&[a, b], None, &opt, &mut |_, _| {});
    assert_eq!(bib.clips.len(), 2);
    assert_eq!(bib.statistik.duplikate, 1);
    assert_eq!(bib.clips[1].duplikat_von, Some(0));
    assert_eq!(bib.fahrten.len(), 1);
    assert_eq!(bib.fahrten[0].spuren.len(), 1);
    assert_eq!(bib.fahrten[0].spuren[0].teile.len(), 1, "Kopie nicht als zweiter Teil");
    std::fs::remove_dir_all(k).unwrap();
}

/// Abbrechen (L-1): kein Ergebnis; was schon ausgewertet war, liegt im Zwischenspeicher.
#[test]
fn einlesen_abbrechen_und_fortsetzen() {
    let k = ordner("abbrechen");
    let d = k.join("clips");
    std::fs::create_dir_all(&d).unwrap();
    for i in 0..6 {
        std::fs::copy(testdatei("tesla_h264.mp4"), d.join(format!("2026-11-28_17-4{i}-00-front.mp4"))).unwrap();
    }
    let speicher = Speicher::neu(k.join("speicher")).unwrap();
    let opt = Optionen { telemetrie: false, ..Optionen::default() };
    let halt = std::sync::atomic::AtomicBool::new(false);
    let mut gesehen = 0;
    let r = einlesen_abbrechbar(std::slice::from_ref(&d), Some(&speicher), &opt, &halt, &mut |n, _| {
        gesehen = n;
        // nach der ersten fertigen Datei abbrechen
        halt.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(r.is_none());
    assert!(gesehen >= 1, "mindestens eine Datei fertig");
    // Fortsetzen: neu ausgewertet wird nur, was noch fehlte
    let b = einlesen_ordner(std::slice::from_ref(&d), Some(&speicher), &opt, &mut |_, _| {});
    assert_eq!(b.clips.len(), 6);
    // (alle sechs haben denselben Inhalt und damit denselben Schlüssel – eine fertige reicht für alle)
    assert_eq!(b.statistik.neu_ausgewertet, 0);
    std::fs::remove_dir_all(k).unwrap();
}

/// Rangfolge (L-5.4): Begleitdatei neben dem Video schlägt die eingebetteten Daten; Korrektur von Hand (L-5.6)
/// verschiebt die Spur und verwirft Positionen, das Tempo im HUD folgt.
#[test]
fn quelle_und_korrektur() {
    let k = ordner("korrektur");
    let video = k.join("2026_0314_092650_0001F.MP4");
    std::fs::copy(testdatei("novatek_a119s.mp4"), &video).unwrap();
    let opt = Optionen::default();
    let ohne = einlesen(&k, None, &opt, &mut |_, _| {});
    let c = &ohne.clips[0];
    assert_eq!(c.analyse.telemetrie_quelle.as_deref(), Some("novatek"));
    let n = ohne.fahrten[0].gps.len();
    assert!(n >= 2, "Testdatei hat GPS");
    // Korrektur: 1 s Versatz, Positionen der ersten 2 s verwerfen, Tempo mal 2
    let spur = c.analyse.spur.as_ref().unwrap();
    let t0 = spur.punkte[0].t_ms;
    let kmh0 = ohne.fahrten[0].hud.iter().find_map(|h| h.kmh).unwrap();
    let mut opt2 = opt.clone();
    opt2.korrekturen.insert(
        korrektur_schluessel(c.inhalt.unwrap()),
        dc_spur::spur::Korrektur {
            versatz_ms: Some(1000),
            faktor: Some(2.0),
            positionen_verwerfen: vec![(t0, t0 + 2000)],
            ..Default::default()
        },
    );
    let mit = einlesen(&k, None, &opt2, &mut |_, _| {});
    let s2 = mit.clips[0].analyse.spur.as_ref().unwrap();
    assert_eq!(s2.punkte[0].t_ms, t0 - 1000);
    assert!(s2.punkte.iter().take_while(|p| p.t_ms <= t0 + 1000).all(|p| !p.hat_position()));
    assert!(mit.fahrten[0].gps.len() < n, "weniger Positionen");
    let kmh1 = mit.fahrten[0].hud.iter().find_map(|h| h.kmh).unwrap();
    assert!((kmh1 - 2.0 * kmh0).abs() < 0.5, "HUD folgt der Korrektur: {kmh0} → {kmh1}");
    // Begleitdatei neben dem Video gewinnt
    let b = telemetrie_lesen(&video).unwrap();
    std::fs::write(dc_begleit::pfad_fuer(&video), b.schreiben()).unwrap();
    let neben = einlesen(&k, None, &opt, &mut |_, _| {});
    assert_eq!(neben.clips[0].analyse.telemetrie_quelle.as_deref(), Some("begleitdatei"));
    assert_eq!(neben.fahrten[0].gps.len(), n);
    std::fs::remove_dir_all(k).unwrap();
}

/// Fahrten von Hand trennen und zusammenführen (L-8.1).
#[test]
fn von_hand_trennen_und_zusammenfuehren() {
    let k = ordner("eingriffe");
    for name in ["2026-11-28_17-42-00-front.mp4", "2026-11-28_17-42-03-front.mp4", "2026-11-28_18-30-00-front.mp4"] {
        std::fs::copy(testdatei("tesla_h264.mp4"), k.join(name)).unwrap();
    }
    let mut opt = Optionen { telemetrie: false, ..Optionen::default() };
    assert_eq!(einlesen(&k, None, &opt, &mut |_, _| {}).fahrten.len(), 2);
    let zweite = einlesen(&k, None, &opt, &mut |_, _| {}).fahrten[0].start_s + 3.0;
    opt.eingriffe.trennen_bei(zweite);
    let b = einlesen(&k, None, &opt, &mut |_, _| {});
    assert_eq!(b.fahrten.len(), 3);
    opt.eingriffe.verbinden_bei(b.fahrten[2].start_s);
    let b = einlesen(&k, None, &opt, &mut |_, _| {});
    assert_eq!(b.fahrten.len(), 2);
    assert_eq!(b.fahrten[1].spuren[0].teile.len(), 2, "zweite und dritte Datei zusammen");
    assert_eq!(b.fahrten[1].luecken.len(), 1, "Lücke bleibt sichtbar");
    std::fs::remove_dir_all(k).unwrap();
}

#[test]
fn uhrzeit_aus_der_einblendung() {
    // Video ohne eigene Spur, daneben (im OCR-Ordner) eine per OCR gelesene mit der Uhrzeit der Einblendung
    let d = ordner("ocr_zeit");
    std::fs::create_dir_all(&d).unwrap();
    let video = d.join("FILE0001.MOV");
    std::fs::write(&video, b"kein echtes Video").unwrap();
    let ocr = d.join("ocr");
    std::fs::create_dir_all(&ocr).unwrap();
    let punkte = (0..5)
        .map(|i| dc_begleit::Punkt {
            time: Some(dc_begleit::clipzeit(i * 1000)),
            lat: Some(50.0 + i as f64 * 1e-4),
            lon: Some(8.0),
            speed: Some(40.0),
            ..Default::default()
        })
        .collect();
    let mut b = dc_begleit::Begleitdatei::neu(None, "ocr", punkte);
    b.zeitbezug = Some("clip".into());
    b.weitere.insert(FELD_EINBLENDUNG_START.into(), "2026-03-14T09:26:50".into());
    std::fs::write(ocr_pfad(&ocr, &video).unwrap(), b.schreiben()).unwrap();
    let mut a = DateiAnalyse::default();
    begleitdatei_ergaenzen(&mut a, &video, Some(&ocr), None);
    assert_eq!(a.telemetrie_quelle.as_deref(), Some("ocr"));
    assert_eq!(a.einblendung_start_s, dc_spur::spur::zeit_s("2026-03-14T09:26:50"));
}

#[test]
fn foto_beim_sichern_heisst_manuell() {
    let k = ordner("foto");
    let movie = k.join("DCIM/Movie");
    std::fs::create_dir_all(movie.join("RO")).unwrap();
    std::fs::create_dir_all(k.join("DCIM/Photo")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), movie.join("RO/2026_0314_092655_0002F.MP4")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), movie.join("RO/2026_0314_110000_0003F.MP4")).unwrap();
    // Foto beim Druck auf den Knopf (zwei Sekunden nach Beginn der ersten Aufnahme)
    std::fs::write(k.join("DCIM/Photo/2026_0314_092657_0004F.JPG"), b"jpeg").unwrap();
    let b = einlesen(&k, None, &Optionen::default(), &mut |_, _| {});
    let grund = |n: &str| b.clips.iter().find(|c| c.name.contains(n)).map(|c| c.einordnung.grund.clone());
    assert_eq!(grund("092655"), Some(Some(Grund::Manuell)));
    assert_eq!(grund("110000"), Some(None));
}

#[test]
fn eine_sicherung_ueber_zwei_dateien() {
    // Vantrue-Art: Sichern legt die Datei bis zum Knopfdruck und eine danach ab, dazu ein Foto
    let k = ordner("sicherung-zwei-dateien");
    std::fs::create_dir_all(k.join("Event")).unwrap();
    std::fs::create_dir_all(k.join("Photo")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), k.join("Event/20260314_092655_0001_E_A.MP4")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), k.join("Event/20260314_092700_0002_E_A.MP4")).unwrap();
    std::fs::write(k.join("Photo/20260314_092702_0003_N_A.JPG"), b"jpeg").unwrap();
    let b = einlesen(&k, None, &Optionen::default(), &mut |_, _| {});
    assert!(b.clips.iter().all(|c| c.einordnung.grund == Some(Grund::Manuell)), "{:?}", b.clips);
    let f = &b.fahrten[0];
    let gesichert: Vec<_> = f.ereignisse.iter().filter(|e| matches!(e.art, FahrtEreignisArt::Gesichert(_))).collect();
    assert_eq!(gesichert.len(), 1, "{gesichert:?}");
    // zur Zeit des Fotos (7 s nach Beginn), Grund manuell
    assert!((gesichert[0].t_s - 7.0).abs() < 1e-6, "{gesichert:?}");
    assert_eq!(gesichert[0].art, FahrtEreignisArt::Gesichert(Some(Grund::Manuell)));
    assert_eq!(gesichert[0].bereich, None, "Zeitpunkt aus dem Foto");
}

#[test]
fn sicherung_ohne_bekannten_zeitpunkt() {
    // ohne Foto und Auslösezeit wird keine Stelle geraten: Das Ereignis deckt die gesicherten Dateien ab
    let k = ordner("sicherung-ohne-zeitpunkt");
    std::fs::create_dir_all(k.join("Event")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), k.join("Event/20260314_092655_0001_E_A.MP4")).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), k.join("Event/20260314_092700_0002_E_A.MP4")).unwrap();
    let b = einlesen(&k, None, &Optionen::default(), &mut |_, _| {});
    let f = &b.fahrten[0];
    let gesichert: Vec<_> = f.ereignisse.iter().filter(|e| matches!(e.art, FahrtEreignisArt::Gesichert(_))).collect();
    assert_eq!(gesichert.len(), 1, "{gesichert:?}");
    let (von, bis) = gesichert[0].bereich.expect("Zeitpunkt unbekannt");
    assert!(von.abs() < 1e-6 && (bis - f.dauer_s).abs() < 1e-6, "{von}..{bis} von {}", f.dauer_s);
    assert!(gesichert[0].t_s.abs() < 1e-6);
}

#[test]
fn ordner_mit_einzelnen_aufnahmen() {
    // flacher Ordner mit gesicherten Aufnahmen: jede bleibt für sich, auch mit kurzer Pause dazwischen
    let k = ordner("einzeln");
    std::fs::create_dir_all(k.join("alt")).unwrap();
    for name in [
        "20260314_092655_0001_E_A.MP4",
        "20260314_092655_0001_E_B.MP4",
        "20260314_093000_0002_E_A.MP4",
        "20260314_093100_0003_E_A.MP4",
        "alt/20260314_080000_0004_E_A.MP4",
    ] {
        std::fs::copy(testdatei("novatek_a119s.mp4"), k.join(name)).unwrap();
    }
    let verbunden = einlesen(&k, None, &Optionen::default(), &mut |_, _| {});
    assert_eq!(verbunden.fahrten.len(), 2, "Unterordner mit eigener Fahrt, Rest über Pausen verbunden");
    let optionen = Optionen { einzeln: vec![k.clone()], ohne_unterordner: vec![k.clone()], ..Optionen::default() };
    let b = einlesen(&k, None, &optionen, &mut |_, _| {});
    assert_eq!(b.clips.len(), 4, "ohne Unterordner");
    assert_eq!(b.fahrten.len(), 3, "{:?}", b.fahrten.iter().map(|f| f.start_s).collect::<Vec<_>>());
    // Perspektiven derselben Aufnahme bleiben zusammen
    assert_eq!(b.fahrten[0].spuren.len(), 2);
}

#[test]
fn ergaenzung_aus_karte_und_ungesichtet() {
    // „Ungesichtet“ mit einer gesicherten Aufnahme; auf der Karte die ungesicherten davor und danach, dieselbe
    // gesicherte noch einmal und eine Aufnahme Stunden später
    let u = ordner("ergaenzung-ungesichtet");
    let k = ordner("ergaenzung-karte");
    let kopie = |ziel: &std::path::Path| std::fs::copy(testdatei("novatek_a119s.mp4"), ziel).unwrap();
    kopie(&u.join("20260314_093000_0002_E_A.MP4"));
    for name in [
        "20260314_092655_0001_N_A.MP4",
        "20260314_093000_0002_E_A.MP4",
        "20260314_093300_0003_N_A.MP4",
        "20260314_120000_0009_N_A.MP4",
    ] {
        kopie(&k.join(name));
    }
    // Bibliothek: die Karte ergänzt die Fahrt – ohne die Kopie und ohne die ferne Aufnahme
    let optionen = Optionen { einzeln: vec![u.clone()], ergaenzung: vec![k.clone()], ..Optionen::default() };
    let b = einlesen(&u, None, &optionen, &mut |_, _| {});
    assert!(!b.clips.iter().any(|c| c.name.contains("120000")), "ferne Aufnahme nicht gelesen");
    assert_eq!(b.fahrten.len(), 1, "{:?}", b.fahrten.iter().map(|f| f.start_s).collect::<Vec<_>>());
    let teile: Vec<&str> =
        b.fahrten[0].spuren.iter().flat_map(|s| &s.teile).map(|t| b.clips[t.clip].name.as_str()).collect();
    assert_eq!(teile.len(), 3, "{teile:?}");
    let erste = b.fahrten[0].spuren[0].teile.iter().map(|t| &b.clips[t.clip].quelle).collect::<Vec<_>>();
    assert!(
        erste.iter().any(|q| matches!(q, dp_bibliothek::Quelle::Datei(p) if p.starts_with(&u))),
        "die gesicherte Aufnahme kommt aus „Ungesichtet“"
    );
    // „nur Speicherkarte“: die ganze Karte einlesen, nur Fahrten mit Dateien der Karte – auch die ferne Aufnahme;
    // eine Fahrt nur aus der Bibliothek fällt weg
    kopie(&u.join("20260314_180000_0010_E_A.MP4"));
    let ganz = Optionen { ergaenzung_ganz: true, ..optionen.clone() };
    let b = einlesen(&u, None, &ganz, &mut |_, _| {});
    assert_eq!(b.fahrten.len(), 3, "Vormittag, ferne Aufnahme der Karte, Abend aus der Bibliothek");
    let filter = dp_bibliothek::filter::Filter { nur_unter: vec![k.clone()], ..Default::default() };
    let karte: Vec<f64> = b.fahrten.iter().filter(|f| filter.passt_in(&b, f, &[])).map(|f| f.start_s).collect();
    assert_eq!(karte.len(), 2, "{karte:?}");
    assert!(karte.iter().all(|s| *s < b.fahrten[2].start_s));
    std::fs::remove_file(u.join("20260314_180000_0010_E_A.MP4")).unwrap();
    // ohne Ergänzung bleibt sie für sich
    let allein = einlesen(&u, None, &Optionen { einzeln: vec![u.clone()], ..Optionen::default() }, &mut |_, _| {});
    assert_eq!(allein.fahrten[0].spuren[0].teile.len(), 1);

    // Karte ohne die gesicherte Aufnahme (schon nach „Ungesichtet“ verschoben): die Fahrt der Karte bekommt sie zurück
    std::fs::remove_file(k.join("20260314_093000_0002_E_A.MP4")).unwrap();
    let optionen = Optionen { einzeln: vec![u.clone()], ergaenzung: vec![u.clone()], ..Optionen::default() };
    let b = einlesen(&k, None, &optionen, &mut |_, _| {});
    assert_eq!(b.fahrten.len(), 2, "die Fahrt am Vormittag und die ferne Aufnahme");
    let teile: Vec<&str> =
        b.fahrten[0].spuren.iter().flat_map(|s| &s.teile).map(|t| b.clips[t.clip].name.as_str()).collect();
    assert_eq!(teile, ["20260314_092655_0001_N_A.MP4", "20260314_093000_0002_E_A.MP4", "20260314_093300_0003_N_A.MP4"]);
    // „Ungesichtet“ ohne Anschluss an die Karte: keine eigene Fahrt
    let leer = ordner("ergaenzung-leer");
    kopie(&leer.join("20250101_080000_0001_N_A.MP4"));
    let b = einlesen(&leer, None, &optionen, &mut |_, _| {});
    assert_eq!(b.fahrten.len(), 1);
}

/// Schon ausgewertete Dateien erscheinen als Vorschau, bevor neue ausgewertet werden; die Meldungen sagen, was
/// geschieht.
#[test]
fn vorschau_aus_dem_zwischenspeicher() {
    let k = ordner("vorschau");
    let d = k.join("clips");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), d.join("2026_0314_092650_0001F.MP4")).unwrap();
    let speicher = Speicher::neu(k.join("speicher")).unwrap();
    let opt = Optionen::default();
    let halt = std::sync::atomic::AtomicBool::new(false);
    let mut meldungen = Vec::new();
    einlesen_melden(std::slice::from_ref(&d), Some(&speicher), &opt, &halt, &mut |m| meldungen.push(m)).unwrap();
    // nichts im Speicher: keine Vorschau
    assert!(!meldungen.iter().any(|m| matches!(m, Meldung::Vorschau(_))));
    assert!(matches!(meldungen[0], Meldung::Stand { taetigkeit: Taetigkeit::Suchen, .. }));
    // eine zweite, andere Aufnahme dazu (andere Größe → anderer Inhalt), viel später: eigene Fahrt
    let mut inhalt = std::fs::read(testdatei("tesla_h264.mp4")).unwrap();
    inhalt.extend_from_slice(b"anders");
    std::fs::write(d.join("2026_0314_150000_0002F.MP4"), inhalt).unwrap();
    let mut meldungen = Vec::new();
    let b =
        einlesen_melden(std::slice::from_ref(&d), Some(&speicher), &opt, &halt, &mut |m| meldungen.push(m)).unwrap();
    let vorschau: Vec<&Bibliothek> =
        meldungen.iter().filter_map(|m| if let Meldung::Vorschau(v) = m { Some(v) } else { None }).collect();
    assert_eq!(vorschau.len(), 1);
    assert_eq!(vorschau[0].clips.len(), 1, "nur die schon ausgewertete Datei");
    assert_eq!(vorschau[0].fahrten.len(), 1);
    assert_eq!(b.clips.len(), 2);
    assert_eq!(b.statistik.aus_speicher, 1);
    assert_eq!(b.statistik.neu_ausgewertet, 1);
    // am Ende: zuordnen, dann Fahrten bilden – mit allen Dateien fertig
    let stand: Vec<(usize, usize, Taetigkeit)> = meldungen
        .into_iter()
        .filter_map(|m| {
            if let Meldung::Stand { fertig, gesamt, taetigkeit } = m {
                Some((fertig, gesamt, taetigkeit))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(stand.last(), Some(&(2, 2, Taetigkeit::Fahrten)));
    assert!(stand.contains(&(2, 2, Taetigkeit::Zuordnen)));
    std::fs::remove_dir_all(k).unwrap();
}

/// Nach einem neuen Auswerter: die ältere Auswertung im Zwischenspeicher dient als Vorschau, bis die neue da ist.
#[test]
fn vorschau_aus_aelterer_auswertung() {
    let k = ordner("vorschau-alt");
    let d = k.join("clips");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(testdatei("novatek_a119s.mp4"), d.join("2026_0314_092650_0001F.MP4")).unwrap();
    let speicher = Speicher::neu(k.join("speicher")).unwrap();
    let opt = Optionen::default();
    let halt = std::sync::atomic::AtomicBool::new(false);
    einlesen_melden(std::slice::from_ref(&d), Some(&speicher), &opt, &halt, &mut |_| {}).unwrap();
    // die abgelegte Auswertung zu einer älteren machen
    let mut geaendert = 0;
    for e in std::fs::read_dir(k.join("speicher")).unwrap() {
        let p = e.unwrap().path();
        let text = std::fs::read_to_string(&p).unwrap();
        let alt = text.replacen(&format!("\"version\":{}", dp_bibliothek::AUSWERTER_VERSION), "\"version\":0", 1);
        if alt != text {
            std::fs::write(&p, alt).unwrap();
            geaendert += 1;
        }
    }
    assert!(geaendert > 0, "Auswertung im Zwischenspeicher gefunden");
    let mut meldungen = Vec::new();
    let b =
        einlesen_melden(std::slice::from_ref(&d), Some(&speicher), &opt, &halt, &mut |m| meldungen.push(m)).unwrap();
    let vorschau: Vec<&Bibliothek> =
        meldungen.iter().filter_map(|m| if let Meldung::Vorschau(v) = m { Some(v) } else { None }).collect();
    assert_eq!(vorschau.len(), 1);
    assert_eq!(vorschau[0].clips.len(), 1, "die ältere Auswertung");
    assert_eq!(b.statistik.neu_ausgewertet, 1, "trotzdem neu ausgewertet");
    std::fs::remove_dir_all(k).unwrap();
}

/// Ein Lesen für beide Fingerabdrücke – gleiche Werte wie die frühere Rechnung je Abdruck (der Zwischenspeicher
/// bleibt gültig).
#[test]
fn fingerabdruecke_wie_frueher() {
    // FNV-1a über Größe, (Änderungszeit,) erste und letzte 64 KiB
    fn frueher(p: &std::path::Path, mit_zeit: bool) -> u64 {
        let daten = std::fs::read(p).unwrap();
        let m = std::fs::metadata(p).unwrap();
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mischen = |b: &[u8]| {
            for &x in b {
                h ^= u64::from(x);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mischen(&(daten.len() as u64).to_le_bytes());
        if mit_zeit {
            let t = m.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            mischen(&t.to_le_bytes());
        }
        mischen(&daten[..daten.len().min(65_536)]);
        if daten.len() > 65_536 {
            mischen(&daten[daten.len() - 65_536..]);
        }
        h
    }
    let p = testdatei("novatek_a119s.mp4");
    assert!(std::fs::metadata(&p).unwrap().len() > 65_536);
    let f = fingerabdruecke(&p).unwrap();
    assert_eq!(f.schluessel, frueher(&p, true));
    assert_eq!(f.inhalt, frueher(&p, false));
}
