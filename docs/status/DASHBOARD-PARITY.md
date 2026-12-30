# Dashboard parity: JUCE reference and the Rust Dashboard

**Status: functional parity on Linux, with the exceptions of section 0.** Every row below carries its own status; UNVERIFIED
rows are open work. The Dashboard no longer looks like the original on purpose: see section 0.

- Reference: the JUCE YamAarStudio repository (read-only), `Source/Components/Dashboard/`, `Source/Models/DashboardPrefs.*`,
  `Tests/DashboardTests.cpp`, at HEAD `36eca60`. Only behaviour and visible content are compared. No JUCE or C++ code was
  copied; everything is written natively in Rust.
- Rust: `crates/yamaar-ui/src/dashboard.rs`, `dashboard_pages.rs`, `app/dashboard_ui.rs`, `crates/yamaar-app/src/settings_io.rs`,
  `gui/studio_shell/project_io.rs`, `gui/studio_shell/render.rs`.
- Status words: **IMPLEMENTED**, **PARTIALLY IMPLEMENTED**, **PLANNED** (not built yet), **UNVERIFIED** (built but not run on
  the platform or against the pixel reference), **NOT APPLICABLE** (a platform or architecture difference, reason given).

## 0. The December 2026 campaign

The Dashboard was compared with the original again, repaired and completed. After that it was given the look of the workspace:
the two are places in one application. Screenshots of the running application: `docs/screenshots/signature/` (now), `docs/screenshots/unified-ui/` (before ADR-0019),
`docs/screenshots/dashboard/` (earlier states, see its README).

**Design.** The workspace is the reference. The Dashboard has no colours, sizes or controls of its own: colours come from the
active `Palette`, sizes from the tokens in `palette.rs`, and the sidebar rows, title strips, fields, displays, buttons, check boxes
and scroll bars are the workspace's own drawing code (`controls.rs`, `material.rs`, `lookandfeel.rs`, `lcd.rs`). Pictures
and chosen rows have one quiet colour and the accent (ADR-0019), no hue per subject. A project is drawn as a mixer strip: a band in its colour, and under it its own
tracks, clips and steps. `crates/yamaar-ui/src/dashboard/kit.rs` puts these parts together; `surface.rs` holds the window sizes;
there is one file per page. All pages describe their controls in one list (`dashboard::controls`) that drawing, clicks, tips
and tests share.

**Repaired.** These did not work before:

- the "Unsaved changes" question and the lists of the Settings page were open but not drawn, so the program seemed frozen;
- the workspace's invisible splitters caught clicks and showed a resize cursor on the Dashboard;
- in a large window the Dashboard was an island of 1480x900 in the middle; in a small one it was shrunk. It fills the window now;
- text fields other than the Home search did not hold back keyboard shortcuts;
- a heading of Dashboard Settings was behind a button, and the library card and the activity list were cut off;
- Ctrl+S did nothing on the Dashboard, and Escape did not go back to the workspace;
- with the Notes panel focused in the workspace, typing on the Dashboard went into the notes unseen, and the computer keyboard
  played notes;
- the Plugin Manager listed four plug-in folders only.

**Checked** (Linux, 24 December 2026, final code): `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D
warnings` clean; `xvfb-run -a cargo test --workspace --no-fail-fast` three times in a row: 3134 passed, 0 failed, 4 ignored each time
(the four need third-party plug-ins). The approved frames of Studio and Beat Lab (`golden.rs`) are unchanged, and ten
`--studio-screenshot` images are the same to the byte as before.

**The JACK failure, found and repaired.** One earlier run of the workspace's tests failed in
`jack_lists_plays_and_records_at_the_servers_rate_and_buffer` (`yamaar-audio-io`). The first note here called it a matter of
timing. It was that and a crash, both older than the Dashboard work:

