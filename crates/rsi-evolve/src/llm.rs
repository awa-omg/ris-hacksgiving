use std::collections::BTreeSet;
use std::sync::Arc;

use rsi_agent::{BoxFuture, ChatModel, Message, Usage};
use rsi_core::{Normalizer, Rule, Spec};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::EvolveError;
use crate::operator::{AliasPair, Operator, extraction, validate};
use crate::proposer::{Proposal, ProposalContext, Proposer, deterministic_operators};
use crate::settings::Prices;

const MAX_OUTPUT_TOKENS: u64 = 4_096;
const SAMPLES_PER_FIELD: usize = 3;
const EXCERPT_CHARS: usize = 600;
const RETRY_PROMPT: &str = "That reply was not valid JSON for the schema. Return only {\"operators\": [...]} with 1 or 2 valid operators. Use only the field names listed in the system message, and plain labels without a colon.";

pub struct LlmProposer {
    model: Arc<dyn ChatModel>,
    prices: Prices,
}

impl LlmProposer {
    pub fn new(model: Arc<dyn ChatModel>, prices: Prices) -> Self {
        Self { model, prices }
    }
}

impl std::fmt::Debug for LlmProposer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LlmProposer")
            .field("prices", &self.prices)
            .finish_non_exhaustive()
    }
}

impl Proposer for LlmProposer {
    fn propose<'a>(
        &'a self,
        context: ProposalContext<'a>,
    ) -> BoxFuture<'a, Result<Proposal, EvolveError>> {
        Box::pin(async move {
            let messages = build_messages(&context)?;
            let prompt_chars: usize = messages.iter().map(message_chars).sum();
            let estimated_input = u64::try_from(prompt_chars / 3).unwrap_or(u64::MAX);
            if self.prices.cost(estimated_input, MAX_OUTPUT_TOKENS) > context.budget_remaining_usd {
                return Ok(Proposal {
                    note: Some("budget too low for a proposal call".to_owned()),
                    ..Proposal::default()
                });
            }
            let reply = self
                .model
                .complete(&messages, &[])
                .await
                .map_err(|error| EvolveError::Proposal(error.to_string()))?;
            let usage = reply.usage.unwrap_or(Usage {
                prompt_tokens: estimated_input,
                completion_tokens: MAX_OUTPUT_TOKENS,
            });
            let mut calls = 1_u64;
            let mut totals = usage;
            let mut raw = reply.content.unwrap_or_default();
            let (mut operators, mut rejected) = parse_operators(&raw, context.max_operators);
            if operators.is_empty() {
                let mut retry = messages.clone();
                retry.push(Message::Assistant {
                    content: Some(raw),
                    tool_calls: Vec::new(),
                });
                retry.push(Message::User(RETRY_PROMPT.to_owned()));
                if let Ok(second) = self.model.complete(&retry, &[]).await {
                    calls = 2;
                    if let Some(second_usage) = second.usage {
                        totals.prompt_tokens = totals
                            .prompt_tokens
                            .saturating_add(second_usage.prompt_tokens);
                        totals.completion_tokens = totals
                            .completion_tokens
                            .saturating_add(second_usage.completion_tokens);
                    }
                    raw = second.content.unwrap_or_default();
                    (operators, rejected) = parse_operators(&raw, context.max_operators);
                }
            }
            operators = merge_deterministic(&context, operators)?;
            Ok(Proposal {
                operators,
                llm_calls: calls,
                cost_usd: self
                    .prices
                    .cost(totals.prompt_tokens, totals.completion_tokens),
                note: Some(format!("{rejected} operator(s) rejected by the schema")),
            })
        })
    }
}

fn merge_deterministic(
    context: &ProposalContext<'_>,
    mut operators: Vec<Operator>,
) -> Result<Vec<Operator>, EvolveError> {
    let mut seen: BTreeSet<String> = operators
        .iter()
        .filter_map(|operator| serde_json::to_string(operator).ok())
        .collect();
    for operator in deterministic_operators(context.spec, context.train, context.report)? {
        if operators.len() >= context.max_operators {
            break;
        }
        let key = serde_json::to_string(&operator)?;
        if seen.insert(key) {
            operators.push(operator);
        }
    }
    Ok(operators)
}

