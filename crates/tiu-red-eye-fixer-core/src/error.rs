//! Fehler der Bibliothek. Die Art ist fest, damit die Oberfläche sie übersetzen kann.

/// Was schiefgegangen ist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorKind {
    #[error("cannot read the file")]
    Read,
    #[error("not a readable JPG")]
    Jpeg,
    #[error("cannot write the target file")]
    Write,
    #[error("face detection failed")]
    Model,
    #[error("the source folder is missing")]
    NoSource,
    #[error("source and target folder must differ")]
    SameFolder,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{kind}{}{detail}", if detail.is_empty() { "" } else { ": " })]
pub struct Error {
    pub kind: ErrorKind,
    pub detail: String,
}

impl Error {
    pub fn new(kind: ErrorKind, detail: impl ToString) -> Self {
        Self {
            kind,
            detail: detail.to_string(),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
