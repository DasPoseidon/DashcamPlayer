use dp_import::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

struct Ordner(PathBuf);
impl Drop for Ordner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ordner(name: &str) -> Ordner {
    let p = std::env::temp_dir().join(format!("dp-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Ordner(p)
}

fn datei(wurzel: &Path, rel: &str, groesse: usize) {
    let p = wurzel.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let inhalt: Vec<u8> = (0..groesse).map(|i| (i * 31 + rel.len()) as u8).collect();
    std::fs::write(&p, inhalt).unwrap();
    // feste, alte Änderungszeit wie von der Kamera
    let f = std::fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_795_887_663)).unwrap();
}

/// Alle Dateien mit Größe, Änderungszeit und Inhalt – um zu prüfen, dass die Karte unverändert bleibt.
fn abbild(wurzel: &Path) -> BTreeMap<PathBuf, (u64, SystemTime, Vec<u8>)> {
    let mut m = BTreeMap::new();
    let mut stapel = vec![wurzel.to_path_buf()];
    while let Some(o) = stapel.pop() {
        for e in std::fs::read_dir(&o).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stapel.push(p);
            } else {
                let md = e.metadata().unwrap();
                m.insert(
                    p.strip_prefix(wurzel).unwrap().to_path_buf(),
                    (md.len(), md.modified().unwrap(), std::fs::read(&p).unwrap()),
                );
            }
        }
    }
    m
}

fn viofo(k: &Path) {
    datei(k, "DCIM/Movie/2026_1128_174206_0001F.MP4", 3000);
    datei(k, "DCIM/Movie/2026_1128_174206_0001R.MP4", 2000);
    datei(k, "DCIM/Movie/RO/2026_1128_174306_0002F.MP4", 3_500_000);
    datei(k, "DCIM/Movie/RO/2026_1128_174306_0002R.MP4", 2500);
    datei(k, "DCIM/Movie/RO/2026_1128_174306_0002F.NMEA", 100);
    datei(k, "DCIM/Movie/Parking/2026_1128_230000_0003P.MP4", 1500);
    datei(k, "DCIM/Photo/2026_1128_174400_0004F.JPG", 50);
}

fn tesla(k: &Path) {
    datei(k, "TeslaCam/RecentClips/2026-11-28_17-40-00-front.mp4", 1000);
    datei(k, "TeslaCam/SavedClips/2026-11-28_23-59-30/2026-11-28_23-59-30-front.mp4", 1200);
    datei(k, "TeslaCam/SavedClips/2026-11-28_23-59-30/2026-11-29_00-00-30-front.mp4", 1300);
    datei(k, "TeslaCam/SavedClips/2026-11-28_23-59-30/event.json", 80);
    datei(k, "TeslaCam/SavedClips/2026-11-28_23-59-30/thumb.png", 40);
}

#[test]
fn karten_erkennen() {
    let o = ordner("erkennen");
    let (v, t, leer) = (o.0.join("viofo"), o.0.join("tesla"), o.0.join("leer"));
    viofo(&v);
    tesla(&t);
    datei(&leer, "Urlaub/bild.jpg", 10);
    let kv = untersuchen(&v).unwrap();
    assert_eq!((kv.art, kv.videos, kv.gesicherte), (Kartenart::Dashcam, 5, 3));
    let kt = untersuchen(&t).unwrap();
    assert_eq!((kt.art, kt.videos, kt.gesicherte), (Kartenart::Tesla, 3, 2));
    assert!(untersuchen(&leer).is_none());
    // finden() nimmt die echten Einhängepunkte des Rechners dazu (eine eingesteckte Karte zählt mit)
    let gefunden: Vec<PathBuf> = finden(&[v.clone(), leer.clone(), t.clone()]).into_iter().map(|k| k.pfad).collect();
    assert!(gefunden.contains(&v) && gefunden.contains(&t) && !gefunden.contains(&leer), "{gefunden:?}");
}

