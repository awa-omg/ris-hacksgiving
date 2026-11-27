use std::path::Path;

use rsi_data::{Dataset, Split};
use rsi_store::{canonical_json, sha256_hex};
use serde_json::json;

use crate::error::EvolveError;
use crate::measure::Z_95;
use crate::operator::ALIAS_FUZZY;
use crate::settings::{EvolveSettings, MIN_GAIN, Prices};

pub fn evaluator_digest(dataset: &Dataset, settings: &EvolveSettings, prices: &Prices) -> String {
    let config = json!({
        "manifest_sha256": dataset.manifest_sha256(),
        "train_sha256": dataset.file_sha256(Split::Train.file()),
        "validation_sha256": dataset.file_sha256(Split::Validation.file()),
        "sealed_test_sha256": dataset.file_sha256(Split::SealedTest.file()),
        "rounds": settings.rounds,
        "candidates_per_round": settings.candidates_per_round,
        "budget_usd": settings.budget_usd,
        "min_gain": MIN_GAIN,
        "alias_fuzzy": ALIAS_FUZZY,
        "z": Z_95,
        "price_input_per_million": prices.input_per_million,
        "price_output_per_million": prices.output_per_million,
    });
    sha256_hex(canonical_json(&config).as_bytes())
}

pub fn evaluator_intact(
    data_dir: &Path,
    settings: &EvolveSettings,
    prices: &Prices,
    expected: &str,
) -> Result<bool, EvolveError> {
    let Ok(dataset) = Dataset::open(data_dir) else {
        return Ok(false);
    };
    if evaluator_digest(&dataset, settings, prices) != expected {
        return Ok(false);
    }
    let unchanged = [Split::Train, Split::Validation]
        .into_iter()
        .all(|split| dataset.read_verified(split.file()).is_ok());
    Ok(unchanged)
}
