fn main() {
    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/icon.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            let sdk_bin = r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.22621.0\x64";
            if std::path::Path::new(sdk_bin).exists() {
                res.set_toolkit_path(sdk_bin);
            }
            res.set_icon("assets/icon.ico");
            res.set("ProductName", "NEUROAPEX");
            res.set("FileDescription", "NEUROAPEX — Rust Neuroevolution Racing Simulator");
            res.set("LegalCopyright", "NEUROAPEX Studio");
            if let Err(e) = res.compile() {
                println!("cargo:warning=winresource failed: {e}");
            }
        }
    }
}
