//! Compiles translations and embeds the macOS frameworks the app draws with.

fn main() {
    fastframe_i18n::build::compile_catalogs("assets/i18n");

    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/macos/thumbnail.m");
        println!("cargo:rerun-if-changed=src/macos/preview.m");
        println!("cargo:rustc-link-lib=framework=Quartz");
        println!("cargo:rerun-if-changed=src/macos/markup.m");
        println!("cargo:rerun-if-changed=src/macos/video.m");
        cc::Build::new()
            .file("src/macos/video.m")
            .file("src/macos/thumbnail.m")
            .file("src/macos/preview.m")
            .file("src/macos/markup.m")
            .flag("-fobjc-arc")
            .compile("fs_whats_thumbnail");
        for framework in [
            "CoreGraphics",
            "Foundation",
            "ImageIO",
            "AVFoundation",
            "CoreVideo",
            "CoreMedia",
            "Accelerate",
            "Metal",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
