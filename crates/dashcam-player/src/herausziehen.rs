//! Dateien aus dem Player in andere Programme ziehen – z. B. in das Upload-Feld einer Webseite im Browser.
//!
//! egui (winit) kann selbst nichts aus dem Fenster heraus ziehen. Unter Windows und macOS startet deshalb die
//! Systemfunktion das Ziehen direkt aus der Liste (Crate `drag`). Unter Linux öffnet der Player ein kleines
//! Ziehfenster über X11 (unter Wayland über XWayland), aus dem die Dateien nach dem XDND-Protokoll gezogen werden –
//! der Browser bekommt sie als `text/uri-list`, wie aus einem Dateimanager.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// Ziehen direkt aus der Liste (Windows, macOS); sonst über das Ziehfenster.
pub const DIREKT: bool = cfg!(any(windows, target_os = "macos"));

/// Rückmeldung eines Ziehvorgangs.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Meldung {
    /// Das Ziel hat die Dateien angenommen.
    Abgelegt,
    /// Abgebrochen oder vom Ziel abgelehnt.
    Abgebrochen,
    /// Das Ziehfenster wurde geschlossen.
    Geschlossen,
    Fehler(String),
}

/// Ziehen direkt aus dem Fenster des Players (nur Windows und macOS). Muss aufgerufen werden, solange die Maustaste
/// gedrückt ist; Rückmeldung über den Empfänger.
#[cfg(any(windows, target_os = "macos"))]
pub fn direkt(fenster: &eframe::Frame, dateien: &[PathBuf], ctx: &egui::Context) -> Receiver<Meldung> {
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    let tx2 = tx.clone();
    let bild = drag::Image::Raw(include_bytes!("../../../assets/icon-256.png").to_vec());
    let ergebnis = drag::start_drag(
        fenster,
        drag::DragItem::Files(dateien.to_vec()),
        bild,
        move |r, _| {
            let _ = tx2.send(match r {
                drag::DragResult::Dropped => Meldung::Abgelegt,
                drag::DragResult::Cancel => Meldung::Abgebrochen,
            });
            ctx.request_repaint();
        },
        drag::Options::default(),
    );
    if let Err(e) = ergebnis {
        let _ = tx.send(Meldung::Fehler(e.to_string()));
    }
    rx
}