fn build_messages(context: &ProposalContext<'_>) -> Result<Vec<Message>, EvolveError> {
    let spec = serde_json::to_string(context.spec)?;
    let fields = field_table(context.spec);
    let system = format!(
        "You improve an extraction program for this task: {}\n\nFields and normalizers:\n{fields}\n\nReply only with JSON of the form {{\"operators\": [...]}} and do not invent fields or regular expressions. Allowed operators: {{\"op\": \"add_pattern\", \"field\": \"<field>\", \"label\": \"text that appears before the colon\"}}; {{\"op\": \"add_alias\", \"field\": \"<field>\", \"pairs\": [{{\"raw\": \"text as extracted\", \"canonical\": \"value written in the labels\"}}]}}; {{\"op\": \"add_validator\", \"field\": \"<field>\", \"rule\": \"non_empty\" or \"money_positive\" or \"iso_date\" or \"number\"}}; {{\"op\": \"reorder_patterns\", \"field\": \"<field>\", \"order\": [pattern indexes]}}. Use only the field names above. Labels are plain text without a colon or regex.",
        context.instruction
    );
    let samples = error_samples(context);
    let user = format!(
        "Current spec:\n{spec}\n\nSample errors from the train split:\n{samples}\n\nPropose up to {} operators.",
        context.max_operators
    );
    Ok(vec![Message::System(system), Message::User(user)])
}

fn field_table(spec: &Spec) -> String {
    let mut lines = Vec::new();
    for field in spec.fields() {
        let (normalize, rule) = extraction(spec, &field)
            .map_or(("text", "non_empty"), |(_, normalize)| {
                let rule = match normalize {
                    Normalizer::Money => Rule::MoneyPositive,
                    Normalizer::Date => Rule::IsoDate,
                    Normalizer::Number => Rule::Number,
                    Normalizer::Text | Normalizer::Lower => Rule::NonEmpty,
                };
                (normalize_word(normalize), rule_name(rule))
            });
        lines.push(format!(
            "- {} ({normalize}; validator {rule})",
            field.as_str()
        ));
    }
    lines.join("\n")
}

fn normalize_word(normalize: Normalizer) -> &'static str {
    match normalize {
        Normalizer::Text => "text",
        Normalizer::Lower => "lower",
        Normalizer::Money => "money",
        Normalizer::Date => "date",
        Normalizer::Number => "number",
    }
}

fn rule_name(rule: Rule) -> &'static str {
    match rule {
        Rule::NonEmpty => "non_empty",
        Rule::MoneyPositive => "money_positive",
        Rule::IsoDate => "iso_date",
        Rule::Number => "number",
    }
}

fn error_samples(context: &ProposalContext<'_>) -> String {
    let mut samples: Vec<Value> = Vec::new();
    for field in context.report.fields() {
        for sample in context.report.samples(field).iter().take(SAMPLES_PER_FIELD) {
            let Some(example) = context.train.get(sample.index) else {
                continue;
            };
            samples.push(json!({
                "field": field.as_str(),
                "id": example.id,
                "expected": example.truth.value(field),
                "predicted": sample.predicted,
                "text": example.text.chars().take(EXCERPT_CHARS).collect::<String>(),
            }));
        }
    }
    serde_json::to_string_pretty(&samples).unwrap_or_else(|_| "[]".to_owned())
}

