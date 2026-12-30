# Tooltip system

Status: **IMPLEMENTED** in source, **not yet built or tested** after the DAW-wide rework (uncommitted working-tree change,
see `CHANGELOG.md`). Every statement below describes the source; none of it has run since the rework. Windows and macOS
are UNVERIFIED.

## Parts

| Part | Source | Role |
|---|---|---|
| Engine | `crates/yamaar-ui/src/tooltip.rs` | `TipKey`, `TipTarget`, `TipState` (timing), `layout_lines`, `place`, `draw`, `tip_rect` |
| Text catalog | `crates/yamaar-ui/src/tips.rs` | every description, grouped by area; small functions for texts that depend on state |
| Studio / Dashboard glue and resolvers | `crates/yamaar-ui/src/app/tooltips.rs`, `crates/yamaar-ui/src/app/tip_panels.rs` | which control is under the pointer, its rectangle and text |
| Tooltip plate | `crates/yamaar-ui/src/lookandfeel.rs` (`draw_tooltip_box`) | the look of the original's `YamAarLookAndFeel::drawTooltip` |
| Retained toolkit | `crates/yamaar-ui/src/ui.rs` | the widget toolkit's own `set_tooltip`; uses the engine's delay and `place` |
| Host | `crates/yamaar-app/src/gui/studio_shell.rs` | `MouseLeave` calls `StudioApp::tip_leave` |

The behaviour reference is the JUCE application's `TooltipWindow (this, 600)` (`Source/MainComponent.cpp`) and
`YamAarLookAndFeel::drawTooltip`, read as a reference only. No JUCE code is used.

## Behaviour

* **Delay:** a tip shows after the pointer rests 600 ms on a control (`tooltip::DELAY_SECS`).
* **Staying:** while a tip shows, moving within the same control keeps it in place. The box does not follow the pointer.
* **Switching:** moving onto another control with a tip replaces the tip at once.
* **Re-show window:** within 500 ms of a tip going away (`RESHOW_SECS`), the next control's tip shows without the delay.
* **Quick moves:** while no tip shows, a move of more than 12 px (`QUICK_MOVE_PX`) starts the wait again.
* **Dismissal:** a button press hides the tip until the pointer moves. A wheel movement hides it; it can return after the
  delay. Leaving the window hides it. Nothing shows while tips are switched off (Dashboard > Interface or Settings >
  General, the same preference), while a menu or prompt is open, or during a drag.
* **No stale tips:** each tip is resolved under a *context* number (screen, editor page, workspace, PAT / SONG, side panel
  page and collapse, editor panel Full / hidden / floating, open Browser section, sends panel, Dashboard page, colour
  picker, settings page). A tip whose context is no longer current is never painted; the next `tick` resolves the control
  under the resting pointer again.
* **Live text:** while a tip shows, every `tick` resolves the control again, so a removed control loses its tip and a
  changed state (a step switched on, Full toggled, Play / Pause) shows the new words.
* **Box:** a flat plate (`Palette::overlay`, `radius::CONTROL`, a thin edge), 12 px interface font, 6 / 3 px padding,
  at most 400 px wide. Lines break at spaces; `\n` starts a line; at most 8 lines (cut text ends with "..."). The text is
  shown in the active interface language when a translation exists (`i18n::tr`).
* **Placement** (`tooltip::place`): JUCE `getTooltipBounds` positions: 24 px right of and 6 px below the pointer, or left of
  / above it when the pointer is in the right / lower half of the window. The box is then kept inside the window. If it
  would cover the control it explains, it moves just below (upper half) or above (lower half) that control when that fits.
* **Input:** a tip is only painted. It takes no clicks, and the hit rectangles of controls are unchanged.

## Registration

There is no widget tree in the Studio and Dashboard screens (immediate-mode drawing with hit-testing). A control gets a tip
through its area's **resolver**, which mirrors the area's click code and returns a `TipTarget`:

* `key`: a stable identity (`TipKey { id: &'static str, index }`; repeated controls such as strips, rows and steps use the
  index);
* `area`: the control's window rectangle, the same rectangle its click uses;
* `text`: from `crate::tips`, borrowed when static.

