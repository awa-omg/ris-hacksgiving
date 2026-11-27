use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Field(String);

impl Field {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into().trim().to_lowercase().replace(' ', "_"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Field {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

impl From<String> for Field {
    fn from(name: String) -> Self {
        Self::new(name)
    }
}

impl fmt::Display for Field {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Truth {
    pub values: BTreeMap<String, String>,
}

impl Truth {
    pub fn new(values: BTreeMap<String, String>) -> Self {
        Self { values }
    }

    pub fn value(&self, field: &Field) -> String {
        self.values.get(field.as_str()).cloned().unwrap_or_default()
    }

    pub fn get(&self, field: &Field) -> Option<&str> {
        self.values.get(field.as_str()).map(String::as_str)
    }

    pub fn is_empty(&self, field: &Field) -> bool {
        self.get(field).is_none_or(str::is_empty)
    }

    pub fn fields(&self) -> impl Iterator<Item = &String> {
        self.values.keys()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Example {
    pub id: String,
    pub text: String,
    pub truth: Truth,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prediction {
    pub fields: BTreeMap<Field, String>,
}

impl Prediction {
    pub fn get(&self, field: &Field) -> Option<&str> {
        self.fields.get(field).map(String::as_str)
    }
}

pub fn field_names(examples: &[Example]) -> Vec<Field> {
    let mut names = BTreeSet::new();
    for example in examples {
        for name in example.truth.fields() {
            names.insert(Field::new(name.as_str()));
        }
    }
    names.into_iter().collect()
}
