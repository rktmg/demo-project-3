//! Turtle, the text format LV2 bundles describe themselves in (W3C "RDF 1.1 Turtle"), read into a list of statements.
//! Everything the format has is understood, except that Unicode names are not checked character by character. Input is
//! untrusted: nesting and size are limited, and an error names the line.
use std::collections::HashMap;

/// Largest file read.
pub const MAX_BYTES: u64 = 16 << 20;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Term {
    Iri(String),
    /// A node without a name, numbered within its [`Graph`].
    Blank(u32),
    /// Text, its datatype (an IRI; empty = plain string) and its language (empty = none).
    Literal(String, String, String),
}

impl Term {
    pub fn iri(&self) -> Option<&str> {
        match self {
            Term::Iri(s) => Some(s),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Term::Literal(s, ..) => Some(s),
            _ => None,
        }
    }
    pub fn number(&self) -> Option<f64> {
        match self.text()? {
            "true" => Some(1.0),
            "false" => Some(0.0),
            t => t.trim().parse().ok(),
        }
    }
}

/// Statements of one or more files.
#[derive(Default, Debug)]
pub struct Graph {
    about: HashMap<Term, Vec<(String, Term)>>,
    blanks: u32,
}

impl Graph {
    pub fn add(&mut self, s: Term, p: String, o: Term) {
        let v = self.about.entry(s).or_default();
        if !v.iter().any(|(q, x)| *q == p && *x == o) {
            v.push((p, o)); // a file read twice says nothing new
        }
    }
    pub fn all<'a, 'p>(
        &'a self,
        s: &Term,
        p: &'p str,
    ) -> impl Iterator<Item = &'a Term> + use<'a, 'p> {
        self.about
            .get(s)
            .into_iter()
            .flatten()
            .filter(move |(q, _)| q == p)
            .map(|(_, o)| o)
    }
    pub fn one(&self, s: &Term, p: &str) -> Option<&Term> {
        self.all(s, p).next()
    }
    pub fn statements(&self, s: &Term) -> &[(String, Term)] {
        self.about.get(s).map_or(&[], Vec::as_slice)
    }
    pub fn is_a(&self, s: &Term, class: &str) -> bool {
        self.all(s, RDF_TYPE).any(|t| t.iri() == Some(class))
    }
    /// Everything of a class, in a stable order.
    pub fn of_class(&self, class: &str) -> Vec<Term> {
        let mut v: Vec<Term> = self
            .about
            .keys()
            .filter(|s| self.is_a(s, class))
            .cloned()
            .collect();
        v.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
        v
    }
    /// Text in English or without a language, else in any.
    pub fn label(&self, s: &Term, p: &str) -> Option<&str> {
        let mut any = None;
        for t in self.all(s, p) {
            if let Term::Literal(text, _, lang) = t {
                if lang.is_empty() || lang.to_ascii_lowercase().starts_with("en") {
                    return Some(text);
                }
                any.get_or_insert(text.as_str());
            }
        }
        any
    }

    /// Reads a file's text into the graph. `base` is what relative names are relative to (the file's own `file:` address).
    pub fn read(&mut self, text: &str, base: &str) -> Result<(), String> {
        let mut p = Parser {
            t: text.as_bytes(),
            src: text,
            i: 0,
            base: base.to_string(),
            prefixes: HashMap::new(),
            labels: HashMap::new(),
            g: self,
            depth: 0,
        };
        p.document().map_err(|e| {
            let line = 1 + text.as_bytes()[..p.i.min(text.len())]
                .iter()
                .filter(|b| **b == b'\n')
                .count();
            format!("line {line}: {e}")
        })
    }
}

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

struct Parser<'a> {
    t: &'a [u8],
    src: &'a str,
    i: usize,
    base: String,
    prefixes: HashMap<String, String>,
    labels: HashMap<String, u32>,
    g: &'a mut Graph,
    depth: usize,
}

fn name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80
}

