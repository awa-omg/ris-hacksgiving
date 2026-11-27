use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Url;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionName;
use crate::error::AgentError;
use crate::model::{
    BoxFuture, ChatModel, Emit, Message, ModelMode, ModelReply, ModelSettings, Secret, StreamEvent,
    ToolCall, ToolDefinition, Usage,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_OUTPUT_TOKENS: u32 = 4_096;

#[derive(Debug, Clone)]
pub struct OpenAiModel {
    client: reqwest::Client,
    endpoint: Url,
    model: String,
    mode: ModelMode,
    api_key: Option<Secret>,
}

impl OpenAiModel {
    pub fn new(settings: &ModelSettings) -> Result<Self, AgentError> {
        if settings.mode == ModelMode::Offline {
            return Err(AgentError::Configuration(
                "offline mode has no model endpoint".to_owned(),
            ));
        }
        let base = settings.base_url.as_deref().ok_or_else(|| {
            AgentError::Configuration("RSI_MODEL_BASE_URL is required in this mode".to_owned())
        })?;
        let endpoint = endpoint_for(base)?;
        let api_key = match settings.mode {
            ModelMode::Direct => Some(settings.api_key.clone().ok_or_else(|| {
                AgentError::Configuration("RSI_MODEL_API_KEY is required in direct mode".to_owned())
            })?),
            _ => None,
        };
        let client = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| {
                AgentError::Configuration("the HTTP client could not be created".to_owned())
            })?;
        Ok(Self {
            client,
            endpoint,
            model: settings.name.clone(),
            mode: settings.mode,
            api_key,
        })
    }

    pub fn build_request(
        &self,
        messages: &[Message],
        tools: &[ToolDefinition],
    ) -> Result<reqwest::Request, AgentError> {
        self.build_request_with(messages, tools, false)
    }

    fn build_request_with(
        &self,
        messages: &[Message],
        tools: &[ToolDefinition],
        stream: bool,
    ) -> Result<reqwest::Request, AgentError> {
        let body = request_body(&self.model, messages, tools, stream);
        let mut builder = self.client.post(self.endpoint.clone()).json(&body);
        if let (ModelMode::Direct, Some(key)) = (self.mode, self.api_key.as_ref()) {
            builder = builder.bearer_auth(key.expose());
        }
        builder
            .build()
            .map_err(|_| AgentError::ModelUnavailable("the request could not be built".to_owned()))
    }
}

impl ChatModel for OpenAiModel {
    fn mode(&self) -> ModelMode {
        self.mode
    }

    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [ToolDefinition],
    ) -> BoxFuture<'a, Result<ModelReply, AgentError>> {
        Box::pin(async move {
            let request = self.build_request(messages, tools)?;
            let response = self
                .client
                .execute(request)
                .await
                .map_err(|error| transport_error(&error))?;
            let status = response.status();
            if !status.is_success() {
                return Err(AgentError::ModelUnavailable(format!(
                    "the provider responded HTTP {}",
                    status.as_u16()
                )));
            }
            let bytes = response
                .bytes()
                .await
                .map_err(|error| transport_error(&error))?;
            if bytes.len() > MAX_RESPONSE_BYTES {
                return Err(AgentError::ModelUnavailable(
                    "the response exceeds the size limit".to_owned(),
                ));
            }
            parse_reply(&bytes)
        })
    }

    #[allow(clippy::too_many_lines)]
    fn stream<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [ToolDefinition],
        emit: Emit,
    ) -> BoxFuture<'a, Result<ModelReply, AgentError>> {
        Box::pin(async move {
            let request = self.build_request_with(messages, tools, true)?;
            let response = self
                .client
                .execute(request)
                .await
                .map_err(|error| transport_error(&error))?;
            let status = response.status();
            if !status.is_success() {
                return Err(AgentError::ModelUnavailable(format!(
                    "the provider responded HTTP {}",
                    status.as_u16()
                )));
            }
            let content_type = response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            if !content_type.contains("text/event-stream") {
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|error| transport_error(&error))?;
                let reply = parse_reply(&bytes)?;
                if let Some(content) = reply.content.clone() {
                    emit(StreamEvent::Content(content));
                }
                return Ok(reply);
            }
            let mut stream = response.bytes_stream();
            let mut buffer = String::new();
            let mut content = String::new();
            let mut reasoning = String::new();
            let mut tool_calls: BTreeMap<usize, ToolAccum> = BTreeMap::new();
            let mut usage = None;
            let mut finished = false;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|error| transport_error(&error))?;
                buffer.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(index) = buffer.find('\n') {
                    let line = buffer[..index].trim_end_matches('\r').to_owned();
                    buffer.drain(..=index);
                    let Some(data) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let data = data.trim();
                    if data == "[DONE]" {
                        finished = true;
                        break;
                    }
                    if data.is_empty() {
                        continue;
                    }
                    let Ok(value) = serde_json::from_str::<Value>(data) else {
                        continue;
                    };
                    if let Some(usage_value) = value.get("usage").filter(|v| !v.is_null()) {
                        usage = parse_usage(usage_value);
                    }
                    let Some(choice) = value.pointer("/choices/0") else {
                        continue;
                    };
                    if let Some(delta) = choice.get("delta") {
                        if let Some(piece) = delta.get("reasoning").and_then(Value::as_str) {
                            let piece = clean_model_text(piece);
                            if !piece.is_empty() {
                                reasoning.push_str(&piece);
                                emit(StreamEvent::Reasoning(piece));
                            }
                        }
                        if let Some(piece) = delta.get("content").and_then(Value::as_str) {
                            let piece = clean_model_text(piece);
                            if !piece.is_empty() {
                                content.push_str(&piece);
                                emit(StreamEvent::Content(piece));
                            }
                        }
                        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                            for call in calls {
                                let index = call
                                    .get("index")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0)
                                    .try_into()
                                    .unwrap_or(0);
                                let accumulator = tool_calls.entry(index).or_default();
                                if let Some(id) = call.get("id").and_then(Value::as_str) {
                                    accumulator.id.clear();
                                    accumulator.id.push_str(id);
                                }
                                if let Some(name) =
                                    call.pointer("/function/name").and_then(Value::as_str)
                                {
                                    accumulator.name.push_str(name);
                                }
                                if let Some(arguments) =
                                    call.pointer("/function/arguments").and_then(Value::as_str)
                                {
                                    accumulator.arguments.push_str(arguments);
                                }
                            }
                        }
                    }
                    if choice
                        .get("finish_reason")
                        .and_then(Value::as_str)
                        .is_some()
                    {
                        finished = true;
                    }
                }
                if finished {
                    break;
                }
            }
            let calls = tool_calls
                .into_values()
                .filter(|call| !call.name.is_empty())
                .map(|call| {
                    let name = ActionName::from_tool(&call.name)
                        .map_or(call.name.clone(), |action| action.api_name().to_owned());
                    ToolCall {
                        id: call.id,
                        name,
                        arguments: serde_json::from_str(&call.arguments).unwrap_or(Value::Null),
                    }
                })
                .collect();
            Ok(ModelReply {
                content: (!content.is_empty()).then_some(content),
                tool_calls: calls,
                usage,
            })
        })
    }
}

