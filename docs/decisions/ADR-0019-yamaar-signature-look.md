# ADR-0019: The application has a look of its own, the YamAar Signature

Status: Accepted (owner's decisions of 2026-12-23 and 2026-12-24)

## Context
The interface was drawn to match captures of the original application within a few colour levels. That look had raised metal
plates, a colour for nearly every subject, and corners of nine different sizes. The owner approved a look of its own, with the
condition that the layout does not change: every control keeps its place, its size, its words and its order, and every feature,
workflow and interaction stays.

## Decision
1. **Visual parity with the original is no longer a requirement.** Its features, functions, workflows and interactions still are.
2. **The layout is locked.** `crates/yamaar-gui-tests/tests/layout_lock.rs` and `layout_lock_text.rs` compare every control, label,
   picture, menu and shortcut with records in `crates/yamaar-gui-tests/layout/`. The records were made from the last version
   that matched the captures (`86c4647`). A change of the look may not change them.
3. **One accent.** Blue is what is on or chosen, violet is effects, devices and automation, cyan is time and playback. Red, amber
   and green keep their meanings: recording, mute and warnings, level. Tracks, clips and patterns keep the colours the user gave.
4. **Quiet surfaces.** Flat plates with a hairline and a very light shade; no metal, no glow, no decorative pictures. Waveforms,
   meters and curves that show something stay.
5. **Soft corners from one scale** (`palette::radius`): 2, 4, 6, 8 and 10 points, by what the thing is or how large it is.
6. **Every theme is drawn this way.** The first and default theme is called "YamAar Signature" (its place in the lists was
   "Graphite Pro" before). The other four themes and the high contrast setting keep their own colours. No theme was added to the
   lists, because an entry more would be a change of the layout.
7. **"Graphite Pro" is a theme file**, `themes/Graphite Pro.yamtheme`, for *Import...* on the Interface page. It has a neutral
   palette chosen by the owner on 2026-12-24. It is a new alternative, drawn like every other theme; it does not bring back the
   metallic look that the application had under that name.
8. **A theme file may set five more colours**: `panel`, `surface`, `secondaryAccent`, `text` and `border`, each optional, beside
   `background` and `accent`. What is missing is worked out from those two as before. A secondary accent takes the place of
   violet, and time and playback take the accent then, so that a neutral theme has no violet and no cyan.
9. **Inter is part of the program** (Regular and Bold 4.0, SIL Open Font License 1.1), so that every system draws the same words.

## Consequences
- The tests that compared parts with the captures compare them with approved drawings now (`tests/support/approved.rs`,
  `crates/yamaar-gui-tests/golden/look/`). The captures stay in `ui-spec/` as a record; only `ui-spec/original-bounds.txt` is
  still read.
- On Linux with Inter installed, no label changed its place or width. On Windows, macOS and Linux without Inter, words were drawn
  in another font before, so their widths change there. The controls do not depend on the font.
- Settings files keep the number of the theme, not its name: who used the first theme sees the same theme under its new name.
- Files without the new keys read and write as before. A program from before this change ignores the new keys and shows only the
  background and the accent.
- While a saved theme is in use, no built-in theme is marked. The title of the Theme card reads "THEME: GRAPHITE PRO", its button
  under Saved Themes is lit, and the Theme box of the Settings shows its name. No control was added or moved for that. The name is
  kept as `savedTheme` in `dashboard-preferences.json`. A colour that the user changes afterwards ends it: the colours are not
  those of the saved theme any more, and the built-in theme they stand on is marked, as before.
- The mode switch, the workflows of Studio Mode and Beat Lab, project files and settings files are untouched.
- The names on screen are "YamAarStudio" and "YamAar Beat Lab" (they were "Yam Aar Studio" and "Yam Aar Beat Lab").
- The name of the built-in pitch effect on screen is "YamAar Tune" (it was "Yam Aar Tune"); its key in projects is unchanged.
