fn main() {
    #[cfg(windows)]
    {
        if std::path::Path::new("assets/icon.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico");
            res.set("ProductName", "SwiftView");
            res.set("InternalName", "SwiftView");
            res.set("OriginalFilename", "SwiftView.exe");
            res.set(
                "FileDescription",
                "SwiftView — Spatial tree notepad and code editor",
            );
            res.set("LegalCopyright", "Copyright (c) 2026 SwiftView");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to embed Windows icon resource: {err}");
            }
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
}
