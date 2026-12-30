//! The worker protocol (CP09c): length-framed, checksummed, bounded messages between the application and the plug-in worker.
//!
//! Frame: `"YPW1"`, version (u16), type (u8), payload length (u32), payload, CRC-32 of everything before it (u32); integers
//! little endian. The header is checked (magic, version, type, length <= `MAX_PAYLOAD`) BEFORE any payload is read, every
//! string and list has a limit, and a decoder never indexes or allocates from a number it has not checked: a malformed frame
//! gives a `DecodeError`, never a panic or an unbounded allocation. The peer that sends one is not trusted any more.

use crate::crc::crc32;
use std::io::{Read, Write};

pub const MAGIC: [u8; 4] = *b"YPW1";
/// Frame format. Raised to 3 when the hello began to carry the worker's build identity (`build_id`), so a worker from a build
/// that cannot report one is refused by the frame header instead of being taken for a current one.
pub const VERSION: u16 = 3;
pub const HEADER_LEN: usize = 4 + 2 + 1 + 4;
/// Largest payload accepted (1 MiB).
pub const MAX_PAYLOAD: usize = 1 << 20;
/// Longest string in a message, in bytes (a path may be `MAX_PATH`).
pub const MAX_STRING: usize = 1024;
pub const MAX_PATH: usize = 4096;
/// Most classes in one scan result.
pub const MAX_CLASSES: usize = 512;

pub const ERR_LOAD_FAILED: u16 = 1;
pub const ERR_VALIDATE_FAILED: u16 = 2;
pub const ERR_BAD_REQUEST: u16 = 3;

/// One plug-in class as the worker read it (the client checks it again: see `scan::check_classes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassRecord {
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub sub_categories: String,
    /// Class id, 32 lower-case hex characters.
    pub uid: String,
    pub is_instrument: bool,
}

/// What one-time validation measured (the worker created an instance, prepared it, ran silent / tone blocks, saved and
/// restored its state, and released it).
#[derive(Clone, Debug, PartialEq)]
pub struct ValidateReport {
    pub name: String,
    pub instrument: bool,
    pub in_channels: u32,
    pub out_channels: u32,
    pub event_inputs: u32,
    pub latency: u32,
    pub parameters: u32,
    pub blocks: u32,
    pub peak: f32,
    pub state_bytes: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Hello {
        protocol: u16,
        pid: u32,
        /// `build_id::WORKER_BUILD_ID` of the build this worker came from.
        build: u64,
    },
    Scan {
        path: String,
    },
    ScanResult {
        classes: Vec<ClassRecord>,
        skipped: u32,
        truncated: bool,
    },
    Validate {
        path: String,
        uid: String,
        sample_rate: f64,
        block: u32,
    },
    ValidateResult(ValidateReport),
    Error {
        code: u16,
        text: String,
    },
    Ping,
    Pong,
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    BadMagic,
    BadVersion(u16),
    BadType(u8),
    TooLong(usize),
    BadChecksum,
    BadUtf8,
    /// A string or list longer than its limit.
    BadLength,
    BadBool,
    Trailing,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Truncated => write!(f, "the frame is cut short"),
            DecodeError::BadMagic => write!(f, "not a worker frame (bad marker)"),
            DecodeError::BadVersion(v) => write!(f, "unknown protocol version {v}"),
            DecodeError::BadType(t) => write!(f, "unknown message type {t}"),
            DecodeError::TooLong(n) => write!(f, "payload of {n} bytes is over the limit"),
            DecodeError::BadChecksum => write!(f, "checksum mismatch"),
            DecodeError::BadUtf8 => write!(f, "text is not valid UTF-8"),
            DecodeError::BadLength => write!(f, "a string or list is over its limit"),
            DecodeError::BadBool => write!(f, "a flag is neither 0 nor 1"),
            DecodeError::Trailing => write!(f, "bytes left over after the message"),
        }
    }
}

