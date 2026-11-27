use std::collections::BTreeMap;

use regex::escape;
use rsi_core::normalize::text_key;
use rsi_core::{Field, Normalizer, Rule, Spec, Step};
use serde::{Deserialize, Serialize};

use crate::error::EvolveError;

pub const ALIAS_FUZZY: f64 = 0.6;
const MAX_ALIAS_PAIRS: usize = 20;
const MAX_TEXT_CHARS: usize = 120;
const MAX_LABEL_CHARS: usize = 40;
const MAX_LABEL_WORDS: usize = 6;
const MAX_ORDER_LEN: usize = 8;
const DATE_TAIL: &str = r"[ \t]*:?[ \t]*(.+)$";
const TOTAL_TAIL: &str = r"[ \t]*:?[ \t]*([0-9][0-9.,]*)";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AliasPair {
    pub raw: String,
    pub canonical: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operator {
    AddAlias { field: Field, pairs: Vec<AliasPair> },
    AddDatePattern { label: String },
    AddTotalPattern { label: String },
    AddValidator { field: Field, rule: Rule },
    ReorderPatterns { field: Field, order: Vec<usize> },
}

pub fn validate(operator: &Operator) -> Result<(), EvolveError> {
    match operator {
        Operator::AddAlias { field, pairs } => {
            if !matches!(field, Field::Vendor | Field::Client) {
                return Err(invalid("alias operators apply to vendor or client only"));
            }
            if pairs.is_empty() || pairs.len() > MAX_ALIAS_PAIRS {
                return Err(invalid("alias operators need between 1 and 20 pairs"));
            }
            let plain = pairs.iter().all(|pair| {
                is_plain_text(&pair.raw)
                    && is_plain_text(&pair.canonical)
                    && !text_key(&pair.raw).is_empty()
            });
            if plain {
                Ok(())
            } else {
                Err(invalid("alias text must be short, non-empty plain text"))
            }
        }
        Operator::AddDatePattern { label } | Operator::AddTotalPattern { label } => {
            if is_valid_label(label) {
                Ok(())
            } else {
                Err(invalid(
                    "labels must have 1 to 40 characters: letters, digits, spaces, dots, dashes or slashes",
                ))
            }
        }
        Operator::AddValidator { field, rule } => {
            let allowed = matches!(
                (field, rule),
                (Field::Total, Rule::MoneyPositive)
                    | (Field::Date, Rule::IsoDate)
                    | (Field::Vendor | Field::Client, Rule::NonEmpty)
            );
            if allowed {
                Ok(())
            } else {
                Err(invalid("the validator rule does not apply to this field"))
            }
        }
        Operator::ReorderPatterns { order, .. } => {
            let mut sorted = order.clone();
            sorted.sort_unstable();
            let permutation = (2..=MAX_ORDER_LEN).contains(&order.len())
                && sorted
                    .iter()
                    .enumerate()
                    .all(|(position, value)| position == *value);
            if permutation {
                Ok(())
            } else {
                Err(invalid(
                    "reorder needs a permutation of 2 to 8 pattern indexes",
                ))
            }
        }
    }
}

pub fn apply(spec: &Spec, operator: &Operator) -> Result<Spec, EvolveError> {
    validate(operator)?;
    let mut next = spec.clone();
    match operator {
        Operator::AddAlias { field, pairs } => add_alias(&mut next.steps, *field, pairs),
        Operator::AddDatePattern { label } => prepend_pattern(
            &mut next.steps,
            Field::Date,
            Normalizer::Date,
            label_pattern(label, DATE_TAIL),
        ),
        Operator::AddTotalPattern { label } => prepend_pattern(
            &mut next.steps,
            Field::Total,
            Normalizer::Money,
            label_pattern(label, TOTAL_TAIL),
        ),
        Operator::AddValidator { field, rule } => push_validator(&mut next.steps, *field, *rule),
        Operator::ReorderPatterns { field, order } => {
            reorder(&mut next.steps, *field, order)?;
        }
    }
    Ok(next)
}

pub fn describe(operator: &Operator) -> String {
    match operator {
        Operator::AddAlias { field, pairs } => {
            format!("{} alias ({})", field_word(*field), pairs.len())
        }
        Operator::AddDatePattern { label } => format!("date pattern: {label}"),
        Operator::AddTotalPattern { label } => format!("total pattern: {label}"),
        Operator::AddValidator { field, rule } => {
            format!("{} validator on {}", rule_word(*rule), field_word(*field))
        }
        Operator::ReorderPatterns { field, .. } => {
            format!("reorder {} patterns", field_word(*field))
        }
    }
}

pub fn is_valid_label(label: &str) -> bool {
    let trimmed = label.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_LABEL_CHARS
        && trimmed.split_whitespace().count() <= MAX_LABEL_WORDS
        && trimmed.chars().any(char::is_alphabetic)
        && trimmed.chars().all(|character| {
            character.is_alphanumeric() || matches!(character, ' ' | '.' | '-' | '/')
        })
}

fn is_plain_text(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= MAX_TEXT_CHARS
        && !trimmed.chars().any(char::is_control)
}

fn label_pattern(label: &str, tail: &str) -> String {
    let words: Vec<String> = label.split_whitespace().map(escape).collect();
    format!(r"(?m)^{}{tail}", words.join(r"[ \t]+"))
}

fn invalid(message: &str) -> EvolveError {
    EvolveError::Operator(message.to_owned())
}

fn add_alias(steps: &mut Vec<Step>, field: Field, pairs: &[AliasPair]) {
    let mut additions: BTreeMap<String, String> = BTreeMap::new();
    for pair in pairs {
        additions
            .entry(text_key(&pair.raw))
            .or_insert_with(|| pair.canonical.trim().to_owned());
    }
    let existing = steps.iter_mut().find_map(|step| match step {
        Step::Lookup {
            field: owner,
            table,
            ..
        } if *owner == field => Some(table),
        _ => None,
    });
    match existing {
        Some(table) => {
            for (key, canonical) in additions {
                table.entry(key).or_insert(canonical);
            }
        }
        None => steps.push(Step::Lookup {
            field,
            table: additions,
            fuzzy: Some(ALIAS_FUZZY),
        }),
    }
}

fn prepend_pattern(steps: &mut Vec<Step>, field: Field, normalize: Normalizer, pattern: String) {
    let existing = steps.iter_mut().find_map(|step| match step {
        Step::Extract {
            field: owner,
            patterns,
            ..
        } if *owner == field => Some(patterns),
        _ => None,
    });
    match existing {
        Some(patterns) => {
            if !patterns.contains(&pattern) {
                patterns.insert(0, pattern);
            }
        }
        None => steps.insert(
            0,
            Step::Extract {
                field,
                patterns: vec![pattern],
                normalize,
            },
        ),
    }
}

fn push_validator(steps: &mut Vec<Step>, field: Field, rule: Rule) {
    let present = steps.iter().any(|step| {
        matches!(step, Step::Validate { field: owner, rule: existing } if *owner == field && *existing == rule)
    });
    if !present {
        steps.push(Step::Validate { field, rule });
    }
}

fn reorder(steps: &mut [Step], field: Field, order: &[usize]) -> Result<(), EvolveError> {
    let patterns = steps
        .iter_mut()
        .find_map(|step| match step {
            Step::Extract {
                field: owner,
                patterns,
                ..
            } if *owner == field => Some(patterns),
            _ => None,
        })
        .ok_or_else(|| invalid("there is no extraction step for this field"))?;
    if patterns.len() != order.len() {
        return Err(invalid("the order does not match the number of patterns"));
    }
    let reordered = order
        .iter()
        .map(|index| patterns.get(*index).cloned())
        .collect::<Option<Vec<String>>>()
        .ok_or_else(|| invalid("the order points outside the pattern list"))?;
    *patterns = reordered;
    Ok(())
}

fn field_word(field: Field) -> &'static str {
    match field {
        Field::Date => "date",
        Field::Vendor => "vendor",
        Field::Client => "client",
        Field::Total => "total",
    }
}

