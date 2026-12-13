fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_logo)");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");

    if std::path::Path::new("assets/logo.png").exists() {
        println!("cargo:rustc-cfg=has_embedded_logo");
    }

    #[cfg(target_os = "windows")]
    {
        if std::path::Path::new("assets/logo.ico").exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/logo.ico");
            res.set("ProductName", "Rabit");
            res.set("FileDescription", "Rabit Tablature Studio");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to embed assets/logo.ico: {err}");
            }
        }
    }
}
