#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod dataset;
pub mod error;
pub mod generate;
pub mod pdf;
pub mod receipt;
pub mod rng;
pub mod task;
pub mod tickets;

pub use dataset::{Artifact, Dataset, FileEntry, MANIFEST_FILE, Manifest, Split, write_dataset};
pub use error::DataError;
pub use generate::{DATASET_NAME, Plan, generate, generate_tickets, receipt_task};
pub use pdf::{extract_pdf_text, write_pdf};
pub use task::{
    Kind, MAX_EXAMPLES, MIN_EXAMPLES, RawExample, TASK_FILE, Task, TaskField, TaskInput,
    build_task_dataset, from_input, split_examples, write_task_dataset,
};
