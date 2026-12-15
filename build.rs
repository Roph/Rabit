use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn collect_tbts(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            println!("cargo:rerun-if-changed={}", path.display());
            collect_tbts(&path, root, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tbt"))
        {
            println!("cargo:rerun-if-changed={}", path.display());
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(has_embedded_logo)");
    println!("cargo:rerun-if-changed=assets/logo.ico");
    println!("cargo:rerun-if-changed=assets/logo.png");
    println!("cargo:rerun-if-changed=assets/tbt");

    if Path::new("assets/logo.png").exists() {
        println!("cargo:rustc-cfg=has_embedded_logo");
    }

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let tbt_dir = Path::new(&manifest_dir).join("assets").join("tbt");
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    if tbt_dir.is_dir() {
        collect_tbts(&tbt_dir, &tbt_dir, &mut found);
    }
    found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");
    let dest = Path::new(&out_dir).join("embedded_tbts.rs");
    let mut code = String::from("pub const EMBEDDED_TBTS: &[(&str, &[u8])] = &[\n");
    for (name, path) in found {
        let abs = fs::canonicalize(&path).unwrap_or(path);
        let abs_str = abs.to_string_lossy();
        let abs_clean = abs_str.strip_prefix(r"\\?\").unwrap_or(&abs_str);
        code.push_str(&format!(
            "    ({:?}, include_bytes!({:?})),\n",
            name, abs_clean
        ));
    }
    code.push_str("];\n");
    fs::write(&dest, code).expect("Failed writing embedded_tbts.rs");

    #[cfg(target_os = "windows")]
    {
        if Path::new("assets/logo.ico").exists() {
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
