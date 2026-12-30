//! An LV2 plug-in's settings as bytes for `PluginState::component`: the values of its control ports by symbol, and what its
//! `state` interface stores. Numbers that stand for URIs differ from run to run, so every one of them is written as text,
//! also those inside objects and tuples.
//!
//! `"LV2S1"`, then the ports (count, then symbol and value), then the properties (count, then key, type, flags, data and the
//! URIs the data refers to). Integers are little-endian u32, texts and data are length-prefixed. Input is untrusted: it comes
//! from a project file.
use super::host::{ids, map, unmap};

const MAGIC: &[u8] = b"LV2S1";

#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub key: String,
    pub ty: String,
    pub flags: u32,
    /// Values of the native byte order (little-endian on every processor this runs on), with URI numbers replaced by 1 +
    /// their place in `uris`.
    pub data: Vec<u8>,
    pub uris: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub ports: Vec<(String, f32)>,
    pub properties: Vec<Property>,
}

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Calls `f` with every URI number inside a value of type `ty`; `None` when the value's structure is damaged.
fn each_urid(ty: u32, b: &mut [u8], depth: u32, f: &mut impl FnMut(u32) -> u32) -> Option<()> {
    let i = ids();
    if depth > 32 {
        return None;
    }
    let one = |b: &mut [u8], at: usize, f: &mut dyn FnMut(u32) -> u32| -> Option<()> {
        let v = word(b, at)?;
        if v != 0 {
            b[at..at + 4].copy_from_slice(&f(v).to_ne_bytes());
        }
        Some(())
    };
    // an atom at `at`: size, type, body; returns where the next begins
    fn atom(b: &mut [u8], at: usize, depth: u32, f: &mut impl FnMut(u32) -> u32) -> Option<usize> {
        let (size, ty) = (word(b, at)? as usize, word(b, at + 4)?);
        let body = at + 8;
        let end = body.checked_add(size)?;
        if end > b.len() {
            return None;
        }
        each_urid(ty, &mut b[body..end], depth + 1, f)?;
        if ty != 0 {
            let t = f(ty);
            b[at + 4..at + 8].copy_from_slice(&t.to_ne_bytes());
        }
        Some(end.checked_add(7)? & !7)
    }
    if ty == i.urid {
        one(b, 0, f)
    } else if [i.object, i.blank, i.resource].contains(&ty) {
        one(b, 0, f)?;
        one(b, 4, f)?;
        let mut at = 8;
        while at < b.len() {
            one(b, at, f)?;
            one(b, at + 4, f)?;
            at = atom(b, at + 8, depth, f)?;
        }
        Some(())
    } else if ty == i.tuple {
        let mut at = 0;
        while at < b.len() {
            at = atom(b, at, depth, f)?;
        }
        Some(())
    } else if ty == i.vector {
        let child = word(b, 4)?;
        one(b, 4, f)?;
        if child == i.urid {
            for at in (8..b.len()).step_by(4) {
                one(b, at, f)?;
            }
        }
        Some(())
    } else if ty == i.sequence {
        one(b, 0, f)?;
        let mut at = 8;
        while at < b.len() {
            at = atom(b, at + 8, depth, f)?;
        }
        Some(())
    } else if ty == i.literal {
        one(b, 0, f)?;
        one(b, 4, f)
    } else {
        Some(())
    }
}

impl Property {
    pub fn new(key: u32, ty: u32, flags: u32, data: &[u8]) -> Option<Property> {
        let mut data = data.to_vec();
        let mut uris: Vec<String> = Vec::new();
        let mut unknown = false;
        each_urid(ty, &mut data, 0, &mut |n| match unmap(n) {
            Some(u) => {
                let at = uris.iter().position(|x| *x == u).unwrap_or_else(|| {
                    uris.push(u);
                    uris.len() - 1
                });
                at as u32 + 1
            }
            None => {
                unknown = true;
                0
            }
        })?;
        (!unknown).then_some(())?;
        Some(Property {
            key: unmap(key)?,
            ty: unmap(ty)?,
            flags,
            data,
            uris,
        })
    }
    /// Key, type and data with this process's numbers; the data is aligned for any type.
    pub fn live(&self) -> Option<(u32, u32, Vec<u64>)> {
        let ty = map(&self.ty);
        let mut d = self.data.clone();
        // types inside are places in `uris` now, so they are put back outermost first
        relocate(ty, &mut d, 0, &self.uris)?;
        let mut words = vec![0u64; d.len().div_ceil(8)];
        for (w, c) in words.iter_mut().zip(d.chunks(8)) {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            *w = u64::from_ne_bytes(b);
        }
        Some((map(&self.key), ty, words))
    }
}

