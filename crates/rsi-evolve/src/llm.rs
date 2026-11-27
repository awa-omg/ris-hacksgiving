use std::sync::Arc;

use rsi_agent::{BoxFuture, ChatModel, Message, Usage};
use rsi_core::Field;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::EvolveError;
use crate::operator::{AliasPair, Operator, validate};
use crate::proposer::{Proposal, ProposalContext, Proposer};
use crate::settings::Prices;

const MAX_OUTPUT_TOKENS: u64 = 4_096;
const SAMPLES_PER_FIELD: usize = 3;
const EXCERPT_CHARS: usize = 600;
const RETRY_PROMPT: &str = "That reply was not valid JSON for the schema. Return only {\"operators\": [...]} with 1 or 2 valid operators. Use vendor, client, date, or total as the field. Use plain labels without a colon.";

const SYSTEM_PROMPT: &str = "You optimize extraction rules for receipts. Reply only with JSON of the form {\"operators\": [...]} and do not invent fields or regular expressions. Allowed operators: {\"op\": \"add_alias\", \"field\": \"vendor\" or \"client\", \"pairs\": [{\"raw\": \"text as it appears\", \"canonical\": \"canonical name\"}]}; {\"op\": \"add_total_pattern\", \"label\": \"label of the total line\"}; {\"op\": \"add_date_pattern\", \"label\": \"label of the date line\"}; {\"op\": \"add_validator\", \"field\": \"total\", \"rule\": \"money_positive\"} or {\"op\": \"add_validator\", \"field\": \"date\", \"rule\": \"iso_date\"}; {\"op\": \"reorder_patterns\", \"field\": \"total\", \"order\": [indices]}.";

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

fn build_messages(context: &ProposalContext<'_>) -> Result<Vec<Message>, EvolveError> {
    let spec = serde_json::to_string(context.spec)?;
    let samples = error_samples(context);
    let user = format!(
        "Current spec:\n{spec}\n\nSample errors from the train split:\n{samples}\n\nPropose up to {} operators.",
        context.max_operators
    );
    Ok(vec![
        Message::System(SYSTEM_PROMPT.to_owned()),
        Message::User(user),
    ])
}

fn error_samples(context: &ProposalContext<'_>) -> String {
    let mut samples: Vec<Value> = Vec::new();
    for field in Field::ALL {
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
                let cleaned = text.trim().to_lowercase();
                *text = match cleaned.as_str() {
                    "proveedor" => "vendor".to_owned(),
                    "cliente" => "client".to_owned(),
                    "fecha" => "date".to_owned(),
                    "importe" => "total".to_owned(),
                    _ => cleaned,
                };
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
        Operator::AddTotalPattern { label } => Operator::AddTotalPattern {
            label: clean_label(&label),
        },
        Operator::AddDatePattern { label } => Operator::AddDatePattern {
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
            {"op": "add_total_pattern", "label": "TOTAL A PAGAR"},
            {"op": "add_alias", "field": "vendor", "pairs": [{"raw": "AMZN Mktp", "canonical": "Amazon"}]},
            {"op": "add_total_pattern", "label": "TOTAL (.*)"},
            {"op": "add_total_pattern", "label": "TOTAL", "regex": ".*"},
            {"op": "teleport"}
        ]}"#;
        let (operators, rejected) = parse_operators(content, 12);
        assert_eq!(operators.len(), 2);
        assert_eq!(rejected, 3);
    }

    #[test]
    fn the_operator_limit_is_enforced() {
        let content = r#"{"operators": [
            {"op": "add_total_pattern", "label": "TOTAL A PAGAR"},
            {"op": "add_date_pattern", "label": "Fecha"}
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
}
