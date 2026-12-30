//! Layout lock, part 2: every label stays where it is drawn. See `layout_lock.rs`.
//!
//! The place of a label is measured from the picture without reading any colour. Every text of the interface goes through
//! the language table, so a test language can turn a chosen set of texts into blanks. The screen is drawn `ROUNDS` times;
//! each known text is blank in its own set of `BLANKS` of these drawings. The pixels that change in exactly the drawings of
//! one text belong to it: their box is the place of the label. All sets have the same size, so a pixel that answers to two
//! texts (a line that moves up when the paragraph above it is blank) changes in more drawings; the boxes of all such
//! pixels are kept under one name, `FLOWING`.
//!
//! The language is one for the whole process, so this is a test program with a single test.
#[path = "support/layout_scenes.rs"]
mod layout_scenes;

use layout_scenes::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Barrier, Mutex};
use yamaar_gfx::Rect;
use yamaar_ui::i18n;

/// Rounding of an anti-aliased edge: a letter's faintest pixel may appear or vanish with another colour.
const EDGE: f32 = 1.0;
/// 6435 texts have a set of their own.
const ROUNDS: u32 = 15;
const BLANKS: u32 = 7;
/// Lines below a paragraph that has gone blank move up, and touching labels share pixels.
const FLOWING: &str = "(flowing text)";
/// Screens that are drawn at the same time (each one keeps a few pictures in memory).
const BATCH: usize = 8;

/// The text literals of the interface's source files.
fn literals(dir: &Path, out: &mut BTreeSet<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let path = e.path();
        if path.is_dir() {
            literals(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for t in literals_of(&text) {
                keep(out, t);
            }
        }
    }
}

/// Adds a text the language table can hold (`@` and `#` start other lines of its format).
fn keep(out: &mut BTreeSet<String>, t: String) {
    if !t.trim().is_empty() && t.len() < 160 && !t.starts_with(['@', '#']) {
        out.insert(t);
    }
}

fn literals_of(source: &str) -> Vec<String> {
    let s: Vec<char> = source.chars().collect();
    let at = |i: usize| s.get(i).copied().unwrap_or('\0');
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            '/' if at(i + 1) == '/' => {
                while i < s.len() && s[i] != '\n' {
                    i += 1;
                }
            }
            '\'' if at(i + 1) == '\\' => i += 4,
            '\'' if at(i + 2) == '\'' => i += 3,
            '"' => {
                i += 1;
                let mut t = String::new();
                while i < s.len() && s[i] != '"' {
                    if s[i] != '\\' {
                        t.push(s[i]);
                        i += 1;
                        continue;
                    }
                    i += 2;
                    match at(i - 1) {
                        'n' => t.push('\n'),
                        't' => t.push('\t'),
                        'u' => {
                            let hex: String =
                                s[i..].iter().skip(1).take_while(|c| **c != '}').collect();
                            i += hex.len() + 2;
                            t.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        '\n' => {
                            while at(i).is_whitespace() {
                                i += 1;
                            }
                        }
                        c => t.push(c),
                    }
                }
                i += 1;
                out.push(t);
            }
            _ => i += 1,
        }
    }
    out
}

