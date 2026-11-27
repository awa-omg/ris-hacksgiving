use rsi_store::Store;
use serde_json::{Value, json};

use crate::error::AgentError;
use crate::model::ToolDefinition;
use crate::workspace::{Area, Workspace};

pub const MAX_ACTIONS_PER_TURN: usize = 5;
const MAX_MEMORY_CHARS: usize = 2_000;
const MAX_QUERY_CHARS: usize = 200;
const MAX_LABEL_CHARS: usize = 64;
const MAX_SEARCH_RESULTS: usize = 10;
const PREVIEW_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionName {
    FilesList,
    FilesRead,
    FilesWrite,
    MemorySave,
    MemorySearch,
    SkillList,
    SkillSave,
}

impl ActionName {
    pub const ALL: [Self; 7] = [
        Self::FilesList,
        Self::FilesRead,
        Self::FilesWrite,
        Self::MemorySave,
        Self::MemorySearch,
        Self::SkillList,
        Self::SkillSave,
    ];

    pub const fn api_name(self) -> &'static str {
        match self {
            Self::FilesList => "files.list",
            Self::FilesRead => "files.read",
            Self::FilesWrite => "files.write",
            Self::MemorySave => "memory.save",
            Self::MemorySearch => "memory.search",
            Self::SkillList => "skill.list",
            Self::SkillSave => "skill.save",
        }
    }

    pub const fn tool_name(self) -> &'static str {
        match self {
            Self::FilesList => "files_list",
            Self::FilesRead => "files_read",
            Self::FilesWrite => "files_write",
            Self::MemorySave => "memory_save",
            Self::MemorySearch => "memory_search",
            Self::SkillList => "skill_list",
            Self::SkillSave => "skill_save",
        }
    }

    pub fn from_api(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.api_name() == name)
    }

    pub fn from_tool(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|action| action.tool_name() == name)
    }

    const fn description(self) -> &'static str {
        match self {
            Self::FilesList => "List the files in inbox or outbox.",
            Self::FilesRead => {
                "Read a file from inbox or outbox. PDFs return their extracted text."
            }
            Self::FilesWrite => {
                "Write a text file to outbox. The name cannot contain path separators."
            }
            Self::MemorySave => "Save a note to persistent memory.",
            Self::MemorySearch => "Search memory notes by text.",
            Self::SkillList => "List accepted versions with their label.",
            Self::SkillSave => "Assign a label to the active version.",
        }
    }

    fn parameters(self) -> Value {
        match self {
            Self::FilesList => json!({
                "type": "object",
                "properties": {"area": {"type": "string", "enum": ["inbox", "outbox"]}},
                "required": ["area"],
                "additionalProperties": false
            }),
            Self::FilesRead => json!({
                "type": "object",
                "properties": {
                    "area": {"type": "string", "enum": ["inbox", "outbox"]},
                    "name": {"type": "string", "maxLength": 255}
                },
                "required": ["area", "name"],
                "additionalProperties": false
            }),
            Self::FilesWrite => json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "maxLength": 128},
                    "content": {"type": "string", "maxLength": 65_536}
                },
                "required": ["name", "content"],
                "additionalProperties": false
            }),
            Self::MemorySave => json!({
                "type": "object",
                "properties": {"text": {"type": "string", "maxLength": MAX_MEMORY_CHARS}},
                "required": ["text"],
                "additionalProperties": false
            }),
            Self::MemorySearch => json!({
                "type": "object",
                "properties": {"query": {"type": "string", "maxLength": MAX_QUERY_CHARS}},
                "required": ["query"],
                "additionalProperties": false
            }),
            Self::SkillList => json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            Self::SkillSave => json!({
                "type": "object",
                "properties": {"label": {"type": "string", "maxLength": MAX_LABEL_CHARS}},
                "required": ["label"],
                "additionalProperties": false
            }),
        }
    }
}

