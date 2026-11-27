use crate::error::EvolveError;

pub const MIN_GAIN: f64 = 0.01;
pub const MAX_ROUNDS: u32 = 8;
pub const MAX_CANDIDATES: u32 = 12;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvolveSettings {
    pub rounds: u32,
    pub candidates_per_round: u32,
    pub budget_usd: f64,
}

impl EvolveSettings {
    pub fn new(
        rounds: u32,
        candidates_per_round: u32,
        budget_usd: f64,
    ) -> Result<Self, EvolveError> {
        if !(1..=MAX_ROUNDS).contains(&rounds) {
            return Err(EvolveError::Settings(format!(
                "rounds must be between 1 and {MAX_ROUNDS}"
            )));
        }
        if !(1..=MAX_CANDIDATES).contains(&candidates_per_round) {
            return Err(EvolveError::Settings(format!(
                "candidates_per_round must be between 1 and {MAX_CANDIDATES}"
            )));
        }
        if !budget_usd.is_finite() || budget_usd < 0.0 {
            return Err(EvolveError::Settings(
                "the budget must be a finite, non-negative amount".to_owned(),
            ));
        }
        Ok(Self {
            rounds,
            candidates_per_round,
            budget_usd,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prices {
    pub input_per_million: f64,
    pub output_per_million: f64,
}

impl Prices {
    pub fn new(input_per_million: f64, output_per_million: f64) -> Result<Self, EvolveError> {
        let valid = |value: f64| value.is_finite() && value >= 0.0;
        if !valid(input_per_million) || !valid(output_per_million) {
            return Err(EvolveError::Settings(
                "prices must be finite, non-negative amounts".to_owned(),
            ));
        }
        Ok(Self {
            input_per_million,
            output_per_million,
        })
    }

    #[allow(clippy::cast_precision_loss)]
    pub fn cost(&self, input_tokens: u64, output_tokens: u64) -> f64 {
        (input_tokens as f64 * self.input_per_million
            + output_tokens as f64 * self.output_per_million)
            / 1_000_000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_and_candidates_are_validated_at_both_limits() {
        assert!(EvolveSettings::new(1, 1, 1.0).is_ok());
        assert!(EvolveSettings::new(8, 12, 1.0).is_ok());
        assert!(EvolveSettings::new(0, 1, 1.0).is_err());
        assert!(EvolveSettings::new(9, 1, 1.0).is_err());
        assert!(EvolveSettings::new(1, 0, 1.0).is_err());
        assert!(EvolveSettings::new(1, 13, 1.0).is_err());
        assert!(EvolveSettings::new(1, 1, f64::NAN).is_err());
        assert!(EvolveSettings::new(1, 1, -0.5).is_err());
    }

    #[test]
    fn cost_scales_with_tokens() -> Result<(), EvolveError> {
        let prices = Prices::new(0.15, 0.5)?;
        let cost = prices.cost(1_000_000, 1_000_000);
        assert!((cost - 0.65).abs() < 1e-12);
        assert!(Prices::new(-1.0, 0.5).is_err());
        Ok(())
    }
}
