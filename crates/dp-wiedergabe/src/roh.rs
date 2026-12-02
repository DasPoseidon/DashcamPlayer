//! Die einzigen `unsafe`-Zugriffe des Dekoders: Hardware-Gerät anlegen und an den Codec hängen, Bilder aus dem
//! Grafikspeicher holen. ffmpeg-next kapselt diese Teile von libav nicht.
#![allow(unsafe_code)]

use ff::ffi::{self, AVHWDeviceType as T};
use ffmpeg_next as ff;

/// Hardware-Gerät (`AVBufferRef` eines `AVHWDeviceContext`); gibt sich beim Fallenlassen frei.
pub struct Geraet {
    zeiger: *mut ffi::AVBufferRef,
    pub name: &'static str,
}

impl Drop for Geraet {
    fn drop(&mut self) {
        // SAFETY: eigene Referenz aus av_hwdevice_ctx_create.
        unsafe { ffi::av_buffer_unref(&mut self.zeiger) };
    }
}

/// Gerätearten, die je Betriebssystem versucht werden.
fn kandidaten() -> &'static [(T, &'static str)] {
    #[cfg(target_os = "linux")]
    {
        &[(T::AV_HWDEVICE_TYPE_VAAPI, "vaapi"), (T::AV_HWDEVICE_TYPE_CUDA, "cuda")]
    }
    #[cfg(windows)]
    {
        &[(T::AV_HWDEVICE_TYPE_D3D11VA, "d3d11va"), (T::AV_HWDEVICE_TYPE_DXVA2, "dxva2")]
    }
    #[cfg(target_os = "macos")]
    {
        &[(T::AV_HWDEVICE_TYPE_VIDEOTOOLBOX, "videotoolbox")]
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        &[]
    }
}

/// Gibt es die Hardware überhaupt? Spart Fehlermeldungen von libav beim Versuch (Linux: Gerätedateien).
fn vorhanden(name: &str) -> bool {
    match name {
        "vaapi" => std::path::Path::new("/dev/dri").exists(),
        "cuda" => std::path::Path::new("/dev/nvidiactl").exists(),
        _ => true,
    }
}

/// Unterstützt der Decoder dieses Codecs die Geräteart über `hw_device_ctx`?
fn codec_kann(codec: ff::codec::Id, art: T) -> bool {
    // SAFETY: avcodec_find_decoder liefert einen statischen Zeiger oder NULL; avcodec_get_hw_config liest
    // statische Tabellen und liefert NULL hinter dem Ende.
    unsafe {
        let c = ffi::avcodec_find_decoder(codec.into());
        if c.is_null() {
            return false;
        }
        let mut i = 0;
        loop {
            let k = ffi::avcodec_get_hw_config(c, i);
            if k.is_null() {
                return false;
            }
            if (*k).device_type == art && (*k).methods & ffi::AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0 {
                return true;
            }
            i += 1;
        }
    }
}

/// Erstes Gerät, das sich anlegen lässt und zum Codec passt.
pub fn geraet_fuer(codec: ff::codec::Id) -> Option<Geraet> {
    kandidaten().iter().find_map(|&(art, name)| {
        if !codec_kann(codec, art) || !vorhanden(name) {
            return None;
        }
        let mut zeiger = std::ptr::null_mut();
        // SAFETY: Ausgabezeiger ist gültig; NULL für Gerätename und Optionen ist erlaubt.
        let r = unsafe { ffi::av_hwdevice_ctx_create(&mut zeiger, art, std::ptr::null(), std::ptr::null_mut(), 0) };
        (r >= 0 && !zeiger.is_null()).then_some(Geraet { zeiger, name })
    })
}

/// Gerät an einen noch nicht geöffneten Codec-Kontext hängen; libav wählt dann selbst das Hardware-Format.
pub fn anhaengen(kontext: &mut ff::codec::context::Context, g: &Geraet) {
    // SAFETY: Kontext ist noch nicht geöffnet; av_buffer_ref erhöht nur den Zähler, der Kontext gibt beim
    // Freigeben seine Referenz selbst frei.
    unsafe { (*kontext.as_mut_ptr()).hw_device_ctx = ffi::av_buffer_ref(g.zeiger) };
}

/// Liegt das Bild im Grafikspeicher?
pub fn ist_hardware_bild(b: &ff::util::frame::Video) -> bool {
    // SAFETY: nur lesend.
    unsafe { !(*b.as_ptr()).hw_frames_ctx.is_null() }
}

/// Bild aus dem Grafikspeicher in den Hauptspeicher holen (meist NV12).
pub fn herunterladen(hw: &ff::util::frame::Video, sw: &mut ff::util::frame::Video) -> Result<(), String> {
    // SAFETY: beide Bilder sind gültig; `sw` ist leer und wird von libav belegt.
    let r = unsafe { ffi::av_hwframe_transfer_data(sw.as_mut_ptr(), hw.as_ptr(), 0) };
    if r < 0 { Err(ff::Error::from(r).to_string()) } else { Ok(()) }
}
