//! Strict-enough JSON reader and deterministic writer.
//!
//! Reader: UTF-8 BOM tolerated, depth-limited, numbers parsed as f64, `\uXXXX` with validated surrogate pairs,
//! duplicate keys: the later value replaces the earlier one (position of the first is kept).
//! Writer: indent per level, `"key": value`, integral doubles below 1e15 as integers, other doubles with 17
//! significant digits in `%.17g` style, non-finite numbers as 0.

use yamaar_core::{Obj, Value, YamAarError, YamAarResult};

pub const DEFAULT_MAX_DEPTH: usize = 64;

pub fn parse(text: &str, max_depth: usize) -> YamAarResult<Value> {
    let bytes = text.as_bytes();
    let mut p = Parser {
        b: bytes,
        pos: 0,
        max_depth,
    };
    if bytes.len() >= 3 && bytes[..3] == [0xEF, 0xBB, 0xBF] {
        p.pos = 3;
    }
    p.skip_space();
    if p.pos >= bytes.len() {
        return Err(YamAarError::Parse("the file is empty".into()));
    }
    let v = p.value(0)?;
    p.skip_space();
    if p.pos < bytes.len() {
        return Err(p.err("unexpected text after the end of the JSON value"));
    }
    Ok(v)
}

struct Parser<'a> {
    b: &'a [u8],
    pos: usize,
    max_depth: usize,
}

