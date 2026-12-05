use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let payload_dir = manifest_dir.join("payload");
    let desktop_bin = payload_dir.join("glasspad-desktop.exe");
    let cli_bin = payload_dir.join("glasspad.exe");

    println!("cargo:rerun-if-changed={}", desktop_bin.display());
    println!("cargo:rerun-if-changed={}", cli_bin.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let desktop_lit = if desktop_bin.exists() {
        format!("include_bytes!(r#\"{}\"#)", desktop_bin.display())
    } else {
        "&[]".to_string()
    };
    let cli_lit = if cli_bin.exists() {
        format!("include_bytes!(r#\"{}\"#)", cli_bin.display())
    } else {
        "&[]".to_string()
    };

    let code = format!(
        "pub const HAS_EMBEDDED_DESKTOP: bool = {};\n\
         pub const EMBEDDED_DESKTOP: &[u8] = {};\n\
         pub const HAS_EMBEDDED_CLI: bool = {};\n\
         pub const EMBEDDED_CLI: &[u8] = {};\n",
        desktop_bin.exists(),
        desktop_lit,
        cli_bin.exists(),
        cli_lit,
    );
    fs::write(out_dir.join("embedded_payload.rs"), code).expect("write embedded_payload.rs");

    tauri_build::build();
}
