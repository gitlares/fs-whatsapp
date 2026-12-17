# FS Whats for Apple Silicon

Build on an Apple Silicon Mac with the pinned Rust toolchain and Xcode command line tools.
Run `scripts/check` and follow [the cleanup policy](LIMPIEZA.md).

Set the new Cargo version, update the lockfile and release notes, and choose a
numeric build higher than every build in `appcast.xml`. Run
`packaging/macos/release.sh BUILD` for a local signed ZIP. The script uses
Sparkle 2.10.1, the signing identity and the Sparkle key in the maintainer's
Keychain. Keep the private keys on that Mac.

After pushing a clean main branch, add `--publish` to publish the GitHub
release and update the Sparkle feed. Verify the ZIP URL and build number
in the published feed. Local signing does not provide Apple notarization.
