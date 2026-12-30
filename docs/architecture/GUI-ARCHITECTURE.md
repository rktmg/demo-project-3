# GUI architecture

**Crates:** `yamaar-window` → `yamaar-gfx` → `yamaar-ui` → `yamaar-app` (the shell) · **No GUI library is used**: the toolkit, the renderer and the window layer are the project's own.

## Layers

| Layer | Crate | What it does | Key symbols |
|---|---|---|---|
| Native window | `yamaar-window` | create a window, deliver events, DPI scale, present a pixel buffer. One back-end per OS: `x11.rs` (talks to `libX11.so.6` through `dlopen`), `win32.rs`, `cocoa.rs` | trait `Backend` (`size`, `scale_factor`, `poll_events`, `wait_events`, `events_live`), `WindowEvent` |
| Software renderer | `yamaar-gfx` | 2D drawing on a CPU pixel map: geometry, anti-aliased shapes and paths, text (own TrueType reader `sfnt.rs`, the embedded Inter in `sysfont.rs`), PNG encoder (`png.rs`), dirty-rectangle tracking (`dirty.rs`). `#![forbid(unsafe_code)]` | `Canvas`, `Pixmap`, `font`, `dirty` |
| UI toolkit and screens | `yamaar-ui` | input events, theme (`theme.rs`, `palette.rs`), layout engine (`layout.rs`), retained widgets (`widget.rs`, `widgets/*`), and all screens. `#![forbid(unsafe_code)]`; no dependency on audio crates | trait `Widget`, `WidgetEvent`, `StudioApp` (`app.rs`) |
| Application shell | `yamaar-app` (`src/gui/`) | owns the window, canvas and fonts; mirrors UI state into the project, drives the audio engine, devices, files, recording, plug-ins | `StudioShell` (`gui/studio_shell.rs` + `studio_shell/*.rs`), `EngineBridge` (`project_view/engine.rs`); the shell installs `yamaar_ui::app::ProjectBridge` (`from_project`, `sync`; defined in `yamaar-ui/src/app.rs`) in `gui/studio_shell.rs` |

### Who knows whom

`yamaar-ui` depends on `yamaar-core`, `yamaar-gfx`, `yamaar-fxparams`, `yamaar-model`, `yamaar-edit`, `yamaar-midi` only. The UI therefore cannot touch the engine or devices; everything audible is requested through plain data (`TransportRequest`, `plugin_requests`, `project_requests` lists on `StudioApp`) that the shell reads every frame and acts on. This is checked by `crates/yamaar-gui-tests/tests/architecture.rs`.

## Screens (source locations)

| Screen | Source | Notes |
|---|---|---|
| Studio (arrangement, track list, timeline) | `yamaar-ui/src/studio.rs`, `studio/*`, `arrangement.rs`, `timeline.rs`, `tracklist.rs`, `app/arr.rs`, `app/tracks.rs` | |
| Patterns: PAT loop, placement | `yamaar-ui/src/app/pat_song.rs`, `app/pattern_place.rs`, `app/rack_ui.rs` | |
| Channel Rack / Beat Station | `yamaar-ui/src/beatstation.rs`, `rack.rs`, `app/rack_ui.rs`, `app/rack_typed.rs` | |
| Piano roll | `yamaar-ui/src/pianoroll.rs`, `pianoroll_lane.rs`, `app/piano_edit.rs`, `piano_extra.rs`, `piano_menus.rs`, `piano_lane.rs` | |
| Mixer and Insert mixer | `yamaar-ui/src/mixer.rs`, `insert_mixer.rs`, `insert_selector.rs`, `mixer_graph.rs`, `sends_editor.rs`, `app/insert_strips.rs`, `app/mixer_graph_ui.rs` | |
| Effects editors | `yamaar-ui/src/fxeditor.rs`, `fxmath.rs`, `hostparams.rs`, `app/fx_typed.rs` | parameter tables shared with the DSP through `yamaar-fxparams` |
| Audio editor / tune editor | `yamaar-ui/src/audioeditor.rs`, `audiopages.rs`, `audiowave.rs`, `tuneeditor.rs`, `app/audio_edit.rs` | |
| Browser, plug-in manager, settings, dashboard, menus, notes | `browser.rs`, `pluginmgr.rs`, `settings/*`, `dashboard.rs`, `dashboard/*`, `appmenu/`, `notes.rs` | settings include languages (`i18n.rs`) and shortcuts (`settings/shortcuts.rs`, `chord.rs`) |
| Render/export page | `yamaar-ui/src/render_page/`, `app/render_ui.rs` | |

