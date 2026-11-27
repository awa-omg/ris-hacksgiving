#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod dataset;
pub mod error;
pub mod generate;
pub mod pdf;
pub mod receipt;
pub mod rng;

pub use dataset::{Artifact, Dataset, FileEntry, MANIFEST_FILE, Manifest, Split, write_dataset};
pub use error::DataError;
pub use generate::{DATASET_NAME, Plan, generate};
pub use pdf::{extract_pdf_text, write_pdf};
