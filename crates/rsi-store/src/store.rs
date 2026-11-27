use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::audit;
use crate::error::StoreError;
use crate::fsio::{io_error, list_json, read_optional, write_atomic};
use crate::records::{
    ActivePointer, AuditEntry, AuditVerification, MemoryItem, RunRecord, SealRecord, VersionRecord,
};
use crate::util::now_rfc3339;

#[derive(Debug)]
pub struct Store {
    state: PathBuf,
    audit_lock: Mutex<()>,
    memory_lock: Mutex<()>,
    seal_lock: Mutex<()>,
}

impl Store {
    pub fn open(data_dir: &Path) -> Result<Self, StoreError> {
        let state = data_dir.join("state");
        for directory in [
            state.join("versions"),
            state.join("runs"),
            state.join("seals"),
        ] {
            fs::create_dir_all(&directory).map_err(|source| io_error(&directory, source))?;
        }
        Ok(Self {
            state,
            audit_lock: Mutex::new(()),
            memory_lock: Mutex::new(()),
            seal_lock: Mutex::new(()),
        })
    }

    pub fn append_audit(&self, kind: &str, detail: Value) -> Result<AuditEntry, StoreError> {
        let _guard = self.audit_lock.lock().map_err(|_| StoreError::Poisoned)?;
        let path = self.audit_path();
        let mut entries = self.read_audit()?;
        let (seq, prev_hash) = entries
            .last()
            .map_or((1, None), |last| (last.seq + 1, Some(last.hash.clone())));
        let at = now_rfc3339();
        let detail = crate::util::normalize_json(detail);
        let hash = audit::entry_hash(seq, &at, kind, &detail, prev_hash.as_deref());
        let entry = AuditEntry {
            seq,
            at,
            kind: kind.to_owned(),
            detail,
            prev_hash,
            hash,
        };
        entries.push(entry.clone());
        write_atomic(&path, &lines_of(&path, &entries)?)?;
        Ok(entry)
    }

    pub fn audit_entries(&self) -> Result<Vec<AuditEntry>, StoreError> {
        self.read_audit()
    }

    pub fn verify_audit(&self) -> Result<AuditVerification, StoreError> {
        let _guard = self.audit_lock.lock().map_err(|_| StoreError::Poisoned)?;
        let bytes = read_optional(&self.audit_path())?.unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        Ok(audit::verify(text.lines()))
    }

    pub fn versions(&self) -> Result<Vec<VersionRecord>, StoreError> {
        let mut records = Vec::new();
        for path in list_json(&self.state.join("versions"))? {
            records.push(read_json(&path)?);
        }
        records.sort_by_key(|record: &VersionRecord| record.id);
        Ok(records)
    }

    pub fn version(&self, id: u64) -> Result<Option<VersionRecord>, StoreError> {
        read_json_optional(&self.version_path(id))
    }

    pub fn save_version(&self, record: &VersionRecord) -> Result<(), StoreError> {
        write_json(&self.version_path(record.id), record)
    }

    pub fn next_version_id(&self) -> Result<u64, StoreError> {
        Ok(self.versions()?.last().map_or(1, |record| record.id + 1))
    }

    pub fn active_version_id(&self) -> Result<Option<u64>, StoreError> {
        let pointer: Option<ActivePointer> = read_json_optional(&self.active_path())?;
        Ok(pointer.map(|pointer| pointer.active))
    }

    pub fn set_active_version(&self, id: u64) -> Result<(), StoreError> {
        if !self.version_path(id).is_file() {
            return Err(StoreError::VersionNotFound(id));
        }
        write_json(&self.active_path(), &ActivePointer { active: id })
    }

    pub fn memories(&self) -> Result<Vec<MemoryItem>, StoreError> {
        let path = self.memory_path();
        match read_optional(&path)? {
            Some(bytes) => parse_lines(&path, &bytes),
            None => Ok(Vec::new()),
        }
    }

    pub fn save_memory(&self, title: &str, body: &str) -> Result<MemoryItem, StoreError> {
        let _guard = self.memory_lock.lock().map_err(|_| StoreError::Poisoned)?;
        let mut items = self.memories()?;
        let id = items
            .iter()
            .map(|item| item.id)
            .max()
            .map_or(1, |max| max + 1);
        let item = MemoryItem {
            id,
            title: title.to_owned(),
            body: body.to_owned(),
            created_at: now_rfc3339(),
        };
        items.push(item.clone());
        write_atomic(&self.memory_path(), &lines_of(&self.memory_path(), &items)?)?;
        Ok(item)
    }

