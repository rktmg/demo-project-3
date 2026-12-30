//! Loader for `ui-spec/original-bounds.txt`: the measured bounds (x y w h) of every control of the original
//! application at 1100x700, 1480x900 and 1920x1080. Used by fidelity tests as the layout oracle.

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub size: (u32, u32),
    pub kind: String,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub fn load() -> Vec<Entry> {
    let text = include_str!("../../../ui-spec/original-bounds.txt");
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (sz, rest) = line.split_once(' ').expect("size");
        let (w, h) = sz.split_once('x').expect("WxH");
        let (kind, rest) = rest.split_once(' ').expect("kind");
        let l = rest.find('[').expect("[");
        let r = rest.rfind(']').expect("]");
        let nums: Vec<i32> = rest[r + 1..]
            .split_whitespace()
            .map(|n| n.parse().expect("int"))
            .collect();
        assert_eq!(nums.len(), 4, "{line}");
        out.push(Entry {
            size: (w.parse().unwrap(), h.parse().unwrap()),
            kind: kind.to_string(),
            label: rest[l + 1..r].to_string(),
            x: nums[0],
            y: nums[1],
            w: nums[2],
            h: nums[3],
        });
    }
    out
}

pub fn at(size: (u32, u32)) -> Vec<Entry> {
    load().into_iter().filter(|e| e.size == size).collect()
}

pub fn find<'a>(es: &'a [Entry], label_prefix: &str) -> &'a Entry {
    es.iter()
        .find(|e| e.label.starts_with(label_prefix))
        .unwrap_or_else(|| panic!("no control {label_prefix}"))
}