Resolution happens once per pointer movement, plus once per `tick` while a tip shows or after the context changed. It is
never per frame otherwise. Static texts allocate nothing; texts that name a pattern, a route, a step state or the user's
shortcut keys allocate a short string on that movement. Nothing runs on the audio thread.

Two controls share their geometry with the click code so that tips and clicks cannot disagree:
`StudioApp::header_button_rects` (track R / M / S) and `StudioApp::mixer_strip_at`. The other resolvers use the same
rectangle functions as the clicks (`header::header_right`, `editorbar::zone_control_rects`, `clipbar::*_rects`,
`beatstation::*`, `device::*`, `pianoroll::toolbar_rect`, `audioeditor::*_rects`, `settings::layout::compute_panel`,
`render_page::compute_layout`, the `dashboard::*` rectangles).

### Adding a tip to a new control

1. Put the text in `crates/yamaar-ui/src/tips.rs`, in its area's module. Describe only what the control does in this build.
2. In the area's resolver (`app/tooltips.rs` or `app/tip_panels.rs`), return
   `TipTarget::new(id, rect, text)` (or `indexed` for repeated controls) when the point is in the control's click
   rectangle. Use the click code's rectangle function; do not copy numbers.
3. If the control appears on a page or state the context number does not cover, add that state to
   `StudioApp::tip_context`.
4. Add a headless test (see `crates/yamaar-gui-tests/tests/tooltip_coverage_shell.rs`).

## Areas covered