impl<'a> Parser<'a> {
    fn err(&self, what: &str) -> YamAarError {
        YamAarError::Parse(format!("{what} (at byte {})", self.pos))
    }
    fn skip_space(&mut self) {
        while self.pos < self.b.len() && matches!(self.b[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
    }
    fn value(&mut self, depth: usize) -> YamAarResult<Value> {
        if depth > self.max_depth {
            return Err(self.err("nesting is too deep"));
        }
        self.skip_space();
        let Some(&c) = self.b.get(self.pos) else {
            return Err(self.err("unexpected end of the file"));
        };
        match c {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => Ok(Value::Str(self.string()?)),
            b't' => self.word("true", Value::Bool(true)),
            b'f' => self.word("false", Value::Bool(false)),
            b'n' => self.word("null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.err(&format!("unexpected character '{}'", c as char))),
        }
    }
    fn word(&mut self, w: &str, v: Value) -> YamAarResult<Value> {
        if self.b[self.pos..].starts_with(w.as_bytes()) {
            self.pos += w.len();
            Ok(v)
        } else {
            Err(self.err("invalid value"))
        }
    }
    fn digits(&mut self) -> usize {
        let s = self.pos;
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        self.pos - s
    }
    fn number(&mut self) -> YamAarResult<Value> {
        let start = self.pos;
        if self.b[self.pos] == b'-' {
            self.pos += 1;
        }
        if self.digits() == 0 {
            return Err(self.err("invalid number"));
        }
        if self.b.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return Err(self.err("invalid number"));
            }
        }
        if matches!(self.b.get(self.pos), Some(b'e') | Some(b'E')) {
            self.pos += 1;
            if matches!(self.b.get(self.pos), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.err("invalid number"));
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.pos]).unwrap_or("0");
        match s.parse::<f64>() {
            Ok(d) if d.is_finite() => Ok(Value::Num(d)),
            _ => Err(self.err("number out of range")),
        }
    }
    fn hex4(&mut self) -> YamAarResult<u32> {
        if self.pos + 4 > self.b.len() {
            return Err(self.err("incomplete \\u escape"));
        }
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.b[self.pos];
            self.pos += 1;
            let d = (c as char)
                .to_digit(16)
                .ok_or_else(|| self.err("invalid \\u escape"))?;
            v = (v << 4) | d;
        }
        Ok(v)
    }
    fn string(&mut self) -> YamAarResult<String> {
        self.pos += 1; // opening quote
        let mut out: Vec<u8> = Vec::new();
        loop {
            let Some(&c) = self.b.get(self.pos) else {
                return Err(self.err("unterminated string"));
            };
            self.pos += 1;
            if c == b'"' {
                // the input was a &str and escapes are encoded as UTF-8, so this cannot fail
                return String::from_utf8(out).map_err(|_| self.err("invalid UTF-8 in string"));
            }
            if c != b'\\' {
                out.push(c);
                continue;
            }
            let Some(&e) = self.b.get(self.pos) else {
                return Err(self.err("unterminated string"));
            };
            self.pos += 1;
            match e {
                b'"' => out.push(b'"'),
                b'\\' => out.push(b'\\'),
                b'/' => out.push(b'/'),
                b'b' => out.push(8),
                b'f' => out.push(12),
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'u' => {
                    let mut cp = self.hex4()?;
                    if (0xD800..=0xDBFF).contains(&cp) {
                        let mut low = 0;
                        if self.b.get(self.pos) == Some(&b'\\')
                            && self.b.get(self.pos + 1) == Some(&b'u')
                        {
                            self.pos += 2;
                            low = self.hex4()?;
                        }
                        if !(0xDC00..=0xDFFF).contains(&low) {
                            return Err(self.err("invalid surrogate pair"));
                        }
                        cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
                    } else if (0xDC00..=0xDFFF).contains(&cp) {
                        return Err(self.err("invalid surrogate pair"));
                    }
                    let ch = char::from_u32(cp).ok_or_else(|| self.err("invalid code point"))?;
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                _ => return Err(self.err("invalid escape in a string")),
            }
        }
    }
    fn array(&mut self, depth: usize) -> YamAarResult<Value> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_space();
        if self.b.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(Value::Arr(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.skip_space();
            match self.b.get(self.pos) {
                None => return Err(self.err("unterminated array")),
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Arr(items));
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
    }
    fn object(&mut self, depth: usize) -> YamAarResult<Value> {
        self.pos += 1;
        let mut o = Obj::new();
        self.skip_space();
        if self.b.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(Value::Obj(o));
        }
        loop {
            self.skip_space();
            if self.b.get(self.pos) != Some(&b'"') {
                return Err(self.err("expected a property name"));
            }
            let key = self.string()?;
            self.skip_space();
            if self.b.get(self.pos) != Some(&b':') {
                return Err(self.err("expected ':'"));
            }
            self.pos += 1;
            let v = self.value(depth + 1)?;
            o.set(&key, v);
            self.skip_space();
            match self.b.get(self.pos) {
                None => return Err(self.err("unterminated object")),
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Obj(o));
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
    }
}

/// Format like C's `printf("%.17g")`.
pub fn format_g17(d: f64) -> String {
    if d == 0.0 {
        return if d.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    // scientific form with 17 significant digits gives the decimal exponent after rounding
    let sci = format!("{:.16e}", d);
    let (mant, exp) = sci.split_once('e').unwrap();
    let x: i32 = exp.parse().unwrap();
    if !(-4..17).contains(&x) {
        let mant = mant.trim_end_matches('0').trim_end_matches('.');
        let sign = if x < 0 { '-' } else { '+' };
        format!("{mant}e{sign}{:02}", x.abs())
    } else {
        let decimals = (16 - x).max(0) as usize;
        let s = format!("{:.*}", decimals, d);
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    }
}

fn number_text(d: f64) -> String {
    if !d.is_finite() {
        return "0".into();
    }
    if d == d.floor() && d.abs() < 1.0e15 {
        return format!("{}", d as i64);
    }
    format_g17(d)
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u00{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_value(out: &mut String, v: &Value, indent: i32, level: usize) {
    let newline = |out: &mut String, lvl: usize| {
        if indent >= 0 {
            out.push('\n');
            for _ in 0..(indent as usize * lvl) {
                out.push(' ');
            }
        }
    };
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(&number_text(*n)),
        Value::Str(s) => write_string(out, s),
        Value::Arr(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, level + 1);
                write_value(out, x, indent, level + 1);
            }
            newline(out, level);
            out.push(']');
        }
        Value::Obj(o) => {
            if o.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, x)) in o.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, level + 1);
                write_string(out, k);
                out.push_str(if indent < 0 { ":" } else { ": " });
                write_value(out, x, indent, level + 1);
            }
            newline(out, level);
            out.push('}');
        }
    }
}

