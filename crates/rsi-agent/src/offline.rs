use serde_json::{Value, json};

use crate::error::AgentError;
use crate::model::{
    BoxFuture, ChatModel, Message, ModelMode, ModelReply, ToolCall, ToolDefinition,
};

const HELP: &str = "I did not understand the command. I can: \"list files\", \"read <name>\", \"save a note: <text>\", or \"search <text>\".";

#[derive(Debug, Clone, Copy, Default)]
pub struct OfflineModel;

impl ChatModel for OfflineModel {
    fn mode(&self) -> ModelMode {
        ModelMode::Offline
    }

    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        _tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, Result<ModelReply, AgentError>> {
        Box::pin(async move { Ok(respond(messages)) })
    }
}

pub fn respond(messages: &[Message]) -> ModelReply {
    let Some(last_user) = messages
        .iter()
        .rposition(|message| matches!(message, Message::User(_)))
    else {
        return text(HELP);
    };
    let user_text = match messages.get(last_user) {
        Some(Message::User(content)) => content.as_str(),
        _ => "",
    };
    let turn = messages.get(last_user + 1..).unwrap_or_default();
    let batch = last_batch(turn);
    if !batch.is_empty() {
        if let Some(retry) = outbox_retry(turn) {
            return ModelReply {
                content: None,
                tool_calls: vec![retry],
                usage: None,
            };
        }
        let summaries: Vec<String> = batch.iter().map(|content| summary_of(content)).collect();
        return text(&summaries.join("\n"));
    }
    match parse(user_text) {
        Some(calls) => ModelReply {
            content: None,
            tool_calls: calls,
            usage: None,
        },
        None => text(HELP),
    }
}

fn text(content: &str) -> ModelReply {
    ModelReply {
        content: Some(content.to_owned()),
        tool_calls: Vec::new(),
        usage: None,
    }
}

fn last_batch(turn: &[Message]) -> Vec<&str> {
    let start = turn
        .iter()
        .rposition(|message| matches!(message, Message::Assistant { .. }))
        .map_or(0, |index| index + 1);
    turn.iter()
        .skip(start)
        .filter_map(|message| match message {
            Message::Tool { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect()
}

fn outbox_retry(turn: &[Message]) -> Option<ToolCall> {
    let Some(Message::Assistant { tool_calls, .. }) = turn
        .iter()
        .rev()
        .find(|message| matches!(message, Message::Assistant { .. }))
    else {
        return None;
    };
    let [call] = tool_calls.as_slice() else {
        return None;
    };
    let inbox_read =
        call.name == "files.read" && call.arguments.get("area") == Some(&json!("inbox"));
    let failed = turn.iter().rev().find_map(|message| match message {
        Message::Tool { call_id, content } if *call_id == call.id => Some(content.as_str()),
        _ => None,
    });
    let failed = failed.is_some_and(|content| {
        serde_json::from_str::<Value>(content)
            .ok()
            .and_then(|value| value.get("ok").and_then(Value::as_bool))
            == Some(false)
    });
    if !(inbox_read && failed) {
        return None;
    }
    let name = call.arguments.get("name").cloned().unwrap_or(Value::Null);
    Some(ToolCall {
        id: "offline-retry".to_owned(),
        name: "files.read".to_owned(),
        arguments: json!({"area": "outbox", "name": name}),
    })
}

fn summary_of(content: &str) -> String {
    serde_json::from_str::<Value>(content)
        .ok()
        .and_then(|value| {
            value
                .get("summary")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| content.to_owned())
}

fn parse(message: &str) -> Option<Vec<ToolCall>> {
    let trimmed = message.trim();
    if strip_prefix_ci(trimmed, "list files").is_some() {
        return Some(vec![
            call(1, "files.list", json!({"area": "inbox"})),
            call(2, "files.list", json!({"area": "outbox"})),
        ]);
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "read ") {
        let name = rest.trim();
        if !name.is_empty() {
            return Some(vec![call(
                1,
                "files.read",
                json!({"area": "inbox", "name": name}),
            )]);
        }
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "save a note:") {
        let body = rest.trim();
        if !body.is_empty() {
            return Some(vec![call(1, "memory.save", json!({"text": body}))]);
        }
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "search ") {
        let query = rest.trim();
        if !query.is_empty() {
            return Some(vec![call(1, "memory.search", json!({"query": query}))]);
        }
    }
    None
}

fn call(index: u32, name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        id: format!("offline-{index}"),
        name: name.to_owned(),
        arguments,
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> Message {
        Message::User(text.to_owned())
    }

    #[test]
    fn list_command_asks_for_both_areas() {
        let reply = respond(&[user("list files")]);
        let names: Vec<&str> = reply
            .tool_calls
            .iter()
            .map(|call| call.name.as_str())
            .collect();
        assert_eq!(names, vec!["files.list", "files.list"]);
        assert_eq!(
            reply.tool_calls.first().map(|call| call.arguments.clone()),
            Some(json!({"area": "inbox"}))
        );
    }

    #[test]
    fn note_keeps_the_original_text() {
        let reply = respond(&[user("save a note: review the May total")]);
        let call = reply.tool_calls.first();
        assert_eq!(
            call.map(|call| call.arguments.clone()),
            Some(json!({"text": "review the May total"}))
        );
    }

    #[test]
    fn unknown_orders_get_the_help_text() {
        let reply = respond(&[user("make me a coffee")]);
        assert!(reply.tool_calls.is_empty());
        assert!(
            reply
                .content
                .is_some_and(|content| content.contains("list files"))
        );
    }

    #[test]
    fn tool_results_are_summarized_for_the_user() {
        let messages = vec![
            user("list files"),
            Message::Assistant {
                content: None,
                tool_calls: vec![call(1, "files.list", json!({"area": "inbox"}))],
            },
            Message::Tool {
                call_id: "offline-1".to_owned(),
                content: json!({"ok": true, "summary": "inbox: 2 file(s)"}).to_string(),
            },
        ];
        let reply = respond(&messages);
        assert_eq!(reply.content.as_deref(), Some("inbox: 2 file(s)"));
    }

    #[test]
    fn a_failed_inbox_read_is_retried_in_the_outbox() {
        let messages = vec![
            user("read summary.txt"),
            Message::Assistant {
                content: None,
                tool_calls: vec![call(
                    1,
                    "files.read",
                    json!({"area": "inbox", "name": "resumen.txt"}),
                )],
            },
            Message::Tool {
                call_id: "offline-1".to_owned(),
                content: json!({"ok": false, "summary": "file not found"}).to_string(),
            },
        ];
        let reply = respond(&messages);
        let retry = reply.tool_calls.first();
        assert_eq!(
            retry.map(|call| call.arguments.clone()),
            Some(json!({"area": "outbox", "name": "resumen.txt"}))
        );
    }
}
