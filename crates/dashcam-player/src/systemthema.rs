//! Helles oder dunkles Thema des Systems unter Linux sofort mitverfolgen. Das Fenstersystem meldet einen Wechsel
//! dort nicht zuverlässig (egui bliebe beim Thema vom Start). Deshalb liest der Player die Einstellung
//! `org.freedesktop.appearance color-scheme` des XDG-Desktop-Portals (GNOME, KDE u. a.) und hört auf ihr
//! Änderungssignal – über `gdbus`, ohne eigene D-Bus-Bibliothek. Fehlt beides, gilt weiter, was egui erkennt.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const UNBEKANNT: u8 = 0;
const DUNKEL: u8 = 1;
const HELL: u8 = 2;

/// Zuletzt gemeldetes Thema des Systems.
#[derive(Clone, Default)]
pub struct Systemthema {
    wert: Arc<AtomicU8>,
    #[cfg(target_os = "linux")]
    _waechter: Option<Arc<Waechter>>,
}

impl std::fmt::Debug for Systemthema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Systemthema({:?})", self.dunkel())
    }
}

impl Systemthema {
    /// Beobachten beginnen (unter Linux im Hintergrund; sonst ohne Wirkung).
    pub fn starten(ctx: &egui::Context) -> Self {
        #[cfg(target_os = "linux")]
        {
            let wert = Arc::new(AtomicU8::new(UNBEKANNT));
            let waechter = Arc::new(Waechter(std::sync::Mutex::new(None)));
            let (w, k, ctx) = (wert.clone(), waechter.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("systemthema".into()).spawn(move || beobachten(&w, &k, &ctx));
            Self { wert, _waechter: Some(waechter) }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = ctx;
            Self::default()
        }
    }

    /// `Some(true)` = dunkel, `Some(false)` = hell, `None` = unbekannt.
    pub fn dunkel(&self) -> Option<bool> {
        match self.wert.load(Ordering::Relaxed) {
            DUNKEL => Some(true),
            HELL => Some(false),
            _ => None,
        }
    }
}

/// Beendet den `gdbus monitor`-Prozess, wenn der Player schließt.
#[cfg(target_os = "linux")]
struct Waechter(std::sync::Mutex<Option<std::process::Child>>);

#[cfg(target_os = "linux")]
impl Drop for Waechter {
    fn drop(&mut self) {
        if let Ok(mut k) = self.0.lock()
            && let Some(mut k) = k.take()
        {
            let _ = k.kill();
            let _ = k.wait();
        }
    }
}

/// Wert aus der Ausgabe von `gdbus` (`<uint32 1>`): 1 = dunkel bevorzugt, 2 = hell, 0 = keine Vorliebe (hell).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn deuten(text: &str) -> Option<u8> {
    let rest = &text[text.find("uint32 ")? + 7..];
    let zahl: String = rest.chars().take_while(char::is_ascii_digit).collect();
    match zahl.parse::<u32>().ok()? {
        1 => Some(DUNKEL),
        0 | 2 => Some(HELL),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn beobachten(wert: &AtomicU8, waechter: &Waechter, ctx: &egui::Context) {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    const ZIEL: [&str; 6] = [
        "--session",
        "--dest",
        "org.freedesktop.portal.Desktop",
        "--object-path",
        "/org/freedesktop/portal/desktop",
        "",
    ];
    let setzen = |w: u8| {
        if wert.swap(w, Ordering::Relaxed) != w {
            ctx.request_repaint();
        }
    };
    // Stand beim Start (ReadOne ab Portal-Version 2, sonst Read)
    for methode in ["org.freedesktop.portal.Settings.ReadOne", "org.freedesktop.portal.Settings.Read"] {
        let aus = Command::new("gdbus")
            .arg("call")
            .args(&ZIEL[..5])
            .args(["--method", methode, "org.freedesktop.appearance", "color-scheme"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        if let Ok(aus) = aus
            && let Some(w) = deuten(&String::from_utf8_lossy(&aus.stdout))
        {
            setzen(w);
            break;
        }
    }
    // Änderungen: SettingChanged ('org.freedesktop.appearance', 'color-scheme', <uint32 1>)
    let Ok(mut kind) = Command::new("gdbus")
        .arg("monitor")
        .args(&ZIEL[..5])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return;
    };
    let Some(aus) = kind.stdout.take() else { return };
    if let Ok(mut k) = waechter.0.lock() {
        *k = Some(kind);
    }
    for zeile in std::io::BufReader::new(aus).lines().map_while(Result::ok) {
        if zeile.contains("SettingChanged")
            && zeile.contains("'org.freedesktop.appearance'")
            && zeile.contains("'color-scheme'")
            && let Some(w) = deuten(&zeile)
        {
            setzen(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ausgabe_von_gdbus() {
        assert_eq!(deuten("(<<uint32 1>>,)"), Some(DUNKEL));
        assert_eq!(deuten("(<<<uint32 2>>>,)"), Some(HELL));
        assert_eq!(deuten("(<uint32 0>,)"), Some(HELL));
        assert_eq!(
            deuten(
                "/org/freedesktop/portal/desktop: org.freedesktop.portal.Settings.SettingChanged ('org.freedesktop.appearance', 'color-scheme', <uint32 1>)"
            ),
            Some(DUNKEL)
        );
        assert_eq!(deuten("Error: kein Portal"), None);
    }
}