- *Crash (product code).* When a JACK server ends, libjack2 1.9.21 closes and deletes every client of the process inside the next
  `jack_client_open` (`JackLibGlobals::Init`), and with them the threads that would have reported the loss. A client whose notice
  had not come yet kept a pointer to freed memory, and `jack_client_close` crashed on it.
- *Timing (seen in the test, caused by the product code).* Every client waited for its own notice. After a stream had reported the
  loss, the device list could still show the lost server.
- *Repair (`jack.rs`).* All clients are in one list under one lock. Before a client is opened the server is asked whether it still
  answers; if not, its clients are closed there, each once and after its threads have ended or sleep. One notice tells all
  clients. The assertion of the test is unchanged and holds now without waiting.
- *Tests (`linux_services.rs`, `jack.rs`).* Four with a real `jackd` that is killed or ended (every client knows at once; the
  device list alone; closing in three orders at several moments; old clients beside a new server) and two unit tests.
- *Repeated.* The five tests, with 0, 2 and 6 busy processes on two cores: 300 of 300 runs passed. Three of them with the old
  `jack.rs`, with 0 and 2: 40 of 72 passed, 18 crashed, 14 failed an assertion.
- *Left.* See "Limits" in [AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md). Only `jackd` 1.9.21 with its `dummy` driver was tested.

**Open.**

- CPU use of the audio engine: "not measured in this build" (the original shows it; the engine does not report it).
- Windows and macOS have not run it. File dialogs were tested with answers from the tests, not by hand.
- No keyboard focus traversal. Search fields have no "select all".
- A project file over 64 MB has no picture on its cover.

## 1. Navigation and shell

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| 11 entries, same order | Home, Project Templates, Quick Start, Plugin Manager, Samples, Studio Status, Tutorials & Updates, Dashboard Settings, Interface, Settings, About | Same order and names | IMPLEMENTED |
| Favourite sections first | `favoriteSections()`; favourite entries move to the top of the list | Not present | IMPLEMENTED (this change) |
| Brand tile and caption | "Y" tile, "Yam Aar Studio", "Dashboard" | Same, written "YamAarStudio" (owner, 2026-12-24) | IMPLEMENTED |
| OPEN PROJECT block | Project name, marked "(unsaved changes)" when dirty | Name only | IMPLEMENTED (this change) |
| Back to Workspace | Button at the foot of the list | Same button; the label rules were not compared | IMPLEMENTED: button at the foot of the list, in every window size (`the_dashboard_fills_the_window_and_is_clickable_at_every_size`) |
| Settings entry | A Dashboard page that embeds the application's settings panel | Opened the Studio settings side panel and left the Dashboard | IMPLEMENTED (this change: a Dashboard page; tested in `dashboard_behaviour_shell` and `control_audit`) |
| Narrow window (under 980 px) shows icons only | Nav collapses to icons | Not built. The Dashboard is a fixed 1480 x 900 design surface scaled to the window | **IMPLEMENTED** (December 2026 campaign): an icon rail when the Dashboard has less than 1180 units of width (a small window with a larger interface size); tips name the entries |

