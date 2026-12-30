# Release process

**Status: PLANNED. No release has ever been produced from this repository.** No binary has been signed, packaged, notarised or installed by this repository's tooling, and no installer project exists. This page is guidance to follow on your own machines with your own certificates; check each tool's current documentation, since names and flags change. (It replaces the earlier `RELEASE_SIGNING_AND_INSTALLERS.md`, which said the same.)

## Release blockers on record

1. The project licence is not chosen and no `LICENSE` file exists ([../legal/LICENSE-DECISION.md](../legal/LICENSE-DECISION.md)).
2. VST3 interface provenance and trademark questions are open ([../legal/VST3-PROVENANCE.md](../legal/VST3-PROVENANCE.md)).
3. Windows and macOS have never been built or run ([../platforms/WINDOWS.md](../platforms/WINDOWS.md), [../platforms/MACOS.md](../platforms/MACOS.md)).
4. Re-run `cargo audit` and `cargo deny check` before every release.

## Steps before any release

1. Clean checkout of a tagged commit; `cargo build --release --workspace`. The application refuses a `yamaar-plugin-worker` built from other source, so ship the pair from one build. The identity is computed from the source files (`crates/yamaar-plugin-sandbox/build.rs`); nothing has to be raised by hand. Check the finished package with `yamaar-plugin-run list` and one `yamaar-plugin-run info <class-id>` from inside it, with `YAMAAR_PLUGIN_WORKER` unset.
2. The full verification of [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md) on each target OS, with logs kept (`cargo run --release -p yamaar-tests --example platform_report -- evidence`).
3. Set the version in the workspace `Cargo.toml` and add a `CHANGELOG.md` entry.
4. Run the executable on a clean machine that never had the development tools.
5. Put the notices beside the programs: `docs/legal/THIRD_PARTY_NOTICES.md` and `crates/yamaar-gfx/assets/fonts/Inter-OFL-1.1.txt`. The licence of the embedded typeface asks for its text in every copy.
6. Ship `themes/Graphite Pro.yamtheme` with the programs; the application does not contain it, the user imports it.

## Windows (guidance only)

Build `cargo build --release -p yamaar-app -p yamaar-plugin-worker` (MSVC toolchain) and ship both programs in one folder: without `yamaar-plugin-worker.exe` no plug-in can be used. Sign every `.exe` and the installer (`signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 ...`, then `signtool verify /pa`). Installer options: WiX (MSI), Inno Setup or NSIS; install per-user by default, include an uninstaller, never write into users' project folders. Verify on a clean Windows 10/11 VM.

## macOS (guidance only)

Build both targets (`aarch64-apple-darwin`, `x86_64-apple-darwin`), optionally `lipo -create`. Make an `.app` bundle with `Info.plist` (bundle id, version, `NSMicrophoneUsageDescription` because the app can record, `NSHighResolutionCapable`) and the helper executables inside. Sign with a Developer ID Application certificate and the hardened runtime (`codesign --options runtime --timestamp ...`), package as `.dmg` or `.pkg`, notarise (`xcrun notarytool submit ... --wait`), staple (`xcrun stapler staple`), and verify on a clean Mac with Gatekeeper quarantine.

### What plug-in hosting asks of a signed macOS release

**Nothing of this section was tried**: no Mac, no certificate and no Apple account were available. It is put together from Apple's documentation (*Hardened Runtime*, *Notarizing macOS software before distribution*, *Disable Library Validation Entitlement*) and from how the programs are built.

**Layout.** `yamaar-plugin-worker` lies beside `yamaar-gui` in `YamAarStudio.app/Contents/MacOS/`; that is where it is looked for (`client.rs`, `candidates`). `Contents/Helpers` is not searched. Both programs come from one build, or the application refuses the worker. A universal program is two builds joined with `lipo`: join both programs. The identity of a build includes the target, so the halves only fit when an Apple Silicon process starts the Apple Silicon half of the worker and a process under Rosetta the Intel half. That is what macOS is expected to do; check it on an Apple Silicon Mac with *Open using Rosetta* (a misfit shows as "is from another build").

**Processors.** Apple Silicon loads plug-ins with an `arm64` half, an Intel process those with an `x86_64` half; `arm64e`-only plug-ins are not expected to load. Rosetta is how a user runs Intel-only plug-ins: the whole application, not one plug-in.

**Entitlements.** Code that is loaded into a process has none of its own and gets those of the program. The worker loads the plug-ins, so the worker carries what plug-ins need, and the application keeps the strict settings:

| Entitlement | Program | Why |
|---|---|---|
| `com.apple.security.cs.disable-library-validation` | worker | **required**: with the hardened runtime a program otherwise loads only code signed by Apple or by the same team, so no other maker's plug-in would load |
| `com.apple.security.cs.allow-jit`, `com.apple.security.cs.allow-unsigned-executable-memory` | worker | for plug-ins that write machine code at run time; without them those plug-ins crash. Recommended for a host; decide with real plug-ins |
| `com.apple.security.device.audio-input` | application | recording, together with `NSMicrophoneUsageDescription`. The worker opens no audio device |
| `com.apple.security.get-task-allow` | none | notarisation refuses a program that has it |
| `com.apple.security.app-sandbox` | none | the App Sandbox would keep the worker from the plug-in folders and from its own shared memory |

`worker.entitlements`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>com.apple.security.cs.disable-library-validation</key><true/>
  <key>com.apple.security.cs.allow-jit</key><true/>
  <key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/>
</dict></plist>
```

**Order.** Inner code first, the bundle last, never `--deep`:

```
codesign --force --options runtime --timestamp --entitlements worker.entitlements -s "Developer ID Application: ..." YamAarStudio.app/Contents/MacOS/yamaar-plugin-worker
codesign --force --options runtime --timestamp --entitlements app.entitlements -s "Developer ID Application: ..." YamAarStudio.app
codesign --verify --strict --verbose=2 YamAarStudio.app
codesign -d --entitlements - YamAarStudio.app/Contents/MacOS/yamaar-plugin-worker
ditto -c -k --keepParent YamAarStudio.app YamAarStudio.zip
xcrun notarytool submit YamAarStudio.zip --keychain-profile <profile> --wait
xcrun stapler staple YamAarStudio.app
spctl --assess --type execute --verbose YamAarStudio.app
```

Every other program in the bundle (`yamaar`, `yamaar-plugin-scan`, `yamaar-plugin-run`) is signed like the worker is, without its entitlements. `yamaar-plugin-run` loads plug-ins itself only with `YAMAAR_PLUGIN_BACKEND=inprocess`; the same goes for the application, where in-process hosting therefore does not work in a signed release.

**What a user meets.** A plug-in that was downloaded and is not notarised is stopped by macOS itself until the user allows it in the privacy settings; the plug-in manager then lists it with the system's message. An unsigned local build needs none of the above: on Apple Silicon the linker signs programs for the own machine, and without the hardened runtime there is no library validation.

## Linux

A tarball with the executables is enough (`yamaar-gui`, `yamaar`, `yamaar-plugin-worker`, `yamaar-plugin-scan`, `yamaar-plugin-run`; keep the worker next to `yamaar-gui`, or, in a `bin`/`libexec` layout, in `libexec/yamaarstudio/` or `lib/yamaarstudio/` beside `bin/`). ALSA and X11 libraries are loaded by name at run time and must exist on the user's system.

## Records to keep with a release

SHA-256 of every shipped file, the exact commit, test logs per OS, signing/notarisation output, and a written statement of what was NOT verified.