fn rule_word(rule: Rule) -> &'static str {
    match rule {
        Rule::NonEmpty => "non_empty",
        Rule::MoneyPositive => "money_positive",
        Rule::IsoDate => "iso_date",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baseline() -> Result<Spec, EvolveError> {
        Ok(Spec::from_json(
            r#"{"name":"baseline","steps":[
                {"op":"extract","field":"date","patterns":["(?m)^Fecha:[ \\t]*(\\S+)"],"normalize":"date"},
                {"op":"extract","field":"total","patterns":["TOTAL[ \\t:]*([0-9.,]+)","(?m)^TOTAL A PAGAR[ \\t:]*([0-9.,]+)"],"normalize":"money"}
            ]}"#,
        )?)
    }

    #[test]
    fn date_labels_become_priority_patterns() -> Result<(), EvolveError> {
        let spec = apply(
            &baseline()?,
            &Operator::AddDatePattern {
                label: "Issue date".to_owned(),
            },
        )?;
        let Step::Extract { patterns, .. } = &spec.steps[0] else {
            return Err(invalid("date step expected"));
        };
        assert_eq!(patterns.len(), 2);
        assert!(patterns[0].starts_with("(?m)^Issue"));
        assert!(patterns[0].contains("date"));
        Ok(())
    }

    #[test]
    fn total_labels_are_escaped_and_anchored() -> Result<(), EvolveError> {
        let spec = apply(
            &baseline()?,
            &Operator::AddTotalPattern {
                label: "TOTAL DUE".to_owned(),
            },
        )?;
        let Step::Extract { patterns, .. } = &spec.steps[1] else {
            return Err(invalid("total step expected"));
        };
        assert_eq!(
            patterns[0],
            r"(?m)^TOTAL[ \t]+DUE[ \t]*:?[ \t]*([0-9][0-9.,]*)"
        );
        Ok(())
    }

    #[test]
    fn alias_creates_one_fuzzy_lookup_and_merges_later_pairs() -> Result<(), EvolveError> {
        let first = apply(
            &baseline()?,
            &Operator::AddAlias {
                field: Field::Vendor,
                pairs: vec![AliasPair {
                    raw: "AMZN Mktp US*2K3".to_owned(),
                    canonical: "Amazon".to_owned(),
                }],
            },
        )?;
        let second = apply(
            &first,
            &Operator::AddAlias {
                field: Field::Vendor,
                pairs: vec![AliasPair {
                    raw: "AMAZON.COM*MK2".to_owned(),
                    canonical: "Amazon".to_owned(),
                }],
            },
        )?;
        let lookups: Vec<&Step> = second
            .steps
            .iter()
            .filter(|step| matches!(step, Step::Lookup { .. }))
            .collect();
        assert_eq!(lookups.len(), 1);
        let Step::Lookup { table, fuzzy, .. } = lookups[0] else {
            return Err(invalid("lookup expected"));
        };
        assert_eq!(table.len(), 2);
        assert_eq!(*fuzzy, Some(ALIAS_FUZZY));
        Ok(())
    }

    #[test]
    fn validators_are_added_once() -> Result<(), EvolveError> {
        let operator = Operator::AddValidator {
            field: Field::Total,
            rule: Rule::MoneyPositive,
        };
        let once = apply(&baseline()?, &operator)?;
        let twice = apply(&once, &operator)?;
        assert_eq!(once, twice);
        Ok(())
    }

    #[test]
    fn schema_rejects_out_of_contract_operators() {
        assert!(
            validate(&Operator::AddAlias {
                field: Field::Total,
                pairs: vec![AliasPair {
                    raw: "x".to_owned(),
                    canonical: "y".to_owned(),
                }],
            })
            .is_err()
        );
        assert!(
            validate(&Operator::AddTotalPattern {
                label: "TOTAL (.*)".to_owned(),
            })
            .is_err()
        );
        assert!(
            validate(&Operator::AddValidator {
                field: Field::Date,
                rule: Rule::MoneyPositive,
            })
            .is_err()
        );
        assert!(
            validate(&Operator::ReorderPatterns {
                field: Field::Total,
                order: vec![0, 0],
            })
            .is_err()
        );
        assert!(
            validate(&Operator::ReorderPatterns {
                field: Field::Total,
                order: vec![1, 0],
            })
            .is_ok()
        );
    }

    #[test]
    fn reorder_moves_patterns_by_index() -> Result<(), EvolveError> {
        let spec = apply(
            &baseline()?,
            &Operator::ReorderPatterns {
                field: Field::Total,
                order: vec![1, 0],
            },
        )?;
        let Step::Extract { patterns, .. } = &spec.steps[1] else {
            return Err(invalid("total step expected"));
        };
        assert!(patterns[0].starts_with("(?m)^TOTAL A PAGAR"));
        Ok(())
    }

    #[test]
    fn unknown_fields_in_operators_are_rejected() {
        let json = r#"{"op":"add_total_pattern","label":"TOTAL","regex":"(.*)"}"#;
        assert!(serde_json::from_str::<Operator>(json).is_err());
        let known = r#"{"op":"add_total_pattern","label":"TOTAL"}"#;
        assert!(serde_json::from_str::<Operator>(known).is_ok());
    }
}