#[derive(Debug, Default)]
struct ToolAccum {
    id: String,
    name: String,
    arguments: String,
}

fn clean_model_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut bad = false;
    for character in text.chars() {
        if character == '\u{FFFD}' {
            if !bad {
                out.push('-');
                bad = true;
            }
        } else {
            out.push(character);
            bad = false;
        }
    }
    out
}

fn parse_usage(value: &Value) -> Option<Usage> {
    Some(Usage {
        prompt_tokens: value.get("prompt_tokens")?.as_u64()?,
        completion_tokens: value.get("completion_tokens")?.as_u64()?,
    })
}

fn transport_error(error: &reqwest::Error) -> AgentError {
    if error.is_timeout() {
        AgentError::ModelUnavailable("request timed out".to_owned())
    } else {
        AgentError::ModelUnavailable("connection failure".to_owned())
    }
}

fn endpoint_for(base: &str) -> Result<Url, AgentError> {
    let invalid = || AgentError::Configuration("RSI_MODEL_BASE_URL is not a valid URL".to_owned());
    let mut url = Url::parse(base).map_err(|_| invalid())?;
    let secure = url.scheme() == "https";
    let loopback = url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(secure || loopback) {
        return Err(AgentError::Configuration(
            "RSI_MODEL_BASE_URL must use https".to_owned(),
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(invalid());
    }
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url.join("chat/completions").map_err(|_| invalid())
}

fn request_body(
    model: &str,
    messages: &[Message],
    tools: &[ToolDefinition],
    stream: bool,
) -> Value {
    let mut body = json!({
        "model": model,
        "messages": messages.iter().map(wire_message).collect::<Vec<Value>>(),
        "temperature": 0,
        "max_tokens": MAX_OUTPUT_TOKENS,
        "stream": stream,
    });
    if stream {
        if let Some(object) = body.as_object_mut() {
            object.insert("stream_options".to_owned(), json!({"include_usage": true}));
        }
    }
    if !tools.is_empty() {
        if let Some(object) = body.as_object_mut() {
            object.insert(
                "tools".to_owned(),
                Value::Array(tools.iter().map(wire_tool).collect()),
            );
            object.insert("tool_choice".to_owned(), json!("auto"));
        }
    }
    body
}

fn wire_message(message: &Message) -> Value {
    match message {
        Message::System(content) => json!({"role": "system", "content": content}),
        Message::User(content) => json!({"role": "user", "content": content}),
        Message::UserWithAttachments { text, images } => {
            if images.is_empty() {
                return json!({"role": "user", "content": text});
            }
            let mut parts = vec![json!({"type": "text", "text": text})];
            for image in images {
                parts.push(json!({"type": "image_url", "image_url": {"url": image}}));
            }
            json!({"role": "user", "content": parts})
        }
        Message::Assistant {
            content,
            tool_calls,
        } => {
            let mut value = json!({"role": "assistant", "content": content});
            if !tool_calls.is_empty() {
                if let Some(object) = value.as_object_mut() {
                    object.insert(
                        "tool_calls".to_owned(),
                        Value::Array(tool_calls.iter().map(wire_tool_call).collect()),
                    );
                }
            }
            value
        }
        Message::Tool { call_id, content } => {
            json!({"role": "tool", "tool_call_id": call_id, "content": content})
        }
    }
}

fn wire_tool_call(call: &ToolCall) -> Value {
    let name = ActionName::from_api(&call.name)
        .map_or_else(|| call.name.clone(), |action| action.tool_name().to_owned());
    json!({
        "id": call.id,
        "type": "function",
        "function": {"name": name, "arguments": call.arguments.to_string()}
    })
}

fn wire_tool(tool: &ToolDefinition) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.parameters
        }
    })
}

