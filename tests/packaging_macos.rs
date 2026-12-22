//! The macOS bundle carries the launch agent that starts FS Whats in the tray
//! at login, exactly as fastframe-autostart registers it.
use std::fs;
use std::path::PathBuf;

/// A packaging file as committed. A Windows checkout may turn its line
/// endings into CRLF; the bundle is built on macOS, from LF.
fn packaging(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("packaging/macos")
        .join(file);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

#[test]
fn the_bundle_carries_the_agent_that_starts_in_the_tray() {
    let id = "com.gitlares.fswhats";
    assert!(packaging("Info.plist").contains(&format!("<string>{id}</string>")));
    assert_eq!(
        packaging("autostart.plist"),
        fastframe_autostart::macos_agent_plist(id, fastframe_autostart::START_HIDDEN),
        "the committed agent is the one the crate expects"
    );
    let bundle = packaging("bundle.sh");
    assert!(bundle.contains(&format!("identifier={id}\n")));
    assert!(
        bundle.contains(
            r#""$here/autostart.plist" "$app/Contents/Library/LaunchAgents/$identifier.autostart.plist""#
        ),
        "bundle.sh copies it where SMAppService looks: {}",
        fastframe_autostart::macos_agent_plist_name(id)
    );
}

#[test]
fn the_bundle_requires_apple_silicon_and_uses_the_appkit_window() {
    assert!(packaging("bundle.sh").contains(r#"[[ "$(lipo -archs "$binary")" == arm64 ]]"#));
    assert!(include_str!("../src/main.rs").contains("fs_run_window("));
    let host = include_str!("../swift/Application.swift");
    assert!(host.contains("@_cdecl(\"fs_run_window\")"));
    assert!(host.contains("NSApp.run()"));
    assert!(packaging("bundle.sh").contains("InterVariable.ttf"));
}

#[test]
fn fs_wink_is_used_for_the_bundle_and_the_menu_bar() {
    assert!(
        packaging("Info.plist")
            .contains("<key>CFBundleIconFile</key><string>FS-Wink.icns</string>")
    );
    let bundle = packaging("bundle.sh");
    assert!(bundle.contains("$here/FS-Wink-Plano.png"));
    assert!(bundle.contains("$app/Contents/Resources/FS-Wink.icns"));
    assert!(packaging("FS-Wink-Plano.svg").contains("<title>FS Wink</title>"));
    assert_eq!(
        packaging("FS-Wink-Plano.svg"),
        include_str!("../packaging/icons/fs-whats-small.svg").replace("\r\n", "\n")
    );
}

#[test]
fn sparkle_uses_the_signed_fs_whats_feed() {
    let plist = packaging("Info.plist");
    let feed = "https://raw.githubusercontent.com/gitlares/fs-whatsapp/main/appcast.xml";
    assert!(plist.contains(&format!("<key>SUFeedURL</key><string>{feed}</string>")));
    let key = plist
        .split_once("<key>SUPublicEDKey</key><string>")
        .unwrap()
        .1
        .split_once("</string>")
        .unwrap()
        .0;
    assert_eq!(key.len(), 44);
    assert!(packaging("bundle.sh").contains("Contents/Frameworks/Sparkle.framework"));
    assert!(packaging("release.sh").contains("sign_update"));
}
