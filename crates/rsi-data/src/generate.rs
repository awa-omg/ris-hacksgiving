use std::collections::BTreeMap;
use std::path::Path;

use rsi_core::Example;

use crate::dataset::{Artifact, Manifest, Split, write_dataset};
use crate::error::DataError;
use crate::pdf::{extract_pdf_text, write_pdf};
use crate::receipt::Receipt;
use crate::rng::Rng;
use crate::task::{Kind, Task, TaskField, split_examples, write_task_dataset};
use crate::tickets::Ticket;

pub const DATASET_NAME: &str = "ris-demo";

const STREAM_TRAIN: u64 = 1;
const STREAM_VALIDATION: u64 = 2;
const STREAM_SEALED: u64 = 3;
const STREAM_INBOX: u64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub train: u64,
    pub validation: u64,
    pub sealed: u64,
    pub inbox: u64,
}

impl Plan {
    pub const fn standard() -> Self {
        Self {
            train: 60,
            validation: 40,
            sealed: 200,
            inbox: 12,
        }
    }
}

struct Rendered {
    examples: Vec<Example>,
    pdfs: Vec<Artifact>,
}

pub fn generate(out: &Path, seed: u64, plan: &Plan) -> Result<Manifest, DataError> {
    let train = render_examples(seed, STREAM_TRAIN, "train", plan.train, "eval/pdf")?;
    let validation = render_examples(
        seed,
        STREAM_VALIDATION,
        "validation",
        plan.validation,
        "eval/pdf",
    )?;
    let sealed = render_examples(seed, STREAM_SEALED, "test", plan.sealed, "sealed/pdf")?;
    let inbox = render_inbox(seed, plan.inbox)?;

    let mut artifacts = vec![
        json_artifact(Split::Train.file(), &train.examples)?,
        json_artifact(Split::Validation.file(), &validation.examples)?,
        json_artifact(Split::SealedTest.file(), &sealed.examples)?,
        task_artifact(&receipt_task())?,
    ];
    artifacts.extend(train.pdfs);
    artifacts.extend(validation.pdfs);
    artifacts.extend(sealed.pdfs);
    artifacts.extend(inbox);

    let splits = BTreeMap::from([
        (Split::Train.key().to_owned(), plan.train),
        (Split::Validation.key().to_owned(), plan.validation),
        (Split::SealedTest.key().to_owned(), plan.sealed),
        ("inbox".to_owned(), plan.inbox),
    ]);
    write_dataset(out, &receipt_task().id, seed, splits, &artifacts)
}

pub fn receipt_task() -> Task {
    Task {
        id: "receipts".to_owned(),
        title: "Receipt extraction".to_owned(),
        instruction: "Read each receipt and fill date, vendor, client and total. Dates are ISO, money is stored in cents.".to_owned(),
        fields: vec![
            TaskField {
                name: "date".to_owned(),
                kind: Kind::Date,
            },
            TaskField {
                name: "vendor".to_owned(),
                kind: Kind::Text,
            },
            TaskField {
                name: "client".to_owned(),
                kind: Kind::Text,
            },
            TaskField {
                name: "total".to_owned(),
                kind: Kind::Money,
            },
        ],
        source: "builtin".to_owned(),
    }
}

pub fn generate_tickets(out: &Path, seed: u64, plan: &Plan) -> Result<Manifest, DataError> {
    let task = crate::tickets::task();
    let total = plan.train + plan.validation + plan.sealed;
    let mut rng = stream(seed, 11);
    let mut examples = Vec::new();
    for number in 1..=total {
        let ticket = Ticket::generate(&mut rng, number);
        examples.push(ticket.example(&mut rng));
    }
    let (train, validation, sealed) = split_examples(
        &examples,
        seed,
        usize_of(plan.validation),
        usize_of(plan.sealed),
    )?;
    write_task_dataset(out, &task, &train, &validation, &sealed, Vec::new())
}