impl Parser<'_> {
    fn peek(&self) -> u8 {
        self.t.get(self.i).copied().unwrap_or(0)
    }
    fn space(&mut self) {
        loop {
            match self.peek() {
                b' ' | b'\t' | b'\r' | b'\n' => self.i += 1,
                b'#' => {
                    while self.i < self.t.len() && self.peek() != b'\n' {
                        self.i += 1;
                    }
                }
                _ => return,
            }
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let yes = self.i < self.t.len() && self.peek() == c;
        self.i += usize::from(yes);
        yes
    }
    fn want(&mut self, c: u8) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected '{}'", c as char))
        }
    }
    /// A word such as `a` or `PREFIX`, only when nothing of a name follows it.
    fn word(&mut self, w: &str, any_case: bool) -> bool {
        self.space();
        let Some(s) = self.t.get(self.i..self.i + w.len()) else {
            return false;
        };
        let same = if any_case {
            s.eq_ignore_ascii_case(w.as_bytes())
        } else {
            s == w.as_bytes()
        };
        let next = self.t.get(self.i + w.len()).copied().unwrap_or(b' ');
        let yes = same && !name_byte(next) && next != b':' && next != b'.';
        if yes {
            self.i += w.len();
        }
        yes
    }

    fn document(&mut self) -> Result<(), String> {
        loop {
            self.space();
            if self.i >= self.t.len() {
                return Ok(());
            }
            if self.word("@prefix", false) {
                self.prefix()?;
                self.want(b'.')?;
            } else if self.word("@base", false) {
                self.base = self.iri_ref()?;
                self.want(b'.')?;
            } else if self.word("prefix", true) {
                self.prefix()?;
            } else if self.word("base", true) {
                self.base = self.iri_ref()?;
            } else {
                let anonymous = self.peek() == b'[';
                let s = self.term()?;
                if matches!(s, Term::Literal(..)) {
                    return Err("a text cannot be the subject of a statement".into());
                }
                self.space();
                if !(anonymous && self.peek() == b'.') {
                    self.properties(&s)?;
                }
                self.want(b'.')?;
            }
        }
    }

    fn prefix(&mut self) -> Result<(), String> {
        self.space();
        let from = self.i;
        while self.i < self.t.len() && (name_byte(self.peek()) || self.peek() == b'.') {
            self.i += 1;
        }
        let name = self.src[from..self.i].to_string();
        self.want(b':')?;
        let iri = self.iri_ref()?;
        self.prefixes.insert(name, iri);
        Ok(())
    }

    fn properties(&mut self, s: &Term) -> Result<(), String> {
        loop {
            let p = if self.word("a", false) {
                RDF_TYPE.to_string()
            } else {
                match self.term()? {
                    Term::Iri(p) => p,
                    _ => return Err("expected a property".into()),
                }
            };
            loop {
                let o = self.term()?;
                self.g.add(s.clone(), p.clone(), o);
                if !self.eat(b',') {
                    break;
                }
            }
            if !self.eat(b';') {
                return Ok(());
            }
            while self.eat(b';') {}
            self.space();
            if matches!(self.peek(), b'.' | b']') || self.i >= self.t.len() {
                return Ok(());
            }
        }
    }

    fn blank(&mut self) -> Term {
        self.g.blanks += 1;
        Term::Blank(self.g.blanks)
    }

    fn term(&mut self) -> Result<Term, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nested too deeply".into());
        }
        let r = self.term_inner();
        self.depth -= 1;
        r
    }

    fn term_inner(&mut self) -> Result<Term, String> {
        self.space();
        match self.peek() {
            b'<' => self.iri_ref().map(Term::Iri),
            b'[' => {
                self.i += 1;
                let b = self.blank();
                self.space();
                if self.peek() != b']' {
                    self.properties(&b)?;
                }
                self.want(b']')?;
                Ok(b)
            }
            b'(' => {
                self.i += 1;
                let nil = Term::Iri(format!("{RDF}nil"));
                let mut first = None;
                let mut last: Option<Term> = None;
                while !self.eat(b')') {
                    if self.i >= self.t.len() {
                        return Err("a list is not closed".into());
                    }
                    let item = self.term()?;
                    let b = self.blank();
                    self.g.add(b.clone(), format!("{RDF}first"), item);
                    if let Some(l) = last.replace(b.clone()) {
                        self.g.add(l, format!("{RDF}rest"), b.clone());
                    }
                    first.get_or_insert(b);
                }
                if let Some(l) = last {
                    self.g.add(l, format!("{RDF}rest"), nil.clone());
                }
                Ok(first.unwrap_or(nil))
            }
            b'"' | b'\'' => self.literal(),
            b'_' if self.t.get(self.i + 1) == Some(&b':') => {
                self.i += 2;
                let n = self.local_name();
                if n.is_empty() {
                    return Err("a node without a label".into());
                }
                let id = match self.labels.get(&n) {
                    Some(id) => *id,
                    None => {
                        self.g.blanks += 1;
                        self.labels.insert(n, self.g.blanks);
                        self.g.blanks
                    }
                };
                Ok(Term::Blank(id))
            }
            c if c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.') => self.number(),
            _ => {
                for w in ["true", "false"] {
                    if self.word(w, false) {
                        return Ok(Term::Literal(
                            w.into(),
                            format!("{XSD}boolean"),
                            String::new(),
                        ));
                    }
                }
                self.prefixed().map(Term::Iri)
            }
        }
    }

    fn prefixed(&mut self) -> Result<String, String> {
        let from = self.i;
        while self.i < self.t.len() && (name_byte(self.peek()) || self.peek() == b'.') {
            self.i += 1;
        }
        let prefix = &self.src[from..self.i];
        if self.peek() != b':' {
            return Err(match self.src[from..].chars().next() {
                Some(c) => format!("unexpected '{c}'"),
                None => "the file ends in the middle of a statement".into(),
            });
        }
        let start = self
            .prefixes
            .get(prefix)
            .ok_or_else(|| format!("the prefix '{prefix}:' is not declared"))?
            .clone();
        self.i += 1;
        Ok(start + &self.local_name())
    }

    /// The part of a name after the colon: escapes, `%xx` and dots are allowed, a dot at the end is the statement's.
    fn local_name(&mut self) -> String {
        let mut out = String::new();
        loop {
            let c = self.peek();
            if self.i < self.t.len() && (name_byte(c) || matches!(c, b':' | b'%')) {
                let from = self.i;
                self.i += 1;
                while self.i < self.t.len() && !self.src.is_char_boundary(self.i) {
                    self.i += 1;
                }
                out.push_str(&self.src[from..self.i]);
            } else if c == b'\\' && self.t.get(self.i + 1).is_some_and(|n| n.is_ascii()) {
                out.push(self.t[self.i + 1] as char);
                self.i += 2;
            } else if c == b'.' {
                let dots = self.t[self.i..].iter().take_while(|b| **b == b'.').count();
                let next = self.t.get(self.i + dots).copied().unwrap_or(b' ');
                if !(name_byte(next) || matches!(next, b':' | b'%' | b'\\')) {
                    return out;
                }
                out.push_str(&self.src[self.i..self.i + dots]);
                self.i += dots;
            } else {
                return out;
            }
        }
    }

    fn iri_ref(&mut self) -> Result<String, String> {
        self.want(b'<')?;
        let from = self.i;
        let mut raw = String::new();
        loop {
            match self.peek() {
                b'>' => break,
                b'\\' => {
                    self.i += 1;
                    raw.push(self.escape()?);
                }
                c if self.i >= self.t.len() || c == b'\n' => return Err("'<' is not closed".into()),
                _ => {
                    let c = self.src[self.i..].chars().next().unwrap_or('>');
                    raw.push(c);
                    self.i += c.len_utf8();
                }
            }
        }
        let _ = from;
        self.i += 1;
        Ok(resolve(&self.base, &raw))
    }

    fn escape(&mut self) -> Result<char, String> {
        let c = self.peek();
        self.i += 1;
        Ok(match c {
            b't' => '\t',
            b'b' => '\u{8}',
            b'n' => '\n',
            b'r' => '\r',
            b'f' => '\u{c}',
            b'"' | b'\'' | b'\\' => c as char,
            b'u' | b'U' => {
                let n = if c == b'u' { 4 } else { 8 };
                let h = self
                    .t
                    .get(self.i..self.i + n)
                    .and_then(|h| std::str::from_utf8(h).ok())
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .and_then(char::from_u32)
                    .ok_or("a damaged character number")?;
                self.i += n;
                h
            }
            _ => return Err("an unknown escape".into()),
        })
    }

    fn literal(&mut self) -> Result<Term, String> {
        let q = self.peek();
        let long = self.t.get(self.i..self.i + 3) == Some(&[q, q, q]);
        self.i += if long { 3 } else { 1 };
        let mut s = String::new();
        loop {
            if self.i >= self.t.len() {
                return Err("a text is not closed".into());
            }
            let c = self.peek();
            if c == q && !long {
                self.i += 1;
                break;
            }
            if c == q && self.t.get(self.i..self.i + 3) == Some(&[q, q, q]) {
                // the text may itself end with quotes: """a"""" is a"
                while self.t.get(self.i + 3) == Some(&q) {
                    s.push(q as char);
                    self.i += 1;
                }
                self.i += 3;
                break;
            }
            if c == b'\\' {
                self.i += 1;
                s.push(self.escape()?);
                continue;
            }
            if c == b'\n' && !long {
                return Err("a text is not closed".into());
            }
            let ch = self.src[self.i..].chars().next().unwrap_or(' ');
            s.push(ch);
            self.i += ch.len_utf8();
        }
        if self.peek() == b'@' {
            self.i += 1;
            let from = self.i;
            while self.peek().is_ascii_alphanumeric() || self.peek() == b'-' {
                self.i += 1;
            }
            return Ok(Term::Literal(
                s,
                String::new(),
                self.src[from..self.i].to_string(),
            ));
        }
        if self.t.get(self.i..self.i + 2) == Some(b"^^") {
            self.i += 2;
            return match self.term()? {
                Term::Iri(t) => Ok(Term::Literal(s, t, String::new())),
                _ => Err("a datatype must be a name".into()),
            };
        }
        Ok(Term::Literal(s, String::new(), String::new()))
    }

    fn number(&mut self) -> Result<Term, String> {
        let from = self.i;
        let mut kind = "integer";
        if matches!(self.peek(), b'+' | b'-') {
            self.i += 1;
        }
        loop {
            match self.peek() {
                b'0'..=b'9' => self.i += 1,
                b'.' if self
                    .t
                    .get(self.i + 1)
                    .is_some_and(|c| c.is_ascii_digit() || matches!(c, b'e' | b'E')) =>
                {
                    kind = "decimal";
                    self.i += 1;
                }
                b'e' | b'E' => {
                    kind = "double";
                    self.i += 1;
                    if matches!(self.peek(), b'+' | b'-') {
                        self.i += 1;
                    }
                }
                _ => break,
            }
        }
        let t = &self.src[from..self.i];
        // older files write "90." for 90.0; the dot is the number's when the statement plainly goes on after it
        if self.peek() == b'.' {
            let next = self.t[self.i + 1..]
                .iter()
                .find(|c| !c.is_ascii_whitespace());
            self.i += usize::from(matches!(next, Some(b';' | b',' | b']' | b')' | b'.')));
        }
        if t.parse::<f64>().is_err() {
            return Err(format!("'{t}' is not a number"));
        }
        Ok(Term::Literal(
            t.to_string(),
            format!("{XSD}{kind}"),
            String::new(),
        ))
    }
}

