fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/promises.m");
        println!("cargo:rerun-if-changed=src/capture.m");
        println!("cargo:rerun-if-changed=src/menu.m");
        println!("cargo:rustc-link-lib=framework=Carbon");
        cc::Build::new()
            .file("src/promises.m")
            .file("src/capture.m")
            .file("src/menu.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("horizons_promises");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
