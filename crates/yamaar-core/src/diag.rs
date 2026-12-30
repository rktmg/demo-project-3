//! Structured diagnostic logging for NON-real-time code (window system, GUI, project loading).
//!
//! **Never call this from an audio callback or any real-time path**: it formats a string, takes the stderr lock and may block.
//!
//! Enable with the environment variable `YAMAAR_LOG`:
//! * unset / `off`  - nothing is printed (the default; the check costs one relaxed atomic load);
//! * `error`, `warn`, `info`, `debug`, `trace` - print that level and everything more severe;
//! * a comma list may add per-subsystem filters: `YAMAAR_LOG=info,window.cocoa=trace` (prefix match on the subsystem).
//!
//! Line format (stable, greppable): `[yamaar] <level> <subsystem> <message>` e.g.
//! `[yamaar] debug window.x11 resized w=1280 h=720 scale=1.25`.
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
}

impl Level {
    fn parse(s: &str) -> Option<u8> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "" => 0,
            "error" => Level::Error as u8,
            "warn" | "warning" => Level::Warn as u8,
            "info" => Level::Info as u8,
            "debug" => Level::Debug as u8,
            "trace" | "all" => Level::Trace as u8,
            _ => return None,
        })
    }
    fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
            Level::Trace => "trace",
        }
    }
}

/// Parsed `YAMAAR_LOG`: a global maximum level plus per-subsystem overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    pub global: u8,
    pub overrides: Vec<(String, u8)>,
}

impl Filter {
    pub fn parse(spec: &str) -> Filter {
        let mut f = Filter {
            global: 0,
            overrides: Vec::new(),
        };
        for part in spec.split(',') {
            match part.split_once('=') {
                Some((sub, lvl)) => {
                    if let Some(l) = Level::parse(lvl) {
                        f.overrides.push((sub.trim().to_string(), l));
                    }
                }
                None => {
                    if let Some(l) = Level::parse(part) {
                        f.global = l;
                    }
                }
            }
        }
        f
    }

    /// Would a message of `level` from `subsystem` be printed?
    pub fn allows(&self, level: Level, subsystem: &str) -> bool {
        let max = self
            .overrides
            .iter()
            .filter(|(p, _)| subsystem.starts_with(p.as_str()))
            .max_by_key(|(p, _)| p.len())
            .map_or(self.global, |(_, l)| *l);
        (level as u8) <= max
    }
}

static MAX_LEVEL: AtomicU8 = AtomicU8::new(0);
static FILTER: OnceLock<Filter> = OnceLock::new();

fn filter() -> &'static Filter {
    FILTER.get_or_init(|| {
        let f = Filter::parse(&std::env::var("YAMAAR_LOG").unwrap_or_default());
        let top = f
            .overrides
            .iter()
            .map(|(_, l)| *l)
            .max()
            .unwrap_or(0)
            .max(f.global);
        MAX_LEVEL.store(top, Ordering::Relaxed);
        f
    })
}

/// Cheap pre-check used by `diag!` so disabled logging never formats its arguments.
pub fn enabled(level: Level, subsystem: &str) -> bool {
    let _ = filter();
    (level as u8) <= MAX_LEVEL.load(Ordering::Relaxed) && filter().allows(level, subsystem)
}

#[doc(hidden)]
pub fn emit(level: Level, subsystem: &str, args: fmt::Arguments<'_>) {
    eprintln!("[yamaar] {} {} {}", level.name(), subsystem, args);
}

/// `diag!(Level::Debug, "window.x11", "resized w={} h={}", w, h);`
#[macro_export]
macro_rules! diag {
    ($level:expr, $sub:expr, $($arg:tt)*) => {
        if $crate::diag::enabled($level, $sub) {
            $crate::diag::emit($level, $sub, format_args!($($arg)*));
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_levels_and_subsystem_overrides() {
        let f = Filter::parse("info,window.cocoa=trace");
        assert!(f.allows(Level::Info, "app.shell"));
        assert!(!f.allows(Level::Debug, "app.shell"));
        assert!(f.allows(Level::Trace, "window.cocoa"));
        assert!(!f.allows(Level::Trace, "window.x11"));
    }

    #[test]
    fn off_and_garbage_print_nothing() {
        for s in ["", "off", "loud", "x=y"] {
            let f = Filter::parse(s);
            assert!(!f.allows(Level::Error, "any"), "{s:?}");
        }
    }

    #[test]
    fn longest_prefix_wins() {
        let f = Filter::parse("window=warn,window.x11=debug");
        assert!(f.allows(Level::Debug, "window.x11.dpi"));
        assert!(!f.allows(Level::Debug, "window.win32"));
        assert!(f.allows(Level::Warn, "window.win32"));
    }
}
