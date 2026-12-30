#!/usr/bin/env bash
# Shows that the layout lock (crates/yamaar-gui-tests/tests/layout_lock*.rs) notices mistakes. In a copy of the tree one
# deliberate mistake at a time is made and the lock is run: it must fail for every mistake, and pass for the unchanged tree
# and for a tree in which only colours, corners and edges differ.
# Every case runs twice: with the first theme (YamAar Signature) and with the colours of themes/Graphite Pro.yamtheme.
# Usage:  xvfb-run -a scripts/check_layout_lock.sh        (about an hour and a half on two cores)
# ONLY="part of a title" runs just the cases with that title.
# The working tree is only read. The copy is made in the system's temporary folder and removed at the end.
set -euo pipefail
cd "$(dirname "$0")/.."
COPY="$(mktemp -d "${TMPDIR:-/tmp}/yamaar-lock.XXXXXX")"
trap 'rm -rf "$COPY"' EXIT
tar --exclude=./target --exclude=./.git -cf - . | tar -xf - -C "$COPY"
# newer than whatever an earlier run left in a build folder that is used again: cargo must not run that run's last mistake
find "$COPY" -type f -exec touch {} +
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$COPY/target}" CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_PROFILE_DEV_DEBUG=0
UI="$COPY/crates/yamaar-ui/src"
WRONG=0

replace() { # replace file "old" "new": every place in the file; the old text must be there
  local text; text="$(cat "$UI/$1"; printf x)"; text="${text%x}"
  case "$text" in *"$2"*) ;; *) echo "not found in $1: $2" >&2; exit 2 ;; esac
  printf '%s' "${text//"$2"/"$3"}" > "$UI/$1"
}
check() { # check pass|fail "title": runs the lock in both themes and restores the copy
  local want="$1" title="$2" theme out got named count
  case "$title" in *"${ONLY:-}"*) ;; *) cp -R crates/yamaar-ui/src/. "$UI/"; return ;; esac
  for theme in "YamAar Signature" "Graphite Pro"; do
    if [ "$theme" = "Graphite Pro" ]; then export YAMAAR_LAYOUT_THEME="$COPY/themes/Graphite Pro.yamtheme"; else unset YAMAAR_LAYOUT_THEME; fi
    out="$(cd "$COPY" && cargo test --locked --offline --no-fail-fast -p yamaar-gui-tests --test layout_lock --test layout_lock_text 2>&1)" && got=pass || got=fail
    named="$(printf '%s\n' "$out" | sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' | sort -u | tr '\n' ' ')"
    count="$(printf '%s\n' "$out" | grep -c '^test .* \.\.\. ' || true)"
    # a failure must come from the tests themselves: all of them ran
    if printf '%s\n' "$out" | grep -q '^error\[\|could not compile'; then got="not compiled"; elif [ "$count" -ne 14 ]; then got="only $count of 14 tests ran"; fi
    if [ "$got" = "$want" ]; then printf 'OK     '; else printf 'WRONG  '; WRONG=1; fi
    printf '%s [%s]: %s %s\n' "$title" "$theme" "$got" "${named:+($named)}"
  done
  unset YAMAAR_LAYOUT_THEME
  cp -R crates/yamaar-ui/src/. "$UI/"
}

check pass "the unchanged tree"

# (CARD stays: a floating panel with larger corners shows more of the words behind it, which the lock rightly reports)
replace palette.rs "pub const SMALL: f32 = 4.0" "pub const SMALL: f32 = 7.0"
replace palette.rs "pub const CONTROL: f32 = 6.0" "pub const CONTROL: f32 = 10.0"
replace palette.rs "pub const DIALOG: f32 = 10.0" "pub const DIALOG: f32 = 14.0"
replace palette.rs "(0xff16171a, 0xff4aa8ff, false)" "(0xff1c1a24, 0xff5fd0c0, false)"
check pass "other colours and rounder corners"

replace toolbar.rs "(Glyph::Lasso, 589.0)" "(Glyph::Lasso, 592.0)"
check fail "a toolbar button 3 px to the right"

replace toolbar.rs "(Glyph::Pointer, 557.0),
    (Glyph::Lasso, 589.0)" "(Glyph::Lasso, 557.0),
    (Glyph::Pointer, 589.0)"
check fail "two toolbar pictures swapped"

replace editorbar.rs "area.y + if down { 1.0 } else { 0.0 }" "area.y + 2.0 + if down { 1.0 } else { 0.0 }"
check fail "the words of a tab 2 px lower"

replace editorbar.rs '("Device", 2, 415.0, 80.0)' '("Device", 2, 415.0, 86.0)'
check fail "a tab 6 px wider"

