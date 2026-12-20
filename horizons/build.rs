fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/promises.m");
        cc::Build::new()
            .file("src/promises.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("horizons_promises");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