## 2. Home

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Hero and project line | "Welcome to Yam Aar Studio"; "Open project: <name>" with "(unsaved changes)" | Hero and name; no dirty marker | IMPLEMENTED (this change); the hero says "Welcome to YamAarStudio" (owner, 2026-12-24) |
| New Project | Creates from the default template; asks about unsaved changes | Same | IMPLEMENTED |
| Open Project | Lists every saved project, with search | Opens the file dialog | IMPLEMENTED: Open Project switches the list to every saved project, refreshed from the projects folder (`refresh_all_projects`), and the search field filters it (`recent_matches`). The Browse button opens the file dialog for a project outside the list (`D::BrowseProject`). Tested in `control_audit` (Open Project lists projects; Browse asks for a file) |
| Continue Last Project | `continueLastProject()` (`DashboardView.cpp:352`): if the project id is set and its file exists, or the project is dirty, or it has tracks, the workspace stays on screen; otherwise the first recent project whose file exists opens; otherwise the status "There is no recent project yet. Create one, or open one of your projects." | Always opened the newest recent project | IMPLEMENTED for the three conditions and the fall-through, as Rust code (`dashboard_ui.rs`, `D::Continue`). The file-existence check reads the open project's path each frame (`pointer.rs`, `project_on_disk`). Tests: `continue_keeps_a_project_that_is_saved_on_disk`, `continue_keeps_a_saved_project_that_has_no_tracks_and_no_changes`, `continue_opens_the_newest_recent_project_when_the_open_file_is_gone` (`dashboard_features.rs`), and `control_audit` (dirty / tracks / empty-state cases). The JUCE project-id guard has no separate Rust state and is not modelled (UNVERIFIED) |
| Quick Access buttons | Configurable list of seven actions (Create Beat, Create MIDI, Record Audio, Import Audio, Import MIDI, Start Mixing, Start Mastering); default beat, midi, record, importAudio, mix | Five fixed buttons | **IMPLEMENTED** (December 2026 campaign): all seven, configurable, in the original order, in two rows when they do not fit in one |
| Quick action: Create Beat | Adds a pattern and opens tab 4 | Opened the Beat page; added no pattern | IMPLEMENTED (Batch 1): an empty rack gets one pattern and the Beat Station (page 5) opens; a second press adds none. Tested by `create_beat_adds_one_pattern_to_an_empty_rack_and_no_more_on_a_second_press`, which checks the project's pattern list |
| Quick action: Create MIDI | Adds a MIDI track with a clip and opens the MIDI editor | Adds a MIDI track and opens page 2 | IMPLEMENTED (Batch 1): the clip is named "MIDI Clip" and starts on the JUCE grid (the playhead snapped to the grid, or unchanged when snap is off); its length is four bars (four beats for each beat of the time signature's numerator, so 16 beats in 4/4 and 12 in 3/4). One undo removes the track and its clip. Tested in `dashboard_features` (create_midi tests and `one_undo_removes_the_create_midi_track_and_its_clip_together`). Difference: this build sets a status line, which JUCE does not |
| Quick action: Record Audio | Adds an audio track and arms it | Same | **IMPLEMENTED** (December 2026 campaign): arms the selected or first audio track and adds one only when there is none, as the original; before, it always added a track (`control_audit`) |
| Quick action: Start Mixing | Opens tab 0 | Same | IMPLEMENTED |
| Recent Projects | Saved projects ordered by recent opening, then modification date; count setting 3 to 30 (default 8); search with the title "Search results (N)" and the empty text "No project matches \"…\"." | Recent list, search, fixed three rows | **IMPLEMENTED** (December 2026 campaign): every project counted by the setting is reached, the list scrolls by rows; each project is a cover drawn from its own file (tracks, clips, first pattern, tempo), with the time it was last saved and "Open now". Times older than a week are dates in UTC |
| Pin buttons | Each row has a Pin button | Not present | IMPLEMENTED: a star on the cover |
| Pinned Projects card | Lists pinned projects; empty text "Pin a project with its Pin button to keep it here." | Placeholder text "not part of this build" | IMPLEMENTED: all pinned projects; a star on each row unpins it |
| Recent Activity card | Log of opened, saved and exported projects, newest first, eight shown, fifty kept; default "Nothing yet..." | Placeholder text | IMPLEMENTED: opened, saved, exported and started projects, and failed exports with their reason; dates are in UTC (the original: local time) |
| Last Export card | File name, format and duration, how long ago, a note when the file is gone; "Show in folder" enabled only for a successful export whose file exists; failure text "The last export did not finish: …"; default "No export yet..." | Placeholder text and a button that did nothing | IMPLEMENTED: also a folder of stems can be shown (the button was dimmed for it). The real folder opener is UNVERIFIED on Windows and macOS |
| Startup row | One setting, shared with Dashboard Settings, saved at once | Same | IMPLEMENTED |
| Card visibility | Seven cards can be hidden (Welcome, Continue, Recent, Pinned, Activity, Export, Quick access) | Not present | **IMPLEMENTED** (December 2026 campaign): the other cards take the place of a hidden one (`hidden_cards_leave_no_hole_on_home`) |
| Layout (Comfortable / Compact) | Two densities; two columns at widths of 760 px and over | Not present | **IMPLEMENTED** (December 2026 campaign): both densities; one column when there is less than 860 units of room |

## 3. Project Templates

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| What the templates make | Recording: inputs 1 to 4, metronome, one bar of count-in; MIDI Production: metronome and scale snap | The descriptions said so, the projects did not have it | **IMPLEMENTED** (December 2026 campaign) (`the_templates_make_what_their_descriptions_say`) |
| Six built-in templates | Empty Project, Beat Making, Music Production, Recording, Mixing and Mastering, MIDI Production | Same six names and descriptions | IMPLEMENTED |
| Template preview thumbnails | Lanes, clips and a step grid per template | Text only | **IMPLEMENTED** (December 2026 campaign): tracks, clips and step grid, read from the project the template builds (nothing is drawn by hand) |
| Settings before creating | Name, tempo (20 to 300 BPM), time signature (eight choices, the same list as JUCE), key and scale, metronome | Create button per template, no settings | **IMPLEMENTED** (December 2026 campaign): key and scale are written as the original's `scaleRoot`, `scaleType`, `scaleSnap`, set the piano roll and survive a save. Choosing a template takes its own tempo, metronome and key |
| Custom templates | Save the current project as a template; list; delete with confirmation; "CUSTOM TEMPLATE" marker | Not present | **IMPLEMENTED** (December 2026 campaign): with the "CUSTOM TEMPLATE" marker, a preview and a line of what is in it |

## 4. Quick Start

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Action tiles with descriptions | One tile per action, three columns | Five tiles with descriptions | **IMPLEMENTED** (December 2026 campaign): one tile per action, 4, 3 or 2 across |
| Create Beat, Create MIDI, Record Audio, Import Audio, Start Mixing | As in the Quick Access row above | As above | IMPLEMENTED (see Home) |

## 5. Plugin Manager

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Instruments / Effects / Plugins tabs | Three tabs | A page exists (`pluginmgr`, 1,564 lines) | IMPLEMENTED (`tabs_split_instruments_and_effects`) |
| Search, vendor, category and view filters | Yes; view is All, Favorites or Recently used | Not compared | IMPLEMENTED (`tabs_search_filters_and_the_table_show_what_the_scan_found`) |
| Favourite stars and "Recently used" | Stored in preferences | Not compared | IMPLEMENTED (`a_favorite_is_saved_and_survives_a_new_session…`, `favorites_and_recent_views`) |
| Add to the selected track, double-click to add | Yes, with a status line when it cannot | Not compared | IMPLEMENTED (Batch 1): a double-click on a row adds that plugin to the selected track and selects the row; a single click only selects; the star column and the Studio Plugins tab are unchanged. Tested by three unit tests in `pluginmgr/tests.rs` and two end-to-end tests in `dashboard_features`. Difference: when the add is blocked, the reason is shown on the page, not in a status line |
| Built-in plugins list (five effects and a synth) | Listed | Not compared | IMPLEMENTED: the five built-in effects are listed; the built-in synth is not a plugin in this build |
| Scan, full rescan, cancel, progress | Yes | Not compared | IMPLEMENTED (`scanning_from_the_page_fills_the_lists_from_the_real_worker`, `a_scan_can_be_cancelled_and_reports_it`) |
| Failed files, duplicates, extra folders, search locations | Yes | Not compared | IMPLEMENTED (`a_plugin_that_crashes_the_scan_appears_under_problems`, `folders_can_be_added_selected_and_removed…`, `every_plugin_folder_has_a_line_that_can_be_chosen`) |

## 6. Samples

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Sample list from the sample folders | Yes, with category guess and size | Yes, through the Browser's Samples list | IMPLEMENTED (no category column) |
| Preview, Stop, double-click to play | Yes | Select plays; Play and Stop buttons | IMPLEMENTED |
| Search, category and view filters | Yes | Not present | IMPLEMENTED (this change; tested in `samples_are_filtered_by_search_text_typed_into_the_field` and `the_sample_category_and_view_buttons_change_the_list`) |
| Favourite samples and recently used | Stored in preferences | Not present | IMPLEMENTED (this change; saved and read back, tested in `samples_favourites_and_recent_use_are_saved_and_read_back`) |
| Add to Beat Station | Button | Adds the chosen sample as a sample channel | IMPLEMENTED; playback verified on Linux through the app loaders and the offline and shared renderers only (the CLI loader, macOS, Windows and the real audio device are UNVERIFIED) (model, engine voice and button; no root-note pitching, no sample-channel editor, no missing-file marker on the channel row). Needs a chosen sample, an open project and a readable file, else the status line says why and nothing is added. Tested in `add_to_beat_station_*`, `adding_the_same_sample_twice_reuses_its_asset` and `a_missing_sample_file_is_refused_by_name_and_nothing_is_added` (`dashboard_features.rs`), `sample_channel_render.rs` and the `yamaar-edit` `AddSampleChannel` test; Linux only, UNVERIFIED on Windows and macOS |
| Show file | Button | Button | PARTIALLY IMPLEMENTED: built; the no-sample message is tested (`show_file_says_when_no_sample_is_chosen`); the reveal itself is UNVERIFIED on Windows and macOS |
| Sample folder management (add, remove last, rescan) | Yes | Not present (managed in the Browser's Browser Settings) | IMPLEMENTED: also the folders are read again when the page opens; before, it said "No sample folders yet" beside a full list |

## 7. Studio Status

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Audio: engine state, device, sample rate, buffer, output latency, CPU | Refreshed every second | Not present | PARTIALLY IMPLEMENTED: three cards (Audio, MIDI, System) refresh every second while the page is open. The output latency is read from the open stream at each refresh, not copied when the stream opened. Only the output figure's source is shown; the input figure's source is not. The Audio page's copy of the figure refreshes only when its device or settings sync runs. It is shown as measured by the device, estimated from the buffer size, initializing (the stream has no figure yet; a zero is never shown as a latency), or not available. ALSA's figure is measured (device delay). WinMM and CoreAudio figures are estimates (UNVERIFIED on those systems). The app fills the text, because the GUI crate does not depend on the engine. The full field list is not compared line by line with JUCE (UNVERIFIED) |
| MIDI inputs and outputs with their state | Yes | Not present | PARTIALLY IMPLEMENTED: the MIDI card lists the ports the app knows; the port states are not compared with JUCE (UNVERIFIED) |
| System: memory, disk, projects folder, OS, CPU | Yes; Linux only for process memory | Not present | PARTIALLY IMPLEMENTED: the folder line reads "Open project folder" when a project is open, "Settings folder" otherwise, and "not available" when neither is known. JUCE's own Projects folder is fixed (`ProjectStore::getProjectsDirectory()`), so this line never shows a user-chosen library (see the Dashboard Settings row below for that, a Rust-only addition). On Linux the card reads process memory and installed memory from `/proc`, and free disk space through `df` for the folder named on the card. Unreadable figures are said to be unknown. Parser and latency tests are in `studio_status.rs`; the page is tested in `the_studio_status_page_shows_three_cards_for_the_open_project`. Windows and macOS: UNVERIFIED |
| Dashboard Settings: Projects library folder (C-b) | Not in JUCE (fixed folder only) | Not present | IMPLEMENTED as a Rust-only enhancement, not a parity item: a chosen folder's `.yamaarproject` files are discovered on Home and in Open Project, never in Browser Recent. ADR-0017. Tested in `browser_source.rs` (persistence, discovery, missing folder) and `dashboard_features.rs` (`the_projects_library_folder_is_chosen_discovered_and_cleared_without_touching_recent`) |
| Project summary | Not in JUCE | Tracks, clips, tempo, transport, undo steps | Kept as a Rust addition; not a JUCE feature |

## 8. Tutorials & Updates

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Cards: Beginner Tutorials, Quick Tips, Keyboard Shortcuts, What's New, Software Updates | Yes | Same five cards with text for this workspace | IMPLEMENTED |
| Keyboard Shortcuts text | From the current shortcut map | Same | IMPLEMENTED |
| Software Updates | Version, and that this build does not check for updates | Same | IMPLEMENTED |

## 9. Dashboard Settings

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Startup Preference | Switch and text: ON / OFF explanation | Startup row only; the page showed the Studio's settings panel | IMPLEMENTED (this change: the page is now the Dashboard's own settings) |
| Home cards toggles | Seven toggles | Not present | IMPLEMENTED (this change; Continue and Quick access switches tested) |
| Quick access toggles | Seven toggles | Not present | IMPLEMENTED: seven toggles in two rows (this change; the toggles are tested in `quick_access_adds_and_removes_actions_in_the_usual_order`) |
| Recent projects count | Slider 3 to 30 | Not present | IMPLEMENTED (this change: stepper buttons, same range; the 3 and 30 limits are tested) |
| Layout | Comfortable / Compact | Not present | **IMPLEMENTED** (see Home) |
| Favourite sections toggles | Eleven toggles | Not present | IMPLEMENTED (this change; one toggle tested end to end, including the navigation order and the click on the top slot) |
| Pinned projects list and Unpin all | Yes | Not present | IMPLEMENTED (this change; tested) |

## 10. Interface

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Five theme tiles | Yes | Same five, with the same names | IMPLEMENTED: small pictures of each theme |
| Background and accent colour pickers, preset colours | Yes | Not present (Studio settings only) | IMPLEMENTED: a saturation/value square and a hue strip (drag), plus an editable hex field (`AARRGGBB`, `PICKER_HEX_FIELD` in `dashboard.rs`) for typing a colour directly. Tested in `dashboard_themes.rs` (GUI), including the invalid-hex-value case |
| Save as theme, import, export, apply, delete (.yamtheme) | Yes | Not present | IMPLEMENTED: `.yamtheme` parse/render/save/load/delete/import/export in `yamaar-app/src/theme_file.rs` (format, colour and preset checks, golden-format test), wired to the Interface page in `dashboard_themes.rs`. Tested at both layers, including a file that is not a theme. Files may also set five more colours (`panel`, `surface`, `secondaryAccent`, `text`, `border`), an addition of this application (ADR-0019) |
| UI scale (75 to 150 %, automatic) | Yes | Not present on this page | IMPLEMENTED (this change: step buttons and the automatic switch, both tested in `the_interface_controls_change_the_zoom_and_the_automatic_switch`; ) |
| Language | English is the only language | Not present on this page | **IMPLEMENTED** (December 2026 campaign): the interface language with a button to the next installed one; a note when only English is there |
| Browser panel open at start | Yes | Not present | IMPLEMENTED (Batch 1): the switch is shown and saved (default on). At startup a Browser that is not open starts collapsed, as JUCE's MainComponent does. Tested by `browser_open_on_start_is_saved_and_read_back` and three startup tests in `dashboard_features` (`the_browser_starts_collapsed_when_the_saved_choice_is_off` and the others). Changing the switch mid-session takes effect at the next start, as in JUCE |
| Editor panel open at start | Yes | Yes | IMPLEMENTED |
| High contrast | Yes; stored and applied to the palette | Not present on this page | IMPLEMENTED (this change; the switch is tested with a restart. The palette itself is not compared with the original) |
| Show tooltips | Yes | Yes | IMPLEMENTED |

## 11. About

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Version, developer, copyright, logo | Yes | Same | IMPLEMENTED |
| Build date and time | Compile date and time | "no build date is recorded" | NOT APPLICABLE: a deliberate Rust-build difference, stated on the page |
| Third-party software block (JUCE, VST3 SDK) | Yes | "None": the build has no third-party crates | NOT APPLICABLE: follows AGENTS.md section 4 |

## 12. Startup and preferences

| Area | JUCE behaviour | Rust before this change | Status now |
|---|---|---|---|
| Start screen rule | Dashboard when ON; the last project's workspace when OFF and it opens; otherwise the Dashboard | Same, tested | IMPLEMENTED |
| One startup setting, two places | One value, read and written by both switches | Same, tested | IMPLEMENTED |
| Preferences file | `dashboard-preferences.json`, saved at once, announced to every view | Same file; keys added in the previous change | IMPLEMENTED |
| Preference keys for the new settings (pinned, activity, last export, recent count, cards, quick access, favourite sections, layout, high contrast) | Stored | Not stored | IMPLEMENTED (this change; save and load round trip and damaged values tested in `dashboard_parity_shell`) |
| Recent project list | Only projects whose files exist | Same | IMPLEMENTED |

## 13. JUCE test mapping (`Tests/DashboardTests.cpp`)

| JUCE test | Rust equivalent | Status |
|---|---|---|
| `start_screen_rule` | `dashboard_behaviour_shell` start-screen tests | IMPLEMENTED |
| `startup_on_opens_the_dashboard` | `with_startup_on_…` | IMPLEMENTED |
| `startup_off_opens_the_last_projects_workspace` | `with_startup_off_the_last_valid_project_comes_back` | IMPLEMENTED |
| `startup_off_without_a_recent_project_falls_back_to_the_dashboard` | `with_startup_off_and_no_valid_…`, `…damaged…` | IMPLEMENTED |
| `both_switches_are_one_setting_and_it_persists` | `the_startup_preference_is_saved_…`, `toggling_startup_…` | IMPLEMENTED |
| `dashboard_and_workspace_keep_the_project` | `home_button_…` | IMPLEMENTED: also `on_the_dashboard_escape_goes_back_save_works_and_the_transport_keys_rest` |
| `navigation_shows_every_section` | `control_audit`: every navigation entry opens its page, and Settings stays on the Dashboard | IMPLEMENTED |
| `templates_create_real_projects` | `a_template_button_replaces_the_project`, `a_custom_template_creates_a_project_with_the_chosen_name`, `template_settings_reach_the_request_for_a_new_project` | IMPLEMENTED (key: `the_key_of_a_new_project_reaches_the_piano_roll_and_the_saved_file`) |
| `custom_templates_save_list_load_remove` | `a_custom_template_is_saved_listed_used_and_deleted_after_a_confirmation` | IMPLEMENTED |
| `midi_file_import_makes_midi_tracks` | `import_midi_asks_for_a_file_and_adds_its_tracks` | IMPLEMENTED (the file dialog is answered by a test hook) |
| `five_themes_apply_and_persist` | `the_interface_page_chooses_a_theme…`, `a_saved_theme_…` | IMPLEMENTED |
| `layout_keeps_the_startup_switch_at_the_bottom_of_home` | `dashboard_behaviour_shell` clicks the switch where it is drawn; `dashboard_layout::every_control_of_every_page_can_be_reached_at_every_window_size` (five sizes) | IMPLEMENTED |
| `dashboard_settings_control_home` | Dashboard Settings tests (this change) | IMPLEMENTED (this change) |
| `quick_start_actions_use_the_workspace` | `quick_start_lists_all_seven_actions_with_their_descriptions` (the list only) | IMPLEMENTED (`every_control_of_every_page_takes_its_click`, `control_audit`) |

## 14. Limits that are not planned for this build

- **Pixel parity.** Given up on purpose with the redesign. The Dashboard is compared with approved frames of itself
  (`yamaar-gui-tests/tests/dashboard.rs`: Home dark and light, Templates, Interface), and its surfaces with the workspace's palette in every theme. The original's capture stays in `ui-spec/`
  as a record.
- **Platform.** Windows and macOS have not run the Dashboard. The "Show in folder" action depends on the operating system.
- **Architecture.** No JUCE code, no third-party crates (AGENTS.md section 4), so the About page's third-party block and
  the build date are different by design.

## 15. Verification record (earlier changes)

Commands were run from the workspace root on the Rust tree after the last edit. Each row gives the exact command and its result.

| Command | Exit | Result |
| --- | --- | --- |
| `cargo fmt --all -- --check` | 0 | no formatting differences |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | no warnings |
| `cargo test -p yamaar-ui --lib dashboard` (no display needed) | 0 | 5 passed, including the two new unit tests for the activity time wording and the civil date conversion |
| `xvfb-run -a cargo test -p yamaar-gui-tests --test dashboard --test dashboard_behaviour_shell --test dashboard_parity_shell --test control_audit` | 0 | 9, 2, 15 and 11 passed; the pixel test is in the `dashboard` suite |
| `xvfb-run -a cargo test --workspace --no-fail-fast` (earlier round) | 0 | 318 result summaries, 2257 passed, 0 failed, 1 ignored |
| `cargo fmt --all -- --check` (this change) | 0 | no formatting differences |
| `cargo clippy --workspace --all-targets -- -D warnings` (this change) | 0 | no warnings |
| `xvfb-run -a cargo test --workspace --no-fail-fast` (this change, log in `/tmp/yamaar-full-test-20261210.log`) | 0 | 319 result summaries, 2285 passed, 0 failed, 1 ignored |
| `cargo fmt --all -- --check` (Batch 1; `cargo fmt --all` was run first on the four files edited in this batch) | 0 | no formatting differences |
| `cargo clippy --workspace --all-targets -- -D warnings` (Batch 1) | 0 | no warnings |
| `cargo test -p yamaar-app --lib` (Batch 1) | 0 | 57 passed (includes the four `stem_record_tests`) |
| `cargo test -p yamaar-ui --lib` (Batch 1) | 0 | 179 passed (includes the Plugin Manager tests) |
| `xvfb-run -a cargo test -p yamaar-gui-tests` on `dashboard_features`, `dashboard`, `dashboard_behaviour_shell`, `dashboard_pages_shell`, `dashboard_parity_shell`, `dashboard_tooltips_shell`, `control_audit`, `plugin_settings_shell`, `plugins`, `app_menu`, `palette` (Batch 1) | 0 | all 11 test binaries passed; `dashboard_features` has 34 tests; the pixel test `dashboard_home_matches_original_capture` passes in `dashboard` |
| Mutation check (Batch 1): the pre-fix Rescan action, with the fix removed | 101 | `removing_the_last_sample_folder_and_rescanning_changes_the_sample_list` fails; with the fix restored it passes |

The full workspace suite was not run for Batch 1; the last full run is the 2285-pass row above, from before these changes. The Browser startup and Create MIDI mutation checks were not run.

One earlier full run exited 101 because `yamaar-test-x11 --test display_selection` found display `:567` in use (a stale socket in `/tmp/.X11-unix`). That single target passed 3/3 when rerun alone, and the full workspace run after it passed with exit 0. The test code was not changed.

Recent Activity times follow the original wording and steps: "just now", "N min ago", "N h ago", "N days ago" below seven days, then the date as "DD Mon YYYY". The original uses local time; this build uses UTC.