replace mixer.rs "fa.w - mw - 10.0, fa.h);" "fa.w - mw - 10.0, fa.h - 4.0);"
check fail "the mixer's faders 4 px shorter"

replace tracklist.rs "rx += row2_h + 6.0;" "rx += row2_h + 10.0;"
check fail "4 px more between a track's knobs, where they are painted only"

replace header.rs "notes: Some(Rect::new(1438.0 + dx, 10.0, 32.0, 32.0))" "notes: None"
check fail "the Notes button removed"

replace beatstation.rs "pub const CELL_W: f32 = 28.0" "pub const CELL_W: f32 = 29.0"
check fail "the Beat Station's steps 1 px wider"

replace appmenu/mod.rs 'm.add(&mut v, FILE_NEW, "New Project", "");
            m.add(&mut v, FILE_OPEN, "Open Project...", "");' 'm.add(&mut v, FILE_OPEN, "Open Project...", "");
            m.add(&mut v, FILE_NEW, "New Project", "");'
check fail "two menu entries swapped"

replace settings/shortcuts.rs "Self::PlayPause => vec![Chord::plain(Space)]" "Self::PlayPause => vec![Chord::plain(End)]"
check fail "another key for Play"

replace glyphs.rs "cen.y - g * 0.5 + nudge, g, g)" "cen.y - g * 0.5 + nudge + 2.0, g, g)"
check fail "the pictures of buttons 2 px lower"

replace glyphs.rs "cen.y - g * 0.5 + nudge, g, g)" "cen.y - g * 0.5 + nudge, g * 0.85, g * 0.85)"
check fail "the pictures of buttons 15 % smaller"

replace dashboard/kit.rs "font.text_width(&next, h) > width" "font.text_width(&next, h) > width * 0.8"
check fail "a text that wraps earlier"

replace dashboard.rs ".chain((0..NAV_ITEMS.len()).filter(" ".chain((0..NAV_ITEMS.len()).rev().filter("
check fail "the pages of the Dashboard in another order"

# one pixel
replace glyphs.rs "cen.y - g * 0.5 + nudge, g, g)" "cen.y - g * 0.5 + nudge + 1.0, g, g)"
check fail "1 px: the pictures of buttons lower"

replace glyphs.rs "Rect::new(cen.x - g * 0.5, cen.y - g * 0.5 + nudge, g, g)" "Rect::new(cen.x - g * 0.5 - 1.0, cen.y - g * 0.5 + nudge, g, g)"
check fail "1 px: the pictures of buttons to the left"

replace glyphs.rs "Rect::new(cen.x - g * 0.5, cen.y - g * 0.5 + nudge, g, g)" "Rect::new(cen.x - g * 0.5 - 0.5, cen.y - g * 0.5 + nudge - 0.5, g + 1.0, g + 1.0)"
check fail "1 px: the pictures of buttons larger, in the same middle"

replace glyphs.rs "cen.y - g * 0.5 + nudge, g, g)" "cen.y - g * 0.5 + nudge + if glyph == Glyph::Play { 1.0 } else { 0.0 }, g, g)"
check fail "1 px: only the picture of Play lower"

replace dashboard/home.rs "k.glyph(ACTION_GLYPHS[index], g, hue);" "k.glyph(ACTION_GLYPHS[index], g.translate(1.0, 0.0), hue);"
check fail "1 px: the pictures of the large Dashboard buttons to the right"

# painted elsewhere than noted: only the pixels show it
replace glyphs.rs "        c,
        o,
        u,
        body," "        c,
        o: Point::new(o.x, o.y + 1.0),
        u,
        body,"
check fail "1 px: every picture painted lower than its square"

replace sidebar.rs "rail_glyph(c, p, page, origin, u, &tone);" "rail_glyph(c, p, page, Point::new(origin.x + 1.0, origin.y), u, &tone);"
check fail "1 px: the pictures of the rail to the right"

# the buttons that lie under the open Render window: their place, and the click area that the three dots have of their own
replace mixer.rs "    let mut next = || {
        let r = Rect::new(bx + 1.0, row.y," "    let mut next = || {
        let r = Rect::new(bx + 2.0, row.y,"
check fail "1 px: the place of the buttons of the mixer strips to the right"

replace app/tooltips.rs "let menu = Rect::new(HEADER_W - 34.0, 5.0, 18.0, 18.0);" "let menu = Rect::new(HEADER_W - 33.0, 5.0, 18.0, 18.0);"
check fail "1 px: the place of a track's three dots to the right"

replace app/studio_click.rs "hit(Rect::new(HEADER_W - 34.0, 5.0, 18.0, 18.0), lx, ly)" "hit(Rect::new(HEADER_W - 33.0, 5.0, 18.0, 18.0), lx, ly)"
check fail "1 px: the click area of a track's three dots to the right"

exit $WRONG
