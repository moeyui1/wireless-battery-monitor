use std::env;
use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=devices");

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let devices_dir = Path::new(&manifest_dir).join("devices");
    let mut files: Vec<String> = Vec::new();

    if let Ok(entries) = fs::read_dir(&devices_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    println!("cargo:rerun-if-changed=devices/{name}");
                    files.push(name.to_string());
                }
            }
        }
    }
    files.sort();

    let mut generated = String::from("pub const BUILTIN_TOMLS: &[(&str, &str)] = &[\n");
    for name in files {
        let abs = devices_dir.join(&name);
        let abs_str = abs.to_string_lossy().replace('\\', "/");
        generated.push_str(&format!("    ({name:?}, include_str!({abs_str:?})),\n"));
    }
    generated.push_str("];\n");

    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    fs::write(Path::new(&out_dir).join("builtin_devices.rs"), generated)
        .expect("write builtin_devices.rs");
}
