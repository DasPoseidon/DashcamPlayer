//! Senden an ein HTTP-Ziel (`multipart/form-data`). Die Videodatei wird gestreamt (nicht in den Speicher geladen),
//! mit Fortschritt und Abbrechen. Nur auf ausdrücklichen Aufruf (L-14.8).

use crate::kanal::{Kanal, Ziel, vorlage_fuellen};
use crate::pruefen::Einsendung;
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fortschritt {
    pub bytes: u64,
    pub gesamt: u64,
}

/// Antwort des Kanals.
#[derive(Debug, Clone, PartialEq)]
pub struct Quittung {
    pub status: u16,
    /// Antworttext, gekürzt (z. B. eine Eingangsnummer).
    pub text: String,
}

/// Zählt gelesene Bytes, meldet Fortschritt, bricht auf Wunsch ab.
struct Zaehler<'a, R> {
    innen: R,
    bytes: u64,
    gesamt: u64,
    abbrechen: &'a AtomicBool,
    fortschritt: &'a mut dyn FnMut(Fortschritt),
}

impl<R: Read> Read for Zaehler<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.abbrechen.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("abgebrochen"));
        }
        let n = self.innen.read(buf)?;
        self.bytes += n as u64;
        (self.fortschritt)(Fortschritt { bytes: self.bytes, gesamt: self.gesamt });
        Ok(n)
    }
}

fn medientyp(p: &std::path::Path) -> &'static str {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("mkv") => "video/x-matroska",
        Some("ts") => "video/mp2t",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

fn dateiname(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().replace('"', "'")).unwrap_or_else(|| "datei".into())
}

