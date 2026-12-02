fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "macos" {
        println!("cargo:rerun-if-changed=src/platform/macos_usb.c");
        cc::Build::new()
            .file("src/platform/macos_usb.c")
            .warnings(true)
            .compile("halodock_macos_usb");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
    // The executable's icon and version info. Needs the Windows resource compiler, so it only
    // runs when building on Windows (cross-checks from other systems skip it).
    #[cfg(windows)]
    if target_os == "windows" {
        println!("cargo:rerun-if-changed=assets/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "Halo Dock");
        res.set("ProductName", "Halo Dock");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
}