#[derive(Deserialize)]
struct WireResponse {
    choices: Vec<WireChoice>,
    usage: Option<WireUsage>,
}

#[derive(Deserialize)]
struct WireChoice {
    message: WireMessage,
}

#[derive(Deserialize)]
struct WireMessage {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<WireToolCall>,
}

#[derive(Deserialize)]
struct WireToolCall {
    id: String,
    function: WireFunction,
}

#[derive(Deserialize)]
struct WireFunction {
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct WireUsage {
    prompt_tokens: u64,
    completion_tokens: u64,
}

fn parse_reply(bytes: &[u8]) -> Result<ModelReply, AgentError> {
    let invalid = || AgentError::ModelUnavailable("invalid provider response".to_owned());
    let wire: WireResponse = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let choice = wire.choices.into_iter().next().ok_or_else(invalid)?;
    let tool_calls = choice
        .message
        .tool_calls
        .into_iter()
        .map(|call| {
            let name = ActionName::from_tool(&call.function.name)
                .map_or(call.function.name.clone(), |action| {
                    action.api_name().to_owned()
                });
            ToolCall {
                id: call.id,
                name,
                arguments: serde_json::from_str(&call.function.arguments).unwrap_or(Value::Null),
            }
        })
        .collect();
    Ok(ModelReply {
        content: choice
            .message
            .content
            .map(|content| clean_model_text(&content)),
        tool_calls,
        usage: wire.usage.map(|usage| Usage {
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::AUTHORIZATION;

    fn settings(mode: ModelMode, key: Option<&str>) -> ModelSettings {
        ModelSettings {
            mode,
            base_url: Some(concat!("https", ":/", "/gateway.example/v1").to_owned()),
            name: "glm-5.3-flash".to_owned(),
            api_key: key.map(|value| Secret::new(value.to_owned())),
        }
    }

    #[test]
    fn gateway_mode_never_sends_an_authorization_header() -> Result<(), AgentError> {
        let model = OpenAiModel::new(&settings(ModelMode::Gateway, Some("unused-key")))?;
        let request = model.build_request(&[Message::User("hola".to_owned())], &[])?;
        assert!(!request.headers().contains_key(AUTHORIZATION));
        assert_eq!(
            request.url().as_str(),
            concat!("https", ":/", "/gateway.example/v1/chat/completions")
        );
        Ok(())
    }

    #[test]
    fn direct_mode_sends_a_bearer_token() -> Result<(), AgentError> {
        let model = OpenAiModel::new(&settings(ModelMode::Direct, Some("test-key")))?;
        let request = model.build_request(&[Message::User("hola".to_owned())], &[])?;
        let header = request
            .headers()
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        assert_eq!(header, Some("Bearer test-key"));
        Ok(())
    }

    #[test]
    fn direct_mode_requires_a_key_and_https() {
        assert!(OpenAiModel::new(&settings(ModelMode::Direct, None)).is_err());
        let plain = ModelSettings {
            base_url: Some(concat!("http", ":/", "/gateway.example/v1").to_owned()),
            ..settings(ModelMode::Gateway, None)
        };
        assert!(OpenAiModel::new(&plain).is_err());
    }

    #[test]
    fn secrets_never_print() {
        let secret = Secret::new("very-secret".to_owned());
        assert!(!format!("{secret:?}").contains("very-secret"));
    }

    #[test]
    fn replies_map_tool_names_back_to_api_names() -> Result<(), AgentError> {
        let body = json!({
            "choices": [{"message": {"content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "files_list", "arguments": "{\"area\":\"inbox\"}"}}
            ]}}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        });
        let reply = parse_reply(body.to_string().as_bytes())?;
        assert_eq!(
            reply.tool_calls.first().map(|call| call.name.as_str()),
            Some("files.list")
        );
        assert_eq!(
            reply.usage,
            Some(Usage {
                prompt_tokens: 10,
                completion_tokens: 5
            })
        );
        Ok(())
    }
}
