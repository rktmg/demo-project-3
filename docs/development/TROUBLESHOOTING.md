# Troubleshooting

Short answers; deeper material in [DEBUGGING.md](DEBUGGING.md).

| Problem | Answer |
|---|---|
| `cargo run --bin yamaar_gui` says no such binary | the name is `yamaar-gui`: `cargo run --release -p yamaar-app --bin yamaar-gui` |
| Build ends with "Bus error" in the linker | the disk is full; a full build needs about 25 GB. Free space (`cargo clean`, remove `/tmp/yamaar-*` and old `target` data) |
| "no system font found" from `--studio-screenshot` | the embedded Inter could not be read (it cannot be missing: it is compiled in) and no system font was found; check `crates/yamaar-gfx/assets/fonts/` and `sysfont.rs` |
| Tests that need X11 fail | run under `xvfb-run -a`; kill leftover `Xvfb` processes; stale `/tmp/.X*-lock` files are tolerated by the harness |
| `editor_x11` test fails without Xvfb | install Xvfb or set `YAMAAR_ALLOW_NO_XVFB=1` to skip knowingly |
| Golden test fails after an intended UI change | review the diff images, then `YAMAAR_UPDATE_GOLDEN=1 cargo test -p yamaar-gui-tests --test golden` |
| "No plugin can be scanned or loaded" | `yamaar-plugin-worker` was not found next to the executable, or the one found is from other source: build both (`cargo build --release -p yamaar-app -p yamaar-plugin-worker`) or set `YAMAAR_PLUGIN_WORKER`, then open the page again |
| A plug-in is not listed at all | it is not in a folder that is searched (add the folder in the Plug-in Manager), or its format does not exist on this system: VST3 and LV2 on Linux, VST3 on Windows, VST3 and AU on macOS. If one of `YAMAAR_VST3_FOLDERS`, `YAMAAR_LV2_FOLDERS`, `YAMAAR_AU_FOLDERS` is set, only the folders in them are searched |
| "it is built for ..., this program for ..." / "... plug-ins cannot be loaded on ..." | the plug-in is for another processor or system; get the build for this one |
| An LV2 plug-in failed validation: "needs what this host does not have", "uses CV ports", "up to 2 of each are supported" | the host cannot run it; the text names the reason. Nothing is wrong with the installation |
| "cannot load the module: ...: cannot open shared object file" | a library the plug-in needs is not installed; `ldd <file>` lists them |
| A plug-in's window does not open: "of a kind that cannot be shown here" | an LV2 window made with Gtk or Qt; use the application's own controls |
| "crashed: signal 11" (Linux, macOS), "crashed: exception 0xC0000005" (Windows) | the plug-in accessed memory it must not. The application is not affected; **Rescan All** tries it again |
| No audio devices listed | on Linux a sound server (PulseAudio, PipeWire), JACK or ALSA (`libasound.so.2`) must be there; the `null` device always works for tests; `yamaar devices` shows what is found |
| MP3 / Ogg export fails | install `ffmpeg` with the needed encoder or set `YAMAAR_FFMPEG` |
| A project will not save "newer than known" | the file was written by a newer program; this version does not save it, so nothing is overwritten. Save it with the newer program. |
| Old project: first Save only shows a message | that is the upgrade confirmation; Save again to convert (original kept as `.v<N>.bak`) |
| UI too small/large | `YAMAAR_SCALE=1.0..2.0` or Settings > interface scale |
| Real-time priority warning in the terminal | the OS refused it; audio still works; `YAMAAR_RT_PRIORITY=0` silences the request |
| Need verbose logs | `YAMAAR_LOG=debug` (see DEBUGGING) |
