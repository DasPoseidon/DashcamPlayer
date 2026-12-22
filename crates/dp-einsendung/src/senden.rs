//! Senden an ein HTTP-Ziel (`multipart/form-data`) oder per tus (wiederaufnehmbar). Die Videodatei wird gestreamt
//! (nicht in den Speicher geladen), mit Fortschritt und Abbrechen. Nur auf ausdrücklichen Aufruf (L-14.8).

use crate::kanal::{Kanal, Ziel, vorlage_fuellen};
use crate::pruefen::Einsendung;
use std::io::{Cursor, Read, Seek, SeekFrom};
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

fn agent(user_agent: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(user_agent)
        .timeout_connect(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// Senden. Fehler (Netz, Abbruch, HTTP-Status außerhalb 2xx) als Text.
pub fn senden(
    k: &Kanal,
    e: &Einsendung,
    user_agent: &str,
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(Fortschritt),
) -> Result<Quittung, String> {
    senden_mit(k, e, user_agent, abbrechen, fortschritt, None, &mut |_| {})
}

/// Wie [`senden`], mit Wiederaufnahme bei tus-Zielen: `fortsetzen` ist die Adresse eines angefangenen Uploads
/// (ist er beim Kanal nicht mehr bekannt, wird neu angelegt); `angelegt` bekommt die Adresse eines neu angelegten
/// Uploads, bevor das erste Byte geht – zum Merken für später.
pub fn senden_mit(
    k: &Kanal,
    e: &Einsendung,
    user_agent: &str,
    abbrechen: &AtomicBool,
    fortschritt: &mut dyn FnMut(Fortschritt),
    fortsetzen: Option<&str>,
    angelegt: &mut dyn FnMut(&str),
) -> Result<Quittung, String> {
    match &k.ziel {
        Ziel::Http { .. } => multipart(k, e, user_agent, abbrechen, fortschritt),
        Ziel::Tus { url, metadaten, begleitdatei, stueck_mb } => {
            let stueck = stueck_mb.filter(|m| *m > 0.0).map(|m| ((m * 1_048_576.0) as u64).max(65_536));
            let t = Tus { agent: agent(user_agent), url, abbrechen, stueck };
            t.senden(k, e, metadaten, *begleitdatei, fortschritt, fortsetzen, angelegt)
        }
        Ziel::Email { .. } => Err("Dieser Kanal sendet nicht über HTTP".into()),
    }
}

/// Kanalbeschreibung von `url` holen (nur auf Klick, L-14.8). Liefert den Kanal – mit `quelle` = `url` – und den
/// JSON-Text zum Ablegen im Kanalordner.
pub fn kanal_abrufen(url: &str, user_agent: &str) -> Result<(Kanal, String), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Adresse muss mit https:// beginnen".into());
    }
    let mut r = agent(user_agent).get(url).call().map_err(|f| f.to_string())?;
    let status = r.status().as_u16();
    let text = r.body_mut().with_config().limit(1_048_576).read_to_string().map_err(|f| f.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let mut k: Kanal = serde_json::from_str(&text).map_err(|f| format!("keine gültige Kanalbeschreibung: {f}"))?;
    k.quelle = Some(url.to_owned());
    let json = serde_json::to_string_pretty(&k).map_err(|f| f.to_string())?;
    Ok((k, json))
}

fn multipart(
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
    let mut antwort = agent(user_agent)
        .post(url)
        .header("Content-Type", format!("multipart/form-data; boundary={grenze}"))
        .header("Content-Length", gesamt.to_string())
        .send(ureq::SendBody::from_reader(&mut leser))
        .map_err(|f| if abbrechen.load(Ordering::Relaxed) { "abgebrochen".to_owned() } else { f.to_string() })?;
    let (status, text) = status_und_text(&mut antwort);
    if (200..300).contains(&status) {
        Ok(Quittung { status, text })
    } else {
        Err(format!("HTTP {status}: {}", text.trim()))
    }
}

/// Status und Antworttext (gekürzt).
fn status_und_text(antwort: &mut ureq::http::Response<ureq::Body>) -> (u16, String) {
    let status = antwort.status().as_u16();
    let mut text = antwort.body_mut().with_config().limit(65_536).read_to_string().unwrap_or_default();
    if text.chars().count() > 500 {
        text = text.chars().take(500).collect::<String>() + " …";
    }
    (status, text)
}

/// Base64 (Standardalphabet, mit Auffüllung) für `Upload-Metadata`.
fn base64(daten: &[u8]) -> String {
    const Z: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut aus = String::with_capacity(daten.len().div_ceil(3) * 4);
    for c in daten.chunks(3) {
        let n =
            (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                aus.push(Z[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                aus.push('=');
            }
        }
    }
    aus
}

/// `Upload-Metadata`: `schluessel base64(wert)`, durch Kommas getrennt. Schlüssel mit Leer- oder Kommazeichen
/// werden ausgelassen (das Protokoll erlaubt sie nicht).
fn metadaten_kopf(paare: &[(String, String)]) -> String {
    paare
        .iter()
        .filter(|(k, _)| !k.is_empty() && !k.contains([' ', ',']) && k.is_ascii())
        .map(|(k, v)| if v.is_empty() { k.clone() } else { format!("{k} {}", base64(v.as_bytes())) })
        .collect::<Vec<_>>()
        .join(",")
}

/// Adresse aus einem `Location`-Kopf gegen die Adresse des Kanals auflösen.
fn aufloesen(basis: &str, ort: &str) -> String {
    if ort.starts_with("http://") || ort.starts_with("https://") {
        return ort.to_owned();
    }
    let ab = basis.find("://").map_or(0, |i| i + 3);
    let host_ende = basis[ab..].find('/').map_or(basis.len(), |i| ab + i);
    if ort.starts_with('/') {
        return format!("{}{ort}", &basis[..host_ende]);
    }
    match basis.rfind('/').filter(|&i| i >= host_ende) {
        Some(i) => format!("{}{ort}", &basis[..=i]),
        None => format!("{}/{ort}", &basis[..host_ende]),
    }
}

const TUS: &str = "1.0.0";

/// tus-Protokoll (Kern): anlegen, Stand abfragen, ab dem Stand hochladen.
struct Tus<'a> {
    agent: ureq::Agent,
    url: &'a str,
    abbrechen: &'a AtomicBool,
    /// Höchstens so viele Bytes je `PATCH`.
    stueck: Option<u64>,
}

impl Tus<'_> {
    fn netzfehler(&self, f: ureq::Error) -> String {
        if self.abbrechen.load(Ordering::Relaxed) { "abgebrochen".to_owned() } else { f.to_string() }
    }

    /// Upload anlegen; liefert seine Adresse.
    fn anlegen(&self, laenge: u64, metadaten: &str) -> Result<String, String> {
        let mut r = self
            .agent
            .post(self.url)
            .header("Tus-Resumable", TUS)
            .header("Upload-Length", laenge.to_string())
            .header("Upload-Metadata", metadaten)
            .send_empty()
            .map_err(|f| self.netzfehler(f))?;
        let ort = r.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned);
        let (status, text) = status_und_text(&mut r);
        match ort {
            Some(o) if status == 201 || (200..300).contains(&status) => Ok(aufloesen(self.url, &o)),
            _ => Err(format!("HTTP {status}: {}", text.trim())),
        }
    }

    /// Bisher angekommene Bytes eines angelegten Uploads; `None`, wenn der Kanal ihn nicht (mehr) kennt.
    fn stand(&self, ort: &str) -> Result<Option<u64>, String> {
        let r = self.agent.head(ort).header("Tus-Resumable", TUS).call().map_err(|f| self.netzfehler(f))?;
        if !(200..300).contains(&r.status().as_u16()) {
            return Ok(None);
        }
        Ok(r.headers().get("upload-offset").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok()))
    }

    /// Ab `ab` bis zum Ende hochladen, in Stücken von höchstens `stueck` Bytes. Liefert den Text der letzten
    /// Antwort (manche Kanäle melden dort eine Eingangsnummer).
    fn hochladen(
        &self,
        ort: &str,
        datei: &mut std::fs::File,
        mut ab: u64,
        laenge: u64,
        fortschritt: &mut dyn FnMut(Fortschritt),
    ) -> Result<String, String> {
        let mut letzte = String::new();
        while ab < laenge {
            let n = self.stueck.map_or(laenge - ab, |s| s.min(laenge - ab));
            datei.seek(SeekFrom::Start(ab)).map_err(|f| f.to_string())?;
            let teil = (&mut *datei).take(n);
            let mut leser = Zaehler { innen: teil, bytes: ab, gesamt: laenge, abbrechen: self.abbrechen, fortschritt };
            let mut r = self
                .agent
                .patch(ort)
                .header("Tus-Resumable", TUS)
                .header("Upload-Offset", ab.to_string())
                .header("Content-Type", "application/offset+octet-stream")
                .header("Content-Length", n.to_string())
                .send(ureq::SendBody::from_reader(&mut leser))
                .map_err(|f| self.netzfehler(f))?;
            let neu: Option<u64> =
                r.headers().get("upload-offset").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
            let (status, text) = status_und_text(&mut r);
            if !(200..300).contains(&status) {
                return Err(format!("HTTP {status}: {}", text.trim()));
            }
            letzte = text.trim().to_owned();
            match neu {
                Some(x) if x > ab && x <= laenge => ab = x,
                Some(x) => return Err(format!("unvollständig: {x} von {laenge} Bytes angekommen")),
                None => ab += n,
            }
        }
        Ok(letzte)
    }

    #[allow(clippy::too_many_arguments)]
    fn senden(
        &self,
        k: &Kanal,
        e: &Einsendung,
        metadaten: &std::collections::BTreeMap<String, String>,
        begleitdatei: bool,
        fortschritt: &mut dyn FnMut(Fortschritt),
        fortsetzen: Option<&str>,
        angelegt: &mut dyn FnMut(&str),
    ) -> Result<Quittung, String> {
        if self.abbrechen.load(Ordering::Relaxed) {
            return Err("abgebrochen".into());
        }
        let mut datei = std::fs::File::open(&e.video).map_err(|f| format!("{}: {f}", e.video.display()))?;
        let laenge = datei.metadata().map_err(|f| f.to_string())?.len();
        let gefuellt: Vec<(String, String)> =
            metadaten.iter().map(|(k, v)| (k.clone(), vorlage_fuellen(v, &e.werte))).collect();
        let mit = |extra: &[(&str, String)]| {
            let mut v = gefuellt.clone();
            v.extend(extra.iter().map(|(k, w)| ((*k).to_owned(), w.clone())));
            metadaten_kopf(&v)
        };
        // angefangenen Upload fortsetzen, wenn der Kanal ihn noch kennt
        let mut weiter = None;
        if let Some(o) = fortsetzen
            && let Some(ab) = self.stand(o)?
            && ab <= laenge
        {
            weiter = Some((o.to_owned(), ab));
        }
        let (ort, ab) = match weiter {
            Some(w) => w,
            None => {
                let o = self.anlegen(
                    laenge,
                    &mit(&[("filename", dateiname(&e.video)), ("filetype", medientyp(&e.video).to_owned())]),
                )?;
                angelegt(&o);
                (o, 0)
            }
        };
        let antwort = if ab < laenge {
            self.hochladen(&ort, &mut datei, ab, laenge, fortschritt)?
        } else {
            fortschritt(Fortschritt { bytes: laenge, gesamt: laenge });
            String::new()
        };
        // Begleitdatei (klein) als eigener Upload
        if let (true, true, Some(b)) = (begleitdatei, k.telemetrie, &e.begleitdatei)
            && let Ok(mut f) = std::fs::File::open(b)
        {
            let n = f.metadata().map_err(|x| x.to_string())?.len();
            let o = self.anlegen(
                n,
                &mit(&[
                    ("filename", dateiname(b)),
                    ("filetype", "application/json".to_owned()),
                    ("bezug", ort.clone()),
                ]),
            )?;
            if n > 0 {
                self.hochladen(&o, &mut f, 0, n, &mut |_| {})?;
            }
        }
        // Quittung: Antwort des Kanals auf das letzte Stück (z. B. Eingangsnummer), sonst die Adresse des Uploads
        Ok(Quittung { status: 204, text: if antwort.is_empty() { ort } else { antwort } })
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

    #[test]
    fn base64_und_metadaten() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64("Straße".as_bytes()), "U3RyYcOfZQ==");
        let paare = [("a", "foo"), ("leer", ""), ("mit leer", "x"), ("b", "fo")].map(|(a, b)| (a.into(), b.into()));
        assert_eq!(metadaten_kopf(&paare), "a Zm9v,leer,b Zm8=");
    }

    #[test]
    fn adressen_aufloesen() {
        let b = "https://h.example/api/files";
        assert_eq!(aufloesen(b, "https://x.example/1"), "https://x.example/1");
        assert_eq!(aufloesen(b, "/files/7"), "https://h.example/files/7");
        assert_eq!(aufloesen(b, "7"), "https://h.example/api/7");
        assert_eq!(aufloesen("http://h:8080", "7"), "http://h:8080/7");
    }

    /// Je Upload: Metadaten, angekommene Daten, angekündigte Länge, Zahl der PATCH-Anfragen.
    type Ablage = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>, usize, usize)>>>;

    /// Kleiner tus-Empfänger (eine Anfrage je Verbindung): `POST` legt an, `HEAD` meldet den Stand, `PATCH` hängt an.
    /// Liefert die Adresse und die Ablage (Metadaten, Daten je Upload).
    fn tus_empfaenger() -> (String, Ablage) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/files", l.local_addr().unwrap());
        let ablage: Ablage = Default::default();
        let a = ablage.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { continue };
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut erste = String::new();
                if r.read_line(&mut erste).is_err() {
                    continue;
                }
                let mut kopf = std::collections::HashMap::new();
                loop {
                    let mut zeile = String::new();
                    if r.read_line(&mut zeile).unwrap_or(0) == 0 || zeile == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = zeile.split_once(':') {
                        kopf.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                    }
                }
                let mut teile = erste.split_whitespace();
                let (methode, pfad) = (teile.next().unwrap_or(""), teile.next().unwrap_or("").to_owned());
                let id: Option<usize> = pfad.strip_prefix("/files/").and_then(|x| x.parse().ok());
                let mut a = a.lock().unwrap();
                let antwort = match (methode, id) {
                    ("POST", None) => {
                        let laenge = kopf.get("upload-length").and_then(|x| x.parse().ok()).unwrap_or(0);
                        a.push((kopf.get("upload-metadata").cloned().unwrap_or_default(), Vec::new(), laenge, 0));
                        format!("201 Created\r\nLocation: /files/{}", a.len() - 1)
                    }
                    ("HEAD", Some(i)) if i < a.len() => format!("200 OK\r\nUpload-Offset: {}", a[i].1.len()),
                    ("PATCH", Some(i)) if i < a.len() => {
                        let ab: usize = kopf["upload-offset"].parse().unwrap();
                        if ab != a[i].1.len() {
                            "409 Conflict".to_owned()
                        } else {
                            // bis zur angegebenen Länge oder bis die Verbindung abbricht
                            let n: usize = kopf["content-length"].parse().unwrap();
                            let mut daten = Vec::new();
                            let _ = (&mut r).take(n as u64).read_to_end(&mut daten);
                            a[i].1.extend_from_slice(&daten);
                            a[i].3 += 1;
                            // Video vollständig: Eingangsnummer als Text (Begleitdateien: ohne)
                            if a[i].1.len() == a[i].2 && !a[i].0.contains("bezug") {
                                format!("200 OK\r\nUpload-Offset: {}\r\nX-Text: Eingang {i}", a[i].1.len())
                            } else {
                                format!("204 No Content\r\nUpload-Offset: {}", a[i].1.len())
                            }
                        }
                    }
                    _ => "404 Not Found".to_owned(),
                };
                drop(a);
                let (antwort, koerper) = match antwort.split_once("\r\nX-Text: ") {
                    Some((k, t)) => (k.to_owned(), t.to_owned()),
                    None => (antwort, String::new()),
                };
                let mut s = s;
                let _ = write!(
                    s,
                    "HTTP/1.1 {antwort}\r\nTus-Resumable: 1.0.0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{koerper}",
                    koerper.len()
                );
            }
        });
        (url, ablage)
    }

    fn tus_kanal(url: &str) -> Kanal {
        serde_json::from_str(&format!(
            r#"{{ "name": "Tus", "ziel": {{ "art": "tus", "url": "{url}", "begleitdatei": true,
                  "metadaten": {{ "ort": "{{ort}}" }} }} }}"#
        ))
        .unwrap()
    }

    /// Abbruch mitten im Hochladen, dann Fortsetzen ab dem angekommenen Stand; am Ende ist die Datei vollständig.
    #[test]
    fn tus_abbrechen_und_fortsetzen() {
        let (url, ablage) = tus_empfaenger();
        let (d, mut e) = dateien("tus");
        let inhalt: Vec<u8> = (0..400_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&e.video, &inhalt).unwrap();
        let k = tus_kanal(&url);
        let ab = AtomicBool::new(false);
        let mut adresse = None;
        let f = senden_mit(
            &k,
            &e,
            "Test",
            &ab,
            &mut |f| {
                if f.bytes > 100_000 {
                    ab.store(true, Ordering::Relaxed);
                }
            },
            None,
            &mut |o| adresse = Some(o.to_owned()),
        )
        .unwrap_err();
        assert_eq!(f, "abgebrochen");
        let adresse = adresse.expect("angelegt gemeldet");
        assert!(adresse.ends_with("/files/0"), "{adresse}");
        let angekommen = ablage.lock().unwrap()[0].1.len();
        assert!(angekommen < inhalt.len(), "{angekommen}");

        // Fortsetzen: kein neues Anlegen, erster Fortschritt beim angekommenen Stand
        let mut erster = None;
        let mut neu_angelegt = false;
        let q = senden_mit(
            &k,
            &e,
            "Test",
            &AtomicBool::new(false),
            &mut |f| {
                erster.get_or_insert(f.bytes);
            },
            Some(&adresse),
            &mut |_| neu_angelegt = true,
        )
        .unwrap();
        assert!(!neu_angelegt);
        assert_eq!(q.text, "Eingang 0", "Antwort auf das letzte Stück als Quittung");
        assert!(erster.unwrap() > angekommen as u64);
        let a = ablage.lock().unwrap();
        assert_eq!(a[0].1, inhalt, "Video vollständig und in der richtigen Reihenfolge");
        assert!(a[0].0.contains("filename Y2xpcC5tcDQ="), "{}", a[0].0);
        assert!(a[0].0.contains(&format!("ort {}", base64(b"Musterstadt"))));
        // Begleitdatei als zweiter Upload mit Bezug auf das Video
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].1, br#"{"points":[]}"#);
        assert!(a[1].0.contains(&format!("bezug {}", base64(adresse.as_bytes()))));
        drop(a);

        // Unbekannte Adresse: neu anlegen
        e.begleitdatei = None;
        let mut neu = None;
        senden_mit(&k, &e, "Test", &AtomicBool::new(false), &mut |_| {}, Some(&format!("{url}/99")), &mut |o| {
            neu = Some(o.to_owned())
        })
        .unwrap();
        assert!(neu.unwrap().ends_with("/files/2"));
        assert_eq!(ablage.lock().unwrap()[2].1, inhalt);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// `stueck_mb`: mehrere PATCH-Anfragen, zusammen die ganze Datei.
    #[test]
    fn tus_in_stuecken() {
        let (url, ablage) = tus_empfaenger();
        let (d, mut e) = dateien("tus-stuecke");
        e.begleitdatei = None;
        let inhalt: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
        std::fs::write(&e.video, &inhalt).unwrap();
        let k: Kanal = serde_json::from_str(&format!(
            r#"{{ "name": "Tus", "ziel": {{ "art": "tus", "url": "{url}", "stueck_mb": 0.1 }} }}"#
        ))
        .unwrap();
        let q = senden(&k, &e, "Test", &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!(q.text, "Eingang 0");
        let a = ablage.lock().unwrap();
        assert_eq!(a[0].1, inhalt);
        assert_eq!(a[0].3, 3, "300 000 Bytes in Stücken zu 104 857 Bytes");
        drop(a);
        std::fs::remove_dir_all(d).unwrap();
    }
}
