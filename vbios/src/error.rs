use std::fmt;

/// Minimal error type for the leaf vBIOS parser crate. `nvoc-core` converts
/// these variants into its own `Error::Str`/`Error::Custom`, preserving the
/// exact Display text used before the crate split.
#[derive(Debug)]
pub enum Error {
    Str(&'static str),
    Custom(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Str(s) => f.write_str(s),
            Self::Custom(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

impl From<&'static str> for Error {
    fn from(s: &'static str) -> Self {
        Self::Str(s)
    }
}

impl From<String> for Error {
    fn from(s: String) -> Self {
        Self::Custom(s)
    }
}
