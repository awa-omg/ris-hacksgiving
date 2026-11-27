use std::collections::BTreeMap;

use rsi_core::{Example, Truth};

use crate::rng::Rng;
use crate::task::{Kind, Task, TaskField};

pub const INTENTS: [(&str, &str); 5] = [
    ("billing", "Billing question"),
    ("shipping", "SHIPPING delay"),
    ("account", "Account access"),
    ("refund", "Refund request"),
    ("technical", "Technical problem"),
];

pub const PRIORITIES: [(&str, &str); 4] = [
    ("urgent", "P1"),
    ("high", "High"),
    ("medium", "P2"),
    ("low", "Low"),
];

pub const NAMES: [&str; 8] = [
    "Maya Chen",
    "Luis Ortega",
    "Priya Nair",
    "Tom Baker",
    "Nadia Haddad",
    "Sam Rivera",
    "Elena Petrova",
    "Jon Park",
];

pub fn task() -> Task {
    Task {
        id: "support-triage".to_owned(),
        title: "Support ticket triage".to_owned(),
        instruction: "Read each support ticket and fill intent, priority, order_id and refund. Leave refund empty when the customer is not owed money.".to_owned(),
        fields: vec![
            TaskField {
                name: "intent".to_owned(),
                kind: Kind::Lower,
            },
            TaskField {
                name: "priority".to_owned(),
                kind: Kind::Lower,
            },
            TaskField {
                name: "order_id".to_owned(),
                kind: Kind::Text,
            },
            TaskField {
                name: "refund".to_owned(),
                kind: Kind::Money,
            },
        ],
        source: "builtin".to_owned(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    id: String,
    intent: &'static str,
    intent_raw: &'static str,
    priority: &'static str,
    priority_raw: &'static str,
    order: String,
    customer: &'static str,
    opened: String,
    total: i64,
    refund: Option<i64>,
}

impl Ticket {
    pub fn generate(rng: &mut Rng, number: u64) -> Self {
        let (intent, intent_raw) = INTENTS
            .get(rng.index(INTENTS.len()))
            .copied()
            .unwrap_or(INTENTS[0]);
        let (priority, priority_raw) = PRIORITIES
            .get(rng.index(PRIORITIES.len()))
            .copied()
            .unwrap_or(PRIORITIES[2]);
        let order = format!("ORD-{:05}", rng.between(10_000, 99_999));
        let customer = NAMES
            .get(rng.index(NAMES.len()))
            .copied()
            .unwrap_or("Maya Chen");
        let month = rng.between(1, 11);
        let day = rng.between(1, 28);
        let opened = format!("2026-{month:02}-{day:02}");
        let total = i64::try_from(rng.between(2_000, 40_000)).unwrap_or(2_000);
        let refund = match rng.below(3) {
            0 => Some(total.min(i64::try_from(rng.between(500, 9_000)).unwrap_or(500))),
            _ => None,
        };
        Self {
            id: format!("TKT-{number:05}"),
            intent,
            intent_raw,
            priority,
            priority_raw,
            order,
            customer,
            opened,
            total,
            refund,
        }
    }

    pub fn lines(&self, rng: &mut Rng) -> Vec<String> {
        let intent_label = match rng.below(4) {
            0 => "Category",
            1 => "Issue type",
            2 => "Request",
            _ => "Intent",
        };
        let priority_label = match rng.below(3) {
            0 => "Severity",
            1 => "Urgency",
            _ => "Priority",
        };
        let order_label = match rng.below(4) {
            0 => "Order ID",
            1 => "Reference",
            2 => "order #",
            _ => "Order",
        };
        let order_raw = if order_label == "Order ID" && rng.chance(2) {
            self.order
                .trim_start_matches("ORD-")
                .trim_start_matches('0')
                .to_owned()
        } else {
            self.order.clone()
        };
        let mut lines = vec![
            format!("Ticket: {}", self.id),
            format!("Customer: {}", self.customer),
            format!("Opened: {}", self.opened),
            format!("Subject: follow up on order"),
            format!("{order_label}: {order_raw}"),
            format!("{intent_label}: {}", self.intent_raw),
            format!("{priority_label}: {}", self.priority_raw),
        ];
        let amount_style = rng.below(2);
        lines.push(format!("Order total: {}", money(self.total, amount_style)));
        match self.refund {
            Some(cents) => {
                let label = if rng.chance(2) {
                    "Refund"
                } else {
                    "Amount to refund"
                };
                lines.push(format!("{label}: {}", money(cents, amount_style)));
            }
            None => {
                if rng.chance(2) {
                    lines.push("Refund: none".to_owned());
                }
            }
        }
        if rng.chance(2) {
            lines.push("Notes: customer wrote in through the help center".to_owned());
        }
        lines
    }

    pub fn example(&self, rng: &mut Rng) -> Example {
        let mut lines = self.lines(rng);
        lines.push(String::new());
        let text = lines.join("\n");
        let mut values = BTreeMap::new();
        values.insert("intent".to_owned(), self.intent.to_owned());
        values.insert("priority".to_owned(), self.priority.to_owned());
        values.insert("order_id".to_owned(), self.order.clone());
        values.insert(
            "refund".to_owned(),
            self.refund
                .map(|cents| cents.to_string())
                .unwrap_or_default(),
        );
        Example {
            id: self.id.clone(),
            text,
            truth: Truth::new(values),
        }
    }
}

fn money(cents: i64, style: u64) -> String {
    let units = cents / 100;
    let fraction = cents % 100;
    let (thousands, decimal) = if style == 0 { ('.', ',') } else { (',', '.') };
    let units = units.to_string();
    let mut grouped = String::new();
    for (index, digit) in units.chars().enumerate() {
        if index > 0 && (units.len() - index).is_multiple_of(3) {
            grouped.push(thousands);
        }
        grouped.push(digit);
    }
    format!("{grouped}{decimal}{fraction:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_has_four_fields_and_a_weak_baseline() {
        let task = task();
        assert_eq!(
            task.field_names(),
            ["intent", "priority", "order_id", "refund"]
        );
        let spec = task.baseline_spec();
        assert_eq!(spec.steps.len(), 4);
    }

    #[test]
    fn tickets_carry_label_variants() {
        let mut rng = Rng::new(3);
        let mut labels = std::collections::BTreeSet::new();
        for number in 1..=40 {
            let ticket = Ticket::generate(&mut rng, number);
            let lines = ticket.lines(&mut rng);
            for line in lines {
                if let Some((label, _)) = line.split_once(':') {
                    labels.insert(label.to_owned());
                }
            }
        }
        assert!(labels.contains("Category") || labels.contains("Issue type"));
        assert!(labels.contains("Severity") || labels.contains("Urgency"));
    }
}