* **Header:** Open, Save, Undo, Redo, Return to start and Play / Pause (with the user's current shortcut keys), Pause, Stop,
  Record, BPM, time signature, position, time, Loop, Metronome, Follow, Automation read / write, Pre-roll, the master meter, Export / render, Notes.
* **Icon rail:** the seven pages and the Dashboard button.
* **Tool bar:** add audio / MIDI / folder track, Minimize / Expand, Pointer, Lasso, Range, Time stretch, Knife, Delete, Reverse, Automation, the six editor buttons (open / hide state).
* **Editor panel:** Hide / Show, Full, Detach, the panel's tab strip.
* **Arrangement:** clip bar Start / End / Length, the editor button, Arrangement Snap, Insert length, the ruler and the loop
  edges, the scroll bars, timeline and track-height zoom buttons.
* **Track headers:** name (or the frozen note), record arm, Mute (pattern tracks have their own text), Solo, the track menu
  button, the resize edge.
* **Studio Mixer:** sends row, input, output, record arm, Mute, Solo, fader, pan, meter; the sends panel's rows.
* **Mixer Inserts:** chain bypass (allowed / not), effect slots (stand-alone / Studio-track strip), sends row,
  record arm (with the number of feeding tracks), Mute, Solo, fader, pan, meter, the strip row's scroll bar.
* **Beat Station:** previous / next / add / duplicate / delete / rename pattern, PAT, Play, Place, step counts, pattern chips,
  add channel, Mixer Insert selector, volume, pan, Mute, Solo, mixer destination, the channel name (Sample channels have
  their own text), steps, note rows, the velocity lane.
* **Device tab:** the four quick-open buttons, Add effect, and per effect power, bypass, up, down, remove, expand, edit.
* **MIDI Editor:** the five tools, Grid, Key, Scale snap, Ghost notes, Quantize, Velocity, Chords, Tools, Audition, Follow,
  View, the five property fields, Insert length.
* **Audio Editor:** every tool-bar button (undo ... loop, the folded Edit menu), the zoom / fit / view / inspector buttons
  (Waveform / Spectral state), the clip's Mixer Insert selector.
* **Browser:** sort and category chips, search and clear, section chips, breadcrumbs, favourite stars, sample and folder
  rows, the preview player (Play / Pause / Continue, Stop, Loop, volume), and Add to the selected track on the Instruments
  and Effects pages.
* **Render page:** every control of the form.
* **Settings** (Studio side panel and the Dashboard's embedded panel): every control (`settings::layout::Ctl`).
* **Dashboard:** Back to the Studio, navigation, Home buttons and Quick Access, search, recent and pinned rows, pins,
  export, the start-up switch, every page button (templates with their own descriptions), Interface themes, switches,
  colour picker and theme buttons.
* **Plugins tab (`plugins_tip`, `app/browser_ui/plugins_page.rs`):** Add Plugin, each chain card's power / bypass / up /
  down / remove and card selection, a hosted plug-in's generic panel (side-chain key, parameter label / automation-lane
  toggle, program selector Previous / Next / label, and the slider), and the built-in effect editors' own controls:
  EQ band buttons and graph, Compressor's side-chain button, Delay's tempo-sync button, the generic knobs (named from
  `fxeditor::param_name`) and the meters.
* **YamAar Tune (`tune_tip`, `app/browser_ui/tune.rs`):** Low Latency, Reset, Preset, Key and Scale (both with their
  live value in the text), the three correction-mode pills, the four Retune Speed chips, Formant Preserve, the note
  keyboard, the two gain knobs, the Retune Speed dial and the seven correction knobs.
* **Notes panel (`notes_tip`, `app/notes_ui.rs`):** the splitter, Close, Undo, Redo, Retry (while a save failed) and the
  editor itself.
* **Browser Settings page (`browser_settings_tip`, `app/tip_panels.rs`):** the folder-path field, Add as Samples, Add as
  Files, Remove, and each listed folder (its path and kind).
* **Audio Editor pop-overs and inspector (`audio_pop_tip`, `audio_inspector_tip`, `app/tip_panels.rs`):** the Trim
  pop-over's four actions, the View pop-over's zoom / fit / Waveform / Spectral items, and the Settings pop-over or
  docked column's six tabs (Selection / Processing / Fades / Tempo / Markers / Info) and every field of the open tab,
  each described by what it actually does (gain, pitch, normalize, reverse, fades, tempo sync, warp markers, ...).
* **Dashboard Plugin Manager page (`pluginmgr_tip`, `app/tip_panels.rs`):** the three tabs, search, vendor and category
  filters, the view switch, Favorite, Enable, Add, each table row, and, on the Plugins (scan) tab, Scan, Rescan, Cancel,
  the folder field and its buttons, the folder list, Problems, Duplicates, and the scan progress and status text.
* **Mixer routing graph (`mixer_graph_tip`, `app/mixer_graph_ui.rs`):** Close, the five mode buttons, Remove (once a
  connection is selected), each track node, and each connection (named by its two tracks and what it does).
* **Floating editor window (`floating_tip`, `app/tooltips.rs`; `draw_floating`, `app/floating.rs`):** the window's own
  tab strip plus every editor-content resolver above (Sends, Insert strip, Mixer, Device, Rack, Piano Roll, Audio
  Editor, Plugins tab), resolved and painted in the floating window's own local coordinates
  (`crate::studio::in_floating_view()`), since it shows only the editor-zone content with no header, rail, arrangement
  or track headers of its own.

## Not covered (by design or not yet)

* Arrangement clips, lanes, the piano-roll grid and the waveform: the tip would cover the work; the clip bar and status
  line describe the selection.
* Static labels and decorative parts: the logo, the hint bar (project name and status line), section headings.
* Open menus and prompts: their items are labelled, and tips are blocked while one is open.
* Keyboard focus: the Studio and Dashboard screens have no keyboard focus traversal, so a tip cannot be opened from the
  keyboard. `StudioApp::describe_at(x, y)` returns the description of any point (also with tips switched off) for an
  accessibility layer; no platform accessibility API is connected (the workspace has no third-party crates). This also
  covers every area added above: `describe_at` calls the same `tip_target_at` resolver chain, so nothing further was
  needed for them.

## Debugging

* A tip does not appear: check `tooltips_on`, whether a popup, prompt or drag is active (`tip_blocked`), and that the
  area's resolver is reached. The resolvers are tried in `studio_tip`'s order; an earlier one may claim the point.
* A tip shows the wrong text after a state change: the state is probably missing from `tip_context` or the resolver reads
  a different field than the click code.
* Unit tests of the engine: `crates/yamaar-ui/src/tooltip.rs` (`mod tests`). Shell tests:
  `crates/yamaar-gui-tests/tests/tooltip_shell.rs`, `header_tips_shell.rs`, `editor_bar_tips_shell.rs`,
  `sends_tooltip_shell.rs`, `tooltip_coverage_shell.rs`.