/// Offenes Ziehfenster (Linux); schließt, wenn es fallen gelassen wird.
pub struct Ziehfenster {
    pub rx: Receiver<Meldung>,
    #[cfg_attr(not(all(unix, not(target_os = "macos"), not(target_os = "android"))), allow(dead_code))]
    schliessen: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Ziehfenster {
    fn drop(&mut self) {
        self.schliessen.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Texte des Ziehfensters (übersetzt).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Texte {
    pub titel: String,
    pub hinweis: String,
}

/// Ziehfenster öffnen (Linux mit X11 oder XWayland). Ohne X-Server kommt sofort [`Meldung::Fehler`].
pub fn fenster(dateien: Vec<PathBuf>, texte: Texte, ctx: &egui::Context) -> Ziehfenster {
    let (tx, rx) = std::sync::mpsc::channel();
    let schliessen = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        let (halt, ctx) = (schliessen.clone(), ctx.clone());
        std::thread::spawn(move || {
            let melden = |m: Meldung| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            match xdnd::ziehen(&dateien, &texte, &halt, &melden) {
                Ok(()) => melden(Meldung::Geschlossen),
                Err(e) => melden(Meldung::Fehler(e)),
            }
        });
    }
    #[cfg(not(all(unix, not(target_os = "macos"), not(target_os = "android"))))]
    {
        let _ = (dateien, texte, ctx);
        let _ = tx.send(Meldung::Fehler("nicht verfügbar".into()));
    }
    Ziehfenster { rx, schliessen }
}

/// Liste der Dateien als `text/uri-list` (RFC 2483: je Zeile eine URI, Zeilenende CRLF).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn uri_liste(dateien: &[PathBuf]) -> String {
    dateien
        .iter()
        .map(|d| {
            let d = std::fs::canonicalize(d).unwrap_or_else(|_| d.clone());
            format!("{}\r\n", crate::dateimanager::datei_uri(&d))
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
mod xdnd {
    //! Quelle nach dem XDND-Protokoll (Version 5, <https://freedesktop.org/wiki/Specifications/XDND/>).

    use super::{Meldung, Texte};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        AtomEnum, ButtonPressEvent, ClientMessageEvent, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask,
        GrabMode, PropMode, SelectionNotifyEvent, Window, WindowClass,
    };
    use x11rb::wrapper::ConnectionExt as _;

    const BREITE: u16 = 360;
    const ZEILE: i16 = 16;

    x11rb::atom_manager! {
        Atome: AtomeAntwort {
            XdndAware, XdndProxy, XdndSelection, XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop,
            XdndFinished, XdndActionCopy, XdndTypeList, TARGETS, UTF8_STRING, WM_PROTOCOLS, WM_DELETE_WINDOW,
            _NET_WM_NAME, _NET_WM_STATE, _NET_WM_STATE_ABOVE,
            URI_LISTE: b"text/uri-list",
        }
    }

    fn f<E: std::fmt::Display>(e: E) -> String {
        format!("X11: {e}")
    }

    /// Zeichen für die eingebaute Schrift „fixed“ (Latin-1).
    fn latin1(t: &str) -> Vec<u8> {
        t.chars().map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?')).collect()
    }

    /// Ziel unter dem Zeiger: das oberste Fenster mit `XdndAware` (Version, Fenster, Empfänger – evtl. ein Proxy).
    fn ziel_bei(
        c: &impl Connection,
        a: &Atome,
        wurzel: Window,
        eigenes: Window,
        x: i16,
        y: i16,
    ) -> Option<(u32, Window, Window)> {
        let mut w = wurzel;
        loop {
            let kind = c.translate_coordinates(wurzel, w, x, y).ok()?.reply().ok()?.child;
            if kind == x11rb::NONE || kind == eigenes {
                return None;
            }
            let bewusst = c.get_property(false, kind, a.XdndAware, AtomEnum::ATOM, 0, 1).ok()?.reply().ok()?;
            if let Some(v) = bewusst.value32().and_then(|mut v| v.next()) {
                let proxy = c
                    .get_property(false, kind, a.XdndProxy, AtomEnum::WINDOW, 0, 1)
                    .ok()
                    .and_then(|r| r.reply().ok())
                    .and_then(|r| r.value32().and_then(|mut v| v.next()))
                    .unwrap_or(kind);
                return Some((v.min(5), kind, proxy));
            }
            w = kind;
        }
    }

    fn senden(c: &impl Connection, an: Window, fenster: Window, art: u32, daten: [u32; 5]) -> Result<(), String> {
        let ev = ClientMessageEvent::new(32, fenster, art, daten);
        c.send_event(false, an, EventMask::NO_EVENT, ev).map_err(f)?;
        c.flush().map_err(f)
    }

    pub fn ziehen(
        dateien: &[PathBuf],
        texte: &Texte,
        halt: &AtomicBool,
        melden: &dyn Fn(Meldung),
    ) -> Result<(), String> {
        let (c, nr) = x11rb::connect(None).map_err(f)?;
        let bildschirm = c.setup().roots[nr].clone();
        let a = Atome::new(&c).map_err(f)?.reply().map_err(f)?;
        let liste = super::uri_liste(dateien);
        let namen: Vec<String> = dateien
            .iter()
            .map(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            .collect();
        let zeilen = namen.len().min(4) + 2;
        let hoehe = (zeilen as i16 * ZEILE + 16) as u16;
        let w = c.generate_id().map_err(f)?;
        c.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            w,
            bildschirm.root,
            0,
            0,
            BREITE,
            hoehe,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().background_pixel(0x0026_4f78).event_mask(
                EventMask::EXPOSURE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::STRUCTURE_NOTIFY,
            ),
        )
        .map_err(f)?;
        c.change_property8(PropMode::REPLACE, w, a._NET_WM_NAME, a.UTF8_STRING, texte.titel.as_bytes()).map_err(f)?;
        c.change_property8(PropMode::REPLACE, w, AtomEnum::WM_NAME, AtomEnum::STRING, &latin1(&texte.titel))
            .map_err(f)?;
        c.change_property32(PropMode::REPLACE, w, a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW]).map_err(f)?;
        c.change_property32(PropMode::REPLACE, w, a._NET_WM_STATE, AtomEnum::ATOM, &[a._NET_WM_STATE_ABOVE])
            .map_err(f)?;
        // Schrift: die eingebaute „fixed“ gibt es auf jedem X-Server
        let schrift = c.generate_id().map_err(f)?;
        let mit_schrift = c.open_font(schrift, b"fixed").map_err(f)?.check().is_ok();
        let gc = c.generate_id().map_err(f)?;
        let mut aux = CreateGCAux::new().foreground(0x00ff_ffff).background(0x0026_4f78);
        if mit_schrift {
            aux = aux.font(schrift);
        }
        c.create_gc(gc, w, &aux).map_err(f)?;
        c.map_window(w).map_err(f)?;
        c.flush().map_err(f)?;

        let zeichnen = |c: &x11rb::rust_connection::RustConnection| -> Result<(), String> {
            if !mit_schrift {
                return Ok(());
            }
            let mut texte_zeilen: Vec<String> = vec![texte.hinweis.clone(), String::new()];
            texte_zeilen.extend(namen.iter().take(4).cloned());
            if namen.len() > 4 {
                texte_zeilen[5] = format!("… +{}", namen.len() - 3);
            }
            for (i, t) in texte_zeilen.iter().enumerate() {
                let t: Vec<u8> = latin1(t).into_iter().take(255).collect();
                c.image_text8(w, gc, 10, 20 + i as i16 * ZEILE, &t).map_err(f)?;
            }
            c.flush().map_err(f)
        };

        // Zustand des Ziehens
        let mut zieht = false;
        let mut ziel: Option<(u32, Window, Window)> = None;
        let mut angenommen = false;
        let mut wartet_status = false;
        let mut offene_position: Option<(i16, i16, u32)> = None;
        let mut abgelegt: Option<Instant> = None;
        let position = |c: &x11rb::rust_connection::RustConnection,
                        z: (u32, Window, Window),
                        (x, y, zeit): (i16, i16, u32)|
         -> Result<(), String> {
            let xy = ((x as u16 as u32) << 16) | (y as u16 as u32);
            senden(c, z.2, z.1, a.XdndPosition, [w, 0, xy, zeit, a.XdndActionCopy])
        };
        loop {
            if halt.load(Ordering::Relaxed) {
                break;
            }
            if abgelegt.is_some_and(|t| t.elapsed() > Duration::from_secs(10)) {
                // kein XdndFinished – das Ziel hat die Dateien trotzdem bekommen
                melden(Meldung::Abgelegt);
                break;
            }
            let Some(ev) = c.poll_for_event().map_err(f)? else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            match ev {
                Event::Expose(e) if e.count == 0 => zeichnen(&c)?,
                Event::ButtonPress(ButtonPressEvent { detail: 1, time, .. }) if abgelegt.is_none() => {
                    let _ = c
                        .grab_pointer(
                            false,
                            w,
                            EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
                            GrabMode::ASYNC,
                            GrabMode::ASYNC,
                            x11rb::NONE,
                            x11rb::NONE,
                            time,
                        )
                        .map_err(f)?
                        .reply();
                    c.set_selection_owner(w, a.XdndSelection, time).map_err(f)?;
                    c.flush().map_err(f)?;
                    zieht = true;
                    (ziel, angenommen, wartet_status, offene_position) = (None, false, false, None);
                }
                Event::MotionNotify(e) if zieht => {
                    let neu = ziel_bei(&c, &a, bildschirm.root, w, e.root_x, e.root_y);
                    if neu.map(|z| z.1) != ziel.map(|z| z.1) {
                        if let Some(z) = ziel {
                            senden(&c, z.2, z.1, a.XdndLeave, [w, 0, 0, 0, 0])?;
                        }
                        if let Some(z) = neu {
                            senden(&c, z.2, z.1, a.XdndEnter, [w, z.0 << 24, a.URI_LISTE, 0, 0])?;
                        }
                        (ziel, angenommen, wartet_status) = (neu, false, false);
                    }
                    if let Some(z) = ziel {
                        let p = (e.root_x, e.root_y, e.time);
                        if wartet_status {
                            offene_position = Some(p);
                        } else {
                            position(&c, z, p)?;
                            wartet_status = true;
                        }
                    }
                }
                Event::ButtonRelease(e) if zieht => {
                    zieht = false;
                    c.ungrab_pointer(e.time).map_err(f)?;
                    c.flush().map_err(f)?;
                    match ziel {
                        Some(z) if angenommen => {
                            senden(&c, z.2, z.1, a.XdndDrop, [w, 0, e.time, 0, 0])?;
                            abgelegt = Some(Instant::now());
                        }
                        Some(z) => {
                            senden(&c, z.2, z.1, a.XdndLeave, [w, 0, 0, 0, 0])?;
                            melden(Meldung::Abgebrochen);
                        }
                        None => {}
                    }
                }
                Event::ClientMessage(e) if e.type_ == a.XdndStatus => {
                    let d = e.data.as_data32();
                    angenommen = d[1] & 1 == 1;
                    wartet_status = false;
                    if let (Some(z), Some(p)) = (ziel, offene_position.take())
                        && zieht
                    {
                        position(&c, z, p)?;
                        wartet_status = true;
                    }
                }
                Event::ClientMessage(e) if e.type_ == a.XdndFinished => {
                    if abgelegt.is_some() {
                        let ok = e.format == 32 && (e.data.as_data32()[1] & 1 == 1 || ziel.is_some_and(|z| z.0 < 5));
                        melden(if ok { Meldung::Abgelegt } else { Meldung::Abgebrochen });
                        break;
                    }
                }
                Event::ClientMessage(e) if e.type_ == a.WM_PROTOCOLS && e.data.as_data32()[0] == a.WM_DELETE_WINDOW => {
                    break;
                }
                Event::SelectionRequest(e) if e.selection == a.XdndSelection => {
                    let eigenschaft = if e.property == x11rb::NONE { e.target } else { e.property };
                    let ok = if e.target == a.URI_LISTE {
                        c.change_property8(PropMode::REPLACE, e.requestor, eigenschaft, a.URI_LISTE, liste.as_bytes())
                            .map_err(f)?;
                        true
                    } else if e.target == a.TARGETS {
                        c.change_property32(
                            PropMode::REPLACE,
                            e.requestor,
                            eigenschaft,
                            AtomEnum::ATOM,
                            &[a.TARGETS, a.URI_LISTE],
                        )
                        .map_err(f)?;
                        true
                    } else {
                        false
                    };
                    let antwort = SelectionNotifyEvent {
                        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: e.time,
                        requestor: e.requestor,
                        selection: e.selection,
                        target: e.target,
                        property: if ok { eigenschaft } else { x11rb::NONE },
                    };
                    c.send_event(false, e.requestor, EventMask::NO_EVENT, antwort).map_err(f)?;
                    c.flush().map_err(f)?;
                }
                Event::DestroyNotify(_) => break,
                _ => {}
            }
        }
        let _ = c.destroy_window(w);
        let _ = c.flush();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liste_der_uris() {
        let l = uri_liste(&[PathBuf::from("/gibt/es/nicht/Clip 1.mp4"), PathBuf::from("/x/ä.mp4")]);
        assert_eq!(l, "file:///gibt/es/nicht/Clip%201.mp4\r\nfile:///x/%C3%A4.mp4\r\n");
    }

    /// Braucht einen X-Server: `xvfb-run -a cargo test -p dashcam-player ziehfenster -- --ignored`
    #[test]
    #[ignore]
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    fn ziehfenster_oeffnet_und_schliesst() {
        let ctx = egui::Context::default();
        let texte = Texte { titel: "Clips herausziehen".into(), hinweis: "Von hier ziehen:".into() };
        let z = fenster(vec![PathBuf::from("/tmp/a.mp4")], texte, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(z.rx.try_recv().is_err(), "kein Fehler, noch offen");
        let rx = {
            let Ziehfenster { rx, schliessen } = &z;
            schliessen.store(true, std::sync::atomic::Ordering::Relaxed);
            rx
        };
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(2)), Ok(Meldung::Geschlossen));
    }

    /// Ganzer Ziehvorgang gegen ein nachgebautes Ziel (XDND, Maus über XTEST). Braucht einen X-Server:
    /// `xvfb-run -a cargo test -p dashcam-player ziehfenster -- --ignored`
    #[test]
    #[ignore]
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    fn ziehfenster_legt_ab() {
        use x11rb::connection::Connection;
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::*;
        use x11rb::protocol::xtest::ConnectionExt as _;
        use x11rb::wrapper::ConnectionExt as _;
        let (c, nr) = x11rb::connect(None).unwrap();
        let wurzel = c.setup().roots[nr].root;
        let atom = |n: &[u8]| c.intern_atom(false, n).unwrap().reply().unwrap().atom;
        let (aware, enter, position, status, drop_, finished, auswahl, uri, kopie) = (
            atom(b"XdndAware"),
            atom(b"XdndEnter"),
            atom(b"XdndPosition"),
            atom(b"XdndStatus"),
            atom(b"XdndDrop"),
            atom(b"XdndFinished"),
            atom(b"XdndSelection"),
            atom(b"text/uri-list"),
            atom(b"XdndActionCopy"),
        );
        // Ziel: Fenster bei (500, 400), 300 × 300, versteht XDND 5
        let ziel = c.generate_id().unwrap();
        c.create_window(0, ziel, wurzel, 500, 400, 300, 300, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())
            .unwrap();
        c.change_property32(PropMode::REPLACE, ziel, aware, AtomEnum::ATOM, &[5]).unwrap();
        c.map_window(ziel).unwrap();
        c.flush().unwrap();
        let ctx = egui::Context::default();
        let texte = Texte { titel: "Clips herausziehen".into(), hinweis: "Von hier ziehen:".into() };
        let z = fenster(vec![PathBuf::from("/tmp/a b.mp4")], texte, &ctx);
        std::thread::sleep(std::time::Duration::from_millis(500));
        // Maus: ins Ziehfenster (links oben), drücken, zum Ziel ziehen, loslassen
        let maus = |art: u8, taste: u8, x: i16, y: i16| {
            c.xtest_fake_input(art, taste, x11rb::CURRENT_TIME, wurzel, x, y, 0).unwrap();
            c.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(60));
        };
        maus(MOTION_NOTIFY_EVENT, 0, 40, 20);
        maus(BUTTON_PRESS_EVENT, 1, 0, 0);
        for k in 1..=10 {
            maus(MOTION_NOTIFY_EVENT, 0, 40 + k * 60, 20 + k * 50);
        }
        // Ziel beantwortet Enter/Position und holt beim Ablegen die Liste
        let mut gesehen = (false, false);
        let mut liste = None;
        let ende = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut losgelassen = false;
        while std::time::Instant::now() < ende && liste.is_none() {
            if gesehen.1 && !losgelassen {
                maus(BUTTON_RELEASE_EVENT, 1, 0, 0);
                losgelassen = true;
            }
            let Some(ev) = c.poll_for_event().unwrap() else {
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            };
            match ev {
                Event::ClientMessage(e) if e.type_ == enter => {
                    assert_eq!(e.data.as_data32()[2], uri, "bietet text/uri-list an");
                    gesehen.0 = true;
                }
                Event::ClientMessage(e) if e.type_ == position => {
                    let quelle = e.data.as_data32()[0];
                    let antwort = ClientMessageEvent::new(32, quelle, status, [ziel, 1, 0, 0, kopie]);
                    c.send_event(false, quelle, EventMask::NO_EVENT, antwort).unwrap();
                    c.flush().unwrap();
                    gesehen.1 = true;
                }
                Event::ClientMessage(e) if e.type_ == drop_ => {
                    let d = e.data.as_data32();
                    c.convert_selection(ziel, auswahl, uri, uri, d[2]).unwrap();
                    c.flush().unwrap();
                }
                Event::SelectionNotify(e) => {
                    let r = c.get_property(true, ziel, e.property, AtomEnum::ANY, 0, 1024).unwrap().reply().unwrap();
                    liste = Some(String::from_utf8(r.value).unwrap());
                    let quelle = c.get_selection_owner(auswahl).unwrap().reply().unwrap().owner;
                    let fertig = ClientMessageEvent::new(32, quelle, finished, [ziel, 1, kopie, 0, 0]);
                    c.send_event(false, quelle, EventMask::NO_EVENT, fertig).unwrap();
                    c.flush().unwrap();
                }
                _ => {}
            }
        }
        assert!(gesehen.0 && gesehen.1, "Enter und Position kamen an: {gesehen:?}");
        assert_eq!(liste.as_deref(), Some("file:///tmp/a%20b.mp4\r\n"));
        assert_eq!(z.rx.recv_timeout(std::time::Duration::from_secs(2)), Ok(Meldung::Abgelegt));
    }
}
