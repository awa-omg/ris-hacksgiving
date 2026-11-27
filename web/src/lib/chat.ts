const BASE = process.env.NEXT_PUBLIC_RSI_API ?? "";

export type ToolCallView = {
  id: string;
  name: string;
  arguments: unknown;
};

export type StoredMessage = {
  role: "user" | "assistant" | "tool";
  content: string;
  reasoning?: string | null;
  tool_calls?: ToolCallView[];
  tool_call_id?: string | null;
};

export type ChatSession = {
  id: string;
  title: string;
  created_at: string;
  updated_at: string;
  model: string;
  messages: StoredMessage[];
};

export type SessionSummary = {
  id: string;
  title: string;
  updated_at: string;
  messages: number;
};

export type AttachmentInput = {
  name: string;
  mime: string;
  data: string;
};

export type Usage = {
  prompt_tokens: number;
  completion_tokens: number;
};

export type StreamEvent =
  | { type: "session"; id: string; title: string }
  | { type: "reasoning"; delta: string }
  | { type: "content"; delta: string }
  | { type: "tool_call"; id: string; name: string; arguments: unknown }
  | {
      type: "tool_result";
      id: string;
      name: string;
      ok: boolean;
      summary: string;
      data: unknown;
    }
  | { type: "run"; id: string; status: string }
  | { type: "done"; reply: string; usage: Usage }
  | { type: "error"; code: string; message: string };

export type ToolOutcome = {
  ok: boolean;
  summary: string;
  data: unknown;
};

export type UiTool = ToolCallView & { result?: ToolOutcome };

export type UiMessage = {
  id: string;
  role: "user" | "assistant";
  content: string;
  reasoning: string;
  tools: UiTool[];
  runs: string[];
  usage?: Usage;
  streaming: boolean;
};

async function readError(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as { error?: { message?: string } };
    return body.error?.message ?? `HTTP ${response.status}`;
  } catch {
    return `HTTP ${response.status}`;
  }
}

async function getJson<T>(path: string): Promise<T> {
  const response = await fetch(`${BASE}${path}`, {
    headers: { accept: "application/json" },
    cache: "no-store",
  });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as T;
}

export async function listSessions(): Promise<SessionSummary[]> {
  const data = await getJson<{ items: SessionSummary[] }>("/api/chat/sessions");
  return data.items;
}

export async function getSession(id: string): Promise<ChatSession> {
  return getJson<ChatSession>(`/api/chat/sessions/${encodeURIComponent(id)}`);
}

export async function renameSession(id: string, title: string): Promise<void> {
  const response = await fetch(`${BASE}/api/chat/sessions/${encodeURIComponent(id)}`, {
    method: "PATCH",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ title }),
  });
  if (!response.ok) throw new Error(await readError(response));
}

export async function deleteSession(id: string): Promise<void> {
  const response = await fetch(`${BASE}/api/chat/sessions/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
  if (!response.ok) throw new Error(await readError(response));
}

export async function streamChat(
  body: {
    message: string;
    session_id?: string | null;
    attachments: AttachmentInput[];
  },
  onEvent: (event: StreamEvent) => void,
  signal: AbortSignal,
): Promise<void> {
  const response = await fetch(`${BASE}/api/chat/stream`, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "text/event-stream" },
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok || response.body === null) {
    throw new Error(await readError(response));
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let boundary = buffer.indexOf("\n\n");
    while (boundary >= 0) {
      const chunk = buffer.slice(0, boundary);
      buffer = buffer.slice(boundary + 2);
      for (const line of chunk.split("\n")) {
        const trimmed = line.trimStart();
        if (!trimmed.startsWith("data:")) continue;
        const payload = trimmed.slice(5).trim();
        if (payload.length === 0) continue;
        try {
          onEvent(JSON.parse(payload) as StreamEvent);
        } catch {
          continue;
        }
      }
      boundary = buffer.indexOf("\n\n");
    }
  }
}

export function toUiMessages(session: ChatSession): UiMessage[] {
  const results = new Map<string, ToolOutcome>();
  for (const message of session.messages) {
    if (message.role !== "tool" || !message.tool_call_id) continue;
    try {
      const parsed = JSON.parse(message.content) as ToolOutcome;
      results.set(message.tool_call_id, parsed);
    } catch {
      results.set(message.tool_call_id, {
        ok: false,
        summary: "tool output could not be parsed",
        data: null,
      });
    }
  }
  const out: UiMessage[] = [];
  for (const message of session.messages) {
    if (message.role === "tool") continue;
    if (message.role === "user") {
      out.push({
        id: `u-${out.length}`,
        role: "user",
        content: message.content,
        reasoning: "",
        tools: [],
        runs: [],
        streaming: false,
      });
      continue;
    }
    const tools = (message.tool_calls ?? []).map((call) => ({
      ...call,
      result: results.get(call.id),
    }));
    const runs = tools
      .filter((tool) => tool.name === "rsi_start_run")
      .map((tool) => {
        const data = tool.result?.data as { id?: string } | undefined;
        return data?.id;
      })
      .filter((id): id is string => typeof id === "string");
    out.push({
      id: `a-${out.length}`,
      role: "assistant",
      content: message.content,
      reasoning: message.reasoning ?? "",
      tools,
      runs,
      streaming: false,
    });
  }
  return out;
}
