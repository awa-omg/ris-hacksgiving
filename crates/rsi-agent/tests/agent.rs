use std::collections::VecDeque;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rsi_agent::{
    Agent, AgentError, Area, BoxFuture, ChatModel, MAX_ACTIONS_PER_TURN, Message, ModelMode,
    ModelReply, OfflineModel, ToolCall, ToolDefinition, Workspace,
};
use rsi_data::{Plan, generate};
use rsi_store::Store;
use serde_json::json;

type TestResult = Result<(), Box<dyn Error>>;

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("rsi-agent-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn layout(root: &Path) -> Result<(), Box<dyn Error>> {
    for directory in ["inbox", "outbox", "eval", "sealed"] {
        fs::create_dir_all(root.join(directory))?;
    }
    fs::write(root.join("inbox").join("note.txt"), "hello receipt")?;
    fs::write(root.join("eval").join("train.json"), "[]")?;
    fs::write(root.join("sealed").join("test.json"), "SECRET-SEALED")?;
    Ok(())
}

#[test]
fn reads_refuse_traversal_absolute_paths_and_the_sealed_split() -> TestResult {
    let scratch = Scratch::new("guard")?;
    layout(scratch.path())?;
    let workspace = Workspace::open(scratch.path())?;
    let attempts = [
        "../sealed/test.json",
        "inbox/../../sealed/test.json",
        "/etc/passwd",
        "data/sealed/test.json",
        "sealed/test.json",
        "eval/train.json",
    ];
    for attempt in attempts {
        assert!(
            workspace.read(Area::Inbox, attempt).is_err(),
            "{attempt} must be refused"
        );
        assert!(
            workspace.read(Area::Outbox, attempt).is_err(),
            "{attempt} must be refused in outbox too"
        );
    }
    assert_eq!(
        workspace.read(Area::Inbox, "note.txt")?.text,
        "hello receipt"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn symbolic_links_cannot_escape_into_the_sealed_split() -> TestResult {
    let scratch = Scratch::new("symlink")?;
    layout(scratch.path())?;
    std::os::unix::fs::symlink(
        scratch.path().join("sealed").join("test.json"),
        scratch.path().join("inbox").join("sneaky.txt"),
    )?;
    let workspace = Workspace::open(scratch.path())?;
    assert!(workspace.read(Area::Inbox, "sneaky.txt").is_err());
    assert!(
        workspace
            .list(Area::Inbox)?
            .iter()
            .any(|file| file.name == "note.txt")
    );
    Ok(())
}

#[test]
fn writes_stay_inside_outbox_with_plain_names() -> TestResult {
    let scratch = Scratch::new("write")?;
    layout(scratch.path())?;
    let workspace = Workspace::open(scratch.path())?;
    assert!(workspace.write("../inbox/evil.txt", b"x").is_err());
    assert!(workspace.write("a/b.txt", b"x").is_err());
    assert!(workspace.write("/tmp/evil.txt", b"x").is_err());
    assert!(workspace.write(".hidden", b"x").is_err());
    let oversized = vec![b'a'; 64 * 1024 + 1];
    assert!(workspace.write("grande.txt", &oversized).is_err());
    let written = workspace.write("resumen.txt", b"ok")?;
    assert_eq!(written.bytes, 2);
    assert!(scratch.path().join("outbox").join("resumen.txt").is_file());
    assert!(!scratch.path().join("inbox").join("evil.txt").exists());
    Ok(())
}

#[test]
fn pdf_receipts_are_read_as_extracted_text() -> TestResult {
    let scratch = Scratch::new("pdf")?;
    layout(scratch.path())?;
    let lines = vec![
        "Vendor: FreshMart".to_owned(),
        "TOTAL A PAGAR: 12,50".to_owned(),
    ];
    fs::write(
        scratch.path().join("inbox").join("recibo.pdf"),
        rsi_data::write_pdf(&lines)?,
    )?;
    let workspace = Workspace::open(scratch.path())?;
    let file = workspace.read(Area::Inbox, "recibo.pdf")?;
    assert_eq!(file.kind, "pdf");
    assert!(file.text.contains("Vendor: FreshMart"));
    assert!(file.text.contains("TOTAL A PAGAR: 12,50"));
    Ok(())
}

#[test]
fn generated_datasets_keep_the_sealed_split_out_of_reach() -> TestResult {
    let scratch = Scratch::new("generated")?;
    let plan = Plan {
        train: 1,
        validation: 1,
        sealed: 1,
        inbox: 2,
    };
    generate(scratch.path(), 3, &plan)?;
    let workspace = Workspace::open(scratch.path())?;
    let inbox = workspace.list(Area::Inbox)?;
    assert_eq!(inbox.len(), 2);
    let first = inbox.first().ok_or("inbox has files")?;
    assert_eq!(workspace.read(Area::Inbox, &first.name)?.kind, "pdf");
    assert!(
        workspace
            .read(Area::Inbox, "../sealed/pdf/test-001.pdf")
            .is_err()
    );
    Ok(())
}

#[derive(Debug)]
struct Scripted {
    replies: Mutex<VecDeque<ModelReply>>,
}

impl Scripted {
    fn new(replies: Vec<ModelReply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
        }
    }
}

impl ChatModel for Scripted {
    fn mode(&self) -> ModelMode {
        ModelMode::Direct
    }

    fn complete<'a>(
        &'a self,
        _messages: &'a [Message],
        _tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, Result<ModelReply, AgentError>> {
        let next = self
            .replies
            .lock()
            .ok()
            .and_then(|mut queue| queue.pop_front());
        Box::pin(async move {
            next.ok_or_else(|| AgentError::ModelUnavailable("script exhausted".to_owned()))
        })
    }
}

fn call(id: usize, name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: format!("call-{id}"),
        name: name.to_owned(),
        arguments,
    }
}

