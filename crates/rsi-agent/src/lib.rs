#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

use std::sync::Arc;

pub mod actions;
pub mod agent;
pub mod error;
pub mod guard;
pub mod model;
pub mod offline;
pub mod openai;
pub mod workspace;

pub use actions::{ActionName, Context, MAX_ACTIONS_PER_TURN, execute, tool_definitions};
pub use agent::{ActionSummary, Agent, TurnOutcome};
pub use error::AgentError;
pub use model::{
    BoxFuture, ChatModel, Emit, Message, ModelMode, ModelReply, ModelSettings, Secret, StreamEvent,
    ToolCall, ToolDefinition, Usage,
};
pub use offline::OfflineModel;
pub use openai::OpenAiModel;
pub use workspace::{Area, FileInfo, FileText, MAX_FILE_BYTES, Workspace};

pub fn build_model(settings: &ModelSettings) -> Result<Arc<dyn ChatModel>, AgentError> {
    match settings.mode {
        ModelMode::Offline => Ok(Arc::new(OfflineModel)),
        ModelMode::Gateway | ModelMode::Direct => Ok(Arc::new(OpenAiModel::new(settings)?)),
    }
}
