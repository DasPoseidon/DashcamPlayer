//! Spike S6: Zuschnitt über libav gegen die ffmpeg-Kommandozeile, paketgenau über `framecrc`
//! (Zeitstempel, Dauer, Größe und Prüfsumme jedes Pakets aller Ströme).
//!
//! Braucht das Programm `ffmpeg` (mit libx264/AAC) zum Erzeugen der Testclips und für die Referenz. Fehlt es,
//! wird der Test übersprungen – außer `DP_VERGLEICH_PFLICHT` ist gesetzt (CI).

use dc_schnitt::{ausschnitte, schnitt_args};
use dp_schnitt::{Teil, schneiden};
use std::path::{Path, PathBuf};
use std::process::Command;

fn ffmpeg(args: &[&str]) -> Result<Vec<u8>, String> {
    let aus = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-y"])
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !aus.status.success() {
        return Err(format!("ffmpeg {args:?}: {}", String::from_utf8_lossy(&aus.stderr)));
    }
    Ok(aus.stdout)
}

fn ffmpeg_da() -> bool {
    let da = Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success());
    if !da {
        assert!(std::env::var_os("DP_VERGLEICH_PFLICHT").is_none(), "ffmpeg fehlt, Vergleich ist aber Pflicht");
        eprintln!("ffmpeg fehlt – Vergleich übersprungen");
    }
    da
}

fn encoder_da(name: &str) -> bool {
    ffmpeg(&["-encoders"]).is_ok_and(|o| String::from_utf8_lossy(&o).contains(name))
}

/// Paketliste aller Ströme (ohne Kopfzeilen mit der Programmversion).
fn framecrc(p: &Path) -> String {
    let o = ffmpeg(&["-i", p.to_str().unwrap(), "-map", "0", "-c", "copy", "-f", "framecrc", "-"]).unwrap();
    String::from_utf8_lossy(&o).lines().filter(|l| !l.starts_with("#software")).collect::<Vec<_>>().join("\n")
}

