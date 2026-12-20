//! Compiles translations and embeds the macOS frameworks the app draws with.

fn main() {
    assert_eq!(
        std::env::var("TARGET").as_deref(),
        Ok("aarch64-apple-darwin"),
        "FS Whats requires macOS on Apple Silicon"
    );

    if std::env::var_os("CARGO_FEATURE_SWIFT").is_some() {
        swift();
    }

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
    let mut native = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_SWIFT").is_none()
        || std::env::var_os("FS_WHATS_SKIP_SWIFT").is_some()
    {
        native.file("src/macos/history.m");
    }
    native
        .file("src/macos/new_chat.m")
        .file("src/macos/chat_search.m")
        .file("src/macos/chat_list.m")
        .file("src/macos/rail.m")
        .file("src/macos/header.m")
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

/// Compiles the views written in Swift (`swift/`, with the UniFFI bindings in
/// `swift/Generated/`) into one static library and links it. The module cache
/// and the library live in `OUT_DIR`, inside the build cache, so nothing else
/// is written. The Swift runtime is the system's (`/usr/lib/swift`).
/// `FS_WHATS_SKIP_SWIFT=1` skips it, for `scripts/swift-bindings`, which needs
/// the Rust library before the bindings exist.
fn swift() {
    use std::{path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=swift");
    println!("cargo:rerun-if-env-changed=FS_WHATS_SKIP_SWIFT");
    if std::env::var_os("FS_WHATS_SKIP_SWIFT").is_some() {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let generated = PathBuf::from("swift/Generated");
    let mut sources: Vec<PathBuf> = ["swift", "swift/Generated"]
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).expect("swift sources").flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "swift"))
        .collect();
    sources.sort();
    let debug = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    let target = "arm64-apple-macos14.0";
    let library = out.join("libfs_whats_swift.a");
    let status = Command::new("swiftc")
        .args(["-emit-library", "-static", "-parse-as-library"])
        .args(["-module-name", "FsWhatsSwift", "-swift-version", "5"])
        .args(["-target", target])
        .args(["-import-objc-header", "swift/HistoryABI.h"])
        .args(if std::env::var_os("CARGO_FEATURE_DEMO").is_some() {
            vec!["-D", "FS_WHATS_DEMO"]
        } else {
            vec![]
        })
        .arg(if debug { "-Onone" } else { "-O" })
        .args(if debug { vec!["-g"] } else { vec![] })
        .arg("-module-cache-path")
        .arg(out.join("swift-modules"))
        .arg("-Xcc")
        .arg(format!(
            "-fmodule-map-file={}",
            generated.join("fs_whatsFFI.modulemap").display()
        ))
        .arg("-I")
        .arg(&generated)
        .arg("-o")
        .arg(&library)
        .args(&sources)
        .status()
        .expect("swiftc is part of Xcode's command line tools");
    assert!(status.success(), "swiftc failed");

    let swiftc = Command::new("xcrun")
        .args(["--find", "swiftc"])
        .output()
        .expect("xcrun");
    let swiftc = PathBuf::from(String::from_utf8_lossy(&swiftc.stdout).trim());
    let toolchain = swiftc.parent().and_then(|bin| bin.parent());
    let sdk = Command::new("xcrun")
        .args(["--show-sdk-path"])
        .output()
        .expect("xcrun");
    let sdk = PathBuf::from(String::from_utf8_lossy(&sdk.stdout).trim());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=fs_whats_swift");
    println!(
        "cargo:rustc-link-search=native={}",
        sdk.join("usr/lib/swift").display()
    );
    if let Some(toolchain) = toolchain {
        // Swift's small static back-deployment libraries, when the toolchain has any.
        println!(
            "cargo:rustc-link-search=native={}",
            toolchain.join("lib/swift/macosx").display()
        );
    }
    println!("cargo:rustc-link-arg=-mmacosx-version-min=14.0");
    for crate_type in ["bins", "tests", "examples"] {
        println!("cargo:rustc-link-arg-{crate_type}=-Wl,-rpath,/usr/lib/swift");
    }
}
