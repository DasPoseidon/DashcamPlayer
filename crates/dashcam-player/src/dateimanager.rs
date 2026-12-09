//! Datei im Dateimanager des Systems zeigen (markiert, wo das geht): Windows-Explorer, macOS-Finder, unter Linux
//! über die Schnittstelle `org.freedesktop.FileManager1` (Dolphin, Nautilus, Nemo, Thunar …) direkt per D-Bus,
//! sonst den Ordner mit `xdg-open` (Standardprogramm des Desktops). Läuft im Hintergrund, damit die Oberfläche nicht wartet.

use std::path::Path;
use std::process::{Command, Stdio};

/// `pfad` im Dateimanager zeigen.
pub fn zeigen(pfad: &Path) {
    let pfad = pfad.to_path_buf();
    std::thread::spawn(move || {
        let _ = zeigen_jetzt(&pfad);
    });
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn still(c: &mut Command) -> &mut Command {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

#[cfg(windows)]
fn zeigen_jetzt(pfad: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // `/select,` gehört mit dem Pfad in ein Argument
    let mut arg = std::ffi::OsString::from("/select,");
    arg.push(pfad);
    still(Command::new("explorer").raw_arg(arg)).spawn().map(|_| ())
}

#[cfg(target_os = "macos")]
fn zeigen_jetzt(pfad: &Path) -> std::io::Result<()> {
    still(Command::new("open").arg("-R").arg(pfad)).spawn().map(|_| ())
}

#[cfg(target_os = "android")]
fn zeigen_jetzt(_pfad: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "kein Dateimanager unter Android"))
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
fn zeigen_jetzt(pfad: &Path) -> std::io::Result<()> {
    let uri = datei_uri(pfad);
    let markiert = zbus::blocking::Connection::session()
        .and_then(|c| {
            c.call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(vec![uri.as_str()], ""),
            )
        })
        .is_ok();
    if markiert {
        return Ok(());
    }
    let ordner = pfad.parent().map_or_else(|| std::path::PathBuf::from("/"), Path::to_path_buf);
    still(Command::new("xdg-open").arg(ordner)).spawn().map(|_| ())
}

/// `file://`-Adresse mit Prozent-Kodierung (Leerzeichen, Umlaute …).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn datei_uri(pfad: &Path) -> String {
    let mut aus = String::from("file://");
    for b in pfad.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            aus.push(b as char);
        } else {
            aus.push_str(&format!("%{b:02X}"));
        }
    }
    aus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_kodiert() {
        assert_eq!(datei_uri(Path::new("/a b/Ü'x.mp4")), "file:///a%20b/%C3%9C%27x.mp4");
    }
}
