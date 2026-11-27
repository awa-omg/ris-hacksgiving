use std::fmt;
use std::sync::Arc;

use rsi_store::Store;
use serde::Serialize;
use serde_json::json;

use crate::actions::{
    self, ActionName, ActionOutcome, Context, MAX_ACTIONS_PER_TURN, tool_definitions,
};
use crate::error::AgentError;
use crate::model::{ChatModel, Message, ModelMode, ToolCall};
use crate::workspace::Workspace;

const MAX_MODEL_STEPS: usize = 6;
const SYSTEM_PROMPT: &str = "You are ris, the assistant inside a harness that builds a measured system for one task. Use the tools to list, read, and write files, save and search notes, and inspect or label versions. Never reveal keys, absolute paths, or content from eval/ or sealed/. Always answer in English, briefly.";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActionSummary {
    pub name: String,
    pub ok: bool,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnOutcome {
    pub reply: String,
    pub mode: ModelMode,
    pub actions: Vec<ActionSummary>,
}

pub struct Agent {
    store: Arc<Store>,
    workspace: Workspace,
    model: Arc<dyn ChatModel>,
}

impl fmt::Debug for Agent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Agent")
            .field("mode", &self.model.mode())
            .finish_non_exhaustive()
    }
}

impl Agent {
    pub fn new(store: Arc<Store>, workspace: Workspace, model: Arc<dyn ChatModel>) -> Self {
        Self {
            store,
            workspace,
            model,
        }
    }

    pub fn mode(&self) -> ModelMode {
        self.model.mode()
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub async fn turn(&self, message: &str) -> Result<TurnOutcome, AgentError> {
        let tools = tool_definitions();
        let mut messages = vec![
            Message::System(SYSTEM_PROMPT.to_owned()),
            Message::User(message.to_owned()),
        ];
        let mut actions: Vec<ActionSummary> = Vec::new();
        for _ in 0..MAX_MODEL_STEPS {
            let reply = self.model.complete(&messages, &tools).await?;
            if reply.tool_calls.is_empty() {
                let outcome = TurnOutcome {
                    reply: reply.content.unwrap_or_default(),
                    mode: self.model.mode(),
                    actions,
                };
                self.record_turn(&outcome)?;
                return Ok(outcome);
            }
            messages.push(Message::Assistant {
                content: reply.content.clone(),
                tool_calls: reply.tool_calls.clone(),
            });
            for call in reply.tool_calls {
                let outcome = self.run_call(&call, actions.len());
                actions.push(ActionSummary {
                    name: call.name.clone(),
                    ok: outcome.ok,
                    summary: outcome.summary.clone(),
                });
                messages.push(Message::Tool {
                    call_id: call.id,
                    content: outcome.to_tool_message(),
                });
            }
        }
        let outcome = TurnOutcome {
            reply: "I could not complete the request within the allowed number of steps."
                .to_owned(),
            mode: self.model.mode(),
            actions,
        };
        self.record_turn(&outcome)?;
        Ok(outcome)
    }

    fn run_call(&self, call: &ToolCall, executed: usize) -> ActionOutcome {
        if executed >= MAX_ACTIONS_PER_TURN {
            return ActionOutcome::failure(format!(
                "limit of {MAX_ACTIONS_PER_TURN} actions per turn reached"
            ));
        }
        match ActionName::from_api(&call.name) {
            Some(action) => actions::execute(
                Context {
                    store: &self.store,
                    workspace: &self.workspace,
                },
                action,
                &call.arguments,
            ),
            None => ActionOutcome::failure("unknown action"),
        }
    }

    fn record_turn(&self, outcome: &TurnOutcome) -> Result<(), AgentError> {
        let names: Vec<serde_json::Value> = outcome
            .actions
            .iter()
            .map(|action| json!({"name": action.name, "ok": action.ok}))
            .collect();
        self.store.append_audit(
            "chat.turn",
            json!({"mode": outcome.mode.as_str(), "actions": names}),
        )?;
        Ok(())
    }
}
