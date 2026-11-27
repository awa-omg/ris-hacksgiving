use std::path::PathBuf;
use std::process::ExitCode;

use rsi_data::{Plan, generate};

const USAGE: &str = "usage: rsi-gen --out <dir> --seed <u64>";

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
            "--help" | "-h" => return Ok(USAGE.to_owned()),
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }
    let out = out.ok_or_else(|| format!("missing --out\n{USAGE}"))?;
    let seed = seed.ok_or_else(|| format!("missing --seed\n{USAGE}"))?;
    let manifest = generate(&out, seed, &Plan::standard()).map_err(|error| error.to_string())?;
    Ok(format!(
        "wrote {} files to {} (seed {seed})",
        manifest.files.len(),
        out.display()
    ))
}
