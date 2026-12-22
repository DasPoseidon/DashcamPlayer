//! Die einzigen `unsafe`-Zugriffe: Felder von libav-Strukturen, für die ffmpeg-next keine Methode anbietet.
#![allow(unsafe_code)]

use ffmpeg_next as ff;
use std::ffi::CStr;

/// `AVFormatContext.start_time` (µs) oder `None`.
pub fn startzeit(ictx: &ff::format::context::Input) -> Option<i64> {
    // SAFETY: Zeiger aus einem gültigen, geöffneten Kontext; nur lesend.
    let s = unsafe { (*ictx.as_ptr()).start_time };
    (s != ff::ffi::AV_NOPTS_VALUE).then_some(s)
}

/// `AVCodecParameters.video_delay` eines Eingangsstroms.
pub fn video_verzug(st: &ff::format::stream::Stream) -> i32 {
    // SAFETY: gültiger Strom des offenen Kontexts; nur lesend.
    unsafe { (*st.parameters().as_ptr()).video_delay }
}

/// `codec_tag` und `disposition` des Ausgangsstroms setzen.
pub fn strom_feinheiten(ost: &mut ff::format::stream::StreamMut, codec_tag: u32, disposition: i32) {
    // SAFETY: Strom des noch nicht geschriebenen Ausgangskontexts; Felder sind einfache Zahlen.
    unsafe {
        let st = ost.as_mut_ptr();
        (*(*st).codecpar).codec_tag = codec_tag;
        (*st).disposition = disposition;
    }
}

/// `codec_tag` und `disposition` eines Eingangsstroms.
pub fn strom_kennung(st: &ff::format::stream::Stream) -> (u32, i32) {
    // SAFETY: nur lesend.
    unsafe { ((*st.parameters().as_ptr()).codec_tag, (*st.as_ptr()).disposition) }
}

/// Würde das Ausgabeformat die Kennung (`codec_tag`) des Eingangs übernehmen? Regel der ffmpeg-Kommandozeile
/// beim Stromkopieren (`streamcopy_init`): ja, wenn das Format keine Kennungstabelle hat, die Kennung dort zu
/// diesem Codec gehört oder es für den Codec gar keine Kennung kennt.
pub fn kennung_behalten(octx: &ff::format::context::Output, codec: ff::codec::Id, tag: u32) -> bool {
    // SAFETY: `oformat` des gültigen Ausgangskontexts; die Tabellen sind statische libav-Daten.
    unsafe {
        let of = (*octx.as_ptr()).oformat;
        let tabelle = (*of).codec_tag;
        if tabelle.is_null() {
            return true;
        }
        let id: ff::ffi::AVCodecID = codec.into();
        if ff::ffi::av_codec_get_id(tabelle, tag) == id {
            return true;
        }
        let mut t = 0u32;
        ff::ffi::av_codec_get_tag2(tabelle, id, &mut t) == 0
    }
}

/// Eingabeformat nach Namen (z. B. `concat`).
pub fn eingabeformat(name: &CStr) -> Option<ff::format::format::Input> {
    // SAFETY: libav liefert einen Zeiger auf eine statische Formatbeschreibung oder NULL.
    let p = unsafe { ff::ffi::av_find_input_format(name.as_ptr()) };
    // SAFETY: nicht NULL geprüft; `Input` hält nur den Zeiger.
    (!p.is_null()).then(|| unsafe { ff::format::format::Input::wrap(p as *mut _) })
}

/// Sucht das Eingabeformat nach Darstellungszeit (`AVFMT_SEEK_TO_PTS`)?
pub fn sucht_nach_pts(ictx: &ff::format::context::Input) -> bool {
    // SAFETY: `iformat` eines offenen Kontexts ist gültig; nur lesend.
    unsafe { (*(*ictx.as_ptr()).iformat).flags & ff::ffi::AVFMT_SEEK_TO_PTS != 0 }
}

/// Verlangt das Ausgabeformat streng steigende DTS (kein `AVFMT_TS_NONSTRICT`)?
pub fn strenge_zeitstempel(octx: &ff::format::context::Output) -> bool {
    // SAFETY: `oformat` eines gültigen Ausgangskontexts; nur lesend.
    unsafe { (*(*octx.as_ptr()).oformat).flags & ff::ffi::AVFMT_TS_NONSTRICT == 0 }
}

/// Automatische Bitstrom-Filter des Muxers abschalten (`AVFMT_FLAG_AUTO_BSF`). Der MP4-Muxer schaltet sonst
/// `aac_adtstoasc` ein, wenn das **erste** Tonpaket zufällig mit dem ADTS-Muster (0xFFF…) beginnt – bei Ton, der schon
/// ohne ADTS vorliegt, scheitert danach jedes Paket mit „Invalid data found“.
pub fn ohne_auto_filter(octx: &mut ff::format::context::Output) {
    // SAFETY: gültiger Ausgangskontext vor dem Schreiben des Kopfs; `flags` ist eine einfache Zahl.
    unsafe { (*octx.as_mut_ptr()).flags &= !ff::ffi::AVFMT_FLAG_AUTO_BSF }
}

/// Größe der Codec-Beschreibung (`extradata`) eines Eingangsstroms.
pub fn beschreibung_groesse(st: &ff::format::stream::Stream) -> i32 {
    // SAFETY: nur lesend.
    unsafe { (*st.parameters().as_ptr()).extradata_size }
}
