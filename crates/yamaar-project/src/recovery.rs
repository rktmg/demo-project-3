//! Recovery (autosave) file codec.
//!
//! Layout: `"YAMAAR-RECOVERY 1\n"` header-JSON-line `"\n"` project-JSON (`length` bytes) `"\nEND "` 16 lowercase hex digits `"\n"`.
//! The hex digits are the FNV-1a 64-bit hash of every byte before `"\nEND "`.
//! Two alternating slots plus a session lock exist in the original; this module only provides the codec and slot choice.

use crate::json;
use yamaar_core::{Obj, Value};

pub const FORMAT_VERSION: i64 = 1;
const MAGIC: &str = "YAMAAR-RECOVERY";
const TRAILER: &str = "\nEND ";

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub session_id: String,
    pub project_id: String,
    pub project_name: String,
    pub sequence: i64,
    pub saved_at_ms: i64,
    pub document_json: String,
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

pub fn encode(e: &Entry) -> String {
    let mut h = Obj::new();
    h.set("version", Value::Num(FORMAT_VERSION as f64));
    h.set("session", e.session_id.as_str().into());
    h.set("project", e.project_id.as_str().into());
    h.set("name", e.project_name.as_str().into());
    h.set("sequence", e.sequence.into());
    h.set("savedAt", e.saved_at_ms.into());
    h.set("length", (e.document_json.len() as i64).into());
    let mut out = format!("{MAGIC} {FORMAT_VERSION}\n");
    out.push_str(&json::write(&Value::Obj(h), -1));
    out.push('\n');
    out.push_str(&e.document_json);
    let sum = fnv1a64(out.as_bytes());
    out.push_str(TRAILER);
    out.push_str(&format!("{sum:016x}"));
    out.push('\n');
    out
}

pub fn decode(bytes: &[u8]) -> Result<Entry, &'static str> {
    let first = format!("{MAGIC} ");
    if !bytes.starts_with(first.as_bytes()) {
        return Err("is not a recovery file");
    }
    let trailer_size = TRAILER.len() + 16 + 1;
    if bytes.len() < first.len() + trailer_size || *bytes.last().unwrap() != b'\n' {
        return Err("is incomplete");
    }
    let body_size = bytes.len() - trailer_size;
    if &bytes[body_size..body_size + TRAILER.len()] != TRAILER.as_bytes() {
        return Err("is incomplete");
    }
    let body = &bytes[..body_size];
    let expect = format!("{:016x}", fnv1a64(body));
    if &bytes[body_size + TRAILER.len()..body_size + TRAILER.len() + 16] != expect.as_bytes() {
        return Err("is damaged (checksum mismatch)");
    }
    let end1 = body
        .iter()
        .position(|&c| c == b'\n')
        .ok_or("has a damaged header")?;
    let end2 = body[end1 + 1..]
        .iter()
        .position(|&c| c == b'\n')
        .map(|i| i + end1 + 1)
        .ok_or("has a damaged header")?;
    let header_text =
        std::str::from_utf8(&body[end1 + 1..end2]).map_err(|_| "has a damaged header")?;
    let header =
        json::parse(header_text, json::DEFAULT_MAX_DEPTH).map_err(|_| "has a damaged header")?;
    let h = header.as_obj().ok_or("has a damaged header")?;
    let geti = |k: &str, d: i64| h.get(k).map_or(d, |v| v.i64_or(d));
    if geti("version", 0) != FORMAT_VERSION {
        return Err("was written by a different version");
    }
    let doc = &body[end2 + 1..];
    if geti("length", -1) < 0 || doc.len() as i64 != geti("length", -1) {
        return Err("has the wrong length");
    }
    let gets = |k: &str| h.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let e = Entry {
        session_id: gets("session"),
        project_id: gets("project"),
        project_name: gets("name"),
        sequence: geti("sequence", 0),
        saved_at_ms: geti("savedAt", 0),
        document_json: String::from_utf8(doc.to_vec()).map_err(|_| "has a damaged header")?,
    };
    if !is_valid_session_id(&e.session_id) || e.sequence < 1 {
        return Err("has a damaged header");
    }
    Ok(e)
}

/// Of the two alternating slots, the newest *valid* one wins; an invalid slot never hides a valid one.
pub fn newest_valid(slots: &[&[u8]]) -> Option<Entry> {
    slots
        .iter()
        .filter_map(|b| decode(b).ok())
        .max_by_key(|e| e.sequence)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(seq: i64) -> Entry {
        Entry {
            session_id: "abc-123".into(),
            project_id: "p1".into(),
            project_name: "Song \u{e9}".into(),
            sequence: seq,
            saved_at_ms: 1_700_000_000_000,
            document_json: "{\"format\":\"YamAarStudioProject\"}".into(),
        }
    }

    #[test]
    fn fnv_known_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf29ce484222325);
        assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x85944171f73967e8);
    }

    #[test]
    fn roundtrip() {
        let e = entry(5);
        let text = encode(&e);
        assert!(text.starts_with("YAMAAR-RECOVERY 1\n{\"version\":1,"));
        assert!(text.ends_with('\n'));
        assert_eq!(decode(text.as_bytes()).unwrap(), e);
    }

    #[test]
    fn detects_every_single_byte_damage_and_truncation() {
        let text = encode(&entry(2)).into_bytes();
        for i in 0..text.len() {
            let mut d = text.clone();
            d[i] ^= 0x01;
            assert!(decode(&d).is_err(), "byte {i} flip not detected");
        }
        for n in 0..text.len() {
            assert!(
                decode(&text[..n]).is_err(),
                "truncation at {n} not detected"
            );
        }
        let mut extra = text.clone();
        extra.push(b'x');
        assert!(decode(&extra).is_err());
    }

    #[test]
    fn newest_valid_slot_wins_and_damaged_never_hides_valid() {
        let a = encode(&entry(3)).into_bytes();
        let b = encode(&entry(4)).into_bytes();
        assert_eq!(newest_valid(&[&a, &b]).unwrap().sequence, 4);
        let mut bad = b.clone();
        bad[30] ^= 0xff;
        assert_eq!(newest_valid(&[&a, &bad]).unwrap().sequence, 3);
        assert!(newest_valid(&[&bad]).is_none());
    }

    #[test]
    fn session_id_rules() {
        assert!(is_valid_session_id("Ab-1"));
        assert!(!is_valid_session_id(""));
        assert!(!is_valid_session_id("a/b"));
        assert!(!is_valid_session_id(&"x".repeat(101)));
    }
}
