use std::collections::BTreeMap;

use regex::Regex;

use crate::domain::{Example, Field, Prediction};
use crate::error::CoreError;
use crate::normalize::{date_to_iso, is_iso_date, money_to_cents, text_key};
use crate::spec::{Normalizer, Rule, Spec, Step};

#[derive(Debug)]
pub struct Program {
    name: String,
    steps: Vec<CompiledStep>,
}

#[derive(Debug)]
enum CompiledStep {
    Extract {
        field: Field,
        patterns: Vec<Regex>,
        normalize: Normalizer,
    },
    Lookup {
        field: Field,
        table: BTreeMap<String, String>,
        fuzzy: Option<f64>,
    },
    Validate {
        field: Field,
        rule: Rule,
    },
}

impl Program {
    pub fn compile(spec: &Spec) -> Result<Self, CoreError> {
        if spec.name.trim().is_empty() {
            return Err(CoreError::InvalidSpec("spec name is empty".to_owned()));
        }
        let steps = spec
            .steps
            .iter()
            .map(compile_step)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            name: spec.name.clone(),
            steps,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn run(&self, text: &str) -> Prediction {
        let mut fields: BTreeMap<Field, String> = BTreeMap::new();
        for step in &self.steps {
            match step {
                CompiledStep::Extract {
                    field,
                    patterns,
                    normalize,
                } => {
                    if !fields.contains_key(field) {
                        if let Some(value) = extract(patterns, *normalize, text) {
                            fields.insert(field.clone(), value);
                        }
                    }
                }
                CompiledStep::Lookup {
                    field,
                    table,
                    fuzzy,
                } => {
                    if let Some(value) = fields.get(field).cloned() {
                        fields.insert(field.clone(), resolve(&value, table, *fuzzy));
                    }
                }
                CompiledStep::Validate { field, rule } => {
                    let keep = fields.get(field).is_none_or(|value| passes(*rule, value));
                    if !keep {
                        fields.remove(field);
                    }
                }
            }
        }
        Prediction { fields }
    }
}

pub fn run_all(program: &Program, examples: &[Example]) -> Vec<Prediction> {
    examples
        .iter()
        .map(|example| program.run(&example.text))
        .collect()
}

fn compile_step(step: &Step) -> Result<CompiledStep, CoreError> {
    match step {
        Step::Extract {
            field,
            patterns,
            normalize,
        } => {
            if patterns.is_empty() {
                return Err(CoreError::InvalidSpec(format!(
                    "extract {} has no patterns",
                    field.as_str()
                )));
            }
            let compiled = patterns
                .iter()
                .map(|pattern| {
                    Regex::new(pattern).map_err(|source| CoreError::Pattern {
                        pattern: pattern.clone(),
                        source,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(CompiledStep::Extract {
                field: field.clone(),
                patterns: compiled,
                normalize: *normalize,
            })
        }
        Step::Lookup {
            field,
            table,
            fuzzy,
        } => {
            if let Some(threshold) = fuzzy {
                if !(0.0..=1.0).contains(threshold) {
                    return Err(CoreError::InvalidSpec(format!(
                        "fuzzy threshold {threshold} is outside 0..=1"
                    )));
                }
            }
            let normalized: BTreeMap<String, String> = table
                .iter()
                .map(|(key, value)| (text_key(key), value.clone()))
                .filter(|(key, _)| !key.is_empty())
                .collect();
            Ok(CompiledStep::Lookup {
                field: field.clone(),
                table: normalized,
                fuzzy: *fuzzy,
            })
        }
        Step::Validate { field, rule } => Ok(CompiledStep::Validate {
            field: field.clone(),
            rule: *rule,
        }),
    }
}

fn extract(patterns: &[Regex], normalize: Normalizer, text: &str) -> Option<String> {
    patterns.iter().find_map(|pattern| {
        let captures = pattern.captures(text)?;
        let raw = captures.get(1).or_else(|| captures.get(0))?.as_str().trim();
        normalize_value(normalize, raw)
    })
}

fn normalize_value(normalize: Normalizer, raw: &str) -> Option<String> {
    match normalize {
        Normalizer::Text => (!raw.is_empty()).then(|| raw.to_owned()),
        Normalizer::Lower => {
            let lowered = raw.trim().to_lowercase();
            (!lowered.is_empty()).then_some(lowered)
        }
        Normalizer::Money => money_to_cents(raw).map(|cents| cents.to_string()),
        Normalizer::Date => date_to_iso(raw),
        Normalizer::Number => number_to_canonical(raw),
    }
}

fn number_to_canonical(raw: &str) -> Option<String> {
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|value| value.to_string())
}

fn resolve(value: &str, table: &BTreeMap<String, String>, fuzzy: Option<f64>) -> String {
    let key = text_key(value);
    if let Some(canonical) = table.get(&key) {
        return canonical.clone();
    }
    match fuzzy {
        Some(threshold) => best_match(&key, table, threshold).unwrap_or_else(|| value.to_owned()),
        None => value.to_owned(),
    }
}

fn best_match(key: &str, table: &BTreeMap<String, String>, threshold: f64) -> Option<String> {
    table
        .iter()
        .map(|(candidate, canonical)| (rsi_native::similarity(key, candidate), canonical))
        .filter(|(score, _)| *score >= threshold)
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, canonical)| canonical.clone())
}

fn passes(rule: Rule, value: &str) -> bool {
    match rule {
        Rule::NonEmpty => !value.trim().is_empty(),
        Rule::MoneyPositive => value.parse::<i64>().is_ok_and(|cents| cents > 0),
        Rule::IsoDate => is_iso_date(value),
        Rule::Number => value.parse::<i64>().is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(json: &str) -> Result<Program, Box<dyn std::error::Error>> {
        let spec = Spec::from_json(json)?;
        Ok(Program::compile(&spec)?)
    }

    #[test]
    fn anchored_patterns_skip_the_subtotal_line() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"total","steps":[{"op":"extract","field":"total","patterns":["(?m)^TOTAL A PAGAR[ \\t:]*([0-9.,]+)","(?m)^TOTAL[ \\t:]*([0-9.,]+)"],"normalize":"money"}]}"#;
        let text = "SUBTOTAL: 10,00\nPROPINA: 2,50\nTOTAL A PAGAR: 12,50";
        let prediction = compile(json)?.run(text);
        assert_eq!(prediction.get(&Field::new("total")), Some("1250"));
        Ok(())
    }

    #[test]
    fn unanchored_pattern_reads_the_subtotal_by_mistake() -> Result<(), Box<dyn std::error::Error>>
    {
        let json = r#"{"name":"baseline","steps":[{"op":"extract","field":"total","patterns":["TOTAL[ \\t:]*([0-9.,]+)"],"normalize":"money"}]}"#;
        let text = "SUBTOTAL: 10,00\nTOTAL A PAGAR: 12,50";
        let prediction = compile(json)?.run(text);
        assert_eq!(prediction.get(&Field::new("total")), Some("1000"));
        Ok(())
    }

    #[test]
    fn lookup_resolves_exact_and_fuzzy_vendor_names() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"vendor","steps":[{"op":"extract","field":"vendor","patterns":["^Vendor: (.+)$"],"normalize":"text"},{"op":"lookup","field":"vendor","table":{"AMZN MKTP":"Amazon"},"fuzzy":0.5}]}"#;
        let program = compile(json)?;
        assert_eq!(
            program
                .run("Vendor: AMZN Mktp US*2K3")
                .get(&Field::new("vendor")),
            Some("Amazon")
        );
        assert_eq!(
            program.run("Vendor: amzn mktp").get(&Field::new("vendor")),
            Some("Amazon")
        );
        Ok(())
    }

    #[test]
    fn unmatched_lookup_keeps_the_raw_value() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"vendor","steps":[{"op":"extract","field":"vendor","patterns":["^Vendor: (.+)$"],"normalize":"text"},{"op":"lookup","field":"vendor","table":{"AMZN MKTP":"Amazon"},"fuzzy":0.9}]}"#;
        let prediction = compile(json)?.run("Vendor: Sunrise Bakery");
        assert_eq!(
            prediction.get(&Field::new("vendor")),
            Some("Sunrise Bakery")
        );
        Ok(())
    }

    #[test]
    fn validation_drops_values_that_break_the_rule() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"total","steps":[{"op":"extract","field":"total","patterns":["TOTAL: (\\S+)"],"normalize":"money"},{"op":"validate","field":"total","rule":"money_positive"}]}"#;
        let program = compile(json)?;
        assert_eq!(program.run("TOTAL: 0,00").get(&Field::new("total")), None);
        assert_eq!(
            program.run("TOTAL: 3,00").get(&Field::new("total")),
            Some("300")
        );
        Ok(())
    }

    #[test]
    fn first_matching_pattern_wins_and_bad_values_fall_through()
    -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"date","steps":[{"op":"extract","field":"date","patterns":["Fecha: (\\S+)","Emitido: (.+)$"],"normalize":"date"}]}"#;
        let prediction = compile(json)?.run("Fecha: 31/02/2026\nEmitido: 12/11/2026");
        assert_eq!(prediction.get(&Field::new("date")), Some("2026-11-12"));
        Ok(())
    }

    #[test]
    fn lower_and_number_normalizers_are_available() -> Result<(), Box<dyn std::error::Error>> {
        let json = r#"{"name":"fields","steps":[
            {"op":"extract","field":"intent","patterns":["(?m)^Intent: (.+)$"],"normalize":"lower"},
            {"op":"extract","field":"order","patterns":["(?m)^Order: (.+)$"],"normalize":"number"}
        ]}"#;
        let prediction = compile(json)?.run("Intent: Billing\nOrder: #000123");
        assert_eq!(prediction.get(&Field::new("intent")), Some("billing"));
        assert_eq!(prediction.get(&Field::new("order")), Some("123"));
        Ok(())
    }

    #[test]
    fn invalid_pattern_is_rejected_at_compile_time() {
        let json = r#"{"name":"bad","steps":[{"op":"extract","field":"total","patterns":["("],"normalize":"money"}]}"#;
        assert!(compile(json).is_err());
    }

    #[test]
    fn out_of_range_fuzzy_threshold_is_rejected() {
        let json = r#"{"name":"bad","steps":[{"op":"lookup","field":"vendor","table":{"a":"b"},"fuzzy":1.5}]}"#;
        assert!(compile(json).is_err());
    }
}
