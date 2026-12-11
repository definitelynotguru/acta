use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=src/macos.swift");
    println!("cargo:rerun-if-changed=src/macos_state.swift");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        println!("cargo:rustc-env=AW_WATCHER_WINDOW_SWIFT_HELPER=");
        return;
    }

    println!("cargo:rustc-link-lib=framework=ApplicationServices");
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo");
    let helper = Path::new(&out_dir).join("aw-watcher-window-macos");
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        Ok(other) => panic!("unsupported macOS architecture for Swift helper: {other}"),
        Err(err) => panic!("CARGO_CFG_TARGET_ARCH unavailable: {err}"),
    };
    let target = format!("{arch}-apple-macosx12.0");
    let status = Command::new("swiftc")
        .arg("-target")
        .arg(target)
        .arg("src/macos.swift")
        .arg("src/macos_state.swift")
        .arg("-o")
        .arg(&helper)
        .status()
        .expect("swiftc is required to build the macOS window helper");
    if !status.success() {
        panic!("swiftc failed while building aw-watcher-window-macos");
    }
    println!(
        "cargo:rustc-env=AW_WATCHER_WINDOW_SWIFT_HELPER={}",
        helper.display()
    );
}