fn usize_of(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

fn task_artifact(task: &Task) -> Result<Artifact, DataError> {
    let bytes = serde_json::to_vec_pretty(task).map_err(|source| DataError::Json {
        path: crate::task::TASK_FILE.into(),
        source,
    })?;
    Ok(Artifact {
        path: crate::task::TASK_FILE.to_owned(),
        bytes,
    })
}

fn stream(seed: u64, tag: u64) -> Rng {
    let mut rng = Rng::new(seed.wrapping_add(tag.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
    rng.next_u64();
    rng
}

fn render_examples(
    seed: u64,
    tag: u64,
    prefix: &str,
    count: u64,
    directory: &str,
) -> Result<Rendered, DataError> {
    let mut rng = stream(seed, tag);
    let mut rendered = Rendered {
        examples: Vec::new(),
        pdfs: Vec::new(),
    };
    for number in 1..=count {
        let receipt = Receipt::generate(&mut rng, number);
        let id = format!("{prefix}-{number:03}");
        let (text, pdf) = render_receipt(&receipt, &id)?;
        rendered.pdfs.push(Artifact {
            path: format!("{directory}/{id}.pdf"),
            bytes: pdf,
        });
        rendered.examples.push(Example {
            id,
            text,
            truth: receipt.truth(),
        });
    }
    Ok(rendered)
}

fn render_inbox(seed: u64, count: u64) -> Result<Vec<Artifact>, DataError> {
    let mut rng = stream(seed, STREAM_INBOX);
    let mut artifacts = Vec::new();
    for number in 1..=count {
        let receipt = Receipt::generate(&mut rng, number);
        let id = format!("receipt-{number:02}");
        let (_, pdf) = render_receipt(&receipt, &id)?;
        artifacts.push(Artifact {
            path: format!("inbox/{id}.pdf"),
            bytes: pdf,
        });
    }
    Ok(artifacts)
}

fn render_receipt(receipt: &Receipt, id: &str) -> Result<(String, Vec<u8>), DataError> {
    let lines = receipt.lines();
    let pdf = write_pdf(&lines)?;
    let text = extract_pdf_text(&pdf)?;
    if text.lines().ne(lines.iter().map(String::as_str)) {
        return Err(DataError::Extraction(id.to_owned()));
    }
    Ok((text, pdf))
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(label: &str) -> Result<Self, Box<dyn std::error::Error>> {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos();
            let path = std::env::temp_dir()
                .join(format!("rsi-data-{label}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path)?;
            Ok(Self(path))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn small_plans_are_deterministic_for_a_seed() -> Result<(), Box<dyn std::error::Error>> {
        let plan = Plan {
            train: 3,
            validation: 2,
            sealed: 2,
            inbox: 1,
        };
        let first = Scratch::new("first")?;
        let second = Scratch::new("second")?;
        let third = Scratch::new("third")?;
        let one = generate(first.path(), 99, &plan)?;
        let two = generate(second.path(), 99, &plan)?;
        assert_eq!(one, two);
        let other = generate(third.path(), 100, &plan)?;
        assert_ne!(one.files, other.files);
        Ok(())
    }

    #[test]
    fn examples_carry_the_expected_traps() -> Result<(), Box<dyn std::error::Error>> {
        let plan = Plan {
            train: 12,
            validation: 0,
            sealed: 0,
            inbox: 0,
        };
        let out = Scratch::new("traps")?;
        generate(out.path(), 5, &plan)?;
        let text = std::fs::read_to_string(out.path().join("eval/train.json"))?;
        assert!(text.contains("TOTAL DUE"));
        assert!(text.contains("SUBTOTAL"));
        assert!(text.contains("TIP:"));
        assert!(text.contains("AMZN Mktp US*") || text.contains("AMAZON.COM*"));
        assert!(text.contains("ACME Ltd.") || text.contains("Globex Inc."));
        Ok(())
    }
}