pub fn tool_definitions() -> Vec<ToolDefinition> {
    ActionName::ALL
        .into_iter()
        .map(|action| ToolDefinition {
            name: action.tool_name().to_owned(),
            description: action.description().to_owned(),
            parameters: action.parameters(),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActionOutcome {
    pub ok: bool,
    pub summary: String,
    pub data: Value,
}

impl ActionOutcome {
    pub fn failure(summary: impl Into<String>) -> Self {
        Self {
            ok: false,
            summary: summary.into(),
            data: Value::Null,
        }
    }

    pub fn to_tool_message(&self) -> String {
        json!({"ok": self.ok, "summary": self.summary, "data": self.data}).to_string()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub store: &'a Store,
    pub workspace: &'a Workspace,
}

pub fn execute(context: Context<'_>, action: ActionName, arguments: &Value) -> ActionOutcome {
    match run(context, action, arguments) {
        Ok(outcome) => outcome,
        Err(error) => ActionOutcome::failure(public_message(&error)),
    }
}

fn public_message(error: &AgentError) -> String {
    match error {
        AgentError::Store(_) | AgentError::Data(_) | AgentError::Storage => {
            "error interno de almacenamiento".to_owned()
        }
        other => other.to_string(),
    }
}

fn run(
    context: Context<'_>,
    action: ActionName,
    arguments: &Value,
) -> Result<ActionOutcome, AgentError> {
    match action {
        ActionName::FilesList => files_list(context, arguments),
        ActionName::FilesRead => files_read(context, arguments),
        ActionName::FilesWrite => files_write(context, arguments),
        ActionName::MemorySave => memory_save(context, arguments),
        ActionName::MemorySearch => memory_search(context, arguments),
        ActionName::SkillList => skill_list(context),
        ActionName::SkillSave => skill_save(context, arguments),
    }
}

fn files_list(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let area = area_argument(arguments)?;
    let files = context.workspace.list(area)?;
    let names: Vec<&str> = files
        .iter()
        .take(10)
        .map(|file| file.name.as_str())
        .collect();
    let summary = if files.is_empty() {
        format!("{}: no files", area.as_str())
    } else {
        format!(
            "{}: {} file(s): {}",
            area.as_str(),
            files.len(),
            names.join(", ")
        )
    };
    let listed: Vec<Value> = files
        .iter()
        .map(|file| json!({"name": file.name, "bytes": file.bytes}))
        .collect();
    Ok(ActionOutcome {
        ok: true,
        summary,
        data: json!({"area": area.as_str(), "files": listed}),
    })
}

fn files_read(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let area = area_argument(arguments)?;
    let name = text_argument(arguments, "name")?;
    let file = context.workspace.read(area, name)?;
    let preview: String = file.text.chars().take(PREVIEW_CHARS).collect();
    Ok(ActionOutcome {
        ok: true,
        summary: format!("{} ({}): {}", file.name, file.kind, preview.trim()),
        data: json!({
            "name": file.name,
            "kind": file.kind,
            "text": file.text,
            "truncated": file.truncated
        }),
    })
}

fn files_write(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let name = text_argument(arguments, "name")?;
    let body = text_argument(arguments, "content")?;
    let written = context.workspace.write(name, body.as_bytes())?;
    context.store.append_audit(
        "file.written",
        json!({"name": written.name, "bytes": written.bytes}),
    )?;
    Ok(ActionOutcome {
        ok: true,
        summary: format!("saved {} ({} bytes) to outbox", written.name, written.bytes),
        data: json!({"name": written.name, "bytes": written.bytes}),
    })
}

fn memory_save(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let text = bounded_text(arguments, "text", MAX_MEMORY_CHARS)?;
    let title: String = text.chars().take(60).collect();
    let item = context.store.save_memory(&title, &text)?;
    context
        .store
        .append_audit("memory.saved", json!({"id": item.id}))?;
    Ok(ActionOutcome {
        ok: true,
        summary: format!("note {} saved", item.id),
        data: json!({"id": item.id}),
    })
}

fn memory_search(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let query = bounded_text(arguments, "query", MAX_QUERY_CHARS)?;
    let items = context.store.search_memories(&query, MAX_SEARCH_RESULTS)?;
    let listed: Vec<Value> = items
        .iter()
        .map(|item| json!({"id": item.id, "title": item.title, "body": item.body}))
        .collect();
    Ok(ActionOutcome {
        ok: true,
        summary: format!("{} note(s) found", items.len()),
        data: json!({"items": listed}),
    })
}

fn skill_list(context: Context<'_>) -> Result<ActionOutcome, AgentError> {
    let active = context.store.active_version_id()?;
    let versions = context.store.versions()?;
    let listed: Vec<Value> = versions
        .iter()
        .map(|record| {
            json!({
                "id": record.id,
                "name": record.name,
                "status": if Some(record.id) == active { "active" } else { "superseded" },
                "macro_accuracy": record.metrics.macro_accuracy
            })
        })
        .collect();
    let active_text = active.map_or_else(|| "none".to_owned(), |id| id.to_string());
    Ok(ActionOutcome {
        ok: true,
        summary: format!(
            "{} accepted version(s); active: {active_text}",
            versions.len()
        ),
        data: json!({"versions": listed}),
    })
}

fn skill_save(context: Context<'_>, arguments: &Value) -> Result<ActionOutcome, AgentError> {
    let label = bounded_text(arguments, "label", MAX_LABEL_CHARS)?;
    if label.chars().any(char::is_control) {
        return Err(AgentError::InvalidInput(
            "the label cannot contain control characters".to_owned(),
        ));
    }
    let active = context
        .store
        .active_version_id()?
        .ok_or_else(|| AgentError::InvalidInput("there is no active version".to_owned()))?;
    let mut record = context
        .store
        .version(active)?
        .ok_or_else(|| AgentError::InvalidInput("the active version does not exist".to_owned()))?;
    record.name.clone_from(&label);
    context.store.save_version(&record)?;
    context
        .store
        .append_audit("skill.labeled", json!({"id": active, "label": label}))?;
    Ok(ActionOutcome {
        ok: true,
        summary: format!("version {active} labeled as \"{label}\""),
        data: json!({"id": active, "label": label}),
    })
}

fn text_argument<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, AgentError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| AgentError::InvalidInput(format!("falta el argumento `{key}`")))
}

fn bounded_text(arguments: &Value, key: &str, max_chars: usize) -> Result<String, AgentError> {
    let text = text_argument(arguments, key)?.trim().to_owned();
    let length = text.chars().count();
    if length == 0 || length > max_chars {
        return Err(AgentError::InvalidInput(format!(
            "`{key}` debe tener entre 1 y {max_chars} caracteres"
        )));
    }
    Ok(text)
}

fn area_argument(arguments: &Value) -> Result<Area, AgentError> {
    let value = text_argument(arguments, "area")?;
    Area::parse(value)
        .ok_or_else(|| AgentError::InvalidInput("area must be inbox or outbox".to_owned()))
}
