use std::collections::{BTreeMap, BTreeSet};

use rsi_agent::BoxFuture;
use rsi_core::normalize::{date_to_iso, money_to_cents, text_key};
use rsi_core::{Example, Field, Normalizer, Program, Rule, Spec, Step};

use crate::error::EvolveError;
use crate::measure::ErrorReport;
use crate::operator::{AliasPair, Operator, is_valid_label};

const MAX_PAIRS_PER_OPERATOR: usize = 20;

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
    let total_labels = ranked_labels(train, &report.indices(Field::Total), |value, example| {
        money_to_cents(value) == Some(example.truth.total_cents)
    });
    let date_labels = ranked_labels(train, &report.indices(Field::Date), |value, example| {
        date_to_iso(value).as_deref() == Some(example.truth.date.as_str())
    });
    let vendor_pairs = ranked_pairs(spec, train, &report.indices(Field::Vendor), Field::Vendor)?;
    let client_pairs = ranked_pairs(spec, train, &report.indices(Field::Client), Field::Client)?;

    let mut operators = Vec::new();
    operators.extend(
        total_labels
            .iter()
            .take(1)
            .map(|label| total_operator(label)),
    );
    operators.extend(date_labels.iter().take(1).map(|label| date_operator(label)));
    push_alias(&mut operators, Field::Vendor, &vendor_pairs);
    push_alias(&mut operators, Field::Client, &client_pairs);
    operators.extend(
        total_labels
            .iter()
            .skip(1)
            .take(1)
            .map(|label| total_operator(label)),
    );
    operators.extend(
        date_labels
            .iter()
            .skip(1)
            .take(1)
            .map(|label| date_operator(label)),
    );
    operators.extend(missing_validators(spec));
    operators.extend(reorders(spec, train)?);
    operators.extend(
        vendor_pairs
            .iter()
            .map(|pair| single_alias(Field::Vendor, pair)),
    );
    operators.extend(
        client_pairs
            .iter()
            .map(|pair| single_alias(Field::Client, pair)),
    );
    operators.extend(
        total_labels
            .iter()
            .skip(2)
            .map(|label| total_operator(label)),
    );
    operators.extend(date_labels.iter().skip(2).map(|label| date_operator(label)));
    Ok(operators)
}

fn total_operator(label: &str) -> Operator {
    Operator::AddTotalPattern {
        label: label.to_owned(),
    }
}

fn date_operator(label: &str) -> Operator {
    Operator::AddDatePattern {
        label: label.to_owned(),
    }
}

fn single_alias(field: Field, pair: &AliasPair) -> Operator {
    Operator::AddAlias {
        field,
        pairs: vec![pair.clone()],
    }
}

fn push_alias(operators: &mut Vec<Operator>, field: Field, pairs: &[AliasPair]) {
    if !pairs.is_empty() {
        operators.push(Operator::AddAlias {
            field,
            pairs: pairs.iter().take(MAX_PAIRS_PER_OPERATOR).cloned().collect(),
        });
    }
}

fn usable_label(label: &str) -> bool {
    is_valid_label(label) && !label.chars().any(|character| character.is_ascii_digit())
}

fn ranked_labels(
    train: &[Example],
    indices: &[usize],
    accepts: impl Fn(&str, &Example) -> bool,
) -> Vec<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for index in indices {
        let Some(example) = train.get(*index) else {
            continue;
        };
        let labels: BTreeSet<String> = example
            .text
            .lines()
            .filter_map(|line| {
                let (label, value) = line.split_once(':')?;
                let label = label.trim();
                (usable_label(label) && accepts(value.trim(), example)).then(|| label.to_owned())
            })
            .collect();
        for label in labels {
            *counts.entry(label).or_default() += 1;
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
    field: Field,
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

fn extraction_program(spec: &Spec, field: Field) -> Result<Option<Program>, EvolveError> {
    let steps: Vec<Step> = spec
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Extract { field: owner, .. } if *owner == field))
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

fn extract_patterns(spec: &Spec, field: Field) -> Option<(Vec<String>, Normalizer)> {
    spec.steps.iter().find_map(|step| match step {
        Step::Extract {
            field: owner,
            patterns,
            normalize,
        } if *owner == field => Some((patterns.clone(), *normalize)),
        _ => None,
    })
}

fn reorders(spec: &Spec, train: &[Example]) -> Result<Vec<Operator>, EvolveError> {
    let mut operators = Vec::new();
    for field in Field::ALL {
        let Some((patterns, normalize)) = extract_patterns(spec, field) else {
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
                    field,
                    patterns: vec![pattern.clone()],
                    normalize,
                }],
            };
            let program = Program::compile(&single)?;
            let hits = train
                .iter()
                .filter(|example| {
                    program.run(&example.text).get(field)
                        == Some(example.truth.value(field).as_str())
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
    [
        (Field::Total, Rule::MoneyPositive),
        (Field::Date, Rule::IsoDate),
    ]
    .into_iter()
    .filter(|(field, rule)| {
        !spec.steps.iter().any(|step| {
            matches!(step, Step::Validate { field: owner, rule: existing } if owner == field && existing == rule)
        })
    })
    .map(|(field, rule)| Operator::AddValidator { field, rule })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsi_core::Truth;

    fn example(id: &str, text: &str, total: i64, vendor: &str) -> Example {
        Example {
            id: id.to_owned(),
            text: text.to_owned(),
            truth: Truth {
                date: "2026-11-12".to_owned(),
                vendor: vendor.to_owned(),
                client: "Acme".to_owned(),
                total_cents: total,
            },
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
        assert_eq!(
            operators.first(),
            Some(&Operator::AddTotalPattern {
                label: "TOTAL A PAGAR".to_owned()
            })
        );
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
            Operator::AddAlias { field, pairs } if *field == Field::Vendor => Some(pairs.len()),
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
        let pairs = ranked_pairs(&naive()?, &train, &[0, 1], Field::Vendor)?;
        assert!(pairs.is_empty());
        Ok(())
    }
}
