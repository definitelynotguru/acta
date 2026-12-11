fn main() {
    println!("cargo:rerun-if-env-changed=AW_VERSION");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_ENDPOINTS");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_PUBLIC_KEY");
    println!("cargo:rerun-if-env-changed=ACTA_UPDATE_BUNDLE_TYPE");
}
