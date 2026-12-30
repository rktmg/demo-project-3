# First run

Commands marked **checked** were executed on Linux x86_64 (release build) while writing this document. They do not need a sound card.

## 1. Look at the user interface without a window (checked)

```
target/release/yamaar-gui --studio-screenshot studio.png            # Studio Mode, 1480 x 900
target/release/yamaar-gui --studio-screenshot dash.png --dashboard  # Dashboard
```

This renders one frame through the software renderer and writes a PNG. It proves the application shell builds its UI; it does not open a window. `--page N` selects a lower-zone page and `--project FILE` loads a project first.

## 2. Make a sample project and render it offline (checked)

```
target/release/yamaar-gui --write-sample-project sample.json
target/release/yamaar render sample.json out.wav        # offline render; prints frames and over-range samples
```

`sample.json` is a version-22 project (`"format": "YamAarStudioProject"`, `"version": 22`).

## 3. List audio devices and play a tone (checked)

```
target/release/yamaar devices
target/release/yamaar tone --seconds 1 --device null
```

`--device null` uses the ALSA `null` device (discards samples), so the run is silent and needs no hardware. Without `libasound.so.2`, a sound server and JACK there is no audio back-end: both commands end with an error that says so. There is no software device.

## 4. Open the application window

Needs a display and `libX11.so.6` (Linux):

```
target/release/yamaar-gui                      # empty Studio window
target/release/yamaar-gui sample.json          # open a project; add --no-audio to skip the audio device
target/release/yamaar-gui --studio-selftest    # opens a real window, drives it with synthetic clicks, exits 0/1 (X11 only)
```

Under `xvfb-run -a` the self-test runs without a screen. The window shows the Studio Mode screen.

## 5. Turn on diagnostics

```
YAMAAR_LOG=debug target/release/yamaar-gui --studio-screenshot x.png     # checked: prints "[yamaar] debug app.layout ..."
```

Details: [../development/DEBUGGING.md](../development/DEBUGGING.md).

## What is not verified

Opening the window on Windows or macOS, real audio output, MIDI hardware and third-party plug-ins have not been verified. See [../status/IMPLEMENTATION-STATUS.md](../status/IMPLEMENTATION-STATUS.md).
