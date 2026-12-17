// Errors that reach the API: a message, an HTTP status, and whether trying
// again with the standard packages might help.
// SPDX-License-Identifier: MIT

use std::fmt;

#[derive(Debug, Clone)]
pub struct Error {
    pub status: u16,
    pub message: String,
    /// The sandbox failed to start with the project's own manifest.
    pub suggest_standard_packages: bool,
}

impl Error {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Error { status, message: message.into(), suggest_standard_packages: false }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(message: String) -> Self {
        Error::new(500, message)
    }
}

impl From<&str> for Error {
    fn from(message: &str) -> Self {
        Error::new(500, message)
    }
}

impl From<std::io::Error> for Error {
    fn from(err: std::io::Error) -> Self {
        Error::new(500, err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
