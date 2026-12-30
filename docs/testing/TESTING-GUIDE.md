# Testing guide

## Run tests

All commands are from the repository root. They were run on Linux; the first full run takes minutes (413 s for the workspace tests on 2 vCPUs in the recorded run) and a build needs about 25 GB of disk.

```
cargo test -p yamaar-edit                       # one crate
cargo test -p yamaar-project --test p2_migration  # one test file
cargo test --workspace                          # everything (X11 tests need a display)
xvfb-run -a -s "-screen 0 1600x1000x24" cargo test --workspace --locked --no-fail-fast   # as CI does
```

* **X11 tests.** Tests that open a real window need an X server. Under `xvfb-run -a` they run. Without Xvfb, the `editor_x11` plug-in-host test **fails** with a message unless `YAMAAR_ALLOW_NO_XVFB=1` is set to skip it knowingly; other X11 tests skip without a display. The harness `crates/yamaar-test-x11` starts private Xvfb servers and copes with stale `/tmp/.X*-lock` files and sockets.
* **Fonts.** The interface draws with the embedded Inter, so tests that compare pictures or widths need no installed font. On Windows and macOS this is UNVERIFIED (never run).
* **Disk.** The suite leaves temporary directories in `/tmp` (`yamaar-worker-tests-*`, `yamaar-app-pm-tests-*`, about 174 MB per plug-in-worker test process). They filled the disk twice. Remove them after runs: `rm -rf /tmp/yamaar-*` (only your own).
* **Opt-in tests** run the code of plug-ins this project did not write; run them only if you mean to. They are ignored in a normal run and never count as passed there. Record results in [../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md).
  * `YAMAAR_THIRD_PARTY_DIR=<folder> cargo test -p yamaar-plugin-engine --test third_party -- --ignored --nocapture`: every VST3 and LV2 bundle in the folder through scan, worker, save, render and crash recovery.
  * `YAMAAR_THIRD_PARTY_LV2=<folder> cargo test -p yamaar-plugin-host --test lv2_third_party -- --ignored --nocapture`: every LV2 plug-in in a process of its own, with its window when there is a display.
  * `YAMAAR_THIRD_PARTY_VST3=<bundle> cargo test -p yamaar-plugin-host --test third_party -- --ignored --nocapture`: one VST3 bundle, in detail.
* **Windows build under Wine**: `scripts/windows_under_wine.sh build`, `selftest` or `test -p yamaar-gui-tests --test sidebar_pages` (any `cargo test` arguments). It builds the test plug-in and the worker first, because no compiler runs under Wine. `layout_lock` needs more than ten minutes there. It is not a run on Windows. Start a window manager (for example `openbox`) for each test program: without one, tests that open plug-in windows side by side can fail inside Wine. Without `rustup` the standard library can be built from its source: `YAMAAR_BUILD_STD=1`.