fn message_chars(message: &Message) -> usize {
    match message {
        Message::System(text) | Message::User(text) => text.chars().count(),
        _ => 0,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorDocument {
    operators: Vec<Value>,
}

pub fn parse_operators(content: &str, limit: usize) -> (Vec<Operator>, usize) {
    let values = match object_slice(content)
        .and_then(|slice| serde_json::from_str::<OperatorDocument>(slice).ok())
    {
        Some(document) => document.operators,
        None => operator_values(content)
            .into_iter()
            .filter_map(|text| serde_json::from_str::<Value>(text).ok())
            .collect(),
    };
    if values.is_empty() {
        return (Vec::new(), 1);
    }
    let mut accepted = Vec::new();
    let mut rejected = 0;
    for value in values {
        let parsed = serde_json::from_value::<Operator>(clean_value(value))
            .ok()
            .map(sanitize)
            .filter(|operator| validate(operator).is_ok());
        match parsed {
            Some(operator) if accepted.len() < limit => accepted.push(operator),
            _ => rejected += 1,
        }
    }
    (accepted, rejected)
}

fn clean_value(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        for key in ["op", "field", "rule"] {
            if let Some(Value::String(text)) = object.get_mut(key) {
                *text = text.trim().to_lowercase();
            }
        }
        if let Some(Value::String(label)) = object.get_mut("label") {
            *label = clean_label(label);
        }
        if let Some(Value::Array(pairs)) = object.get_mut("pairs") {
            for pair in pairs {
                if let Some(pair) = pair.as_object_mut() {
                    for key in ["raw", "canonical"] {
                        if let Some(Value::String(text)) = pair.get_mut(key) {
                            *text = text.trim().to_owned();
                        }
                    }
                }
            }
        }
    }
    value
}

fn sanitize(operator: Operator) -> Operator {
    match operator {
        Operator::AddPattern { field, label } => Operator::AddPattern {
            field,
            label: clean_label(&label),
        },
        Operator::AddAlias { field, pairs } => {
            let pairs = pairs
                .into_iter()
                .filter_map(|pair| {
                    let raw = pair.raw.trim().to_owned();
                    let canonical = pair.canonical.trim().to_owned();
                    (!raw.is_empty() && !canonical.is_empty())
                        .then_some(AliasPair { raw, canonical })
                })
                .collect();
            Operator::AddAlias { field, pairs }
        }
        Operator::AddValidator { field, rule } => Operator::AddValidator { field, rule },
        Operator::ReorderPatterns { field, order } => Operator::ReorderPatterns { field, order },
    }
}

fn clean_label(label: &str) -> String {
    label.trim().trim_end_matches(':').trim().to_owned()
}

fn operator_values(content: &str) -> Vec<&str> {
    let Some(key) = content.find("\"operators\"") else {
        return Vec::new();
    };
    let Some(offset) = content[key..].find('[') else {
        return Vec::new();
    };
    let start = key + offset + 1;
    let mut objects = Vec::new();
    let mut depth = 0_usize;
    let mut in_string = false;
    let mut escape = false;
    let mut object_start = None;
    for (offset, character) in content[start..].char_indices() {
        let index = start + offset;
        if in_string {
            if escape {
                escape = false;
            } else if character == '\\' {
                escape = true;
            } else if character == '"' {
                in_string = false;
            }
            continue;
        }
        match character {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    object_start = Some(index);
                }
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(begin) = object_start {
                        objects.push(&content[begin..=index]);
                    }
                    object_start = None;
                }
            }
            ']' if depth == 0 => break,
            _ => {}
        }
    }
    objects
}

fn object_slice(content: &str) -> Option<&str> {
    let start = content.find('{')?;
    let end = content.rfind('}')?;
    content.get(start..=end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_operators_pass_and_invalid_ones_are_counted() {
        let content = r#"Here you go:
        {"operators": [
            {"op": "add_pattern", "field": "total", "label": "TOTAL A PAGAR"},
            {"op": "add_alias", "field": "vendor", "pairs": [{"raw": "AMZN Mktp", "canonical": "Amazon"}]},
            {"op": "add_pattern", "field": "total", "label": "TOTAL (.*)"},
            {"op": "add_pattern", "field": "total", "label": "TOTAL", "regex": ".*"},
            {"op": "teleport"}
        ]}"#;
        let (operators, rejected) = parse_operators(content, 12);
        assert_eq!(operators.len(), 2);
        assert_eq!(rejected, 3);
    }

    #[test]
    fn the_operator_limit_is_enforced() {
        let content = r#"{"operators": [
            {"op": "add_pattern", "field": "total", "label": "TOTAL A PAGAR"},
            {"op": "add_pattern", "field": "date", "label": "Fecha"}
        ]}"#;
        let (operators, rejected) = parse_operators(content, 1);
        assert_eq!(operators.len(), 1);
        assert_eq!(rejected, 1);
    }

    #[test]
    fn content_without_a_json_object_is_rejected_whole() {
        let (operators, rejected) = parse_operators("no json here", 12);
        assert!(operators.is_empty());
        assert_eq!(rejected, 1);
    }

    #[test]
    fn rules_are_named_for_the_prompt() {
        assert_eq!(rule_name(Rule::MoneyPositive), "money_positive");
        assert_eq!(normalize_word(Normalizer::Lower), "lower");
    }
}