#[derive(Debug)]
pub enum ReadError {
    Io(std::io::Error),
    Decode(DecodeError),
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReadError::Io(e) => write!(f, "read failed: {e}"),
            ReadError::Decode(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum EncodeError {
    StringTooLong,
    TooManyClasses,
    PayloadTooLong,
}

const T_HELLO: u8 = 1;
const T_SCAN: u8 = 2;
const T_SCAN_RESULT: u8 = 3;
const T_VALIDATE: u8 = 4;
const T_VALIDATE_RESULT: u8 = 5;
const T_ERROR: u8 = 6;
const T_PING: u8 = 7;
const T_PONG: u8 = 8;
const T_SHUTDOWN: u8 = 9;

fn type_known(t: u8) -> bool {
    (T_HELLO..=T_SHUTDOWN).contains(&t)
}

// ---- encoding ----

struct Wr(Vec<u8>);

impl Wr {
    fn str(&mut self, s: &str, max: usize) -> Result<(), EncodeError> {
        if s.len() > max {
            return Err(EncodeError::StringTooLong);
        }
        self.0.extend_from_slice(&(s.len() as u16).to_le_bytes());
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.f64(f64::from_bits(v));
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn bool(&mut self, v: bool) {
        self.0.push(v as u8);
    }
}

fn type_of(m: &Message) -> u8 {
    match m {
        Message::Hello { .. } => T_HELLO,
        Message::Scan { .. } => T_SCAN,
        Message::ScanResult { .. } => T_SCAN_RESULT,
        Message::Validate { .. } => T_VALIDATE,
        Message::ValidateResult(_) => T_VALIDATE_RESULT,
        Message::Error { .. } => T_ERROR,
        Message::Ping => T_PING,
        Message::Pong => T_PONG,
        Message::Shutdown => T_SHUTDOWN,
    }
}

/// The frame for `m`.
pub fn encode(m: &Message) -> Result<Vec<u8>, EncodeError> {
    let mut w = Wr(Vec::new());
    match m {
        Message::Hello {
            protocol,
            pid,
            build,
        } => {
            w.u16(*protocol);
            w.u32(*pid);
            w.u64(*build);
        }
        Message::Scan { path } => w.str(path, MAX_PATH)?,
        Message::ScanResult {
            classes,
            skipped,
            truncated,
        } => {
            if classes.len() > MAX_CLASSES {
                return Err(EncodeError::TooManyClasses);
            }
            w.u32(classes.len() as u32);
            for c in classes {
                w.str(&c.name, MAX_STRING)?;
                w.str(&c.vendor, MAX_STRING)?;
                w.str(&c.version, MAX_STRING)?;
                w.str(&c.sub_categories, MAX_STRING)?;
                w.str(&c.uid, MAX_STRING)?;
                w.bool(c.is_instrument);
            }
            w.u32(*skipped);
            w.bool(*truncated);
        }
        Message::Validate {
            path,
            uid,
            sample_rate,
            block,
        } => {
            w.str(path, MAX_PATH)?;
            w.str(uid, MAX_STRING)?;
            w.f64(*sample_rate);
            w.u32(*block);
        }
        Message::ValidateResult(r) => {
            w.str(&r.name, MAX_STRING)?;
            w.bool(r.instrument);
            for v in [
                r.in_channels,
                r.out_channels,
                r.event_inputs,
                r.latency,
                r.parameters,
                r.blocks,
            ] {
                w.u32(v);
            }
            w.f32(r.peak);
            w.u32(r.state_bytes);
        }
        Message::Error { code, text } => {
            w.u16(*code);
            w.str(text, MAX_STRING)?;
        }
        Message::Ping | Message::Pong | Message::Shutdown => {}
    }
    if w.0.len() > MAX_PAYLOAD {
        return Err(EncodeError::PayloadTooLong);
    }
    let mut frame = Vec::with_capacity(HEADER_LEN + w.0.len() + 4);
    frame.extend_from_slice(&MAGIC);
    frame.extend_from_slice(&VERSION.to_le_bytes());
    frame.push(type_of(m));
    frame.extend_from_slice(&(w.0.len() as u32).to_le_bytes());
    frame.extend_from_slice(&w.0);
    let crc = crc32(&frame);
    frame.extend_from_slice(&crc.to_le_bytes());
    Ok(frame)
}

// ---- decoding ----

struct Rd<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Truncated)?;
        let s = self.b.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, DecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> Result<f32, DecodeError> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn u64(&mut self) -> Result<u64, DecodeError> {
        self.f64().map(f64::to_bits)
    }
    fn f64(&mut self) -> Result<f64, DecodeError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(f64::from_le_bytes(a))
    }
    fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError::BadBool),
        }
    }
    fn str(&mut self, max: usize) -> Result<String, DecodeError> {
        let n = self.u16()? as usize;
        if n > max {
            return Err(DecodeError::BadLength);
        }
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| DecodeError::BadUtf8)
    }
}