/// Dateinamen eines Ordners (ohne Unterordner gibt es keine).
fn namen(wurzel: &Path) -> Vec<String> {
    let mut v: Vec<String> = abbild(wurzel).keys().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    v.sort();
    v
}

#[test]
fn nur_gesicherte_kopieren_pruefen_und_karte_unveraendert() {
    let o = ordner("kopieren");
    let (karte, bib, ablage) = (o.0.join("karte"), o.0.join("bibliothek"), o.0.join("ablage"));
    viofo(&karte);
    tesla(&karte);
    let vorher = abbild(&karte);

    let opt = Optionen { ablage: Some(ablage.clone()), ..Optionen::default() };
    let plan = planen(&karte, &bib, &opt);
    assert_eq!(plan.ungesichert, 3, "zwei Viofo-Clips in Movie/ und Tesla RecentClips");
    assert_eq!(plan.kopien.len(), 5, "nur die gesicherten Videos – keine NMEA, Fotos, event.json, thumb.png");
    assert_eq!(plan.merken.len(), 5, "RO F/R, Parking und die Tesla-Ereignisse: {:?}", plan.merken);
    assert_eq!(plan.fotos.len(), 1, "Foto beim Sichern: nur die Zeit");

    let mut meldungen = 0;
    let b = ausfuehren(&plan, &AtomicBool::new(false), &mut |_| meldungen += 1);
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!(b.kopiert.len(), 5);
    assert_eq!(b.bytes, plan.bytes());
    assert!(meldungen >= 5);
    for k in &plan.kopien {
        assert_eq!(std::fs::read(&k.quelle).unwrap(), std::fs::read(&k.ziel).unwrap());
        assert_eq!(std::fs::metadata(&k.ziel).unwrap().modified().unwrap(), k.geaendert.unwrap());
    }
    // Im Zielordner nur die Videos, flach
    assert_eq!(
        namen(&bib),
        [
            "2026-11-28_23-59-30-front.mp4",
            "2026-11-29_00-00-30-front.mp4",
            "2026_1128_174306_0002F.MP4",
            "2026_1128_174306_0002R.MP4",
            "2026_1128_230000_0003P.MP4",
        ]
    );
    // Karte unverändert; Einordnung und Fotozeit in der Ablage
    assert_eq!(abbild(&karte), vorher);
    assert_eq!(dp_bibliothek::import_ablage::einordnungen(&ablage).len(), 5);
    assert_eq!(dp_bibliothek::import_ablage::fotos(&ablage).len(), 1);

    // Zweiter Lauf: alles schon da
    let zweit = planen(&karte, &bib, &opt);
    assert!(zweit.kopien.is_empty());
    assert_eq!(zweit.schon_da.len(), 5);

    // Alles kopieren: zusätzlich die ungesicherten
    let alles = planen(&karte, &bib, &Optionen { nur_gesicherte: false, ..opt.clone() });
    assert_eq!(alles.kopien.len(), 3);
    assert_eq!(alles.ungesichert, 0);

    // Die Bibliothek erkennt die Sicherung über die Ablage
    let lib = dp_bibliothek::einlesen(
        &bib,
        None,
        &dp_bibliothek::Optionen { telemetrie: false, import_ablage: Some(ablage), ..Default::default() },
        &mut |_, _| {},
    );
    assert_eq!(lib.clips.len(), 5);
    assert!(lib.clips.iter().all(|c| c.einordnung.sicherung != dc_format::ereignis::Sicherung::Ungesichert));
}

