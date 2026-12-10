//! The one error type of the time record.

use std::io;

/// What can go wrong in the time record. The messages are meant to be shown to a person.
#[derive(Debug)]
pub enum Error {
    /// The database refused or failed an operation.
    Db(rusqlite::Error),
    /// The database file or its directory could not be created or reached.
    Io(io::Error),
    /// The request breaks a rule of the record; the text says which.
    Invalid(String),
    /// The row asked for does not exist.
    NotFound,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Db(e) => write!(f, "time database error: {e}"),
            Error::Io(e) => write!(f, "file error: {e}"),
            Error::Invalid(msg) => write!(f, "{msg}"),
            Error::NotFound => write!(f, "not found"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Db(e) => Some(e),
            Error::Io(e) => Some(e),
            Error::Invalid(_) | Error::NotFound => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// Result of every operation on the time record.
pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn invalid<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(msg.into()))
}