fn decode_payload(t: u8, payload: &[u8]) -> Result<Message, DecodeError> {
    let mut r = Rd { b: payload, pos: 0 };
    let m = match t {
        T_HELLO => Message::Hello {
            protocol: r.u16()?,
            pid: r.u32()?,
            build: r.u64()?,
        },
        T_SCAN => Message::Scan {
            path: r.str(MAX_PATH)?,
        },
        T_SCAN_RESULT => {
            let n = r.u32()? as usize;
            if n > MAX_CLASSES {
                return Err(DecodeError::BadLength);
            }
            let mut classes = Vec::with_capacity(n.min(64));
            for _ in 0..n {
                classes.push(ClassRecord {
                    name: r.str(MAX_STRING)?,
                    vendor: r.str(MAX_STRING)?,
                    version: r.str(MAX_STRING)?,
                    sub_categories: r.str(MAX_STRING)?,
                    uid: r.str(MAX_STRING)?,
                    is_instrument: r.bool()?,
                });
            }
            Message::ScanResult {
                classes,
                skipped: r.u32()?,
                truncated: r.bool()?,
            }
        }
        T_VALIDATE => Message::Validate {
            path: r.str(MAX_PATH)?,
            uid: r.str(MAX_STRING)?,
            sample_rate: r.f64()?,
            block: r.u32()?,
        },
        T_VALIDATE_RESULT => Message::ValidateResult(ValidateReport {
            name: r.str(MAX_STRING)?,
            instrument: r.bool()?,
            in_channels: r.u32()?,
            out_channels: r.u32()?,
            event_inputs: r.u32()?,
            latency: r.u32()?,
            parameters: r.u32()?,
            blocks: r.u32()?,
            peak: r.f32()?,
            state_bytes: r.u32()?,
        }),
        T_ERROR => Message::Error {
            code: r.u16()?,
            text: r.str(MAX_STRING)?,
        },
        T_PING => Message::Ping,
        T_PONG => Message::Pong,
        T_SHUTDOWN => Message::Shutdown,
        other => return Err(DecodeError::BadType(other)),
    };
    if r.pos != payload.len() {
        return Err(DecodeError::Trailing);
    }
    Ok(m)
}

/// Checks the header; returns (type, payload length).
fn check_header(h: &[u8; HEADER_LEN]) -> Result<(u8, usize), DecodeError> {
    if h[..4] != MAGIC {
        return Err(DecodeError::BadMagic);
    }
    let version = u16::from_le_bytes([h[4], h[5]]);
    if version != VERSION {
        return Err(DecodeError::BadVersion(version));
    }
    if !type_known(h[6]) {
        return Err(DecodeError::BadType(h[6]));
    }
    let len = u32::from_le_bytes([h[7], h[8], h[9], h[10]]) as usize;
    if len > MAX_PAYLOAD {
        return Err(DecodeError::TooLong(len));
    }
    Ok((h[6], len))
}

/// One whole frame held in memory.
pub fn decode(frame: &[u8]) -> Result<Message, DecodeError> {
    if frame.len() < HEADER_LEN + 4 {
        return Err(DecodeError::Truncated);
    }
    let mut h = [0u8; HEADER_LEN];
    h.copy_from_slice(&frame[..HEADER_LEN]);
    let (t, len) = check_header(&h)?;
    if frame.len() != HEADER_LEN + len + 4 {
        return Err(if frame.len() < HEADER_LEN + len + 4 {
            DecodeError::Truncated
        } else {
            DecodeError::Trailing
        });
    }
    let body = frame.len() - 4;
    let crc = u32::from_le_bytes([
        frame[body],
        frame[body + 1],
        frame[body + 2],
        frame[body + 3],
    ]);
    if crc32(&frame[..body]) != crc {
        return Err(DecodeError::BadChecksum);
    }
    decode_payload(t, &frame[HEADER_LEN..body])
}

/// Reads the next frame from a stream. `Ok(None)` is a clean end of stream between frames; an end inside a frame is
/// `Truncated`. The payload buffer is only made after the header passed, so it is at most `MAX_PAYLOAD` + 4 bytes.
pub fn read_frame<R: Read>(r: &mut R) -> Result<Option<Message>, ReadError> {
    let mut h = [0u8; HEADER_LEN];
    let mut got = 0;
    while got < HEADER_LEN {
        match r.read(&mut h[got..]) {
            Ok(0) if got == 0 => return Ok(None),
            Ok(0) => return Err(ReadError::Decode(DecodeError::Truncated)),
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(ReadError::Io(e)),
        }
    }
    let (t, len) = check_header(&h).map_err(ReadError::Decode)?;
    let mut rest = vec![0u8; len + 4];
    if let Err(e) = r.read_exact(&mut rest) {
        return Err(if e.kind() == std::io::ErrorKind::UnexpectedEof {
            ReadError::Decode(DecodeError::Truncated)
        } else {
            ReadError::Io(e)
        });
    }
    let (payload, crc) = rest.split_at(len);
    let crc = u32::from_le_bytes([crc[0], crc[1], crc[2], crc[3]]);
    let mut all = Vec::with_capacity(HEADER_LEN + len);
    all.extend_from_slice(&h);
    all.extend_from_slice(payload);
    if crc32(&all) != crc {
        return Err(ReadError::Decode(DecodeError::BadChecksum));
    }
    decode_payload(t, payload)
        .map(Some)
        .map_err(ReadError::Decode)
}