struct Ordner(PathBuf);
impl Drop for Ordner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ordner(name: &str) -> Ordner {
    let p = std::env::temp_dir().join(format!("dp-schnitt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    Ordner(p)
}

fn dauer(p: &Path) -> f64 {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(p)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().parse().unwrap()
}

/// Referenz wie der bewährte Ablauf: je Teil schneiden (ganze MP4 direkt), dann über concat zusammenfügen.
fn referenz(teile: &[Teil], ziel: &Path, dir: &Path) {
    let mut liste = String::new();
    for (i, t) in teile.iter().enumerate() {
        let ext = t.pfad.extension().unwrap().to_str().unwrap().to_ascii_lowercase();
        let pfad = t.pfad.to_str().unwrap();
        if teile.len() > 1 && t.ganz && ext == "mp4" {
            liste.push_str(&format!("file '{pfad}'\n"));
            continue;
        }
        let aus = if teile.len() == 1 { ziel.to_path_buf() } else { dir.join(format!("ref{i}.mp4")) };
        let mut a: Vec<String> = Vec::new();
        if t.ganz {
            a.extend(["-i".into(), pfad.into()]);
        } else {
            let z = schnitt_args(t.in_s, t.out_s, t.dauer_s, &ext);
            a.extend(z.vor);
            a.extend(["-i".into(), pfad.into()]);
            a.extend(z.nach);
        }
        a.extend(["-c", "copy", "-avoid_negative_ts", "make_zero"].map(String::from));
        if t.ganz {
            a.truncate(a.len() - 2);
        }
        a.push(aus.to_str().unwrap().into());
        ffmpeg(&a.iter().map(String::as_str).collect::<Vec<_>>()).unwrap();
        liste.push_str(&format!("file '{}'\n", aus.display()));
    }
    if teile.len() > 1 {
        let l = dir.join("ref.txt");
        std::fs::write(&l, liste).unwrap();
        ffmpeg(&["-f", "concat", "-safe", "0", "-i", l.to_str().unwrap(), "-c", "copy", ziel.to_str().unwrap()])
            .unwrap();
    }
}

fn vergleichen(fall: &str, teile: &[Teil], dir: &Path) {
    let ref_ziel = dir.join(format!("{fall}-ref.mp4"));
    let ziel = dir.join(format!("{fall}-dp.mp4"));
    referenz(teile, &ref_ziel, dir);
    let e = schneiden(teile, &ziel, &mut |_| {}).unwrap_or_else(|f| panic!("{fall}: {f}"));
    let (r, d) = (framecrc(&ref_ziel), framecrc(&ziel));
    if r != d {
        let unterschied: Vec<String> = r
            .lines()
            .zip(d.lines())
            .filter(|(a, b)| a != b)
            .take(6)
            .map(|(a, b)| format!("  ref: {a}\n  dp:  {b}"))
            .collect();
        panic!(
            "{fall}: framecrc weicht ab ({} vs. {} Zeilen)\n{}",
            r.lines().count(),
            d.lines().count(),
            unterschied.join("\n")
        );
    }
    assert!(e.zu_kurz.is_empty(), "{fall}: {:?}", e.zu_kurz);
    assert!(e.laenge_s > 0.0);
    // Keine Zwischendateien übrig
    let rest: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|x| x.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(rest.is_empty(), "{fall}: Zwischendateien übrig");
    eprintln!(
        "{fall}: gleich ({} Pakete, Beginn {:.3} s, Länge {:.3} s)",
        d.lines().filter(|l| !l.starts_with('#')).count(),
        e.start_s,
        e.laenge_s
    );
}

fn teil(p: &Path, in_s: f64, out_s: f64) -> Teil {
    let d = dauer(p);
    Teil { pfad: p.to_path_buf(), in_s, out_s, dauer_s: Some(d), ganz: false }
}

/// Teile wie der Player sie für einen Ausschnitt `[von, bis]` über mehrere Dateien bildet.
fn ueber_dateien(dateien: &[PathBuf], von: f64, bis: f64) -> Vec<Teil> {
    let dauern: Vec<f64> = dateien.iter().map(|p| dauer(p)).collect();
    ausschnitte(&dauern, von, bis, 0.05)
        .into_iter()
        .map(|a| Teil {
            pfad: dateien[a.datei].clone(),
            in_s: a.in_s,
            out_s: a.out_s,
            dauer_s: Some(dauern[a.datei]),
            ganz: a.ganz,
        })
        .collect()
}

#[test]
fn wie_die_kommandozeile() {
    if !ffmpeg_da() {
        return;
    }
    let o = ordner("vergleich");
    let dir = &o.0;
    let clip = |name: &str, quelle: &str, extra: &[&str]| -> PathBuf {
        let p = dir.join(name);
        let mut a =
            vec!["-f", "lavfi", "-i", quelle, "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "6"];
        a.extend_from_slice(extra);
        a.push(p.to_str().unwrap());
        ffmpeg(&a).unwrap();
        p
    };
    let h264 = [
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "15",
        "-bf",
        "2",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "64k",
    ];
    let a = clip("a.mp4", "testsrc2=size=320x240:rate=30", &h264);
    let b = clip("b.mp4", "testsrc=size=320x240:rate=30", &h264);
    let ts = clip("c.ts", "testsrc2=size=320x240:rate=30", &h264);

    vergleichen("mitte", &[teil(&a, 1.3, 3.7)], dir);
    vergleichen("bis-ende", &[teil(&a, 2.2, 6.0)], dir);
    vergleichen("ab-anfang", &[teil(&a, 0.0, 2.0)], dir);
    vergleichen("ts-vorlauf", &[teil(&ts, 4.1, 5.0)], dir);
    vergleichen("ueber-grenze", &ueber_dateien(&[a.clone(), b.clone()], 4.2, 8.1), dir);
    vergleichen("drei-dateien", &ueber_dateien(&[a.clone(), b.clone(), a.clone()], 3.0, 15.0), dir);
    // Wie bei echten Dashcam-Dateien (Bericht 2026-12-02): jede Datei mit leicht anderen Codec-Parametern
    // (hier andere Zahl an Referenzbildern → anderes SPS)
    let mut h264_anders = h264.to_vec();
    h264_anders.extend(["-x264-params", "ref=3"]);
    let d = clip("d.mp4", "testsrc=size=320x240:rate=30", &h264_anders);
    vergleichen("andere-parameter", &ueber_dateien(&[a.clone(), d.clone()], 4.2, 8.1), dir);

    let tesla = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tesla_h264.mp4");
    vergleichen("tesla", &[teil(&tesla, 1.5, 2.2)], dir);

    if encoder_da("libx265") {
        let h = clip(
            "h.mp4",
            "testsrc2=size=320x240:rate=25",
            &[
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-x265-params",
                "keyint=12:bframes=3:log-level=error",
                "-tag:v",
                "hvc1",
                "-an",
            ],
        );
        vergleichen("hevc", &[teil(&h, 2.5, 4.0)], dir);
    } else {
        eprintln!("libx265 fehlt – HEVC-Fall übersprungen");
    }
}

#[test]
fn ziel_wird_nicht_ueberschrieben() {
    if !ffmpeg_da() {
        return;
    }
    let o = ordner("vorhanden");
    let ziel = o.0.join("da.mp4");
    std::fs::write(&ziel, b"x").unwrap();
    let tesla = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdaten/tesla_h264.mp4");
    let e =
        schneiden(&[Teil { pfad: tesla, in_s: 0.0, out_s: 1.0, dauer_s: Some(3.0), ganz: false }], &ziel, &mut |_| {});
    assert!(e.is_err());
    assert_eq!(std::fs::read(&ziel).unwrap(), b"x");
}

/// Ton-Pakete, die zufällig mit dem ADTS-Muster (0xFFF…) beginnen: Der Muxer schaltete sonst einen Umwandler ein, und
/// der Schnitt scheiterte mit „Invalid data found“. Ein paar so beginnende Pakete am Schnittbeginn werden ausgelassen.
#[test]
fn ton_mit_adts_muster_am_schnittbeginn() {
    if !ffmpeg_da() || !encoder_da("libx264") {
        return;
    }
    let o = ordner("adts");
    let roh = o.0.join("roh.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=160x120:rate=30",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=16000",
        "-t",
        "4",
        "-c:v",
        "libx264",
        "-g",
        "15",
        "-c:a",
        "aac",
        "-ac",
        "1",
        roh.to_str().unwrap(),
    ])
    .unwrap();
    let pakete = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a", "-show_entries", "packet=pts_time,pos", "-of", "csv=p=0"])
        .arg(&roh)
        .output()
        .unwrap();
    let mut daten = std::fs::read(&roh).unwrap();
    let mut gepatcht = 0;
    for z in String::from_utf8_lossy(&pakete.stdout).lines() {
        let mut f = z.split(',');
        let (Some(t), Some(pos)) =
            (f.next().and_then(|t| t.parse::<f64>().ok()), f.next().and_then(|p| p.parse::<usize>().ok()))
        else {
            continue;
        };
        if (1.85..2.0).contains(&t) {
            daten[pos] = 0xFF;
            daten[pos + 1] = 0xF1;
            gepatcht += 1;
        }
    }
    assert!(gepatcht > 0);
    let quelle = o.0.join("adts.mp4");
    std::fs::write(&quelle, daten).unwrap();
    let ziel = o.0.join("schnitt.mp4");
    let e = schneiden(&[teil(&quelle, 2.0, 3.0)], &ziel, &mut |_| {}).expect("Schnitt");
    assert!(e.ausgelassen > 0 && e.ausgelassen <= gepatcht, "{}", e.ausgelassen);
    assert!(dauer(&ziel) > 0.9);
}

/// Leeres Tonpaket am Schnittbeginn (wie am Anfang von 70mai-Ereignisaufnahmen): Der MP4-Muxer lehnte es mit
/// „Invalid data found“ ab, und der ganze Schnitt scheiterte. Leere Pakete werden jetzt übergangen.
#[test]
fn leeres_tonpaket_am_schnittbeginn() {
    if !ffmpeg_da() || !encoder_da("libx264") {
        return;
    }
    let o = ordner("leer");
    let roh = o.0.join("roh.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=160x120:rate=30",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=16000",
        "-t",
        "4",
        "-c:v",
        "libx264",
        "-g",
        "15",
        "-c:a",
        "aac",
        "-ac",
        "1",
        roh.to_str().unwrap(),
    ])
    .unwrap();
    let zeiten = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a", "-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(&roh)
        .output()
        .unwrap();
    let k = String::from_utf8_lossy(&zeiten.stdout)
        .lines()
        .position(|z| z.trim().parse::<f64>().is_ok_and(|t| t >= 1.9))
        .unwrap();
    // Größe dieses Tonpakets in der Tabelle `stsz` der Tonspur auf 0 setzen
    let mut daten = std::fs::read(&roh).unwrap();
    let finden = |d: &[u8], was: &[u8], ab: usize| d[ab..].windows(was.len()).position(|w| w == was).map(|p| p + ab);
    let soun = finden(&daten, b"soun", 0).unwrap();
    let stsz = finden(&daten, b"stsz", soun).unwrap();
    let eintrag = stsz + 4 + 4 + 4 + 4 + 4 * k;
    daten[eintrag..eintrag + 4].copy_from_slice(&0u32.to_be_bytes());
    let quelle = o.0.join("leer.mp4");
    std::fs::write(&quelle, daten).unwrap();
    let ziel = o.0.join("schnitt.mp4");
    let e = schneiden(&[teil(&quelle, 2.0, 3.0)], &ziel, &mut |_| {}).expect("Schnitt");
    assert_eq!(e.ausgelassen, 0);
    assert!(dauer(&ziel) > 0.9);
}
