//! Ein kurzer Export aus Testbildern wird geschrieben und wieder gelesen.
#![cfg(feature = "ffmpeg")]

use dp_export::{Auftrag, Lage, Lauf, Leinwand, QuellenAuftrag, Rechteck, Stand, exportieren, raster};
use dp_wiedergabe::ffmpeg::FfmpegDekoder;
use dp_wiedergabe::{Dekoder, Testbild};
use std::path::PathBuf;

fn ziel(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dp-export-test-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn auftrag(ziel: PathBuf, sekunden: f64) -> Auftrag {
    let plaetze = raster(2, 320, 120, 4.0);
    let quellen = [[250, 40, 40], [40, 40, 250]]
        .into_iter()
        .zip(plaetze)
        .map(|(farbe, platz)| QuellenAuftrag {
            fabrik: Box::new(move || Ok(Box::new(Testbild::neu(160, 90, 30.0, 10.0, farbe)) as Box<dyn Dekoder>)),
            platz,
            lage: Lage::default(),
            versatz_s: 0.0,
            verpixeln: None,
        })
        .collect();
    Auftrag {
        ziel,
        breite: 320,
        hoehe: 120,
        bilder_je_s: 10.0,
        von_s: 1.0,
        bis_s: 1.0 + sekunden,
        qualitaet: 60,
        quellen,
        einblendung: Some(Box::new(|l: &mut Leinwand, t: f64| {
            l.rechteck(Rechteck::neu(0.0, 90.0, 320.0, 30.0), [0, 0, 0, 160]);
            l.text_mit_schatten(6.0, 94.0, &format!("{t:.1} s"), 20.0, [255, 255, 255, 255]);
        })),
        ton: Vec::new(),
    }
}

#[test]
fn testbilder_als_mp4() {
    let pfad = ziel("zwei.mp4");
    let e = exportieren(auftrag(pfad.clone(), 2.0), &mut |_| true).unwrap();
    assert_eq!(e.bilder, 20);
    assert!(!e.kodierer.is_empty());
    let mut d = FfmpegDekoder::oeffnen(&pfad, None).unwrap();
    let info = d.info();
    assert_eq!((info.breite, info.hoehe), (320, 120));
    assert!((info.dauer_s - 2.0).abs() < 0.15, "{info:?}");
    let mut n = 0;
    let mut erstes = None;
    while let Some(b) = d.naechstes().unwrap() {
        erstes.get_or_insert(b);
        n += 1;
    }
    assert_eq!(n, 20);
    // links rötlich, rechts bläulich
    let b = erstes.unwrap();
    let px = |x: usize, y: usize| &b.rgba[(y * 320 + x) * 4..(y * 320 + x) * 4 + 3];
    let (l, r) = (px(70, 75), px(250, 75));
    assert!(l[0] > l[2] && r[2] > r[0], "{l:?} {r:?}");
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn abbrechen_laesst_nichts_liegen() {
    let pfad = ziel("abbruch.mp4");
    let r = exportieren(auftrag(pfad.clone(), 5.0), &mut |x| x < 0.3);
    assert_eq!(r.unwrap_err().0, "abgebrochen");
    assert!(!pfad.exists());
    let teil = PathBuf::from(format!("{}.teil", pfad.display()));
    assert!(!teil.exists());
}

#[test]
fn lauf_im_hintergrund() {
    let pfad = ziel("lauf.mp4");
    let lauf = Lauf::starten(auftrag(pfad.clone(), 1.0));
    let start = std::time::Instant::now();
    loop {
        match lauf.stand() {
            (_, Stand::Laeuft) => {
                assert!(start.elapsed().as_secs() < 60);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            (a, Stand::Fertig(e)) => {
                assert_eq!(a, 1.0);
                assert_eq!(e.bilder, 10);
                break;
            }
            s => panic!("{s:?}"),
        }
    }
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn mpeg4_als_rueckfall() {
    use dp_export::Kodierer;
    let pfad = ziel("mpeg4.mp4");
    let mut k = Kodierer::neu_mit(&pfad, 64, 48, 25.0, 50, &["gibt-es-nicht", "mpeg4"], false).unwrap();
    assert_eq!(k.name(), "mpeg4");
    let mut l = Leinwand::neu(64, 48);
    for i in 0..25 {
        l.fuellen([i * 10, 100, 200, 255]);
        k.bild(&l).unwrap();
    }
    assert_eq!(k.abschliessen().unwrap(), 25);
    let mut d = FfmpegDekoder::oeffnen(&pfad, None).unwrap();
    let mut n = 0;
    while d.naechstes().unwrap().is_some() {
        n += 1;
    }
    assert_eq!(n, 25);
    assert!(Kodierer::neu_mit(&pfad, 64, 48, 25.0, 50, &["gibt-es-nicht"], false).is_err());
    let _ = std::fs::remove_file(&pfad);
}

#[test]
fn zeitstempel_bleiben_erhalten() {
    use dp_export::Kodierer;
    let pfad = ziel("zeiten.mp4");
    let mut k = Kodierer::neu(&pfad, 64, 48, 10.0, 50).unwrap();
    let l = Leinwand::neu(64, 48);
    // Lücke nach dem dritten Bild (0,3 s fehlen), dann ein zu früher Zeitstempel
    for z in [0.0, 0.1, 0.2, 0.6, 0.7, 0.65, 0.9] {
        k.bild_zu(&l, Some(z)).unwrap();
    }
    k.abschliessen().unwrap();
    let mut d = FfmpegDekoder::oeffnen(&pfad, None).unwrap();
    let mut zeiten = Vec::new();
    while let Some(b) = d.naechstes().unwrap() {
        zeiten.push((b.zeit_s * 10.0).round() as i64);
    }
    assert_eq!(zeiten, [0, 1, 2, 6, 7, 8, 9]);
    let _ = std::fs::remove_file(&pfad);
}

/// Ton: zwei „Aufnahmen“ mit Sinuston und Lücke dazwischen; der Export hat eine Tonspur über die ganze Länge, in der
/// Lücke Stille, sonst Ton.
#[test]
fn ton_mit_luecke() {
    use dp_export::{Kodierer, TON_RATE};
    use dp_wiedergabe::tondatei::TonDatei;
    let aufnahme = |name: &str| {
        let p = ziel(name);
        let mut k = Kodierer::mit_ton(&p, 64, 48, 10.0, 30).unwrap();
        let l = Leinwand::neu(64, 48);
        for _ in 0..20 {
            k.bild(&l).unwrap();
        }
        // 2 s Sinus 440 Hz, Stereo
        let proben: Vec<f32> = (0..2 * TON_RATE as usize)
            .flat_map(|i| {
                let v = (i as f32 * 440.0 * std::f32::consts::TAU / TON_RATE as f32).sin() * 0.5;
                [v, v]
            })
            .collect();
        k.ton(&proben).unwrap();
        k.abschliessen().unwrap();
        p
    };
    let (a, b) = (aufnahme("ton_a.mp4"), aufnahme("ton_b.mp4"));
    let pfad = ziel("ton_export.mp4");
    let mut auftrag = auftrag(pfad.clone(), 4.0);
    auftrag.von_s = 1.0;
    auftrag.bis_s = 5.0;
    // a: 0–2 s, Lücke 2–3 s, b: 3–5 s
    auftrag.ton = vec![(a.clone(), 0.0, 2.0), (b.clone(), 3.0, 2.0)];
    exportieren(auftrag, &mut |_| true).unwrap();

    let mut t = TonDatei::oeffnen(&pfad, TON_RATE, 2).unwrap().expect("Tonspur");
    let mut alle = Vec::new();
    while let Some((_, p)) = t.naechstes().unwrap() {
        alle.extend(p);
    }
    let sekunden = alle.len() as f64 / 2.0 / f64::from(TON_RATE);
    assert!((sekunden - 4.0).abs() < 0.1, "{sekunden}");
    // Lautstärke je halbe Sekunde (Export beginnt bei 1 s): 1–2 laut, 2–3 still, 3–5 laut
    let pegel = |von: f64| {
        let i = (von * f64::from(TON_RATE)) as usize * 2;
        let n = (0.25 * f64::from(TON_RATE)) as usize * 2;
        (alle[i..i + n].iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt()
    };
    assert!(pegel(0.25) > 0.2, "{}", pegel(0.25));
    assert!(pegel(1.4) < 0.02, "{}", pegel(1.4));
    assert!(pegel(2.5) > 0.2, "{}", pegel(2.5));
    for p in [a, b, pfad] {
        let _ = std::fs::remove_file(p);
    }
}
