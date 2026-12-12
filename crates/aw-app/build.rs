fn main() {
    println!("cargo:rerun-if-env-changed=AW_VERSION");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_ENDPOINTS");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_PUBLIC_KEY");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_BUNDLE_TYPE");
    println!("cargo:rerun-if-env-changed=ACTA_COMMIT_HASH");
    let hash = std::env::var("ACTA_COMMIT_HASH").ok().or_else(|| {
        std::process::Command::new("git")
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|hash| hash.trim().to_string())
            .filter(|hash| !hash.is_empty())
    });
    println!(
        "cargo:rustc-env=ACTA_COMMIT_HASH={}",
        hash.as_deref().unwrap_or("unknown")
    );
}
