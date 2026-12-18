//! Compiles translations and embeds the macOS frameworks the app draws with.

fn main() {
    assert_eq!(
        std::env::var("TARGET").as_deref(),
        Ok("aarch64-apple-darwin"),
        "FS Whats requires macOS on Apple Silicon"
    );
    fastframe_i18n::build::compile_catalogs("assets/i18n");

    println!("cargo:rerun-if-changed=src/macos/thumbnail.m");
    println!("cargo:rerun-if-changed=src/macos/preview.m");
    println!("cargo:rustc-link-lib=framework=Quartz");
    println!("cargo:rerun-if-changed=src/macos/markup.m");
    println!("cargo:rerun-if-changed=src/macos/video.m");
    let mut native = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_DEMO").is_some() {
        println!("cargo:rerun-if-changed=src/macos/conversations.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
        native.file("src/macos/conversations.m");
    }
    native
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
