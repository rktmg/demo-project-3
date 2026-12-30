use std::fmt;

/// Error type shared by the non-realtime crates.
#[derive(Debug, Clone, PartialEq)]
pub enum YamAarError {
    /// Text could not be parsed (message includes a character position when known).
    Parse(String),
    /// The data was well-formed but is not a valid YamAarStudio object.
    Invalid(String),
    /// A file-system operation failed.
    Io(String),
    /// A feature is not available in this build.
    Unsupported(String),
}

pub type YamAarResult<T> = Result<T, YamAarError>;

impl fmt::Display for YamAarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            YamAarError::Parse(m) => write!(f, "parse error: {m}"),
            YamAarError::Invalid(m) => write!(f, "invalid data: {m}"),
            YamAarError::Io(m) => write!(f, "I/O error: {m}"),
            YamAarError::Unsupported(m) => write!(f, "unsupported: {m}"),
        }
    }
}

impl std::error::Error for YamAarError {}

impl From<std::io::Error> for YamAarError {
    fn from(e: std::io::Error) -> Self {
        YamAarError::Io(e.to_string())
    }
}
