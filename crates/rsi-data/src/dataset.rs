use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use rsi_core::Example;
use rsi_store::{sha256_hex, write_atomic};
use serde::{Deserialize, Serialize};

use crate::error::DataError;
use crate::task::{TASK_FILE, Task};

pub const MANIFEST_FILE: &str = "manifest.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    Train,
    Validation,
    SealedTest,
}

impl Split {
    pub const fn file(self) -> &'static str {
        match self {
            Self::Train => "eval/train.json",
            Self::Validation => "eval/validation.json",
            Self::SealedTest => "sealed/test.json",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Train => "train",
            Self::Validation => "validation",
            Self::SealedTest => "sealed_test",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub seed: u64,
    pub generator: String,
    pub splits: BTreeMap<String, u64>,
    pub files: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub path: String,
    pub bytes: Vec<u8>,
}

pub fn write_dataset(
    out: &Path,
    name: &str,
    seed: u64,
    splits: BTreeMap<String, u64>,
    artifacts: &[Artifact],
) -> Result<Manifest, DataError> {
    let mut files = Vec::with_capacity(artifacts.len());
    for artifact in artifacts {
        let relative = checked_relative(&artifact.path)?;
        write_atomic(&out.join(relative), &artifact.bytes)?;
        files.push(FileEntry {
            path: artifact.path.clone(),
            bytes: u64::try_from(artifact.bytes.len()).unwrap_or(u64::MAX),
            sha256: sha256_hex(&artifact.bytes),
        });
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    let manifest = Manifest {
        name: name.to_owned(),
        seed,
        generator: format!("rsi-gen {}", env!("CARGO_PKG_VERSION")),
        splits,
        files,
    };
    let mut bytes = serde_json::to_vec_pretty(&manifest).map_err(|source| DataError::Json {
        path: out.join(MANIFEST_FILE),
        source,
    })?;
    bytes.push(b'\n');
    write_atomic(&out.join(MANIFEST_FILE), &bytes)?;
    Ok(manifest)
}

#[derive(Debug, Clone)]
pub struct Dataset {
    root: PathBuf,
    manifest: Manifest,
    manifest_sha256: String,
}

impl Dataset {
    pub fn open(root: &Path) -> Result<Self, DataError> {
        let path = root.join(MANIFEST_FILE);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(source) if source.kind() == ErrorKind::NotFound => {
                return Err(DataError::Missing { path });
            }
            Err(source) => return Err(DataError::Io { path, source }),
        };
        let manifest: Manifest =
            serde_json::from_slice(&bytes).map_err(|source| DataError::Json {
                path: path.clone(),
                source,
            })?;
        Ok(Self {
            root: root.to_path_buf(),
            manifest,
            manifest_sha256: sha256_hex(&bytes),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }

    pub fn split_count(&self, split: Split) -> u64 {
        self.manifest.splits.get(split.key()).copied().unwrap_or(0)
    }

    pub fn file_sha256(&self, relative: &str) -> Option<&str> {
        self.entry(relative).map(|entry| entry.sha256.as_str())
    }

    pub fn inbox_dir(&self) -> PathBuf {
        self.root.join("inbox")
    }

    pub fn read_verified(&self, relative: &str) -> Result<Vec<u8>, DataError> {
        let entry = self.entry(relative).ok_or_else(|| DataError::Integrity {
            path: relative.to_owned(),
        })?;
        let path = self.root.join(checked_relative(relative)?);
        let bytes = fs::read(&path).map_err(|source| DataError::Io {
            path: path.clone(),
            source,
        })?;
        let length_matches = u64::try_from(bytes.len()).ok() == Some(entry.bytes);
        if !length_matches || sha256_hex(&bytes) != entry.sha256 {
            return Err(DataError::Integrity {
                path: relative.to_owned(),
            });
        }
        Ok(bytes)
    }

    pub fn load_split(&self, split: Split) -> Result<Vec<Example>, DataError> {
        let bytes = self.read_verified(split.file())?;
        let examples: Vec<Example> =
            serde_json::from_slice(&bytes).map_err(|source| DataError::Json {
                path: self.root.join(split.file()),
                source,
            })?;
        let expected = self.split_count(split);
        if u64::try_from(examples.len()).ok() != Some(expected) {
            return Err(DataError::Invalid(format!(
                "{} holds {} examples but the manifest declares {expected}",
                split.key(),
                examples.len()
            )));
        }
        Ok(examples)
    }

    pub fn task(&self) -> Result<Task, DataError> {
        let bytes = self.read_verified(TASK_FILE)?;
        serde_json::from_slice(&bytes).map_err(|source| DataError::Json {
            path: self.root.join(TASK_FILE),
            source,
        })
    }

    pub fn has_task(&self) -> bool {
        self.entry(TASK_FILE).is_some()
    }

    fn entry(&self, relative: &str) -> Option<&FileEntry> {
        self.manifest
            .files
            .iter()
            .find(|entry| entry.path == relative)
    }
}

fn checked_relative(path: &str) -> Result<PathBuf, DataError> {
    let candidate = Path::new(path);
    let plain = !path.is_empty()
        && candidate
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if plain {
        Ok(candidate.to_path_buf())
    } else {
        Err(DataError::Invalid(format!("unsafe dataset path `{path}`")))
    }
}