/// A relative address against a base, as far as bundles need it (RFC 3986, without `//host` references).
fn resolve(base: &str, r: &str) -> String {
    let scheme = r.find(':').is_some_and(|c| {
        r[..c]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            && c > 0
            && r.as_bytes()[0].is_ascii_alphabetic()
    });
    if scheme {
        return r.to_string();
    }
    let no_fragment = base.split('#').next().unwrap_or(base);
    if r.is_empty() {
        return no_fragment.to_string();
    }
    if r.starts_with('#') {
        return format!("{no_fragment}{r}");
    }
    let root = no_fragment
        .find("://")
        .map_or(0, |i| match no_fragment[i + 3..].find('/') {
            Some(j) => i + 3 + j,
            None => no_fragment.len(),
        });
    let (host, path) = no_fragment.split_at(root);
    let joined = if r.starts_with('/') {
        r.to_string()
    } else {
        format!("{}{r}", &path[..path.rfind('/').map_or(0, |i| i + 1)])
    };
    let mut parts: Vec<&str> = Vec::new();
    for p in joined.split('/') {
        match p {
            "." => {}
            ".." if parts.len() > 1 => {
                parts.pop();
            }
            ".." => {}
            p => parts.push(p),
        }
    }
    if joined.ends_with("/.") || joined.ends_with("/..") {
        parts.push("");
    }
    format!("{host}{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(t: &str) -> Graph {
        let mut g = Graph::default();
        g.read(t, "file:///b/x.lv2/manifest.ttl").unwrap();
        g
    }
    fn iri(s: &str) -> Term {
        Term::Iri(s.into())
    }

    #[test]
    fn a_manifest_with_all_the_usual_forms_is_read() {
        let g = g(r#"
@prefix lv2: <http://lv2plug.in/ns/lv2core#> .
PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#>
# a comment with "quotes" and <brackets>
<http://e.org/amp> a lv2:Plugin , lv2:AmplifierPlugin ;
    lv2:binary <amp.so> ; rdfs:seeAlso <amp.ttl>, <sub/more.ttl> ;;
    lv2:port [ a lv2:InputPort ; lv2:index 0 ; lv2:default -1.5e0 ; lv2:name "G\u00e4in"@de , "Gain" ] ,
             [ lv2:index 1 ; lv2:minimum -90. ] .
_:x lv2:name """two
"lines\"""" . [] a lv2:Thing .
[ a lv2:Alone ] .
<http://e.org/l> lv2:list ( 1 "b" ( ) ) ; lv2:on true .
"#);
        let a = iri("http://e.org/amp");
        let l = |s: &str| format!("http://lv2plug.in/ns/lv2core#{s}");
        assert!(g.is_a(&a, &l("Plugin")) && g.is_a(&a, &l("AmplifierPlugin")));
        assert_eq!(
            g.one(&a, &l("binary")),
            Some(&iri("file:///b/x.lv2/amp.so"))
        );
        let p = l("port");
        let ports: Vec<_> = g.all(&a, &p).collect();
        assert_eq!(ports.len(), 2);
        let n = |t: &Term, s: &str| g.one(t, &l(s)).and_then(Term::number);
        assert_eq!(n(ports[0], "default"), Some(-1.5));
        assert_eq!(n(ports[1], "minimum"), Some(-90.0));
        assert_eq!(g.label(ports[0], &l("name")), Some("Gain"));
        assert_eq!(g.of_class(&l("Alone")).len(), 1);
        assert!(g
            .about
            .values()
            .flatten()
            .any(|(_, o)| o.text() == Some("two\n\"lines\"")));
        assert_eq!(n(&iri("http://e.org/l"), "on"), Some(1.0));
        // rdf:first / rest chain of three
        let first = g.one(&iri("http://e.org/l"), &l("list")).unwrap().clone();
        assert_eq!(
            g.one(&first, &format!("{RDF}first")).unwrap().number(),
            Some(1.0)
        );
    }

    #[test]
    fn addresses_are_resolved() {
        let b = "file:///a/b.lv2/m.ttl";
        for (r, want) in [
            ("x.so", "file:///a/b.lv2/x.so"),
            ("./x.so", "file:///a/b.lv2/x.so"),
            ("../c/x", "file:///a/c/x"),
            ("../../../../x", "file:///x"),
            ("/r", "file:///r"),
            ("#f", "file:///a/b.lv2/m.ttl#f"),
            ("", "file:///a/b.lv2/m.ttl"),
            ("http://h/p", "http://h/p"),
            ("urn:x:y", "urn:x:y"),
        ] {
            assert_eq!(resolve(b, r), want, "{r}");
        }
    }

    #[test]
    fn a_name_may_hold_dots_and_the_last_one_ends_the_statement() {
        let g = g("@prefix e: <http://e/> . e:a.b e:p e:c.d.");
        assert_eq!(
            g.one(&iri("http://e/a.b"), "http://e/p"),
            Some(&iri("http://e/c.d"))
        );
    }

    #[test]
    fn damaged_text_is_refused_with_its_line_and_never_panics() {
        let mut g = Graph::default();
        let e = g
            .read("@prefix e: <http://e/> .\ne:a e:b\n  x:c .", "file:///f")
            .unwrap_err();
        assert!(e.starts_with("line 3") && e.contains("'x:'"), "{e}");
        let deep = format!("<a> <b> {}", "[ <c> ".repeat(5000));
        assert!(g.read(&deep, "file:///f").unwrap_err().contains("deeply"));
        let whole = "@prefix é: <http://e/> .\n<a> é:p \"\"\"x\\u00e9\"\"\"@en, 'y', -1.5e3, (1 [é:q true]) ; a <b> .";
        g.read(whole, "file:///f").unwrap();
        for i in 0..whole.len() {
            if whole.is_char_boundary(i) {
                let _ = Graph::default().read(&whole[..i], "file:///f");
                let _ = Graph::default().read(&whole[i..], "file:///f");
            }
        }
    }

    /// Text of others: whatever is cut off or changed in it ends in an error or in some graph, never in a panic.
    #[test]
    fn damaged_text_is_an_error_not_a_crash() {
        let t = include_str!("../../../yamaar-test-plugins/lv2/plugins.ttl");
        let read = |t: &str| {
            let _ = Graph::default().read(t, "file:///b/x.lv2/plugins.ttl");
        };
        assert!(Graph::default().read(t, "file:///b/x").is_ok());
        for i in (0..t.len()).filter(|i| t.is_char_boundary(*i)) {
            read(&t[..i]);
        }
        let mut seed = 7u32;
        for _ in 0..3000 {
            let mut b = t.as_bytes().to_vec();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % b.len();
                b[at] = *b"<>[](){}.;,:@\"\\'#%_ \n\xC3\xA9"
                    .get(seed as usize % 26)
                    .unwrap_or(&b' ');
            }
            read(&String::from_utf8_lossy(&b));
        }
        let deep = "@prefix : <x:> . :a :b ".to_string() + &"[ :c ".repeat(100_000);
        assert!(Graph::default().read(&deep, "file:///x").is_err());
    }
}
