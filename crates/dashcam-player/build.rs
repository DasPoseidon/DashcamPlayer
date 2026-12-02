//! Unter Windows: Programmsymbol und Angaben in die EXE einbetten.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/icon.ico");
        r.set("ProductName", "DashcamPlayer");
        r.set("FileDescription", "DashcamPlayer – Videoplayer für Dashcam-Material");
        if let Err(e) = r.compile() {
            println!("cargo:warning=Programmsymbol nicht eingebettet: {e}");
        }
    }
}
