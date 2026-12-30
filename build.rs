fn main() {
    println!("cargo:rustc-check-cfg=cfg(embedded_pdfium)");
    #[cfg(windows)]
    {
        let icon_path = std::path::Path::new("assets/app.ico");
        println!("cargo:rerun-if-changed=assets/app.ico");
        if icon_path.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set("ProductName", "FolioLab");
            res.set("FileDescription", "FolioLab");
            res.set_icon("assets/app.ico");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to embed Windows icon: {err}");
            }
        }
        // Optionally embed pdfium.dll into a single standalone Windows executable when present.
        let pdfium_candidates = [
            std::path::Path::new("runtime/windows-x64/pdfium.dll"),
            std::path::Path::new("../pdfium.dll"),
        ];
        if let Some(found) = pdfium_candidates.iter().find(|p| p.is_file()) {
            if let Ok(abs) = std::fs::canonicalize(found) {
                println!("cargo:rerun-if-changed={}", abs.display());
                println!("cargo:rustc-cfg=embedded_pdfium");
                println!("cargo:rustc-env=EMBEDDED_PDFIUM_PATH={}", abs.display());
            }
        }
    }
}