#[test]
fn abbruch_hinterlaesst_nichts_halbes() {
    let o = ordner("abbruch");
    let (karte, bib) = (o.0.join("karte"), o.0.join("bibliothek"));
    viofo(&karte);
    let plan = planen(&karte, &bib, &Optionen::default());
    let stopp = AtomicBool::new(false);
    // nach dem ersten Block der großen Datei abbrechen
    let b = ausfuehren(&plan, &stopp, &mut |f| {
        if f.bytes > 0 && f.bytes < f.bytes_gesamt {
            stopp.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    assert!(b.abgebrochen);
    let da = abbild(&bib);
    assert!(da.keys().all(|p| !p.to_string_lossy().ends_with(".teil")), "{da:?}");
    // Fortsetzen: Rest wird kopiert, Fertiges übersprungen
    let rest = planen(&karte, &bib, &Optionen::default());
    assert_eq!(rest.kopien.len() + rest.schon_da.len(), plan.kopien.len());
    let b2 = ausfuehren(&rest, &AtomicBool::new(false), &mut |_| {});
    assert!(b2.fehler.is_empty() && !b2.abgebrochen);
    assert!(planen(&karte, &bib, &Optionen::default()).kopien.is_empty());
}

#[test]
fn telemetrie_ungesicherter_aufnahmen_ohne_video() {
    let o = ordner("telemetrie");
    let (karte, bib) = (o.0.join("karte"), o.0.join("bibliothek"));
    let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tesla_h264.mp4");
    let kopie = |rel: &str| {
        let p = karte.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::copy(&clip, p).unwrap();
    };
    // ungesichert direkt vor der Sicherung, gesichert danach – eine Fahrt
    kopie("TeslaCam/RecentClips/2026-11-28_17-42-03-front.mp4");
    kopie("TeslaCam/RecentClips/2026-11-28_17-42-03-back.mp4");
    kopie("TeslaCam/SavedClips/2026-11-28_17-42-06/2026-11-28_17-42-06-front.mp4");
    let vorher = abbild(&karte);

    let ablage = o.0.join("ablage");
    let opt = Optionen { ablage: Some(ablage.clone()), ..Optionen::default() };
    let plan = planen(&karte, &bib, &opt);
    assert_eq!(plan.kopien.len(), 1, "nur das gesicherte Video");
    assert_eq!(plan.telemetrie.len(), 1, "Telemetrie nur aus der Front der ungesicherten Aufnahme");
    let b = ausfuehren(&plan, &AtomicBool::new(false), &mut |_| {});
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!((b.kopiert.len(), b.telemetrie), (1, 1));
    assert_eq!(abbild(&karte), vorher, "Karte unverändert");
    // im Zielordner nur das gesicherte Video; die Telemetrie der ungesicherten Aufnahme liegt in der Ablage
    assert_eq!(namen(&bib), ["2026-11-28_17-42-06-front.mp4"]);
    assert!(dp_bibliothek::import_ablage::telemetrie_pfad(&ablage, "2026-11-28_17-42-03-front.mp4").is_file());

    // Bibliothek: eine Fahrt, davon ein Teil nur Telemetrie; GPS reicht über beide
    let lib = dp_bibliothek::einlesen(
        &bib,
        None,
        &dp_bibliothek::Optionen { import_ablage: Some(ablage.clone()), import_telemetrie: true, ..Default::default() },
        &mut |_, _| {},
    );
    assert_eq!(lib.fahrten.len(), 1);
    let f = &lib.fahrten[0];
    let teile = &f.spuren.iter().find(|s| s.rolle == dc_heuristik::Rolle::Front).unwrap().teile;
    assert_eq!(teile.iter().map(|t| t.nur_telemetrie).collect::<Vec<_>>(), [true, false]);
    assert!(f.gps.first().unwrap().t_s < 1.0 && f.gps.last().unwrap().t_s > 3.0, "GPS über beide Teile");
    // zweiter Import: Telemetrie schon da
    assert!(planen(&karte, &bib, &opt).telemetrie.is_empty());
}

/// Bericht 2026-12-02: Aufnahmen, die nur am Schreibschutz als gesichert erkennbar sind, bleiben es in der
/// Bibliothek; ungesicherte ohne Telemetrie werden nach dem ersten Versuch nicht mehr angekündigt.
#[test]
fn schreibschutz_und_aufnahmen_ohne_telemetrie() {
    let o = ordner("schreibschutz");
    let (karte, bib) = (o.0.join("karte"), o.0.join("bibliothek"));
    // gesichert nur per Schreibschutz-Attribut
    datei(&karte, "DCIM/Movie/2026_1128_174206_0001F.MP4", 3000);
    let p = karte.join("DCIM/Movie/2026_1128_174206_0001F.MP4");
    let mut r = std::fs::metadata(&p).unwrap().permissions();
    r.set_readonly(true);
    std::fs::set_permissions(&p, r).unwrap();
    // ungesichert, ohne Telemetrie (kein echtes Video)
    datei(&karte, "DCIM/Movie/2026_1128_174306_0002F.MP4", 2000);
    let liste = o.0.join("cache/ohne-telemetrie.txt");
    let opt =
        Optionen { ohne_telemetrie: Some(liste.clone()), ablage: Some(o.0.join("ablage")), ..Optionen::default() };
    let plan = planen(&karte, &bib, &opt);
    assert_eq!((plan.kopien.len(), plan.telemetrie.len()), (1, 1));
    assert!(plan.kopien[0].schreibschutz);
    let b = ausfuehren(&plan, &AtomicBool::new(false), &mut |_| {});
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!((b.telemetrie, b.ohne_telemetrie), (0, 1));
    let ziel = &plan.kopien[0].ziel;
    assert!(std::fs::metadata(ziel).unwrap().permissions().readonly(), "Kopie trägt den Schreibschutz");
    // zweiter Plan: nichts mehr anzukündigen
    assert!(planen(&karte, &bib, &opt).telemetrie.is_empty());
    // aufräumen: Schreibschutz lösen, sonst lässt sich der Ordner nicht überall löschen
    for f in [p, ziel.clone()] {
        let mut r = std::fs::metadata(&f).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        r.set_readonly(false);
        std::fs::set_permissions(&f, r).unwrap();
    }
}

/// Gesicherte Videos löschen (L-2.12): nur Dateien aus Gesichert-Ordnern, deren Kopie in der Bibliothek liegt (auch
/// verschoben); Daueraufnahmen, Parkmodus, Fotos und alles, was von der Kopie abweicht, bleiben.
#[test]
fn gesicherte_videos_loeschen_nur_aus_gesichert_ordnern() {
    let o = ordner("leeren");
    let (karte, bib) = (o.0.join("karte"), o.0.join("bibliothek"));
    viofo(&karte);
    tesla(&karte);
    // gesicherte Viofo-Aufnahmen sind schreibgeschützt
    let ro = karte.join("DCIM/Movie/RO/2026_1128_174306_0002R.MP4");
    let mut r = std::fs::metadata(&ro).unwrap().permissions();
    r.set_readonly(true);
    std::fs::set_permissions(&ro, r).unwrap();

    // vor dem Import ist nichts zu löschen
    assert!(loeschbare(&karte, std::slice::from_ref(&bib)).is_empty());
    let plan = planen(&karte, &bib, &Optionen::default());
    assert!(ausfuehren(&plan, &AtomicBool::new(false), &mut |_| {}).fehler.is_empty());

    // eine Kopie in der Bibliothek woandershin verschieben: wird trotzdem gefunden
    let f = plan.kopien.iter().find(|k| k.quelle.ends_with("RO/2026_1128_174306_0002F.MP4")).unwrap();
    let verschoben = bib.join("Clips/Unfall/2026_1128_174306_0002F.MP4");
    std::fs::create_dir_all(verschoben.parent().unwrap()).unwrap();
    std::fs::rename(&f.ziel, &verschoben).unwrap();

    let weg = loeschbare(&karte, std::slice::from_ref(&bib));
    let namen: Vec<String> = weg.iter().map(|k| k.quelle.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(weg.len(), 4, "nur Videos – Beifang wurde nicht kopiert: {namen:?}");
    assert!(weg.iter().any(|k| k.ziel == verschoben));
    assert!(!namen.iter().any(|n| n.contains("0003P") || n.ends_with(".JPG")), "kein Parkmodus, keine Fotos");
    // eine Kopie in der Bibliothek verfälschen (gleiche Größe): das Original muss bleiben
    let falsch = weg.iter().find(|k| k.quelle.ends_with("2026-11-29_00-00-30-front.mp4")).unwrap();
    let mut inhalt = std::fs::read(&falsch.ziel).unwrap();
    inhalt[0] ^= 0xff;
    std::fs::write(&falsch.ziel, inhalt).unwrap();

    let mut meldungen = 0;
    let b = leeren(&karte, &weg, &AtomicBool::new(false), &mut |_, _| meldungen += 1);
    assert!(meldungen > 0 && !b.abgebrochen);
    assert_eq!(b.dateien.len(), 3, "{:?}", b.fehler);
    assert_eq!(b.fehler.len(), 1);
    assert!(b.fehler[0].0.ends_with("2026-11-29_00-00-30-front.mp4"));

    let mut rest: Vec<String> = abbild(&karte).keys().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
    let mut erwartet = vec![
        "DCIM/Movie/2026_1128_174206_0001F.MP4",
        "DCIM/Movie/2026_1128_174206_0001R.MP4",
        "DCIM/Movie/Parking/2026_1128_230000_0003P.MP4",
        "DCIM/Movie/RO/2026_1128_174306_0002F.NMEA",
        "DCIM/Photo/2026_1128_174400_0004F.JPG",
        "TeslaCam/RecentClips/2026-11-28_17-40-00-front.mp4",
        "TeslaCam/SavedClips/2026-11-28_23-59-30/2026-11-29_00-00-30-front.mp4",
        "TeslaCam/SavedClips/2026-11-28_23-59-30/event.json",
        "TeslaCam/SavedClips/2026-11-28_23-59-30/thumb.png",
    ];
    erwartet.sort();
    rest.sort();
    assert_eq!(rest, erwartet);
    assert!(karte.join("DCIM/Movie/RO").is_dir(), "Kameraordner bleiben");

    // ohne den Tesla-Fehler: auch das letzte Video geht; ohne Kopie bleiben event.json und thumb.png
    std::fs::write(&falsch.ziel, std::fs::read(&falsch.quelle).unwrap()).unwrap();
    let b = leeren(&karte, &loeschbare(&karte, std::slice::from_ref(&bib)), &AtomicBool::new(false), &mut |_, _| {});
    assert_eq!((b.dateien.len(), b.fehler.len()), (1, 0), "{:?}", b.fehler);
    assert!(karte.join("TeslaCam/SavedClips/2026-11-28_23-59-30/event.json").is_file());
}

/// Begleitdateien auf die Karte (Opt-in): nur neben Videos mit Telemetrie, nur wo noch keine liegt.
#[test]
fn begleitdateien_auf_die_karte() {
    let o = ordner("begleit");
    let karte = o.0.join("karte");
    let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/novatek_a119s.mp4");
    let ziel = karte.join("DCIM/Movie/2026_1128_174206_0001F.MP4");
    std::fs::create_dir_all(ziel.parent().unwrap()).unwrap();
    std::fs::copy(&clip, &ziel).unwrap();
    datei(&karte, "DCIM/Movie/2026_1128_174306_0002F.MP4", 500); // ohne Telemetrie
    datei(&karte, "DCIM/Movie/2026_1128_174206_0001R.MP4", 500); // Heck: keine Telemetrie erwartet
    let offen = ohne_begleitdatei(&karte);
    assert_eq!(offen.len(), 2, "{offen:?}");
    let b = begleitdateien_schreiben(&offen, &AtomicBool::new(false), &mut |_, _| {});
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!((b.dateien.len(), b.uebersprungen), (1, 1));
    let geschrieben = karte.join("DCIM/Movie/2026_1128_174206_0001F.MP4.gps.json");
    assert!(std::fs::read_to_string(&geschrieben).unwrap().contains("points"));
    // zweiter Lauf: nur noch das Video ohne Telemetrie
    assert_eq!(ohne_begleitdatei(&karte).len(), 1);
}

#[test]
fn flach_mit_ablage_ohne_ueberschreiben_und_danach_loeschen() {
    let o = ordner("flach");
    let (karte, bib, ablage) = (o.0.join("karte"), o.0.join("Ungesichtet"), o.0.join("ablage"));
    viofo(&karte);
    tesla(&karte);
    // In „Ungesichtet“ liegt schon eine andere Datei mit dem Namen einer gesicherten Aufnahme
    datei(&bib, "2026_1128_174306_0002R.MP4", 77);
    let fremd = std::fs::read(bib.join("2026_1128_174306_0002R.MP4")).unwrap();

    let opt = Optionen { ablage: Some(ablage.clone()), ..Optionen::default() };
    let plan = planen(&karte, &bib, &opt);
    let ziele: Vec<String> =
        plan.kopien.iter().map(|k| k.ziel.strip_prefix(&bib).unwrap().to_string_lossy().replace('\\', "/")).collect();
    for erwartet in [
        "2026_1128_174306_0002F.MP4",
        // nicht überschrieben: eigener Name
        "2026_1128_174306_0002R_2.MP4",
        "2026_1128_230000_0003P.MP4",
        // auch Tesla flach
        "2026-11-29_00-00-30-front.mp4",
    ] {
        assert!(ziele.iter().any(|z| z == erwartet), "{erwartet} fehlt in {ziele:#?}");
    }
    assert!(!ziele.iter().any(|z| z.contains('/')), "{ziele:#?}");

    let mut schritte = Vec::new();
    let b = ausfuehren(&plan, &AtomicBool::new(false), &mut |f| {
        if schritte.last() != Some(&f.schritt) {
            schritte.push(f.schritt);
        }
        assert!((0.0..=1.0).contains(&f.anteil()));
    });
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!(schritte.first(), Some(&Schritt::Kopieren));
    assert_eq!(schritte.last(), Some(&Schritt::Fertig));
    assert_eq!(std::fs::read(bib.join("2026_1128_174306_0002R.MP4")).unwrap(), fremd, "fremde Datei unverändert");
    assert!(namen(&bib).iter().all(|n| n.to_lowercase().ends_with(".mp4")), "nur Videos: {:?}", namen(&bib));

    // Die Bibliothek ordnet die flachen Kopien wie auf der Karte ein (die fremde Datei nicht)
    let lib = dp_bibliothek::einlesen(
        &bib,
        None,
        &dp_bibliothek::Optionen { telemetrie: false, import_ablage: Some(ablage.clone()), ..Default::default() },
        &mut |_, _| {},
    );
    use dc_format::ereignis::Sicherung;
    let sicherung = |n: &str| lib.clips.iter().find(|c| c.name == n).map(|c| c.einordnung.sicherung);
    assert_eq!(sicherung("2026_1128_174306_0002F.MP4"), Some(Sicherung::Gesichert));
    assert_eq!(sicherung("2026_1128_174306_0002R_2.MP4"), Some(Sicherung::Gesichert));
    assert_eq!(sicherung("2026_1128_230000_0003P.MP4"), Some(Sicherung::Parkmodus));
    assert_eq!(sicherung("2026-11-29_00-00-30-front.mp4"), Some(Sicherung::Gesichert));
    assert_eq!(sicherung("2026_1128_174306_0002R.MP4"), Some(Sicherung::Ungesichert));

    // Zweiter Lauf: alles schon da, auch unter dem eigenen Namen
    let zweit = planen(&karte, &bib, &opt);
    assert!(zweit.kopien.is_empty(), "{:#?}", zweit.kopien);

    // Nach dem Import: genau das Importierte von der Karte löschen
    let k = leeren(&karte, &zweit.schon_da, &AtomicBool::new(false), &mut |_, _| {});
    assert!(k.fehler.is_empty(), "{:?}", k.fehler);
    assert!(!karte.join("DCIM/Movie/RO/2026_1128_174306_0002R.MP4").exists());
    assert!(!karte.join("DCIM/Movie/Parking/2026_1128_230000_0003P.MP4").exists());
    assert!(karte.join("DCIM/Movie/2026_1128_174206_0001F.MP4").exists(), "Ungesichertes bleibt");
}

/// Testclip ohne eigene Telemetrie: der Novatek-Clip mit unkenntlich gemachten GPS-Blöcken.
fn clip_ohne_telemetrie() -> Vec<u8> {
    let mut d = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/novatek_a119s.mp4")).unwrap();
    let marke = b"freeGPS";
    let mut i = 0;
    while i + marke.len() <= d.len() {
        if &d[i..i + marke.len()] == marke {
            d[i..i + marke.len()].copy_from_slice(b"xxxxxxx");
        }
        i += 1;
    }
    d
}

#[test]
fn siebzigmai_protokoll_als_begleitdatei() {
    // 70mai: GPS nur im Protokoll der Karte – gesicherte Videos bekommen ihre Begleitdatei in der Bibliothek
    let o = ordner("70mai");
    let (karte, bib) = (o.0.join("karte"), o.0.join("bibliothek"));
    let clip = clip_ohne_telemetrie();
    for rel in ["Event/Front/EV20260314-092655-000002F.MP4", "Normal/Front/NO20260314-092555-000001F.MP4"] {
        let p = karte.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &clip).unwrap();
    }
    let mut protokoll = String::from("$V02\n");
    for (i, k) in ["092555-000001", "092655-000002"].iter().enumerate() {
        for s in 0..10 {
            let t = 1_700_000_000 + i * 60 + s;
            protokoll += &format!(
                "{t},A,48.{:06}, 11.500000,9000,1388,0,100,0,NO20260314-{k}F.MP4,0,0,0\n",
                100_000 + i * 1000 + s * 10
            );
        }
    }
    std::fs::write(karte.join("GPSData000001.txt"), protokoll).unwrap();
    let vorher = abbild(&karte);
    let ablage = o.0.join("ablage");
    let plan = planen(&karte, &bib, &Optionen { ablage: Some(ablage.clone()), ..Optionen::default() });
    assert_eq!(plan.kopien.len(), 1, "nur das gesicherte Video");
    assert_eq!(plan.telemetrie.len(), 2, "Telemetrie beider aus dem Protokoll (die ungesicherte ohne Video)");
    let b = ausfuehren(&plan, &AtomicBool::new(false), &mut |_| {});
    assert!(b.fehler.is_empty(), "{:?}", b.fehler);
    assert_eq!(b.telemetrie, 2);
    assert_eq!(abbild(&karte), vorher, "Karte unverändert");
    assert_eq!(namen(&bib), ["EV20260314-092655-000002F.MP4"], "nur das Video, keine Begleitdatei daneben");
    let inhalt = dp_bibliothek::inhalt(&bib.join("EV20260314-092655-000002F.MP4")).unwrap();
    let begleit = dp_bibliothek::import_ablage::begleit_pfad(&ablage, inhalt);
    let d = dc_begleit::Begleitdatei::lesen(&std::fs::read_to_string(&begleit).unwrap()).unwrap();
    assert_eq!((d.quelle.as_deref(), d.points.len()), (Some("70mai"), 10));
    // Die Bibliothek nimmt das GPS aus der Ablage
    let lib = dp_bibliothek::einlesen(
        &bib,
        None,
        &dp_bibliothek::Optionen { import_ablage: Some(ablage), ..Default::default() },
        &mut |_, _| {},
    );
    let c = lib.clips.iter().find(|c| c.name == "EV20260314-092655-000002F.MP4").unwrap();
    assert_eq!(c.analyse.spur.as_ref().map(|s| s.punkte.len()), Some(10), "GPS aus der Ablage");
}