/// The reverse of [`each_urid`] on saved data: a type has to be put back before what it describes can be read.
fn relocate(ty: u32, b: &mut [u8], depth: u32, uris: &[String]) -> Option<()> {
    let i = ids();
    if depth > 32 {
        return None;
    }
    let one = |b: &mut [u8], at: usize| -> Option<u32> {
        let v = word(b, at)?;
        if v == 0 {
            return Some(0);
        }
        let n = map(uris.get(v as usize - 1)?);
        b[at..at + 4].copy_from_slice(&n.to_ne_bytes());
        Some(n)
    };
    let atom = |b: &mut [u8], at: usize| -> Option<usize> {
        let size = word(b, at)? as usize;
        let ty = one(b, at.checked_add(4)?)?;
        let body = at + 8;
        let end = body.checked_add(size)?;
        relocate(ty, b.get_mut(body..end)?, depth + 1, uris)?;
        Some(end.checked_add(7)? & !7)
    };
    if ty == i.urid {
        one(b, 0)?;
    } else if [i.object, i.blank, i.resource].contains(&ty) {
        one(b, 0)?;
        one(b, 4)?;
        let mut at = 8;
        while at < b.len() {
            one(b, at)?;
            one(b, at + 4)?;
            at = atom(b, at + 8)?;
        }
    } else if ty == i.tuple {
        let mut at = 0;
        while at < b.len() {
            at = atom(b, at)?;
        }
    } else if ty == i.vector {
        let child = one(b, 4)?;
        if child == i.urid {
            for at in (8..b.len()).step_by(4) {
                one(b, at)?;
            }
        }
    } else if ty == i.sequence {
        one(b, 0)?;
        let mut at = 8;
        while at < b.len() {
            at = atom(b, at + 8)?;
        }
    } else if ty == i.literal {
        one(b, 0)?;
        one(b, 4)?;
    }
    Some(())
}

impl Settings {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = MAGIC.to_vec();
        let n = |v: &mut Vec<u8>, x: usize| v.extend((x as u32).to_le_bytes());
        let t = |v: &mut Vec<u8>, s: &[u8]| {
            v.extend((s.len() as u32).to_le_bytes());
            v.extend_from_slice(s);
        };
        n(&mut v, self.ports.len());
        for (s, x) in &self.ports {
            t(&mut v, s.as_bytes());
            v.extend(x.to_bits().to_le_bytes());
        }
        n(&mut v, self.properties.len());
        for p in &self.properties {
            t(&mut v, p.key.as_bytes());
            t(&mut v, p.ty.as_bytes());
            v.extend(p.flags.to_le_bytes());
            t(&mut v, &p.data);
            n(&mut v, p.uris.len());
            for u in &p.uris {
                t(&mut v, u.as_bytes());
            }
        }
        v
    }

    pub fn from_bytes(b: &[u8]) -> Option<Settings> {
        struct R<'a>(&'a [u8]);
        impl<'a> R<'a> {
            fn take(&mut self, n: usize) -> Option<&'a [u8]> {
                let (a, b) = self.0.split_at_checked(n)?;
                self.0 = b;
                Some(a)
            }
            fn n(&mut self) -> Option<u32> {
                Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
            }
            fn bytes(&mut self) -> Option<&'a [u8]> {
                let n = self.n()? as usize;
                self.take(n)
            }
            fn text(&mut self) -> Option<String> {
                String::from_utf8(self.bytes()?.to_vec()).ok()
            }
        }
        let mut r = R(b.strip_prefix(MAGIC)?);
        let mut s = Settings::default();
        for _ in 0..r.n()? {
            s.ports.push((r.text()?, f32::from_bits(r.n()?)));
        }
        for _ in 0..r.n()? {
            let mut p = Property {
                key: r.text()?,
                ty: r.text()?,
                flags: r.n()?,
                data: r.bytes()?.to_vec(),
                uris: Vec::new(),
            };
            for _ in 0..r.n()? {
                p.uris.push(r.text()?);
            }
            s.properties.push(p);
        }
        r.0.is_empty().then_some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(ty: u32, body: &[u8]) -> Vec<u8> {
        let mut v = (body.len() as u32).to_ne_bytes().to_vec();
        v.extend(ty.to_ne_bytes());
        v.extend_from_slice(body);
        v.resize(v.len().next_multiple_of(8), 0);
        v
    }

    #[test]
    fn uri_numbers_inside_values_are_saved_as_text() {
        let i = ids();
        let (k, c) = (map("urn:s:key"), map("urn:s:class"));
        // an object with an URID, a tuple holding an object, and a float
        let mut inner = 0u32.to_ne_bytes().to_vec();
        inner.extend(c.to_ne_bytes());
        let mut o = 0u32.to_ne_bytes().to_vec();
        o.extend(c.to_ne_bytes());
        for (key, a) in [
            (k, atom(i.urid, &c.to_ne_bytes())),
            (c, atom(i.tuple, &atom(i.object, &inner))),
            (k, atom(i.float, &1.5f32.to_ne_bytes())),
        ] {
            o.extend(key.to_ne_bytes());
            o.extend(0u32.to_ne_bytes());
            o.extend(a);
        }
        let p = Property::new(k, i.object, 3, &o).unwrap();
        assert!(p.uris.contains(&"urn:s:class".to_string()));
        assert_ne!(p.data, o);
        let s = Settings {
            ports: vec![("gain".into(), -0.5), ("é".into(), f32::MIN)],
            properties: vec![p],
        };
        let b = s.to_bytes();
        let back = Settings::from_bytes(&b).unwrap();
        assert_eq!(back, s);
        let (key, ty, words) = back.properties[0].live().unwrap();
        assert_eq!((key, ty), (k, i.object));
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        assert_eq!(
            bytes[..o.len()],
            o[..],
            "the same numbers in the same process"
        );
        // damaged: refused, never a panic or a huge allocation
        for n in 0..b.len() {
            assert_eq!(Settings::from_bytes(&b[..n]), None);
            let mut x = b.clone();
            x[n] ^= 0xFF;
            if let Some(s) = Settings::from_bytes(&x) {
                for p in &s.properties {
                    let _ = p.live();
                }
            }
        }
        assert_eq!(Property::new(k, i.object, 3, &o[..20]), None);
    }
}