/// `indent < 0` writes compact JSON.
pub fn write(v: &Value, indent: i32) -> String {
    let mut s = String::new();
    write_value(&mut s, v, indent, 0);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g17_matches_printf() {
        assert_eq!(format_g17(0.4), "0.40000000000000002");
        assert_eq!(format_g17(0.30000001192092896), "0.30000001192092896");
        assert_eq!(format_g17(1.5), "1.5");
        assert_eq!(format_g17(1e20), "1e+20");
        assert_eq!(format_g17(1.5e-7), "1.4999999999999999e-07");
        assert_eq!(format_g17(0.0001), "0.0001");
        assert_eq!(format_g17(123456789012345678.0), "1.2345678901234568e+17");
        assert_eq!(format_g17(-2.25), "-2.25");
    }

    #[test]
    fn numbers_written_like_the_original() {
        assert_eq!(number_text(8.0), "8");
        assert_eq!(number_text(-3.0), "-3");
        assert_eq!(number_text(f64::NAN), "0");
        assert_eq!(number_text(f64::INFINITY), "0");
        assert_eq!(number_text(0.5), "0.5");
        assert_eq!(number_text(1e15), "1000000000000000");
        assert_eq!(number_text(1e17), "1e+17");
    }

    #[test]
    fn parse_basic_and_bom() {
        let v = parse(
            "\u{feff} {\"a\": [1, 2.5, true, null], \"b\": \"x\\u00e9\\n\"} ",
            64,
        )
        .unwrap();
        let o = v.as_obj().unwrap();
        assert_eq!(o.get("a").unwrap().as_arr().unwrap().len(), 4);
        assert_eq!(o.get("b").unwrap().as_str(), Some("x\u{e9}\n"));
    }

    #[test]
    fn surrogate_pairs() {
        let v = parse("\"\\ud83d\\ude00\"", 64).unwrap();
        assert_eq!(v.as_str(), Some("\u{1F600}"));
        assert!(parse("\"\\ud83d\"", 64).is_err());
        assert!(parse("\"\\ude00\"", 64).is_err());
    }

    #[test]
    fn errors() {
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\" 1}",
            "tru",
            "01x",
            "\"abc",
            "1 2",
            "-",
            "1e",
            "{\"a\":1,}",
        ] {
            assert!(parse(bad, 64).is_err(), "should fail: {bad:?}");
        }
        let deep = "[".repeat(100) + &"]".repeat(100);
        assert!(parse(&deep, 64).is_err());
        assert!(parse(&deep, 200).is_ok());
    }

    #[test]
    fn duplicate_key_later_wins_first_position() {
        let v = parse("{\"a\":1,\"b\":2,\"a\":3}", 64).unwrap();
        let o = v.as_obj().unwrap();
        assert_eq!(o.keys().collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(o.get("a").unwrap().as_f64(), Some(3.0));
    }

    #[test]
    fn write_layout() {
        let v = parse("{\"a\":[1,{\"b\":[]}],\"c\":{}}", 64).unwrap();
        assert_eq!(
            write(&v, 1),
            "{\n \"a\": [\n  1,\n  {\n   \"b\": []\n  }\n ],\n \"c\": {}\n}"
        );
        assert_eq!(write(&v, -1), "{\"a\":[1,{\"b\":[]}],\"c\":{}}");
    }

    #[test]
    fn string_escapes_roundtrip() {
        let s = "q\"b\\s/\u{1}\u{8}\t\u{e9}\u{1F600}";
        let text = write(&Value::Str(s.into()), 1);
        assert_eq!(parse(&text, 64).unwrap().as_str(), Some(s));
        assert!(text.contains("\\u0001"));
    }

    #[test]
    fn double_roundtrip_exact() {
        for d in [
            0.1f64,
            1.0 / 3.0,
            123456.789e-5,
            4294967295.0,
            1e300,
            5e-324,
        ] {
            let t = write(&Value::Num(d), 1);
            assert_eq!(parse(&t, 64).unwrap().as_f64(), Some(d), "{t}");
        }
    }
}
