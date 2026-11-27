use std::collections::{BTreeMap, BTreeSet};

use rsi_agent::BoxFuture;
use rsi_core::normalize::{date_to_iso, money_to_cents, text_key};
use rsi_core::{Example, Field, Normalizer, Program, Rule, Spec, Step};

use crate::error::EvolveError;
use crate::measure::ErrorReport;
use crate::operator::{AliasPair, Operator, extraction, is_valid_label};

const MAX_PAIRS_PER_OPERATOR: usize = 20;
const LABELS_PER_FIELD: usize = 2;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Proposal {
    pub operators: Vec<Operator>,
    pub llm_calls: u64,
    pub cost_usd: f64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct ProposalContext<'a> {
    pub spec: &'a Spec,
    pub train: &'a [Example],
    pub report: &'a ErrorReport,
    pub instruction: &'a str,
    pub max_operators: usize,
    pub budget_remaining_usd: f64,
}

pub trait Proposer: Send + Sync {
    fn propose<'a>(
        &'a self,
        context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, EvolveError>>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DeterministicProposer;

impl Proposer for DeterministicProposer {
    fn propose<'a>(
        &'a self,
        context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, EvolveError>> {
        Box::pin(async move {
            let operators = deterministic_operators(context.spec, context.train, context.report)?;
            Ok(Proposal {
                operators,
                ..Proposal::default()
            })
        })
    }
}

pub fn deterministic_operators(
    spec: &Spec,
    train: &[Example],
    report: &ErrorReport,
) -> Result<Vec<Operator>, EvolveError> {
    let fields = spec.fields();
    let mut labels: BTreeMap<Field, Vec<String>> = BTreeMap::new();
    let mut pairs: BTreeMap<Field, Vec<AliasPair>> = BTreeMap::new();
    for field in &fields {
        let Some((_, normalize)) = extraction(spec, field) else {
            continue;
        };
        labels.insert(
            field.clone(),
            ranked_labels(train, &report.indices(field), field, normalize),
        );
        pairs.insert(
            field.clone(),
            ranked_pairs(spec, train, &report.indices(field), field)?,
        );
    }

    let mut operators = Vec::new();
    for field in &fields {
        if let Some(list) = pairs.get(field) {
            if !list.is_empty() {
                operators.push(Operator::AddAlias {
                    field: field.clone(),
                    pairs: list.iter().take(MAX_PAIRS_PER_OPERATOR).cloned().collect(),
                });
            }
        }
    }
    for round in 0..LABELS_PER_FIELD {
        for field in &fields {
            if let Some(label) = labels.get(field).and_then(|list| list.get(round)) {
                operators.push(Operator::AddPattern {
                    field: field.clone(),
                    label: label.clone(),
                });
            }
        }
    }
    let known: BTreeSet<String> = labels.values().flatten().cloned().collect();
    for field in &fields {
        if blind_needed(train, &report.indices(field), field, spec) {
            if let Some(label) = blind_labels(train, &report.indices(field), &known) {
                operators.push(Operator::AddPattern {
                    field: field.clone(),
                    label,
                });
            }
        }
    }
    for field in &fields {
        if let Some(list) = pairs.get(field) {
            operators.extend(list.iter().map(|pair| Operator::AddAlias {
                field: field.clone(),
                pairs: vec![pair.clone()],
            }));
        }
    }
    for field in &fields {
        if let Some(list) = labels.get(field) {
            operators.extend(list.iter().skip(LABELS_PER_FIELD).map(|label| {
                Operator::AddPattern {
                    field: field.clone(),
                    label: label.clone(),
                }
            }));
        }
    }
    operators.extend(reorders(spec, train)?);
    operators.extend(missing_validators(spec));
    Ok(operators)
}

fn blind_needed(train: &[Example], indices: &[usize], field: &Field, spec: &Spec) -> bool {
    let Some(program) = extraction_program(spec, field).ok().flatten() else {
        return false;
    };
    if indices.is_empty() {
        return false;
    }
    let missing = indices
        .iter()
        .filter_map(|index| train.get(*index))
        .filter(|example| program.run(&example.text).get(field).is_none())
        .count();
    missing * 2 >= indices.len()
}

fn blind_labels(train: &[Example], indices: &[usize], known: &BTreeSet<String>) -> Option<String> {
    let mut columns: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for index in indices {
        let Some(example) = train.get(*index) else {
            continue;
        };
        for line in example.text.lines() {
            let Some((label, value)) = line.split_once(':') else {
                continue;
            };
            let label = label.trim();
            let value = value.trim();
            if !usable_label(label) || value.is_empty() || known.contains(label) {
                continue;
            }
            *columns
                .entry(label.to_owned())
                .or_default()
                .entry(value.to_lowercase())
                .or_default() += 1;
        }
    }
    let mut ranked: Vec<(usize, String)> = columns
        .into_iter()
        .filter_map(|(label, values)| {
            let total: usize = values.values().sum();
            let distinct = values.len();
            let categorical = (2..=8).contains(&distinct) && total >= 3;
            categorical.then_some((total - distinct, label))
        })
        .collect();
    ranked.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    ranked.into_iter().next().map(|(_, label)| label)
}

fn usable_label(label: &str) -> bool {
    is_valid_label(label) && !label.chars().any(|character| character.is_ascii_digit())
}

fn equivalent(normalize: Normalizer, raw: &str, truth: &str) -> bool {
    match normalize {
        Normalizer::Money => money_to_cents(raw).is_some_and(|cents| cents.to_string() == truth),
        Normalizer::Date => date_to_iso(raw).as_deref() == Some(truth),
        Normalizer::Number => {
            let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            !digits.is_empty()
                && digits
                    .parse::<i64>()
                    .is_ok_and(|value| value.to_string() == truth)
        }
        Normalizer::Lower => raw.trim().to_lowercase() == truth,
        Normalizer::Text => raw == truth,
    }
}

fn ranked_labels(
    train: &[Example],
    indices: &[usize],
    field: &Field,
    normalize: Normalizer,
) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for index in indices {
        let Some(example) = train.get(*index) else {
            continue;
        };
        let truth = example.truth.value(field);
        if truth.is_empty() {
            continue;
        }
        for line in example.text.lines() {
            let Some((label, value)) = line.split_once(':') else {
                continue;
            };
            let label = label.trim();
            let value = value.trim();
            if !usable_label(label) || value.is_empty() {
                continue;
            }
            if equivalent(normalize, value, &truth) {
                *counts.entry(label.to_owned()).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    ranked.into_iter().map(|(label, _)| label).collect()
}

fn ranked_pairs(
    spec: &Spec,
    train: &[Example],
    indices: &[usize],
    field: &Field,
) -> Result<Vec<AliasPair>, EvolveError> {
    let Some(program) = extraction_program(spec, field)? else {
        return Ok(Vec::new());
    };
    let mut counts: BTreeMap<String, (AliasPair, usize)> = BTreeMap::new();
    let mut conflicts: BTreeSet<String> = BTreeSet::new();
    for index in indices {
        let Some(example) = train.get(*index) else {
            continue;
        };
        let Some(raw) = program.run(&example.text).get(field).map(str::to_owned) else {
            continue;
        };
        let canonical = example.truth.value(field);
        if canonical.is_empty() {
            continue;
        }
        let key = text_key(&raw);
        if key.is_empty() || key == text_key(&canonical) {
            continue;
        }
        match counts.get_mut(&key) {
            Some((pair, count)) => {
                if pair.canonical == canonical {
                    *count += 1;
                } else {
                    conflicts.insert(key);
                }
            }
            None => {
                counts.insert(key, (AliasPair { raw, canonical }, 1));
            }
        }
    }
    let mut ranked: Vec<(String, AliasPair, usize)> = counts
        .into_iter()
        .filter(|(key, _)| !conflicts.contains(key))
        .map(|(key, (pair, count))| (key, pair, count))
        .collect();
    ranked.sort_by(|left, right| right.2.cmp(&left.2).then_with(|| left.0.cmp(&right.0)));
    Ok(ranked.into_iter().map(|(_, pair, _)| pair).collect())
}

fn extraction_program(spec: &Spec, field: &Field) -> Result<Option<Program>, EvolveError> {
    let steps: Vec<Step> = spec
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Extract { field: owner, .. } if owner == field))
        .cloned()
        .collect();
    if steps.is_empty() {
        return Ok(None);
    }
    Ok(Some(Program::compile(&Spec {
        name: "extract".to_owned(),
        steps,
    })?))
}

fn reorders(spec: &Spec, train: &[Example]) -> Result<Vec<Operator>, EvolveError> {
    let mut operators = Vec::new();
    for field in spec.fields() {
        let Some((patterns, normalize)) = extraction(spec, &field) else {
            continue;
        };
        if patterns.len() < 2 {
            continue;
        }
        let mut correct = Vec::with_capacity(patterns.len());
        for pattern in &patterns {
            let single = Spec {
                name: "single".to_owned(),
                steps: vec![Step::Extract {
                    field: field.clone(),
                    patterns: vec![pattern.clone()],
                    normalize,
                }],
            };
            let program = Program::compile(&single)?;
            let hits = train
                .iter()
                .filter(|example| {
                    let expected = example.truth.value(&field);
                    let Some(predicted) = program.run(&example.text).get(&field).map(str::to_owned)
                    else {
                        return expected.is_empty();
                    };
                    predicted == expected
                })
                .count();
            correct.push(hits);
        }
        let mut order: Vec<usize> = (0..patterns.len()).collect();
        order.sort_by(|left, right| correct.get(*right).cmp(&correct.get(*left)));
        if order != (0..patterns.len()).collect::<Vec<usize>>() {
            operators.push(Operator::ReorderPatterns { field, order });
        }
    }
    Ok(operators)
}

fn missing_validators(spec: &Spec) -> Vec<Operator> {
    let mut operators = Vec::new();
    for field in spec.fields() {
        let Some((_, normalize)) = extraction(spec, &field) else {
            continue;
        };
        let rule = match normalize {
            Normalizer::Money => Rule::MoneyPositive,
            Normalizer::Date => Rule::IsoDate,
            Normalizer::Number => Rule::Number,
            Normalizer::Text | Normalizer::Lower => Rule::NonEmpty,
        };
        let present = spec.steps.iter().any(|step| {
            matches!(step, Step::Validate { field: owner, rule: existing } if *owner == field && *existing == rule)
        });
        if !present {
            operators.push(Operator::AddValidator { field, rule });
        }
    }
    operators
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsi_core::Truth;

    fn example(id: &str, text: &str, total: i64, vendor: &str) -> Example {
        let mut values = BTreeMap::new();
        values.insert("date".to_owned(), "2026-11-12".to_owned());
        values.insert("vendor".to_owned(), vendor.to_owned());
        values.insert("client".to_owned(), "Acme".to_owned());
        values.insert("total".to_owned(), total.to_string());
        Example {
            id: id.to_owned(),
            text: text.to_owned(),
            truth: Truth::new(values),
        }
    }

    fn naive() -> Result<Spec, EvolveError> {
        Ok(Spec::from_json(
            r#"{"name":"baseline","steps":[
                {"op":"extract","field":"vendor","patterns":["(?m)^Comercio:[ \\t]*(.+)$"],"normalize":"text"},
                {"op":"extract","field":"total","patterns":["TOTAL[ \\t:]*([0-9.,]+)"],"normalize":"money"}
            ]}"#,
        )?)
    }

    #[test]
    fn total_labels_come_from_lines_that_hold_the_true_amount() -> Result<(), EvolveError> {
        let train = vec![example(
            "a",
            "Comercio: AMZN Mktp US*2K3\nSUBTOTAL: 10,00\nPROPINA: 2,50\nTOTAL A PAGAR: 12,50\n",
            1_250,
            "Amazon",
        )];
        let report = crate::measure::error_report(&naive()?, &train)?;
        let operators = deterministic_operators(&naive()?, &train, &report)?;
        assert!(operators.iter().any(|operator| matches!(
            operator,
            Operator::AddPattern { field, label } if field.as_str() == "total" && label == "TOTAL A PAGAR"
        )));
        Ok(())
    }

    #[test]
    fn vendor_aliases_come_from_raw_extractions() -> Result<(), EvolveError> {
        let train = vec![
            example(
                "a",
                "Comercio: AMZN Mktp US*2K3\nTOTAL: 1,00\n",
                100,
                "Amazon",
            ),
            example(
                "b",
                "Comercio: AMAZON.COM*MK2\nTOTAL: 1,00\n",
                100,
                "Amazon",
            ),
        ];
        let report = crate::measure::error_report(&naive()?, &train)?;
        let operators = deterministic_operators(&naive()?, &train, &report)?;
        let alias = operators.iter().find_map(|operator| match operator {
            Operator::AddAlias { field, pairs } if field.as_str() == "vendor" => Some(pairs.len()),
            _ => None,
        });
        assert_eq!(alias, Some(2));
        Ok(())
    }

    #[test]
    fn conflicting_aliases_are_dropped() -> Result<(), EvolveError> {
        let train = vec![
            example("a", "Comercio: Tienda X\nTOTAL: 1,00\n", 100, "Uno"),
            example("b", "Comercio: Tienda X\nTOTAL: 1,00\n", 100, "Dos"),
        ];
        let pairs = ranked_pairs(&naive()?, &train, &[0, 1], &Field::new("vendor"))?;
        assert!(pairs.is_empty());
        Ok(())
    }
}