pub fn write_frame<W: Write>(w: &mut W, m: &Message) -> std::io::Result<()> {
    let f = encode(m)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{e:?}")))?;
    w.write_all(&f)?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(i: usize) -> ClassRecord {
        ClassRecord {
            name: format!("Plug {i}"),
            vendor: "V".into(),
            version: "1.0".into(),
            sub_categories: "Fx|Delay".into(),
            uid: "00112233445566778899aabbccddeeff".into(),
            is_instrument: i.is_multiple_of(2),
        }
    }

    fn samples() -> Vec<Message> {
        vec![
            Message::Hello {
                protocol: VERSION,
                pid: 4242,
                build: crate::build_id::WORKER_BUILD_ID,
            },
            Message::Scan {
                path: "/usr/lib/vst3/A.vst3".into(),
            },
            Message::ScanResult {
                classes: vec![class(0), class(1)],
                skipped: 3,
                truncated: true,
            },
            Message::ScanResult {
                classes: vec![],
                skipped: 0,
                truncated: false,
            },
            Message::Validate {
                path: "/x".into(),
                uid: "ab".into(),
                sample_rate: 48_000.0,
                block: 512,
            },
            Message::ValidateResult(ValidateReport {
                name: "n".into(),
                instrument: true,
                in_channels: 0,
                out_channels: 2,
                event_inputs: 1,
                latency: 64,
                parameters: 3,
                blocks: 16,
                peak: 0.25,
                state_bytes: 10,
            }),
            Message::Error {
                code: ERR_LOAD_FAILED,
                text: "no".into(),
            },
            Message::Ping,
            Message::Pong,
            Message::Shutdown,
        ]
    }

    #[test]
    fn every_message_round_trips_in_memory_and_through_a_stream() {
        for m in samples() {
            let f = encode(&m).unwrap();
            assert_eq!(decode(&f).unwrap(), m);
            let mut stream: &[u8] = &f;
            assert_eq!(read_frame(&mut stream).unwrap(), Some(m));
            assert!(
                read_frame(&mut stream).unwrap().is_none(),
                "clean end after the frame"
            );
        }
    }

    #[test]
    fn two_frames_back_to_back_and_a_partial_second_one() {
        let (a, b) = (
            encode(&Message::Ping).unwrap(),
            encode(&Message::Pong).unwrap(),
        );
        let mut both = a.clone();
        both.extend_from_slice(&b);
        let mut s: &[u8] = &both;
        assert_eq!(read_frame(&mut s).unwrap(), Some(Message::Ping));
        assert_eq!(read_frame(&mut s).unwrap(), Some(Message::Pong));
        let mut cut: &[u8] = &both[..a.len() + 5];
        assert_eq!(read_frame(&mut cut).unwrap(), Some(Message::Ping));
        assert!(matches!(
            read_frame(&mut cut),
            Err(ReadError::Decode(DecodeError::Truncated))
        ));
    }

    #[test]
    fn every_single_damaged_byte_is_refused_and_never_panics() {
        for m in samples() {
            let good = encode(&m).unwrap();
            for i in 0..good.len() {
                for flip in [0x01u8, 0x80, 0xFF] {
                    let mut bad = good.clone();
                    bad[i] ^= flip;
                    assert!(decode(&bad).is_err(), "{m:?} byte {i} ^ {flip:#x}");
                    let mut s: &[u8] = &bad;
                    let _ = read_frame(&mut s); // must not panic or hang
                }
            }
        }
    }

    #[test]
    fn every_cut_and_every_extension_is_refused() {
        for m in samples() {
            let good = encode(&m).unwrap();
            for n in 0..good.len() {
                assert!(decode(&good[..n]).is_err(), "cut at {n}");
            }
            let mut longer = good.clone();
            longer.push(0);
            assert_eq!(decode(&longer), Err(DecodeError::Trailing));
        }
    }

    #[test]
    fn the_header_is_judged_before_the_payload_is_read() {
        // 4 GiB promised, nothing behind it: refused without reading (or allocating) a payload
        let mut h = Vec::new();
        h.extend_from_slice(&MAGIC);
        h.extend_from_slice(&VERSION.to_le_bytes());
        h.push(T_SCAN);
        h.extend_from_slice(&u32::MAX.to_le_bytes());
        let mut s: &[u8] = &h;
        assert!(matches!(
            read_frame(&mut s),
            Err(ReadError::Decode(DecodeError::TooLong(_)))
        ));
        // exactly MAX_PAYLOAD + 1
        h[7..11].copy_from_slice(&((MAX_PAYLOAD + 1) as u32).to_le_bytes());
        let mut s: &[u8] = &h;
        assert!(matches!(
            read_frame(&mut s),
            Err(ReadError::Decode(DecodeError::TooLong(_)))
        ));
        let mut bad_magic = encode(&Message::Ping).unwrap();
        bad_magic[0] = b'X';
        assert_eq!(decode(&bad_magic), Err(DecodeError::BadMagic));
    }

    /// A frame with a valid CRC around a payload the decoder must refuse.
    fn framed(t: u8, payload: &[u8]) -> Vec<u8> {
        let mut f = Vec::new();
        f.extend_from_slice(&MAGIC);
        f.extend_from_slice(&VERSION.to_le_bytes());
        f.push(t);
        f.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        f.extend_from_slice(payload);
        let c = crc32(&f);
        f.extend_from_slice(&c.to_le_bytes());
        f
    }

    #[test]
    fn lying_lengths_bad_text_bad_flags_and_trailing_bytes_inside_a_valid_frame_are_refused() {
        // a class count above the limit, and one the data cannot hold
        assert_eq!(
            decode(&framed(
                T_SCAN_RESULT,
                &(MAX_CLASSES as u32 + 1).to_le_bytes()
            )),
            Err(DecodeError::BadLength)
        );
        assert_eq!(
            decode(&framed(T_SCAN_RESULT, &1u32.to_le_bytes())),
            Err(DecodeError::Truncated)
        );
        // string longer than its limit / than the data
        let mut p = (MAX_PATH as u16 + 1).to_le_bytes().to_vec();
        p.extend(vec![b'a'; MAX_PATH + 1]);
        assert_eq!(decode(&framed(T_SCAN, &p)), Err(DecodeError::BadLength));
        assert_eq!(
            decode(&framed(T_SCAN, &[10, 0, b'a'])),
            Err(DecodeError::Truncated)
        );
        // invalid UTF-8
        assert_eq!(
            decode(&framed(T_SCAN, &[2, 0, 0xFF, 0xFE])),
            Err(DecodeError::BadUtf8)
        );
        // flag 2
        let mut r = Vec::new();
        r.extend_from_slice(&0u32.to_le_bytes());
        r.extend_from_slice(&0u32.to_le_bytes());
        r.push(2);
        assert_eq!(
            decode(&framed(T_SCAN_RESULT, &r)),
            Err(DecodeError::BadBool)
        );
        // trailing bytes inside the payload
        assert_eq!(decode(&framed(T_PING, &[0])), Err(DecodeError::Trailing));
        // unknown type with a valid checksum
        assert_eq!(decode(&framed(200, &[])), Err(DecodeError::BadType(200)));
    }

    #[test]
    fn encoding_refuses_what_the_decoder_would_refuse() {
        let long = "x".repeat(MAX_STRING + 1);
        assert_eq!(
            encode(&Message::Error {
                code: 1,
                text: long.clone()
            }),
            Err(EncodeError::StringTooLong)
        );
        let many = Message::ScanResult {
            classes: vec![class(0); MAX_CLASSES + 1],
            skipped: 0,
            truncated: false,
        };
        assert_eq!(encode(&many), Err(EncodeError::TooManyClasses));
        assert!(encode(&Message::Scan {
            path: "p".repeat(MAX_PATH)
        })
        .is_ok());
        // the largest legal scan result fits in one frame
        let full = Message::ScanResult {
            classes: (0..MAX_CLASSES)
                .map(|_| ClassRecord {
                    name: "n".repeat(MAX_STRING),
                    ..class(0)
                })
                .collect(),
            skipped: 0,
            truncated: false,
        };
        assert!(encode(&full).unwrap().len() < MAX_PAYLOAD + 64);
    }

    #[test]
    fn pseudo_random_bytes_never_panic_and_are_never_accepted() {
        let mut x = 0x1234_5678_9ABC_DEF0u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for round in 0..2000 {
            let n = (next() % 64) as usize;
            let junk: Vec<u8> = (0..n).map(|_| next() as u8).collect();
            assert!(decode(&junk).is_err(), "round {round}");
            let mut s: &[u8] = &junk;
            let _ = read_frame(&mut s);
        }
    }
}
