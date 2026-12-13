fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");

    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/logo.ico").exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/logo.ico");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to embed assets/logo.ico: {err}");
            }
        }
    }
}
