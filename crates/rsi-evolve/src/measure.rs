use std::collections::BTreeMap;

use rsi_core::{Example, Field, Program, Spec, evaluate, field_names, prediction_matches, run_all};
use rsi_store::{Bounds, FieldMetrics, VersionMetrics};

use crate::error::EvolveError;

pub const Z_95: f64 = 1.96;

#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub macro_accuracy: f64,
    pub exact_rate: f64,
    pub fields: FieldMetrics,
    pub interval: Bounds,
    pub examples: u64,
}

pub fn measure(spec: &Spec, examples: &[Example]) -> Result<Measure, EvolveError> {
    let program = Program::compile(spec)?;
    let predictions = run_all(&program, examples);
    let scorecard = evaluate(examples, &predictions)?;
    let mut fields = FieldMetrics::default();
    let mut lower = 0.0;
    let mut upper = 0.0;
    let mut count = 0_u64;
    for (field, _) in scorecard.fields() {
        let accuracy = round(scorecard.field(field).accuracy());
        fields.0.insert(field.as_str().to_owned(), accuracy);
        let interval = scorecard.field_interval(field, Z_95)?;
        lower += interval.lower;
        upper += interval.upper;
        count += 1;
    }
    let count = f64::from(u32::try_from(count).unwrap_or(1)).max(1.0);
    Ok(Measure {
        macro_accuracy: round(scorecard.macro_accuracy()),
        exact_rate: round(ratio(scorecard.exact_matches(), scorecard.examples())),
        fields,
        interval: Bounds {
            lower: round(lower / count),
            upper: round(upper / count),
        },
        examples: scorecard.examples(),
    })
}

pub fn metrics_for(
    measured: &Measure,
    spec: &Spec,
    llm_calls: u64,
    cost_usd: f64,
) -> VersionMetrics {
    VersionMetrics {
        macro_accuracy: Some(measured.macro_accuracy),
        exact_rate: Some(measured.exact_rate),
        fields: measured.fields.clone(),
        steps: u64::try_from(spec.steps.len()).unwrap_or(u64::MAX),
        llm_calls,
        cost_usd,
        validation_examples: measured.examples,
        test: None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorSample {
    pub index: usize,
    pub predicted: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorReport {
    wrong: BTreeMap<Field, Vec<ErrorSample>>,
}

impl ErrorReport {
    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.wrong.keys()
    }

    pub fn indices(&self, field: &Field) -> Vec<usize> {
        self.samples(field)
            .iter()
            .map(|sample| sample.index)
            .collect()
    }

    pub fn samples(&self, field: &Field) -> &[ErrorSample] {
        match self.wrong.get(field) {
            Some(samples) => samples.as_slice(),
            None => &[],
        }
    }
}

pub fn error_report(spec: &Spec, examples: &[Example]) -> Result<ErrorReport, EvolveError> {
    let program = Program::compile(spec)?;
    let mut report = ErrorReport::default();
    let names = field_names(examples);
    for (index, example) in examples.iter().enumerate() {
        let prediction = program.run(&example.text);
        for field in &names {
            let expected = example.truth.value(field);
            if !prediction_matches(prediction.get(field), &expected) {
                report
                    .wrong
                    .entry(field.clone())
                    .or_default()
                    .push(ErrorSample {
                        index,
                        predicted: prediction.get(field).map(str::to_owned),
                    });
            }
        }
    }
    Ok(report)
}

fn round(value: f64) -> f64 {
    (value * 1_000_000.0).round() / 1_000_000.0
}

#[allow(clippy::cast_precision_loss)]
fn ratio(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}