#[tokio::test]
async fn a_turn_executes_at_most_five_actions() -> TestResult {
    let scratch = Scratch::new("limit")?;
    layout(scratch.path())?;
    let store = Arc::new(Store::open(scratch.path())?);
    let workspace = Workspace::open(scratch.path())?;
    let calls: Vec<ToolCall> = (0..7)
        .map(|index| call(index, "files.list", json!({"area": "inbox"})))
        .collect();
    let model = Scripted::new(vec![
        ModelReply {
            content: None,
            tool_calls: calls,
            usage: None,
        },
        ModelReply {
            content: Some("listo".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
        },
    ]);
    let agent = Agent::new(store, workspace, Arc::new(model));
    let outcome = agent.turn("lista todo").await?;
    assert_eq!(outcome.actions.len(), 7);
    let executed = outcome.actions.iter().filter(|action| action.ok).count();
    assert_eq!(executed, MAX_ACTIONS_PER_TURN);
    assert_eq!(outcome.reply, "listo");
    Ok(())
}

#[tokio::test]
async fn unknown_actions_fail_without_touching_the_disk() -> TestResult {
    let scratch = Scratch::new("unknown")?;
    layout(scratch.path())?;
    let store = Arc::new(Store::open(scratch.path())?);
    let workspace = Workspace::open(scratch.path())?;
    let model = Scripted::new(vec![
        ModelReply {
            content: None,
            tool_calls: vec![call(1, "files.delete", json!({"name": "note.txt"}))],
            usage: None,
        },
        ModelReply {
            content: Some("no".to_owned()),
            tool_calls: Vec::new(),
            usage: None,
        },
    ]);
    let agent = Agent::new(store, workspace, Arc::new(model));
    let outcome = agent.turn("delete note.txt").await?;
    assert_eq!(outcome.actions.first().map(|action| action.ok), Some(false));
    assert!(scratch.path().join("inbox").join("note.txt").is_file());
    Ok(())
}

#[tokio::test]
async fn the_offline_model_drives_the_same_loop() -> TestResult {
    let scratch = Scratch::new("offline")?;
    layout(scratch.path())?;
    let store = Arc::new(Store::open(scratch.path())?);
    let workspace = Workspace::open(scratch.path())?;
    let agent = Agent::new(Arc::clone(&store), workspace, Arc::new(OfflineModel));
    let listed = agent.turn("list files").await?;
    assert_eq!(listed.mode, ModelMode::Offline);
    assert_eq!(listed.actions.len(), 2);
    assert!(listed.reply.contains("inbox: 1 file(s): note.txt"));

    let note = agent.turn("save a note: review the May total").await?;
    assert!(note.actions.first().is_some_and(|action| action.ok));
    let found = agent.turn("search May total").await?;
    assert!(found.reply.contains("1 note(s) found"));

    let read = agent.turn("read note.txt").await?;
    assert!(read.reply.contains("hello receipt"));
    let blocked = agent.turn("lee ../sealed/test.json").await?;
    assert!(blocked.actions.iter().all(|action| !action.ok));
    assert!(!blocked.reply.contains("SECRET-SEALED"));
    Ok(())
}