    pub fn search_memories(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryItem>, StoreError> {
        let needle = query.to_lowercase();
        let mut found: Vec<MemoryItem> = self
            .memories()?
            .into_iter()
            .filter(|item| {
                item.title.to_lowercase().contains(&needle)
                    || item.body.to_lowercase().contains(&needle)
            })
            .collect();
        found.reverse();
        found.truncate(limit);
        Ok(found)
    }

    pub fn save_run(&self, run: &RunRecord) -> Result<(), StoreError> {
        if !is_run_id(&run.id) {
            return Err(StoreError::InvalidIdentifier(run.id.clone()));
        }
        write_json(&self.run_path(&run.id), run)
    }

    pub fn run(&self, id: &str) -> Result<Option<RunRecord>, StoreError> {
        if !is_run_id(id) {
            return Ok(None);
        }
        read_json_optional(&self.run_path(id))
    }

    pub fn runs(&self) -> Result<Vec<RunRecord>, StoreError> {
        let mut runs = Vec::new();
        for path in list_json(&self.state.join("runs"))? {
            runs.push(read_json(&path)?);
        }
        runs.sort_by(|left: &RunRecord, right: &RunRecord| {
            left.started_at
                .cmp(&right.started_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(runs)
    }

    pub fn next_run_id(&self) -> Result<String, StoreError> {
        let mut highest = 0_u64;
        for path in list_json(&self.state.join("runs"))? {
            let number = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.strip_prefix("run-"))
                .and_then(|digits| digits.parse::<u64>().ok());
            if let Some(number) = number {
                highest = highest.max(number);
            }
        }
        Ok(format!("run-{:04}", highest + 1))
    }

    pub fn seal(&self, dataset_sha256: &str) -> Result<Option<SealRecord>, StoreError> {
        if !is_sha256(dataset_sha256) {
            return Err(StoreError::InvalidIdentifier(dataset_sha256.to_owned()));
        }
        read_json_optional(&self.seal_path(dataset_sha256))
    }

    pub fn record_seal(&self, seal: &SealRecord) -> Result<(), StoreError> {
        let _guard = self.seal_lock.lock().map_err(|_| StoreError::Poisoned)?;
        if self.seal(&seal.dataset_sha256)?.is_some() {
            return Err(StoreError::SealExists);
        }
        write_json(&self.seal_path(&seal.dataset_sha256), seal)
    }

    fn read_audit(&self) -> Result<Vec<AuditEntry>, StoreError> {
        let path = self.audit_path();
        match read_optional(&path)? {
            Some(bytes) => parse_lines(&path, &bytes),
            None => Ok(Vec::new()),
        }
    }

    fn audit_path(&self) -> PathBuf {
        self.state.join("audit.jsonl")
    }

    fn memory_path(&self) -> PathBuf {
        self.state.join("memory.jsonl")
    }

    fn active_path(&self) -> PathBuf {
        self.state.join("active.json")
    }

    fn seal_path(&self, dataset_sha256: &str) -> PathBuf {
        self.state
            .join("seals")
            .join(format!("{dataset_sha256}.json"))
    }

    fn version_path(&self, id: u64) -> PathBuf {
        self.state.join("versions").join(format!("{id}.json"))
    }

    fn run_path(&self, id: &str) -> PathBuf {
        self.state.join("runs").join(format!("{id}.json"))
    }
}

fn is_run_id(id: &str) -> bool {
    id.strip_prefix("run-").is_some_and(|digits| {
        !digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn lines_of<T: Serialize>(path: &Path, items: &[T]) -> Result<Vec<u8>, StoreError> {
    let mut bytes = Vec::new();
    for item in items {
        serde_json::to_writer(&mut bytes, item).map_err(|source| StoreError::Json {
            path: path.to_path_buf(),
            source,
        })?;
        bytes.push(b'\n');
    }
    Ok(bytes)
}

fn parse_lines<T: DeserializeOwned>(path: &Path, bytes: &[u8]) -> Result<Vec<T>, StoreError> {
    let text = std::str::from_utf8(bytes).map_err(|error| StoreError::Corrupt {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).map_err(|source| StoreError::Json {
                path: path.to_path_buf(),
                source,
            })
        })
        .collect()
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, StoreError> {
    read_json_optional(path)?.ok_or_else(|| StoreError::Corrupt {
        path: path.to_path_buf(),
        reason: "file disappeared while reading".to_owned(),
    })
}

fn read_json_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, StoreError> {
    match read_optional(path)? {
        Some(bytes) => {
            serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|source| StoreError::Json {
                    path: path.to_path_buf(),
                    source,
                })
        }
        None => Ok(None),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|source| StoreError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    write_atomic(path, &bytes)
}
