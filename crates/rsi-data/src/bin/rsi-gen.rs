use std::path::PathBuf;
use std::process::ExitCode;

use rsi_data::{Plan, TaskInput, build_task_dataset, generate, generate_tickets};

const USAGE: &str =
    "usage: rsi-gen --out <dir> --seed <u64> [--task receipts|tickets] [--examples <json>]";

fn main() -> ExitCode {
    match run(std::env::args().skip(1)) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: impl Iterator<Item = String>) -> Result<String, String> {
    let mut arguments = arguments;
    let mut out: Option<PathBuf> = None;
    let mut seed: Option<u64> = None;
    let mut task = String::from("receipts");
    let mut examples: Option<PathBuf> = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--out" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| format!("--out needs a directory\n{USAGE}"))?;
                out = Some(PathBuf::from(value));
            }
            "--seed" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| format!("--seed needs an unsigned integer\n{USAGE}"))?;
                seed = Some(
                    value
                        .parse::<u64>()
                        .map_err(|_| format!("--seed must be an unsigned integer\n{USAGE}"))?,
                );
            }
            "--task" => {
                task = arguments
                    .next()
                    .ok_or_else(|| format!("--task needs a name\n{USAGE}"))?;
            }
            "--examples" => {
                let value = arguments
                    .next()
                    .ok_or_else(|| format!("--examples needs a file\n{USAGE}"))?;
                examples = Some(PathBuf::from(value));
            }
            "--help" | "-h" => return Ok(USAGE.to_owned()),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    let out = out.ok_or_else(|| format!("missing --out\n{USAGE}"))?;
    let seed = seed.ok_or_else(|| format!("missing --seed\n{USAGE}"))?;
    let manifest = match examples {
        Some(path) => {
            let bytes = std::fs::read(&path)
                .map_err(|error| format!("could not read {}: {error}", path.display()))?;
            let input: TaskInput = serde_json::from_slice(&bytes)
                .map_err(|error| format!("{} is not a valid task file: {error}", path.display()))?;
            build_task_dataset(&out, input, seed).map_err(|error| error.to_string())?
        }
        None => match task.as_str() {
            "receipts" => generate(&out, seed, &Plan::standard()),
            "tickets" | "support" | "support-triage" => {
                generate_tickets(&out, seed, &Plan::standard())
            }
            other => return Err(format!("unknown task `{other}`\n{USAGE}")),
        }
        .map_err(|error| error.to_string())?,
    };
    Ok(format!(
        "wrote {} files to {} ({}, seed {seed})",
        manifest.files.len(),
        out.display(),
        manifest.name
    ))
}
