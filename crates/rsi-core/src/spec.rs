use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::domain::Field;
use crate::error::CoreError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub name: String,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Normalizer {
    Text,
    Money,
    Date,
    Number,
    Lower,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    NonEmpty,
    MoneyPositive,
    IsoDate,
    Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Step {
    Extract {
        field: Field,
        patterns: Vec<String>,
        normalize: Normalizer,
    },
    Lookup {
        field: Field,
        table: BTreeMap<String, String>,
        #[serde(default)]
        fuzzy: Option<f64>,
    },
    Validate {
        field: Field,
        rule: Rule,
    },
}

impl Spec {
    pub fn from_json(text: &str) -> Result<Self, CoreError> {
        serde_json::from_str(text).map_err(|error| CoreError::InvalidSpec(error.to_string()))
    }

    pub fn to_json(&self) -> Result<String, CoreError> {
        serde_json::to_string_pretty(self)
            .map_err(|error| CoreError::InvalidSpec(error.to_string()))
    }

    pub fn fields(&self) -> Vec<Field> {
        let mut fields = BTreeSet::new();
        for step in &self.steps {
            fields.insert(step.field().clone());
        }
        fields.into_iter().collect()
    }
}

impl Step {
    pub fn field(&self) -> &Field {
        match self {
            Self::Extract { field, .. }
            | Self::Lookup { field, .. }
            | Self::Validate { field, .. } => field,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_round_trips_through_json() -> Result<(), CoreError> {
        let json = r#"{
            "name": "baseline",
            "steps": [
                {"op": "extract", "field": "total", "patterns": ["TOTAL[ \\t:]*([0-9.,]+)"], "normalize": "money"},
                {"op": "lookup", "field": "vendor", "table": {"AMZN MKTP": "Amazon"}, "fuzzy": 0.5},
                {"op": "validate", "field": "total", "rule": "money_positive"}
            ]
        }"#;
        let spec = Spec::from_json(json)?;
        assert_eq!(spec.name, "baseline");
        assert_eq!(spec.steps.len(), 3);
        let again = Spec::from_json(&spec.to_json()?)?;
        assert_eq!(spec, again);
        Ok(())
    }

    #[test]
    fn unknown_operation_is_rejected() {
        let json = r#"{"name":"x","steps":[{"op":"teleport","field":"total"}]}"#;
        assert!(Spec::from_json(json).is_err());
    }

    #[test]
    fn field_names_are_normalized() {
        assert_eq!(Field::new("Order ID").as_str(), "order_id");
    }
}