/// Every text a screen may show: the literals, the numbers the interface writes and the names in the demo projects.
fn known_texts(jobs: &[(&'static Scene, u32, u32)]) -> Option<Vec<String>> {
    let mut out = BTreeSet::new();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    literals(&crates.join("yamaar-ui/src"), &mut out);
    literals(&crates.join("yamaar-app/src"), &mut out);
    for i in -600..=120 {
        out.insert(format!("{:.1} dB", i as f32 / 10.0));
    }
    for i in 0..300 {
        out.insert(i.to_string());
    }
    for i in 0..=100 {
        out.insert(format!("{i} %"));
    }
    let names: BTreeSet<&str> = jobs.iter().map(|j| j.0.name).collect();
    for name in names {
        let s = SCENES.iter().find(|s| s.name == name)?;
        let sh = s.shell(1480, 900, 1.0)?;
        let st = &sh.app.studio;
        for t in &st.tracks {
            keep(&mut out, t.header.name.clone());
        }
        for c in &st.clips {
            keep(&mut out, c.name.clone());
            keep(&mut out, format!("{}  (silent demo)", c.name));
        }
        for t in [&st.project_name, &st.status_message] {
            keep(&mut out, t.clone());
            keep(&mut out, format!("{t} (saved)"));
        }
        keep(&mut out, st.header.bpm.clone());
    }
    Some(out.into_iter().collect())
}

/// The set of drawings of each text, as bits.
fn sets(n: usize) -> Vec<u16> {
    let v: Vec<u16> = (0..1u16 << ROUNDS)
        .filter(|s| s.count_ones() == BLANKS)
        .take(n)
        .collect();
    assert_eq!(v.len(), n, "more texts than sets: raise ROUNDS");
    v
}

/// What stands for a text that is blank: a space, or for a paragraph words without ink that are as wide as its own, so
/// that it breaks into the same lines and nothing below it moves.
fn without_ink(text: &str, font: &yamaar_gfx::SystemFont) -> String {
    if text.len() < 30 {
        return " ".into();
    }
    let space = font.text_width("\u{a0}", 100.0);
    let words = text.split(' ').map(|w| {
        let n = (font.text_width(w, 100.0) / space).ceil() as usize;
        "\u{a0}".repeat(n.max(1))
    });
    words.collect::<Vec<_>>().join(" ")
}

fn blank(texts: &[(String, String)], sets: &[u16], round: u32) -> i18n::Pack {
    let mut t = String::from("@code\tzz\n@name\tZ\nEnglish\t \n");
    for ((k, v), set) in texts.iter().zip(sets) {
        if set >> round & 1 == 1 {
            let _ = writeln!(t, "{}\t{v}", escape(k));
        }
    }
    i18n::parse_pack(&t).unwrap()
}

/// The pixels of one label form one box; the same text drawn somewhere else is another box.
fn boxes_of(mut runs: Vec<[i32; 4]>) -> Vec<Rect> {
    const APART: (i32, i32) = (8, 3);
    let near = |a: &[i32; 4], b: &[i32; 4]| {
        a[0] <= b[2] + APART.0
            && b[0] <= a[2] + APART.0
            && a[1] <= b[3] + APART.1
            && b[1] <= a[3] + APART.1
    };
    let mut out: Vec<[i32; 4]> = Vec::new();
    while let Some(mut r) = runs.pop() {
        while let Some(i) = out.iter().position(|o| near(o, &r)) {
            let o = out.swap_remove(i);
            r = [
                r[0].min(o[0]),
                r[1].min(o[1]),
                r[2].max(o[2]),
                r[3].max(o[3]),
            ];
        }
        out.push(r);
    }
    out.sort_by_key(|r| (r[1], r[0]));
    out.iter()
        .map(|r| {
            Rect::new(
                r[0] as f32,
                r[1] as f32,
                (r[2] - r[0]) as f32,
                (r[3] - r[1]) as f32,
            )
        })
        .collect()
}

#[test]
fn every_label_keeps_its_place() {
    let Some(fonts) = yamaar_ui::lcd::UiFonts::load() else {
        eprintln!("SKIP labels: no system font");
        return;
    };
    if !recorded_font(&fonts) {
        eprintln!("SKIP labels: not the font they were recorded with");
        return;
    }
    let mut jobs: Vec<(&'static Scene, u32, u32)> = Vec::new();
    for s in SCENES {
        let sizes: &[(u32, u32)] = if s.main { SIDE_SIZES } else { &[(1480, 900)] };
        jobs.extend(sizes.iter().map(|&(w, h)| (s, w, h)));
    }
    let texts = known_texts(&jobs).unwrap();
    let sets = sets(texts.len());
    let texts: Vec<(String, String)> = texts
        .into_iter()
        .map(|t| (t.clone(), without_ink(&t, &fonts.regular)))
        .collect();
    let found: Mutex<Record> = Mutex::default();
    for batch in jobs.chunks(BATCH) {
        let turn = Barrier::new(batch.len() + 1);
        std::thread::scope(|scope| {
            for &(s, w, h) in batch {
                let (turn, found) = (&turn, &found);
                let (texts, sets) = (&texts, &sets);
                scope.spawn(move || {
                    let mut sh = s.shell(w, h, 1.0).unwrap();
                    sh.render();
                    let base = sh.canvas.pixels().to_vec();
                    let mut code = vec![0u16; base.len()];
                    for round in 0..ROUNDS {
                        turn.wait(); // every picture is taken
                        turn.wait(); // the language is set
                        sh.render();
                        for (c, (a, b)) in code.iter_mut().zip(base.iter().zip(sh.canvas.pixels()))
                        {
                            *c |= u16::from(a != b) << round;
                        }
                    }
                    turn.wait();
                    let mut runs: BTreeMap<u16, Vec<[i32; 4]>> = BTreeMap::new();
                    for (y, row) in code.chunks(w as usize).enumerate() {
                        let mut x = 0;
                        while x < row.len() {
                            let c = row[x];
                            let from = x;
                            while x < row.len() && row[x] == c {
                                x += 1;
                            }
                            if c != 0 {
                                let y = y as i32;
                                runs.entry(c)
                                    .or_default()
                                    .push([from as i32, y, x as i32, y + 1]);
                            }
                        }
                    }
                    let mut b = Boxes::new();
                    let mut flowing = Vec::new();
                    for (c, runs) in runs {
                        match sets.binary_search(&c) {
                            Ok(i) => {
                                b.insert((texts[i].0.clone(), 0), boxes_of(runs));
                            }
                            Err(_) => flowing.extend(runs),
                        }
                    }
                    if !flowing.is_empty() {
                        b.insert((FLOWING.into(), 0), boxes_of(flowing));
                    }
                    let key = format!("{} {w}x{h}", s.name);
                    found.lock().unwrap().insert(key, b);
                });
            }
            for round in 0..ROUNDS {
                turn.wait();
                i18n::set_active(Some(blank(&texts, &sets, round)));
                turn.wait();
            }
            turn.wait();
        });
        i18n::set_active(None);
    }
    let found = found.into_inner().unwrap();
    let count: usize = found
        .values()
        .map(|b| b.values().map(Vec::len).sum::<usize>())
        .sum();
    println!(
        "{} known texts, {} pictures, {count} labels compared",
        texts.len(),
        jobs.len()
    );
    report("labels", &compare("labels", &found, EDGE));
}
