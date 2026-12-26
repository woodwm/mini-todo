fn main() {
    println!("cargo::rustc-check-cfg=cfg(windows_menu)");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    // Windows and Linux have their menus in the window, behind a button.
    if target != "macos" || std::env::var_os("CARGO_FEATURE_WINDOWS_PREVIEW").is_some() {
        println!("cargo::rustc-cfg=windows_menu");
    }

    if target == "windows" {
        println!("cargo:rerun-if-changed=bearing.rc");
        println!("cargo:rerun-if-changed=assets/icons/Bearing.ico");
        embed_resource::compile_for("bearing.rc", ["bearing-desktop"], embed_resource::NONE)
            .manifest_required()
            .expect("failed to embed the Bearing window and executable icon");
    }

    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/promises.m");
        println!("cargo:rerun-if-changed=src/capture.m");
        println!("cargo:rerun-if-changed=src/menu.m");
        println!("cargo:rustc-link-lib=framework=Carbon");
        println!("cargo:rerun-if-changed=src/notifications.m");
        println!("cargo:rustc-link-lib=framework=UserNotifications");
        let mut native = cc::Build::new();
        native.file("src/notifications.m");
        #[cfg(feature = "eventkit")]
        {
            println!("cargo:rerun-if-changed=src/eventkit.m");
            println!("cargo:rustc-link-lib=framework=EventKit");
            native.file("src/eventkit.m");
        }
        native
            .file("src/promises.m")
            .file("src/capture.m")
            .file("src/menu.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("horizons_promises");
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
}