/// Senden. Fehler (Netz, Abbruch, HTTP-Status außerhalb 2xx) als Text.
pub fn senden(
    k: &Kanal,
    e: &Einsendung,
    user_agent: &str,
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(Fortschritt),
) -> Result<Quittung, String> {
    let Ziel::Http { url, felder, datei_feld, begleitdatei_feld } = &k.ziel else {
        return Err("Dieser Kanal sendet nicht über HTTP".into());
    };
    let grenze = format!("dashcamplayer-{:016x}", crate::gemerkt::jetzt().wrapping_mul(0x9e37_79b9_7f4a_7c15));
    // Kopf: Textfelder, dann der Kopf des Videos
    let mut kopf = String::new();
    for (name, vorlage) in felder {
        kopf.push_str(&format!(
            "--{grenze}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{}\r\n",
            vorlage_fuellen(vorlage, &e.werte)
        ));
    }
    kopf.push_str(&format!(
        "--{grenze}\r\nContent-Disposition: form-data; name=\"{datei_feld}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
        dateiname(&e.video),
        medientyp(&e.video)
    ));
    let video = std::fs::File::open(&e.video).map_err(|f| format!("{}: {f}", e.video.display()))?;
    let video_len = video.metadata().map_err(|f| f.to_string())?.len();
    // Begleitdatei (klein: ganz lesen)
    let mut mitte = String::from("\r\n");
    if let (true, Some(feld), Some(b)) = (k.telemetrie, begleitdatei_feld, &e.begleitdatei)
        && let Ok(inhalt) = std::fs::read_to_string(b)
    {
        mitte.push_str(&format!(
            "--{grenze}\r\nContent-Disposition: form-data; name=\"{feld}\"; filename=\"{}\"\r\nContent-Type: application/json\r\n\r\n{inhalt}\r\n",
            dateiname(b)
        ));
    }
    let ende = format!("--{grenze}--\r\n");
    let gesamt = kopf.len() as u64 + video_len + mitte.len() as u64 + ende.len() as u64;
    let koerper = Cursor::new(kopf.into_bytes())
        .chain(video)
        .chain(Cursor::new(mitte.into_bytes()))
        .chain(Cursor::new(ende.into_bytes()));
    let mut leser = Zaehler { innen: koerper, bytes: 0, gesamt, abbrechen, fortschritt };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(user_agent)
        .timeout_connect(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into();
    let mut antwort = agent
        .post(url)
        .header("Content-Type", format!("multipart/form-data; boundary={grenze}"))
        .header("Content-Length", gesamt.to_string())
        .send(ureq::SendBody::from_reader(&mut leser))
        .map_err(|f| if abbrechen.load(Ordering::Relaxed) { "abgebrochen".to_owned() } else { f.to_string() })?;
    let status = antwort.status().as_u16();
    let mut text = antwort.body_mut().with_config().limit(65_536).read_to_string().unwrap_or_default();
    if text.chars().count() > 500 {
        text = text.chars().take(500).collect::<String>() + " …";
    }
    if (200..300).contains(&status) {
        Ok(Quittung { status, text })
    } else {
        Err(format!("HTTP {status}: {}", text.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Kleiner HTTP-Empfänger: liest eine Anfrage, antwortet mit `antwort`, liefert den Körper zurück.
    fn empfaenger(status: &'static str, antwort: &'static str) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/upload", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut laenge = 0usize;
            loop {
                let mut zeile = String::new();
                r.read_line(&mut zeile).unwrap();
                if zeile == "\r\n" || zeile.is_empty() {
                    break;
                }
                if let Some(v) = zeile.to_ascii_lowercase().strip_prefix("content-length:") {
                    laenge = v.trim().parse().unwrap();
                }
            }
            let mut koerper = vec![0u8; laenge];
            r.read_exact(&mut koerper).unwrap();
            let mut s = s;
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{antwort}", antwort.len())
                .unwrap();
            koerper
        });
        (url, h)
    }

    fn kanal(url: &str) -> Kanal {
        serde_json::from_str(&format!(
            r#"{{ "name": "Test", "ziel": {{ "art": "http", "url": "{url}", "datei_feld": "video",
                  "begleitdatei_feld": "telemetrie", "felder": {{ "ort": "{{ort}}", "von": "{{name}}" }} }} }}"#
        ))
        .unwrap()
    }

    fn dateien(name: &str) -> (std::path::PathBuf, Einsendung) {
        let d = std::env::temp_dir().join(format!("dp-senden-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let v = d.join("clip.mp4");
        std::fs::write(&v, vec![7u8; 100_000]).unwrap();
        let b = d.join("clip.mp4.gps.json");
        std::fs::write(&b, r#"{"points":[]}"#).unwrap();
        let werte = [("ort", "Musterstadt"), ("name", "Erika")].map(|(a, b)| (a.into(), b.into())).into();
        (d, Einsendung { video: v, begleitdatei: Some(b), dauer_s: 10.0, werte })
    }

    #[test]
    fn upload_mit_feldern_video_und_telemetrie() {
        let (url, h) = empfaenger("200 OK", "Eingang 4711");
        let (d, e) = dateien("upload");
        let mut meldungen = 0;
        let q = senden(&kanal(&url), &e, "Test", &AtomicBool::new(false), &mut |_| meldungen += 1).unwrap();
        assert_eq!(q, Quittung { status: 200, text: "Eingang 4711".into() });
        assert!(meldungen > 0);
        let k = h.join().unwrap();
        let text = String::from_utf8_lossy(&k);
        assert!(text.contains("name=\"ort\"\r\n\r\nMusterstadt\r\n"));
        assert!(text.contains("name=\"von\"\r\n\r\nErika\r\n"));
        assert!(text.contains("name=\"video\"; filename=\"clip.mp4\"\r\nContent-Type: video/mp4"));
        assert!(text.contains("name=\"telemetrie\"; filename=\"clip.mp4.gps.json\""));
        assert_eq!(k.iter().filter(|&&b| b == 7).count(), 100_000, "Video vollständig");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn fehlerstatus_und_abbruch() {
        let (url, h) = empfaenger("413 Payload Too Large", "zu groß");
        let (d, e) = dateien("fehler");
        let f = senden(&kanal(&url), &e, "Test", &AtomicBool::new(false), &mut |_| {}).unwrap_err();
        assert!(f.starts_with("HTTP 413"), "{f}");
        h.join().unwrap();
        // Abbruch vor dem ersten Byte: Verbindung wird gar nicht erst sinnvoll benutzt
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/upload", l.local_addr().unwrap());
        let f = senden(&kanal(&url), &e, "Test", &AtomicBool::new(true), &mut |_| {}).unwrap_err();
        assert_eq!(f, "abgebrochen");
        std::fs::remove_dir_all(d).unwrap();
    }
}
