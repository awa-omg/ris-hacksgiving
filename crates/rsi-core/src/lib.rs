#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

pub mod domain;
pub mod error;
pub mod interp;
pub mod normalize;
pub mod score;
pub mod spec;

pub use domain::{Example, Field, Prediction, Truth, field_names};
pub use error::CoreError;
pub use interp::{Program, run_all};
pub use score::{FieldScore, Scorecard, evaluate, prediction_matches};
pub use spec::{Normalizer, Rule, Spec, Step};
