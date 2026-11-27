use std::fs;
use std::path::{Path, PathBuf};

use rsi_store::write_atomic;

use crate::error::AgentError;
use crate::guard::{FORBIDDEN_DIRECTORIES, ensure_within, output_name, relative_path};

pub const MAX_FILE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Inbox,
    Outbox,
}

impl Area {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "inbox" => Some(Self::Inbox),
            "outbox" => Some(Self::Outbox),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Outbox => "outbox",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub name: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileText {
    pub name: String,
    pub kind: &'static str,
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct Workspace {
    data_dir: PathBuf,
    inbox: PathBuf,
    outbox: PathBuf,
}

impl Workspace {
    pub fn open(data_dir: &Path) -> Result<Self, AgentError> {
        let inbox = data_dir.join("inbox");
        let outbox = data_dir.join("outbox");
        fs::create_dir_all(&inbox).map_err(|_| AgentError::Storage)?;
        fs::create_dir_all(&outbox).map_err(|_| AgentError::Storage)?;
        Ok(Self {
            data_dir: canonical(data_dir)?,
            inbox: canonical(&inbox)?,
            outbox: canonical(&outbox)?,
        })
    }

    pub fn list(&self, area: Area) -> Result<Vec<FileInfo>, AgentError> {
        let mut files = Vec::new();
        let entries = fs::read_dir(self.area_root(area)).map_err(|_| AgentError::Storage)?;
        for entry in entries {
            let entry = entry.map_err(|_| AgentError::Storage)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            if !is_file || name.starts_with('.') {
                continue;
            }
            let bytes = entry.metadata().map_or(0, |metadata| metadata.len());
            files.push(FileInfo { name, bytes });
        }
        files.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(files)
    }

    pub fn read(&self, area: Area, name: &str) -> Result<FileText, AgentError> {
        let path = self.resolve(area, name)?;
        let metadata = fs::metadata(&path).map_err(|_| AgentError::NotFound)?;
        if !metadata.is_file() {
            return Err(AgentError::PathRejected(
                "solo se pueden leer archivos regulares",
            ));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(AgentError::TooLarge);
        }
        let bytes = fs::read(&path).map_err(|_| AgentError::NotFound)?;
        if bytes.starts_with(b"%PDF-") {
            let text = rsi_data::extract_pdf_text(&bytes).map_err(|_| AgentError::PdfUnreadable)?;
            let (text, truncated) = truncate(text);
            return Ok(FileText {
                name: name.to_owned(),
                kind: "pdf",
                text,
                truncated,
            });
        }
        let text = String::from_utf8(bytes).map_err(|_| AgentError::UnsupportedContent)?;
        let (text, truncated) = truncate(text);
        Ok(FileText {
            name: name.to_owned(),
            kind: "text",
            text,
            truncated,
        })
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<FileInfo, AgentError> {
        let name = output_name(name)?;
        let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if length > MAX_FILE_BYTES {
            return Err(AgentError::TooLarge);
        }
        let target = self.outbox.join(name);
        if let Ok(metadata) = fs::symlink_metadata(&target) {
            if metadata.file_type().is_symlink() || metadata.is_dir() {
                return Err(AgentError::PathRejected(
                    "el destino existe y no es un archivo regular",
                ));
            }
        }
        write_atomic(&target, bytes).map_err(|_| AgentError::Storage)?;
        Ok(FileInfo {
            name: name.to_owned(),
            bytes: length,
        })
    }

    fn area_root(&self, area: Area) -> &Path {
        match area {
            Area::Inbox => &self.inbox,
            Area::Outbox => &self.outbox,
        }
    }

    fn resolve(&self, area: Area, name: &str) -> Result<PathBuf, AgentError> {
        let relative = relative_path(name)?;
        let root = self.area_root(area);
        let canonical = root
            .join(relative)
            .canonicalize()
            .map_err(|_| AgentError::NotFound)?;
        ensure_within(&canonical, root, &self.forbidden_roots())?;
        Ok(canonical)
    }

    fn forbidden_roots(&self) -> Vec<PathBuf> {
        FORBIDDEN_DIRECTORIES
            .iter()
            .filter_map(|directory| self.data_dir.join(directory).canonicalize().ok())
            .collect()
    }
}

fn canonical(path: &Path) -> Result<PathBuf, AgentError> {
    path.canonicalize().map_err(|_| AgentError::Storage)
}

fn truncate(text: String) -> (String, bool) {
    let limit = usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX);
    if text.len() <= limit {
        return (text, false);
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), true)
}
