fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        println!("cargo:rerun-if-changed=src/platform/macos_usb.c");
        cc::Build::new()
            .file("src/platform/macos_usb.c")
            .warnings(true)
            .compile("dockbat_macos_usb");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
}
