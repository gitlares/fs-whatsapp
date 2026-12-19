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
    println!("cargo:rerun-if-changed=src/macos/chat_search.m");
    println!("cargo:rerun-if-changed=src/macos/new_chat.m");
    println!("cargo:rerun-if-changed=src/macos/chat_list.m");
    println!("cargo:rerun-if-changed=src/macos/chat_list.h");
    println!("cargo:rerun-if-changed=src/macos/rail.m");
    println!("cargo:rerun-if-changed=src/macos/header.m");
    println!("cargo:rerun-if-changed=src/macos/history.m");
    println!("cargo:rerun-if-changed=src/macos/call_controls.m");
    println!("cargo:rerun-if-changed=src/macos/labels.m");
    println!("cargo:rerun-if-changed=src/macos/composer.m");
    println!("cargo:rerun-if-changed=src/macos/label_manager.m");
    println!("cargo:rerun-if-changed=src/macos/settings.m");
    println!("cargo:rerun-if-changed=src/macos/sheet.m");
    println!("cargo:rerun-if-changed=src/macos/info_column.m");
    println!("cargo:rerun-if-changed=src/macos/emoji_panel.m");
    cc::Build::new()
        .file("src/macos/new_chat.m")
        .file("src/macos/chat_search.m")
        .file("src/macos/chat_list.m")
        .file("src/macos/rail.m")
        .file("src/macos/header.m")
        .file("src/macos/history.m")
        .file("src/macos/call_controls.m")
        .file("src/macos/labels.m")
        .file("src/macos/composer.m")
        .file("src/macos/label_manager.m")
        .file("src/macos/settings.m")
        .file("src/macos/sheet.m")
        .file("src/macos/info_column.m")
        .file("src/macos/emoji_panel.m")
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
        "CoreText",
        "CoreImage",
        "Metal",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
