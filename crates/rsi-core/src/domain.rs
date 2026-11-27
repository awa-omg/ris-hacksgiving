use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Date,
    Vendor,
    Client,
    Total,
}

impl Field {
    pub const ALL: [Field; 4] = [Field::Date, Field::Vendor, Field::Client, Field::Total];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::Vendor => "vendor",
            Self::Client => "client",
            Self::Total => "total",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truth {
    pub date: String,
    pub vendor: String,
    pub client: String,
    pub total_cents: i64,
}

impl Truth {
    pub fn value(&self, field: Field) -> String {
        match field {
            Field::Date => self.date.clone(),
            Field::Vendor => self.vendor.clone(),
            Field::Client => self.client.clone(),
            Field::Total => self.total_cents.to_string(),
        }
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
    pub fn get(&self, field: Field) -> Option<&str> {
        self.fields.get(&field).map(String::as_str)
    }
}
