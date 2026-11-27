use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use rsi_core::{Example, Normalizer, Rule, Spec, Step, Truth};
use serde::{Deserialize, Serialize};

use crate::dataset::{Artifact, Manifest, Split, write_dataset};
use crate::error::DataError;

pub const TASK_FILE: &str = "task.json";
pub const MAX_FIELDS: usize = 8;
pub const MAX_EXAMPLES: usize = 2_000;
pub const MIN_EXAMPLES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Lower,
    Money,
    Date,
    Number,
}

impl Kind {
    pub const fn normalizer(self) -> Normalizer {
        match self {
            Self::Text => Normalizer::Text,
            Self::Lower => Normalizer::Lower,
            Self::Money => Normalizer::Money,
            Self::Date => Normalizer::Date,
            Self::Number => Normalizer::Number,
        }
    }

    pub const fn rule(self) -> Rule {
        match self {
            Self::Text | Self::Lower => Rule::NonEmpty,
            Self::Money => Rule::MoneyPositive,
            Self::Date => Rule::IsoDate,
            Self::Number => Rule::Number,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Lower => "lower",
            Self::Money => "money",
            Self::Date => "date",
            Self::Number => "number",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskField {
    pub name: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub instruction: String,
    pub fields: Vec<TaskField>,
    pub source: String,
}

impl Task {
    pub fn validate(&self) -> Result<(), DataError> {
        if self.title.trim().is_empty() || self.title.chars().count() > 90 {
            return Err(DataError::Invalid(
                "task title must have 1 to 90 characters".to_owned(),
            ));
        }
        if self.instruction.trim().is_empty() || self.instruction.chars().count() > 1_200 {
            return Err(DataError::Invalid(
                "task instruction must have 1 to 1200 characters".to_owned(),
            ));
        }
        if self.fields.is_empty() || self.fields.len() > MAX_FIELDS {
            return Err(DataError::Invalid(format!(
                "task needs between 1 and {MAX_FIELDS} fields"
            )));
        }
        let mut seen = BTreeSet::new();
        for field in &self.fields {
            if field.name.trim().is_empty() || field.name.chars().count() > 40 {
                return Err(DataError::Invalid(
                    "field names must have 1 to 40 characters".to_owned(),
                ));
            }
            if !field.name.chars().all(|character| {
                character.is_ascii_lowercase() || character == '_' || character.is_ascii_digit()
            }) {
                return Err(DataError::Invalid(format!(
                    "field `{}` must be lowercase letters, digits or underscores",
                    field.name
                )));
            }
            if !seen.insert(field.name.as_str()) {
                return Err(DataError::Invalid(format!(
                    "duplicate field `{}`",
                    field.name
                )));
            }
        }
        Ok(())
    }

    pub fn field_names(&self) -> Vec<String> {
        self.fields.iter().map(|field| field.name.clone()).collect()
    }

    pub fn kinds(&self) -> BTreeMap<String, Kind> {
        self.fields
            .iter()
            .map(|field| (field.name.clone(), field.kind))
            .collect()
    }

    pub fn baseline_spec(&self) -> Spec {
        let steps = self
            .fields
            .iter()
            .map(|field| {
                let labels = label_candidates(&field.name);
                let patterns = labels
                    .into_iter()
                    .map(|label| format!(r"(?im)^{label}[ \t]*[:=][ \t]*(.+)$"))
                    .collect();
                Step::Extract {
                    field: field.name.clone().into(),
                    patterns,
                    normalize: field.kind.normalizer(),
                }
            })
            .collect();
        Spec {
            name: "baseline".to_owned(),
            steps,
        }
    }
}

fn label_candidates(name: &str) -> Vec<String> {
    let spaced = name.replace('_', " ");
    let mut labels = vec![spaced.clone()];
    for suffix in [" id", " amount", " total", " date", " name", " number"] {
        if let Some(base) = spaced.strip_suffix(suffix) {
            labels.push(base.to_owned());
        }
    }
    if let Some((first, _)) = spaced.split_once(' ') {
        labels.push(first.to_owned());
    }
    labels.sort();
    labels.dedup();
    labels
        .into_iter()
        .map(|label| label.split_whitespace().collect::<Vec<_>>().join(r"[ \t]+"))
        .collect()
}

pub type ExampleSplits = (Vec<Example>, Vec<Example>, Vec<Example>);

pub fn split_examples(
    examples: &[Example],
    seed: u64,
    validation: usize,
    sealed: usize,
) -> Result<ExampleSplits, DataError> {
    if examples.len() < MIN_EXAMPLES {
        return Err(DataError::Invalid(format!(
            "a task needs at least {MIN_EXAMPLES} examples"
        )));
    }
    if examples.len() > MAX_EXAMPLES {
        return Err(DataError::Invalid(format!(
            "a task is limited to {MAX_EXAMPLES} examples"
        )));
    }
    let mut order: Vec<usize> = (0..examples.len()).collect();
    let mut rng = crate::rng::Rng::new(seed ^ 0x5DEE_CE66_D1CE_4E5B);
    for index in (1..order.len()).rev() {
        let other = rng.index(index + 1);
        order.swap(index, other);
    }
    let sealed = sealed.min(examples.len().saturating_sub(2));
    let validation = validation.min(examples.len().saturating_sub(sealed + 1));
    let train = examples.len() - sealed - validation;
    let pick = |range: &[usize]| -> Vec<Example> {
        range
            .iter()
            .filter_map(|index| examples.get(*index).cloned())
            .collect()
    };
    Ok((
        pick(&order[..train]),
        pick(&order[train..train + validation]),
        pick(&order[train + validation..]),
    ))
}

pub fn write_task_dataset(
    out: &Path,
    task: &Task,
    train: &[Example],
    validation: &[Example],
    sealed: &[Example],
    extra: Vec<Artifact>,
) -> Result<Manifest, DataError> {
    task.validate()?;
    let mut artifacts = vec![
        json_artifact(Split::Train.file(), train)?,
        json_artifact(Split::Validation.file(), validation)?,
        json_artifact(Split::SealedTest.file(), sealed)?,
        Artifact {
            path: TASK_FILE.to_owned(),
            bytes: serde_json::to_vec_pretty(task).map_err(|source| DataError::Json {
                path: out.join(TASK_FILE),
                source,
            })?,
        },
    ];
    artifacts.extend(extra);
    let splits = BTreeMap::from([
        (
            Split::Train.key().to_owned(),
            u64::try_from(train.len()).unwrap_or(0),
        ),
        (
            Split::Validation.key().to_owned(),
            u64::try_from(validation.len()).unwrap_or(0),
        ),
        (
            Split::SealedTest.key().to_owned(),
            u64::try_from(sealed.len()).unwrap_or(0),
        ),
        ("inbox".to_owned(), 0),
    ]);
    write_dataset(out, &task.id, 0, splits, &artifacts)
}

fn json_artifact(path: &str, examples: &[Example]) -> Result<Artifact, DataError> {
    let bytes = serde_json::to_vec_pretty(examples).map_err(|source| DataError::Json {
        path: path.into(),
        source,
    })?;
    Ok(Artifact {
        path: path.to_owned(),
        bytes,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskInput {
    pub title: String,
    pub instruction: String,
    pub fields: Vec<TaskField>,
    pub examples: Vec<RawExample>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawExample {
    #[serde(default)]
    pub id: Option<String>,
    pub text: String,
    #[serde(default)]
    pub truth: BTreeMap<String, String>,
}

pub fn from_input(input: TaskInput, source: &str) -> Result<(Task, Vec<Example>), DataError> {
    let id = slug(&input.title);
    let task = Task {
        id,
        title: input.title,
        instruction: input.instruction,
        fields: input.fields,
        source: source.to_owned(),
    };
    task.validate()?;
    let names = task.field_names();
    let examples = input
        .examples
        .into_iter()
        .enumerate()
        .map(|(index, raw)| {
            if raw.text.trim().is_empty() {
                return Err(DataError::Invalid(format!(
                    "example {} has no text",
                    index + 1
                )));
            }
            for key in raw.truth.keys() {
                if !names.contains(key) {
                    return Err(DataError::Invalid(format!(
                        "example {} has an unknown field `{key}`",
                        index + 1
                    )));
                }
            }
            Ok(Example {
                id: raw.id.unwrap_or_else(|| format!("ex-{index:04}")),
                text: raw.text,
                truth: Truth::new(raw.truth),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((task, examples))
}

pub fn build_task_dataset(out: &Path, input: TaskInput, seed: u64) -> Result<Manifest, DataError> {
    let (task, examples) = from_input(input, "intake")?;
    let count = examples.len();
    let validation = (count / 5).max(4);
    let sealed = (count / 5).max(4);
    let (train, validation, sealed) = split_examples(&examples, seed, validation, sealed)?;
    write_task_dataset(out, &task, &train, &validation, &sealed, Vec::new())
}

fn slug(title: &str) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for character in title.chars() {
        if character.is_ascii_alphanumeric() {
            if gap && !slug.is_empty() {
                slug.push('-');
            }
            gap = false;
            slug.push(character.to_ascii_lowercase());
        } else {
            gap = true;
        }
        if slug.len() >= 40 {
            break;
        }
    }
    if slug.is_empty() {
        "task".to_owned()
    } else {
        slug
    }
}
