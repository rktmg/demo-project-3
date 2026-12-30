# Linux

**The only platform on which this project has been built, linked, run and tested** (x86_64, a cloud virtual machine, no sound card). Status words as in [../architecture/OVERVIEW.md](../architecture/OVERVIEW.md).

| Item | Status |
|---|---|
| Native release build of all binaries | IMPLEMENTED, recorded in [../testing/evidence/campaign-11-1/PLATFORM_REPORT.md](../testing/evidence/campaign-11-1/PLATFORM_REPORT.md) |
| Window (X11 via `dlopen("libX11.so.6")`) | IMPLEMENTED; run under Xvfb with synthetic input; **no window manager and no real display tested** (fullscreen/maximise with a real WM unverified) |
| Audio (ALSA via `dlopen("libasound.so.2")`) | IMPLEMENTED; tested against ALSA's `null` device; **no real sound hardware** |
| Audio (PulseAudio / PipeWire via `libpulse`, JACK via `libjack`, loaded when present) | IMPLEMENTED; tested against real servers with virtual devices; **no real sound hardware** ([AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md)) |
| MIDI (ALSA raw MIDI) | IMPLEMENTED; no hardware tested |
| Plug-in hosting (VST3 and LV2, out-of-process worker, shared memory with sealed `memfd`, X11 windows) | IMPLEMENTED; run with our fixtures and with real plug-ins, headless ([PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Recorded third-party runs*) |
| Wayland | not implemented; XWayland would apply |
| Tests | 2182 workspace tests passed, 0 failed, 1 ignored; 740 headless GUI and 209 plug-in-host tests (subsets) in the recorded Campaign 11.1 run |

## Run-time libraries and tools

* Loaded by name at run time (none are needed to build): `libasound.so.2` (ALSA), `libpulse.so.0` and `libjack.so.0` (optional), `libX11.so.6`, and a system TrueType font.
* Needed to run the X11/GUI tests: `xvfb` (`Xvfb`, `xvfb-run`), `fonts-dejavu-core`, `fonts-inter`; CI installs `libasound2t64` on Ubuntu 24.04.
* Real-time priority: `yamaar-audio-io/src/rt_priority.rs` requests it and prints the result if refused; `YAMAAR_RT_PRIORITY=0` disables.

## Commands

```
cargo build --release --workspace
./target/release/yamaar devices
./target/release/yamaar-gui --studio-screenshot /tmp/studio.png
xvfb-run -a ./target/release/yamaar-gui --studio-selftest /tmp/self.png
```
(`yamaar-gui` needs no display for `--studio-screenshot`, and no installed font: Inter is part of the program.)

## Known issues on Linux

* The test suite leaves large temp directories (see [../testing/TESTING-GUIDE.md](../testing/TESTING-GUIDE.md)).
* Stale `/tmp/.X*-lock` files accumulate when Xvfb is killed; the test harness tolerates them.
* Without hardware or a sound server only ALSA's `null` can be opened; it is not a device, so the Audio page does not offer it (`YAMAAR_AUDIO_DEVICE=null` uses it).

See [../getting-started/BUILD.md](../getting-started/BUILD.md), [../development/TROUBLESHOOTING.md](../development/TROUBLESHOOTING.md).