## Lint and format (also CI gates)

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends
cargo deny check      # deny.toml exists; cargo-deny is NOT installed here: UNVERIFIED
```

## Writing tests

1. Prefer the narrowest crate: model/edit rules in their crate, whole-project sound in `yamaar-tests`, screens in `yamaar-gui-tests`.
2. Characterize first: a change to behaviour needs a test that fails before and passes after. **Never weaken, skip or delete an assertion** to make something pass.
3. GUI: drive `StudioApp`/`StudioShell` with scripted input; compare pixels only with goldens (`crates/yamaar-gui-tests/golden/*.rgb`; regenerate deliberately with `YAMAAR_UPDATE_GOLDEN=1` and review).
4. Real-time code: add to the allocation-counting tests; do not add locks.
5. Project format: add a fixture or synthetic file and prove byte-stable round trips.
6. Tests that create temp directories must remove them.

## The layout lock and the approved look

Two kinds of tests watch the interface, and they answer different questions.

| Question | Tests | Records | Make them anew |
|---|---|---|---|
| **Where** is everything? Places, sizes, order, words, line breaks, pictures' places and sizes, menus, shortcuts, in 43 scenes, several window sizes, scales and all themes | `layout_lock.rs`, `layout_lock_text.rs` | `crates/yamaar-gui-tests/layout/*.txt` | `YAMAAR_UPDATE_LAYOUT=1`, only after the owner approved a change of the **layout** |
| **How** does it look? | `golden.rs`, `dashboard.rs`, and one test in `mixer.rs`, `header.rs`, `toolbar.rs`... with `support/approved.rs` | `crates/yamaar-gui-tests/golden/`, `golden/look/` | `YAMAAR_UPDATE_GOLDEN=1`, after an approved change of the **look** |

A change of colours, corners or edges must pass the first kind untouched. The records were made from the version before the new look (`86c4647`), not from the version under test; only the approved names were put into `labels.txt` and `menus.txt`, and `icon_centres.txt` is of the approved look (see below). A failure names the scene and the control: `studio-mixer 1480x900: removed ... added ...`.

**Icons are held to one pixel** by two checks that complete each other:

* `every_icon_is_painted_in_its_exact_square` asks the painter for the square of every icon that is in sight, in buttons of any size, in rows and alone (2,774 in 43 scenes, other window sizes and scale 2), and allows 0.02 px. It is the same for every theme. The version before the new look gives the same squares. The painter notes them only with the feature `layout-trace` of `yamaar-ui`, which only `yamaar-gui-tests` turns on; `cargo build -p yamaar-app` does not contain it.
* `icons_keep_their_place_and_size_in_every_control` looks at the pixels of the 3,028 pictures and letters on small controls: the middle, each pixel weighted by how much it stands out, may be 0.45 px away from `icon_centres.txt`. YamAar Signature and Graphite Pro differ from each other by up to 0.41 px there. While the check passes, a picture that moves by 1 px is at least 0.55 px away and is found; smaller moves are not promised by this check. Its older, wider comparison of the edges (2 px) with the version before the new look stays.

Buttons that lie wholly under the open Render window (scene `render-window`) are left out of the pixel check, because the window would be measured. There are 23, and 8 of them gave a measurement, of the window: `mixer.mute 1`, `mixer.solo 1`, `mixer.arm 5` and `track.menu` 1, 2, 3, 4 and 7. Their places and sizes are compared exactly, as controls, in this scene; the pixels of the same buttons, at the same places, are checked in `studio-mixer`; `strip_buttons_and_track_menus_answer_in_exactly_their_box` clicks the first and last pixel of each side and the next one outside.

**Signs outside the two icon checks.** "Icon" means the family of `glyphs.rs` and the pictures of the rail. The signs below are drawn by the control they belong to. The control has its exact place in `controls.txt`, but a sign that moved by 1 px *inside* its control is not found by the layout lock (tried one by one, in both themes):

| Sign | Painted by | In the 43 scenes |
|---|---|---|
| Arrow of a combo box | `controls::draw_combo` | 85 |
| Magnifier of the search field | `controls::draw_magnifier` | 28 |
| Check mark of a check box | `lookandfeel::draw_toggle_button` | 26 |
| Arrow of the mixer's IN and OUT boxes | `mixer::draw_route` | 266 |
| Arrow of the menu buttons, Audio Editor | `audioeditor::draw_item` | 4 |
| Arrow of the menu buttons, MIDI Editor | `pianoroll::draw_toolbar` | 14 |
| Dot of the key button, MIDI Editor | `pianoroll::draw_toolbar` | 2 |
| Arrow of Hide / Show, editor panel | `editorbar::draw_zone_controls_ex` | 32 |
| Collapse arrow of the side area | `sidebar::draw_collapse_arrow` | 32 |
| Fold arrow of the preview player | `sidebar::draw_player_toggle` | 23 |
| Folder arrow in the Browser | `sidebar::draw_side_browser_ex` | 2 |
| Arrow of the menus in YamAar Tune | `tuneeditor::pill` | 3 |
| Triangle of the playhead on the ruler | `timeline::draw_ruler` | 33 |
| Clip lamp of the master meter | `header::draw_master_meter` | 32 |
| Lamp of a row in Device | `device::draw_device_rows_ex` | 3 |
| Lamp of a plug-in card | `plugins::draw_plugins_chain_ex` | 14 |
| "Saved" dot of the Notes | `notes::draw_notes_panel_ex` | 1 |
| List dots of the Tutorials page | `dashboard::learn::draw` | 10 |

Four more signs are drawn the same way, and a move of 1 px **is** found, by the pixel check: the three dots of a track (`draw_menu_dots`), the star (`star_path`), the star of a Browser row, and the pattern arrows of Beat Station.

No scene shows these, so no picture of them is compared at all: check mark and sub-menu arrow in an open menu (`app/arr.rs`), Minimise / Maximise / Close of the window (`lookandfeel::draw_window_button_state`), the cross that clears a search (`sidebar.rs`), the dots for a mixer lane with automation (`mixer::draw_strip`), favourite marks in Settings > Plugins and in the Dashboard's list, the warp and loop marks of the Audio Editor (`audiowave.rs`), the arrow heads and lines of the routing view (`mixer_graph_ui.rs`), the mark of the colour picker, the dots of the activity list. `icons.rs` is used only by the toolkit's demo.

Signs written as text (`+`, `-`, `<`, `>`, `M`, `S`, `R`): the pixel check holds those on small controls to 1 px, `layout_lock_text.rs` the others to 1 px at each edge, so there a move of exactly 1 px may pass. Knobs, faders, sliders and meters show a value; what is painted is compared within 3 px, their box exactly.

`YAMAAR_LAYOUT_THEME=<file.yamtheme>` runs the lock against the same records with the colours of a theme file.

`xvfb-run -a scripts/check_layout_lock.sh` makes one deliberate mistake after the other in a copy of the tree and shows that the lock notices each one, and that other colours and corners pass, once with the first theme and once with Graphite Pro. It takes about an hour and a half on two cores. Run it after a change of the lock itself.

The lock does not see: what a control does beyond its tip and its click (the other tests do), a label that is drawn in another colour, and a live window of Windows or macOS.

## Tests that do not pass every time

Two groups of audio tests used to fail now and then; the causes and what remains are in [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md). Say in a report how many complete runs were made, not only that one passed.

## Evidence and reports

`cargo run --release -p yamaar-tests --example platform_report -- evidence` runs fmt, clippy, release build, the full suite, the headless application tests and the plug-in host tests, keeps each log and writes `evidence/platform-evidence-<os>-<arch>.md`. Add `--audio-hardware-confirmed` or `--third-party-vst3` **only** after doing those steps by hand. `scripts/verify_external.sh` / `.ps1` produce the evidence requested for Windows/macOS: [EXTERNAL-VERIFICATION.md](EXTERNAL-VERIFICATION.md). Micro-benchmark: `cargo run --release -p yamaar-tests --example bench`.

See [TEST-MATRIX.md](TEST-MATRIX.md) and [VERIFICATION.md](VERIFICATION.md).
