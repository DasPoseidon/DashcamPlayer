//! Vorführ-Bibliothek ohne Dateien: eine Fahrt mit drei Perspektiven (Testbild), GPS-Runde, Telemetrie, Ereignissen.

use crate::{
    Bibliothek, Clip, DateiAnalyse, FahrtEreignis, FahrtEreignisArt, GpsPunkt, HudPunkt, PerspektivenSpur, Quelle, Teil,
};
use dc_format::ereignis::{Einordnung, Grund, Sicherung};
use dc_heuristik::Rolle;

pub fn demo() -> Bibliothek {
    let dauer = 120.0;
    let clips: Vec<Clip> = [(Rolle::Front, [70, 110, 60]), (Rolle::Heck, [90, 80, 110]), (Rolle::Links, [110, 90, 60])]
        .into_iter()
        .map(|(rolle, farbe)| Clip {
            quelle: Quelle::Testbild { farbe, breite: 640, hoehe: 360, bilder_je_s: 30.0 },
            name: format!("Demo {}", rolle.name()),
            rolle,
            aufnahme: Some("20261128174103".into()),
            start_s: Some(1_795_887_663.0),
            einordnung: Einordnung { sicherung: Sicherung::Ungesichert, grund: None, merkmal: String::new() },
            duplikat_von: None,
            inhalt: None,
            analyse: DateiAnalyse {
                dauer_s: Some(dauer),
                breite: 640,
                hoehe: 360,
                codec: "Testbild".into(),
                bilder_je_s: Some(30.0),
                ..Default::default()
            },
        })
        .collect();
    let spuren = (0..clips.len())
        .map(|i| PerspektivenSpur {
            rolle: clips[i].rolle,
            teile: vec![Teil { clip: i, start_s: 0.0, dauer_s: dauer, nur_telemetrie: false }],
        })
        .collect();
    let n = (dauer * 5.0) as usize;
    let gps = (0..n)
        .map(|i| {
            let t = i as f64 / 5.0;
            let w = t / dauer * std::f64::consts::TAU;
            GpsPunkt {
                t_s: t,
                lat: 51.5 + 0.01 * w.sin(),
                lon: 7.5 + 0.016 * w.cos(),
                kmh: Some(50.0 + 30.0 * (w * 2.0).sin()),
                // Kurs entlang des Kreises (gegen den Uhrzeigersinn: Tangente)
                kurs: Some((90.0 - (w.to_degrees() + 90.0)).rem_euclid(360.0)),
            }
        })
        .collect();
    let hud = (0..n)
        .map(|i| {
            let t = i as f64 / 5.0;
            let w = t / dauer * std::f64::consts::TAU;
            HudPunkt {
                t_s: t,
                kmh: Some(50.0 + 30.0 * (w * 2.0).sin()),
                gang: Some("D".into()),
                lenkwinkel: Some(20.0 * w.cos()),
                blinker_links: (30.0..40.0).contains(&t) && (t * 2.0) as i64 % 2 == 0,
                blinker_rechts: false,
                bremse: (55.0..60.0).contains(&t),
                autopilot: Some("Aus".into()),
                // Gas beim Beschleunigen, G-Kraft aus der Tempoänderung, Spitze beim starken Bremsen
                gaspedal: Some((40.0 * (w * 2.0).cos()).max(0.0) + 5.0),
                g: Some(0.04 + 0.15 * (w * 2.0).cos().abs() + 0.48 * (-(t - 57.0).powi(2)).exp()),
            }
        })
        .collect();
    let fahrt = crate::Fahrt {
        start_s: 1_795_887_663.0,
        dauer_s: dauer,
        spuren,
        luecken: vec![],
        gps,
        hud,
        ereignisse: vec![
            FahrtEreignis { t_s: 57.0, art: FahrtEreignisArt::StarkesBremsen { g: 0.52 } },
            FahrtEreignis { t_s: 60.0, art: FahrtEreignisArt::Gesichert(Some(Grund::Hupe)) },
        ],
        zuschnitt: false,
    };
    Bibliothek { clips, fahrten: vec![fahrt], ..Default::default() }
}
