use std::collections::BTreeMap;

use rsi_native::Interval;

use crate::domain::{Example, Field, Prediction};
use crate::error::CoreError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldScore {
    pub correct: u64,
    pub total: u64,
}

impl FieldScore {
    #[allow(clippy::cast_precision_loss)]
    pub fn accuracy(self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.correct as f64 / self.total as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scorecard {
    examples: u64,
    exact: u64,
    fields: BTreeMap<Field, FieldScore>,
}

impl Scorecard {
    pub fn examples(&self) -> u64 {
        self.examples
    }

    pub fn exact_matches(&self) -> u64 {
        self.exact
    }

    pub fn field(&self, field: Field) -> FieldScore {
        self.fields.get(&field).copied().unwrap_or_default()
    }

    #[allow(clippy::cast_precision_loss)]
    pub fn macro_accuracy(&self) -> f64 {
        let sum: f64 = Field::ALL
            .iter()
            .map(|field| self.field(*field).accuracy())
            .sum();
        sum / Field::ALL.len() as f64
    }

    pub fn field_interval(&self, field: Field, z: f64) -> Result<Interval, CoreError> {
        let score = self.field(field);
        Ok(rsi_native::wilson_interval(score.correct, score.total, z)?)
    }
}

pub fn evaluate(examples: &[Example], predictions: &[Prediction]) -> Result<Scorecard, CoreError> {
    if examples.len() != predictions.len() {
        return Err(CoreError::LengthMismatch {
            examples: examples.len(),
            predictions: predictions.len(),
        });
    }
    let mut fields: BTreeMap<Field, FieldScore> = BTreeMap::new();
    let mut exact = 0_u64;
    for (example, prediction) in examples.iter().zip(predictions) {
        let mut all_correct = true;
        for field in Field::ALL {
            let entry = fields.entry(field).or_default();
            entry.total += 1;
            let expected = example.truth.value(field);
            if prediction.get(field) == Some(expected.as_str()) {
                entry.correct += 1;
            } else {
                all_correct = false;
            }
        }
        if all_correct {
            exact += 1;
        }
    }
    Ok(Scorecard {
        examples: u64::try_from(examples.len()).unwrap_or(u64::MAX),
        exact,
        fields,
    })
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use crate::domain::{Example, Truth};

    fn truth() -> Truth {
        Truth {
            date: "2026-11-12".to_owned(),
            vendor: "Amazon".to_owned(),
            client: "Acme".to_owned(),
            total_cents: 1_250,
        }
    }

    fn example(id: &str) -> Example {
        Example {
            id: id.to_owned(),
            text: String::new(),
            truth: truth(),
        }
    }

    fn prediction(total: &str) -> Prediction {
        let mut fields = BTreeMap::new();
        fields.insert(Field::Date, "2026-11-12".to_owned());
        fields.insert(Field::Vendor, "Amazon".to_owned());
        fields.insert(Field::Client, "Acme".to_owned());
        fields.insert(Field::Total, total.to_owned());
        Prediction { fields }
    }

    #[test]
    fn perfect_predictions_score_fully() -> Result<(), CoreError> {
        let scorecard = evaluate(&[example("a")], &[prediction("1250")])?;
        assert_eq!(scorecard.examples(), 1);
        assert_eq!(scorecard.exact_matches(), 1);
        assert!((scorecard.macro_accuracy() - 1.0).abs() < f64::EPSILON);
        Ok(())
    }

    #[test]
    fn one_wrong_field_breaks_the_exact_match() -> Result<(), CoreError> {
        let examples = [example("a"), example("b")];
        let predictions = [prediction("1250"), prediction("1000")];
        let scorecard = evaluate(&examples, &predictions)?;
        assert_eq!(scorecard.exact_matches(), 1);
        assert_eq!(scorecard.field(Field::Total).correct, 1);
        assert_eq!(scorecard.field(Field::Total).total, 2);
        assert_eq!(scorecard.field(Field::Vendor).accuracy(), 1.0);
        Ok(())
    }

    #[test]
    fn missing_prediction_counts_as_wrong() -> Result<(), CoreError> {
        let mut partial = prediction("1250");
        partial.fields.remove(&Field::Client);
        let scorecard = evaluate(&[example("a")], &[partial])?;
        assert_eq!(scorecard.field(Field::Client).correct, 0);
        assert_eq!(scorecard.exact_matches(), 0);
        Ok(())
    }

    #[test]
    fn mismatched_lengths_are_rejected() {
        assert!(matches!(
            evaluate(&[example("a")], &[]),
            Err(CoreError::LengthMismatch { .. })
        ));
    }

    #[test]
    fn field_interval_uses_the_native_wilson_bounds() -> Result<(), CoreError> {
        let examples: Vec<Example> = (0..12).map(|i| example(&i.to_string())).collect();
        let predictions: Vec<Prediction> = (0..12)
            .map(|i| prediction(if i < 9 { "1250" } else { "1" }))
            .collect();
        let scorecard = evaluate(&examples, &predictions)?;
        let interval = scorecard.field_interval(Field::Total, 1.96)?;
        assert!((interval.lower - 0.4677).abs() < 1e-3);
        assert!((interval.upper - 0.9112).abs() < 1e-3);
        Ok(())
    }
}
