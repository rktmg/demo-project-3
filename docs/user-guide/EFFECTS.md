# Effects and instruments

Status: **IMPLEMENTED** for the built-in set; hosted VST3 and LV2 plug-ins on Linux checked with real plug-ins without a screen or sound card; hosting on Windows and macOS is experimental and **UNVERIFIED** there.

## Built-in (`EffectKind` in `crates/yamaar-model/src/effect.rs`; DSP in `crates/yamaar-dsp`)

| Kind | Notes |
|---|---|
| Equalizer | 4-band, editable response display with draggable band nodes, live spectrum |
| Compressor | compression curve display, gain-reduction meter, optional side-chain key |
| Reverb | Freeverb topology |
| Delay | echo pattern display |
| Tune | pitch correction (`yamaar-dsp/src/tune.rs`, editor in `yamaar-ui/src/tuneeditor.rs`); a live pitch display is not provided (earlier note) |
| Limiter | nothing passes the ceiling; looks 2 ms ahead (delay-compensated) |
| Gate | closes below the threshold, with range, attack, hold and release |
| Saturator | five shapes, drive, tone, dry / wet |
| Bit Crusher | word length and sample rate |
| Auto Filter | low-pass, high-pass, band-pass, notch, with an LFO |
| Chorus, Flanger, Phaser | stereo modulation effects |
| Tremolo / Auto-pan | four shapes; moves the level or the place |
| Utility | gain, pan, width, mono bass, polarity |
| Synth | built-in synthesizers (`legacy_synth.rs`, Nebula synth `nebula.rs`) |
| Plugin | a hosted VST3, LV2 or Audio Unit plug-in ([../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md)) |

Unknown effect kinds in a file are preserved but never processed.

## Using them

Effects live on a track's or Insert's chain: add from the **Plugins** tab / effect slots (the newer effects are under *More effects*, plug-ins under *Installed plug-ins*); the editor shows the display and the knob row. Parameters are 0..1 in the project file with real units from `yamaar_dsp::params`. Effect parameters can be automated (automation lanes); changes to fader, pan, send level and built-in effect parameters reach the audio thread without a rebuild.

## Plug-in manager

**Options > Plugin Manager...** and **Settings > Plugin management** scan and list plug-ins: VST3 and LV2 on Linux, VST3 on Windows, VST3 and Audio Units on macOS. Hosting on Windows and macOS is experimental. CLAP, VST2, AAX and Audio Units version 3 are not supported.

* An LV2 plug-in that needs something YamAarStudio does not have (control-voltage ports, more than two channels, certain extensions) is listed with the reason and cannot be inserted. One whose window is made with Gtk or Qt works, but only through YamAarStudio's own controls.

* Plug-ins need `yamaar-plugin-worker` next to the program, for scanning, playing and rendering: without it nothing is scanned or loaded, and the page says so. Build both with `cargo build --release -p yamaar-app -p yamaar-plugin-worker`. Plug-ins are not run inside YamAarStudio instead, because a crash in one would end it.
* The worker must come from the same source as the program; if it does not, the page says to build both again. Open the page again afterwards: no restart is needed.
* The list shows which plug-ins the open project uses and whether they run.
* If a plug-in crashes or hangs while you are using it, it is taken out of the signal path and listed under **Problems**; YamAarStudio and the other plug-ins go on. **Reactivate** (Device tab) starts it again with its last settings; **Rescan All** checks the files over and starts it again if they pass.
* You can rescan while plug-ins are loaded. Plug-ins that run and did not change are not interrupted. One you updated on disk is replaced by the new version with the same settings.

* **Problems** lists each plug-in or file that cannot be used, with the reason. A plug-in that produces invalid audio or cannot restore its settings is refused.

## Freeze and bounce

A track can be frozen/bounced (`yamaar-engine/src/track_render.rs`); tested with fixtures only; replace-clips is refused on MIDI tracks (earlier note).

## Plug-ins, saving and rendering

* Changing a plug-in's parameter, in the panel or in its own window, marks the project as unsaved. **Save** and auto-save's recovery copies hold the plug-ins' settings.
* If you save while a plug-in is stopped after a crash, its last known settings are kept, and a message says so if later changes could not be read.
* Export, freeze and bounce use separate copies of your plug-ins. If one crashes or hangs, the render ends with a message naming the plug-in and its track, nothing is written, and the project is as it was. Rescan the plug-in before you try again. **Cancel** works also while a plug-in hangs.
