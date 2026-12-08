//! Core of Media Organizer: models, the file name parser, title normalization
//! and the SQLite catalog. Platform independent: builds and tests on Windows
//! and Linux alike.

pub mod catalog;
pub mod checks;
pub mod error;
pub mod model;
pub mod normalize;
pub mod parser;

pub use catalog::Catalog;
pub use error::{Error, Result};
pub use model::{Drive, DriveRole, FileKind, FileRecord, NewFile};
pub use parser::{ParseRules, Parsed, parse_path};
