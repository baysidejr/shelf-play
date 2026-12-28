//! Themes and game histories as single files that another computer can install.
//!
//! A `.mctheme` or `.mchistory` file is a ZIP archive without compression. It holds
//! `manifest.json`, the document, and the pictures that the document names. The same content always
//! gives the same bytes, on every system.

mod manifest;
mod names;
mod read;
mod write;

pub use manifest::{Entry, Kind, MANIFEST, Manifest};
pub use read::{Unpacked, unpack};
pub use write::{Asset, digest, is_picture, write};

/// Why a package can't be made or trusted.
#[derive(Debug, thiserror::Error)]
pub enum PackageError {
    #[error("{file}: {reason}")]
    Refused { file: String, reason: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Archive(#[from] zip::result::ZipError),
}

impl PackageError {
    fn refused(file: &str, reason: impl Into<String>) -> Self {
        Self::Refused {
            file: file.into(),
            reason: reason.into(),
        }
    }
}
