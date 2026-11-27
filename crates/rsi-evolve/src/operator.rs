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
const TEXT_TAIL: &str = r"[ \t]*:?[ \t]*(.+)$";
const NUMBER_TAIL: &str = r"[ \t]*:?[ \t]*([0-9][0-9.,]*)";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AliasPair {
    pub raw: String,
    pub canonical: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operator {
    AddPattern { field: Field, label: String },
    AddAlias { field: Field, pairs: Vec<AliasPair> },
    AddValidator { field: Field, rule: Rule },
    ReorderPatterns { field: Field, order: Vec<usize> },
}

pub fn validate(operator: &Operator) -> Result<(), EvolveError> {
    match operator {
        Operator::AddAlias { pairs, .. } => {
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
        Operator::AddPattern { label, .. } => {
            if is_valid_label(label) {
                Ok(())
            } else {
                Err(invalid(
                    "labels must have 1 to 40 characters: letters, digits, spaces, dots, dashes or slashes",
                ))
            }
        }
        Operator::AddValidator { rule, .. } => match rule {
            Rule::NonEmpty | Rule::MoneyPositive | Rule::IsoDate | Rule::Number => Ok(()),
        },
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
    let field = operator.field();
    if extraction(spec, field).is_none() {
        return Err(invalid(
            "the operator points at a field with no extraction step",
        ));
    }
    let mut next = spec.clone();
    match operator {
        Operator::AddAlias { field, pairs } => add_alias(&mut next.steps, field, pairs),
        Operator::AddPattern { field, label } => {
            let normalize = extraction(spec, field)
                .map_or(Normalizer::Text, |(_, normalize)| normalize);
            let tail = match normalize {
                Normalizer::Money | Normalizer::Number => NUMBER_TAIL,
                Normalizer::Text | Normalizer::Lower | Normalizer::Date => TEXT_TAIL,
            };
            prepend_pattern(
                &mut next.steps,
                field.clone(),
                normalize,
                label_pattern(label, tail),
            );
        }
        Operator::AddValidator { field, rule } => {
            push_validator(&mut next.steps, field.clone(), *rule);
        }
        Operator::ReorderPatterns { field, order } => {
            reorder(&mut next.steps, field, order)?;
        }
    }
    Ok(next)
}

impl Operator {
    pub fn field(&self) -> &Field {
        match self {
            Self::AddPattern { field, .. }
            | Self::AddAlias { field, .. }
            | Self::AddValidator { field, .. }
            | Self::ReorderPatterns { field, .. } => field,
        }
    }
}

pub fn describe(operator: &Operator) -> String {
    match operator {
        Operator::AddAlias { field, pairs } => {
            format!("{} alias ({})", field.as_str(), pairs.len())
        }
        Operator::AddPattern { field, label } => {
            format!("{} pattern: {label}", field.as_str())
        }
        Operator::AddValidator { field, rule } => {
            format!("{} validator on {}", rule_word(*rule), field.as_str())
        }
        Operator::ReorderPatterns { field, .. } => {
            format!("reorder {} patterns", field.as_str())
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
            character.is_alphanumeric() || matches!(character, ' ' | '.' | '-' | '/' | '#')
        })
}

pub fn extraction(spec: &Spec, field: &Field) -> Option<(Vec<String>, Normalizer)> {
    spec.steps.iter().find_map(|step| match step {
        Step::Extract {
            field: owner,
            patterns,
            normalize,
        } if owner == field => Some((patterns.clone(), *normalize)),
        _ => None,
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

fn add_alias(steps: &mut Vec<Step>, field: &Field, pairs: &[AliasPair]) {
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
        } if owner == field => Some(table),
        _ => None,
    });
    match existing {
        Some(table) => {
            for (key, canonical) in additions {
                table.entry(key).or_insert(canonical);
            }
        }
        None => steps.push(Step::Lookup {
            field: field.clone(),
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

fn reorder(steps: &mut [Step], field: &Field, order: &[usize]) -> Result<(), EvolveError> {
    let patterns = steps
        .iter_mut()
        .find_map(|step| match step {
            Step::Extract {
                field: owner,
                patterns,
                ..
            } if owner == field => Some(patterns),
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

fn rule_word(rule: Rule) -> &'static str {
    match rule {
        Rule::NonEmpty => "non_empty",
        Rule::MoneyPositive => "money_positive",
        Rule::IsoDate => "iso_date",
        Rule::Number => "number",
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
    fn labels_become_priority_patterns() -> Result<(), EvolveError> {
        let spec = apply(
            &baseline()?,
            &Operator::AddPattern {
                field: "date".into(),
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
    fn money_labels_get_a_numeric_tail_and_are_escaped() -> Result<(), EvolveError> {
        let spec = apply(
            &baseline()?,
            &Operator::AddPattern {
                field: "total".into(),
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
                field: "date".into(),
                pairs: vec![AliasPair {
                    raw: "AMZN Mktp US*2K3".to_owned(),
                    canonical: "Amazon".to_owned(),
                }],
            },
        )?;
        let second = apply(
            &first,
            &Operator::AddAlias {
                field: "date".into(),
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
            field: "total".into(),
            rule: Rule::MoneyPositive,
        };
        let once = apply(&baseline()?, &operator)?;
        let twice = apply(&once, &operator)?;
        assert_eq!(once, twice);
        Ok(())
    }

    #[test]
    fn unknown_fields_and_bad_operators_are_rejected() {
        let unknown = Operator::AddPattern {
            field: "ghost".into(),
            label: "TOTAL".to_owned(),
        };
        assert!(validate(&unknown).is_ok());
        let spec = baseline().unwrap_or(Spec {
            name: "empty".to_owned(),
            steps: Vec::new(),
        });
        assert!(apply(&spec, &unknown).is_err());
        assert!(
            validate(&Operator::AddPattern {
                field: "total".into(),
                label: "TOTAL (.*)".to_owned(),
            })
            .is_err()
        );
        assert!(
            validate(&Operator::ReorderPatterns {
                field: "total".into(),
                order: vec![0, 0],
            })
            .is_err()
        );
        assert!(
            validate(&Operator::ReorderPatterns {
                field: "total".into(),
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
                field: "total".into(),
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
        let json = r#"{"op":"add_pattern","label":"TOTAL","regex":"(.*)"}"#;
        assert!(serde_json::from_str::<Operator>(json).is_err());
        let known = r#"{"op":"add_pattern","field":"total","label":"TOTAL"}"#;
        assert!(serde_json::from_str::<Operator>(known).is_ok());
    }
}
