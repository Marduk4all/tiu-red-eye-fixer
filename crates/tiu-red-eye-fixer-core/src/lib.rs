//! TIU Red-Eye Fixer: Bildverarbeitung ohne Oberfläche.

pub mod correct;
pub mod detect;
mod error;
pub mod files;
pub mod jpeg;

pub use error::{Error, ErrorKind, Result};
