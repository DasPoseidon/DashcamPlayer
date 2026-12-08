//! Helles oder dunkles Thema des Systems unter Linux sofort mitverfolgen. Das Fenstersystem meldet einen Wechsel
//! dort nicht zuverlässig (egui bliebe beim Thema vom Start). Deshalb liest der Player die Einstellung
//! `org.freedesktop.appearance color-scheme` des XDG-Desktop-Portals (GNOME, KDE u. a.) und hört auf ihr
//! Änderungssignal – direkt per D-Bus (zbus). Fehlt das Portal, gilt weiter, was egui erkennt.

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
            let (w, ctx) = (wert.clone(), ctx.clone());
            // Der Faden wartet auf Signale und endet mit dem Programm.
            let _ = std::thread::Builder::new().name("systemthema".into()).spawn(move || beobachten(&w, &ctx));
            Self { wert }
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

/// Wert der Einstellung: 1 = dunkel bevorzugt, 2 = hell, 0 = keine Vorliebe (hell).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn deuten(zahl: u32) -> Option<u8> {
    match zahl {
        1 => Some(DUNKEL),
        0 | 2 => Some(HELL),
        _ => None,
    }
}

/// Zahl aus einem (bei `Read` doppelt) verpackten Wert.
#[cfg(target_os = "linux")]
fn auspacken(v: &zbus::zvariant::Value<'_>) -> Option<u32> {
    match v {
        zbus::zvariant::Value::U32(z) => Some(*z),
        zbus::zvariant::Value::Value(innen) => auspacken(innen),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn beobachten(wert: &AtomicU8, ctx: &egui::Context) {
    use zbus::zvariant::OwnedValue;
    let setzen = |w: u8| {
        if wert.swap(w, Ordering::Relaxed) != w {
            ctx.request_repaint();
        }
    };
    let Ok(verbindung) = zbus::blocking::Connection::session() else { return };
    let Ok(proxy) = zbus::blocking::Proxy::new(
        &verbindung,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Settings",
    ) else {
        return;
    };
    // Erst das Signal abonnieren, dann lesen – sonst ginge ein Wechsel dazwischen verloren.
    let signale = proxy.receive_signal("SettingChanged");
    // Stand beim Start (ReadOne ab Portal-Version 2, sonst Read)
    for methode in ["ReadOne", "Read"] {
        if let Ok(v) = proxy.call::<_, _, OwnedValue>(methode, &("org.freedesktop.appearance", "color-scheme"))
            && let Some(w) = auspacken(&v).and_then(deuten)
        {
            setzen(w);
            break;
        }
    }
    let Ok(signale) = signale else { return };
    for nachricht in signale {
        if let Ok((bereich, schluessel, v)) = nachricht.body().deserialize::<(String, String, OwnedValue)>()
            && bereich == "org.freedesktop.appearance"
            && schluessel == "color-scheme"
            && let Some(w) = auspacken(&v).and_then(deuten)
        {
            setzen(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn werte_deuten() {
        assert_eq!(deuten(1), Some(DUNKEL));
        assert_eq!(deuten(2), Some(HELL));
        assert_eq!(deuten(0), Some(HELL));
        assert_eq!(deuten(7), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn verpackte_werte() {
        use zbus::zvariant::Value;
        assert_eq!(auspacken(&Value::U32(1)), Some(1));
        // Read (Portal-Version 1) liefert den Wert doppelt verpackt
        assert_eq!(auspacken(&Value::Value(Box::new(Value::Value(Box::new(Value::U32(2)))))), Some(2));
        assert_eq!(auspacken(&Value::from("dunkel")), None);
    }
}