## The frame loop

`StudioShell` (a) polls window events (`pointer.rs`, `keys.rs`), (b) hands them to `StudioApp` input handlers (`app/input.rs` and the per-area files), (c) drains requests (transport, project open/save, device changes, plug-ins) in `engine_drive.rs`, `project_io.rs`, `devices.rs`, `plugin_host.rs`, `recording.rs`, `render.rs`, `freeze.rs`, (d) pulls meters and playhead from the engine into the UI, (e) draws only dirty regions and presents the frame. Scale: `YAMAAR_SCALE` overrides the DPI factor.

Headless operation (no window): `yamaar-gui --studio-screenshot out.png`, `--screenshot out.png`, `--studio-selftest` (see [../getting-started/FIRST-RUN.md](../getting-started/FIRST-RUN.md)); the test crate `yamaar-gui-tests` drives the same code with a scripted back-end, and `yamaar-test-x11` can start a private Xvfb server for pixel-level checks.

## State ownership

`StudioApp` holds the UI state (`studio::state`, `studio::model`) and a handle on the project the view last showed (`shown`, the manager's own memory; ADR-0029). The project itself is the `ProjectManager`'s, its only owner (see [PROJECT-MANAGER.md](PROJECT-MANAGER.md), ADR-0007, ADR-0012). Do not store audible state in widgets; add a field to the model and a typed command.

## Rules

1. UI code is safe Rust (`forbid(unsafe_code)`); unsafe lives in platform modules only.
2. UI code never imports engine or device crates; new needs become data on `StudioApp` that the shell serves.
3. Never draw or allocate in the audio thread; the UI reads engine state via atomics.
4. New screens: add a layout function, a draw function and tests in `yamaar-gui-tests/tests/` (pixel comparison uses `crates/yamaar-gui-tests/golden/*.rgb`; update goldens only deliberately with `YAMAAR_UPDATE_GOLDEN=1`, and review the diff).

## Tooltips

One tooltip engine serves the Studio, the Dashboard and the retained widget toolkit: timing, placement and painting in `crates/yamaar-ui/src/tooltip.rs`, every text in `crates/yamaar-ui/src/tips.rs`, and per-area resolvers in `crates/yamaar-ui/src/app/tooltips.rs` and `app/tip_panels.rs` that use the click code's rectangles. See [TOOLTIPS.md](TOOLTIPS.md).

## Status

IMPLEMENTED and tested headless on Linux (740 headless GUI tests in the last recorded run, see [../testing/evidence/campaign-11-1/PLATFORM_REPORT.md](../testing/evidence/campaign-11-1/PLATFORM_REPORT.md)). Windows (`win32.rs`) and macOS (`cocoa.rs`) windows are WRITTEN and **type-checked only**; they have never been run. No pixel parity with any reference application is claimed (the original JUCE application is not available to this project).

## Debugging GUI failures

| Symptom | Check |
|---|---|
| "no system font found" | the embedded Inter could not be read (it cannot be missing: it is compiled in) and no system font was found; check `crates/yamaar-gfx/assets/fonts/` and `sysfont.rs` |
| blank or stale area | dirty-rectangle handling in `yamaar-gfx/src/dirty.rs`; run `--studio-screenshot` to see a full redraw |
| click lands on the wrong thing | widget hit-testing in `yamaar-ui/src/layout.rs` and the screen's layout function; add a test with the scripted back-end |
| scaling wrong | `YAMAAR_SCALE=1` to compare |
| X11 selftest hangs | stale Xvfb lock/socket; `yamaar-test-x11` removes its own stale ones |
| log the shell | `YAMAAR_LOG=debug` or `YAMAAR_LOG=info,window.x11=trace` |

See also [../development/DEBUGGING.md](../development/DEBUGGING.md).

## Design tokens and shared controls

`palette.rs` is the one source for the look: `Palette` (colours, derived from a background and an accent), `browser_colour` and `editor_colour` (the hue of a subject; the screens no longer use them), and the tokens `ctl`, `radius`, `type_scale`, `space`, `icon`, `state` and `dim`. The controls drawn from them (`controls.rs`: buttons, sidebar rows, title strips, fields, the logo; `material.rs`; `lookandfeel.rs`; `lcd.rs`) are shared by the workspace and the Dashboard. The Dashboard may not name a colour: `the_dashboard_defines_no_colours` in `crates/yamaar-gui-tests/tests/dashboard.rs` checks its source. Older workspace painters still hold some sizes as literals: they are places and sizes of the layout, not of the look.

The look is the *YamAar Signature* ([ADR-0019](../decisions/ADR-0019-yamaar-signature-look.md)). In short:

* `Palette::surface` is a card or a field in rest, `overlay` what floats (menus, lists, dialogs), `line` a hairline, `border` the edge of a field, `text_soft` a second text, `ink_on` the readable ink on a filled colour.
* `accent` is on or chosen; `violet()` effects, devices and automation; `cyan()` time and playback. A theme file with a secondary accent changes what the last two return (`ThemeColours`), so painters must ask for them and never name the hue.
* A corner comes from `radius`: `TINY`, `SMALL`, `CONTROL`, `FIELD`, `CARD`, `DIALOG`, or `radius::for_rect` for a thing whose size varies.
* A plate, a key or a surface is drawn by `material.rs` and `controls.rs`, not by the screen.

`glyphs::draw` and the rail note the square of each icon for the layout tests (`glyphs::trace`, feature `layout-trace`, off in the application). A new way to paint an icon should go through them.

**The look may change, the layout may not.** The layout lock (`layout_lock.rs`, `layout_lock_text.rs`) says which control, label or picture moved; see [../testing/TESTING-GUIDE.md](../testing/TESTING-GUIDE.md).

## Dashboard actions and pages

The pages are in `crates/yamaar-ui/src/dashboard/`, one file each, drawn with the parts of `kit.rs` in the room `surface.rs` gives them. `dashboard::controls` lists the controls of the open page (label, action, rectangle, state); drawing, clicks, tips and tests use that list. What project files hold (`ProjectSummary`) is read by the application on a thread (`gui/studio_shell/dashboard_files.rs`).

`DashAction` (`crates/yamaar-ui/src/dashboard.rs`) is the single action type for the Dashboard. `page_buttons` lists each page's buttons; `app/dashboard_ui.rs` hit-tests them and routes unknown actions to `dashboard_more_action` (`app/dashboard_samples.rs`), which falls through to `dashboard_template_action` (`app/dashboard_templates.rs`). Template settings reach the application as `ProjectRequest::NewFromTemplateWith(TemplateSettings)`, and custom templates use `SaveTemplate` / `DeleteTemplate` (`crates/yamaar-ui/src/browser.rs`); the application handles them in `gui/studio_shell/project_io.rs`. Dialogs that the Dashboard asks for (MIDI import, sample folder) are queued in `StudioApp.dashboard_dialogs` and started from `drive_menu`. The Studio Status page's device text is filled by `yamaar-app` (`studio_status.rs`, `gui/studio_shell/status_page.rs`) because the GUI crates do not depend on the engine. Tempo and signature in template settings are built by `yamaar_app::templates::build_tuned`.

## Dashboard settings panel

The Dashboard's Settings page (`dashboard_pages::SETTINGS_PAGE`, the eleventh navigation entry) shows the Studio's settings panel without the Studio rail; it stays on the Dashboard. The layout and the controls take a panel rectangle: `settings/layout.rs` `compute_panel`, `settings/draw.rs` `draw_settings_panel`, and `app/settings_ui.rs` `settings_panel_click` / `settings_wheel_in`. The Studio side panel and the Dashboard's embedded panel use the same `SettingsState` (`studio.settings`), so a switch changes one setting. The panel's rectangle is `dashboard::SETTINGS_PANEL`; the app draws it over the Dashboard when that page is shown, and the wheel is routed there in `app/input.rs`. The Dashboard Settings page (`DASH_SETTINGS_PAGE`) is separate: its switches (startup, Home cards, Quick Access, recent count, layout, favourite sections, Unpin all) change `DashboardState` and are drawn by `dashboard_pages::draw_dashboard_settings_cards`.
