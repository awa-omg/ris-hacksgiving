"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

import { RunLedger } from "@/components/run-ledger";
import {
  deleteSession,
  getSession,
  listSessions,
  renameSession,
  streamChat,
  toUiMessages,
  type AttachmentInput,
  type SessionSummary,
  type UiMessage,
  type UiTool,
} from "@/lib/chat";
import { getOverview, getRun, type Run } from "@/lib/rsi";
import { cleanText, count, modelLabel, time } from "@/lib/ui";

const SUGGESTIONS = [
  "What is the active method and how well does it score?",
  "Start a 6-round run with 8 candidates.",
  "Verify the audit chain.",
  "Search the web for the latest self-evolving harness papers.",
  "Ask the decision model how urgent a payout failure is.",
  "What task is active and which fields does it extract?",
];

function Markdown({ text }: { text: string }) {
  return (
    <div className="md">
      <ReactMarkdown
        remarkPlugins={[remarkGfm]}
        components={{
          a: ({ href, children }) => (
            <a href={href} target="_blank" rel="noreferrer">
              {children}
            </a>
          ),
        }}
      >
        {cleanText(text)}
      </ReactMarkdown>
    </div>
  );
}

function RunPeek({ id }: { id: string }) {
  const [run, setRun] = useState<Run | null>(null);

  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const load = async () => {
      try {
        const data = await getRun(id);
        if (!alive) return;
        setRun(data);
        if (data.status === "queued" || data.status === "running") {
          timer = window.setTimeout(load, 1500);
        }
      } catch {
        if (alive) setRun(null);
      }
    };
    void load();
    return () => {
      alive = false;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [id]);

  return (
    <details className="reasoning" open>
      <summary>
        Run {id} {run ? `· ${run.status}` : ""}
      </summary>
      <div style={{ marginTop: 8 }}>
        {run ? <RunLedger run={run} compact /> : <p className="muted">Reading the run…</p>}
        <Link className="btn btn-ghost btn-small" href={`/runs/?id=${encodeURIComponent(id)}`} style={{ marginTop: 8 }}>
          Open run
        </Link>
      </div>
    </details>
  );
}

function ToolRow({ tool, active, onSelect }: { tool: UiTool; active: boolean; onSelect: () => void }) {
  const failed = tool.result?.ok === false;
  return (
    <button type="button" className={`tool-row${active ? " active" : ""}`} onClick={onSelect}>
      <span className="name">{tool.name}</span>{" "}
      <span className={`chip ${tool.result ? (failed ? "chip-bad" : "chip-ok") : ""}`}>
        {tool.result ? (failed ? "failed" : "ok") : "running"}
      </span>
      {tool.result && <span className="sum">{tool.result.summary}</span>}
    </button>
  );
}

async function readBase64(file: File): Promise<string> {
  const buffer = await file.arrayBuffer();
  let binary = "";
  const bytes = new Uint8Array(buffer);
  for (let index = 0; index < bytes.length; index += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  return btoa(binary);
}

export function ChatView() {
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [messages, setMessages] = useState<UiMessage[]>([]);
  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState<AttachmentInput[]>([]);
  const [streaming, setStreaming] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [model, setModel] = useState("");
  const [selected, setSelected] = useState<UiTool | null>(null);
  const [fileError, setFileError] = useState<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const counterRef = useRef(0);
  const turnsRef = useRef<HTMLDivElement | null>(null);
  const bottomRef = useRef<HTMLDivElement | null>(null);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const refreshSessions = useCallback(async () => {
    try {
      setSessions(await listSessions());
    } catch {
      setError("Could not read the thread list.");
    }
  }, []);

  const openSession = useCallback(async (id: string) => {
    setLoading(true);
    setError(null);
    setSelected(null);
    try {
      const session = await getSession(id);
      setMessages(toUiMessages(session));
      setActiveId(id);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not read the thread.");
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let alive = true;
    const load = async () => {
      try {
        const [items, overview] = await Promise.all([listSessions(), getOverview()]);
        if (!alive) return;
        setSessions(items);
        setModel(overview.health.model.name);
        const first = items[0];
        if (first !== undefined) void openSession(first.id);
      } catch (cause) {
        if (alive) setError(cause instanceof Error ? cause.message : "Could not start the chat.");
      }
    };
    void load();
    return () => {
      alive = false;
      abortRef.current?.abort();
    };
  }, [openSession]);

  useEffect(() => {
    const element = turnsRef.current;
    if (element === null) return;
    const distance = element.scrollHeight - element.scrollTop - element.clientHeight;
    if (distance < 180 || streaming) bottomRef.current?.scrollIntoView({ block: "end" });
  }, [messages, streaming]);

  const updateLive = (update: (message: UiMessage) => UiMessage) => {
    setMessages((previous) => {
      const next = [...previous];
      for (let index = next.length - 1; index >= 0; index -= 1) {
        const current = next[index];
        if (current !== undefined && current.role === "assistant" && current.streaming) {
          next[index] = update(current);
          break;
        }
      }
      return next;
    });
  };

  const send = async (value?: string) => {
    const text = (value ?? draft).trim();
    if (text.length === 0 || streaming) return;
    setDraft("");
    const pending = attachments;
    setAttachments([]);
    setError(null);
    counterRef.current += 1;
    const stamp = counterRef.current;
    const user: UiMessage = { id: `u-${stamp}`, role: "user", content: text, reasoning: "", tools: [], runs: [], streaming: false };
    const assistant: UiMessage = {
      id: `a-${stamp}`,
      role: "assistant",
      content: "",
      reasoning: "",
      tools: [],
      runs: [],
      streaming: true,
    };
    setMessages((previous) => [...previous, user, assistant]);
    setStreaming(true);
    const controller = new AbortController();
    abortRef.current = controller;
    try {
      await streamChat(
        { message: text, session_id: activeId, attachments: pending },
        (event) => {
          if (event.type === "session") {
            setActiveId(event.id);
          } else if (event.type === "reasoning") {
            updateLive((message) => ({ ...message, reasoning: message.reasoning + event.delta }));
          } else if (event.type === "content") {
            updateLive((message) => ({ ...message, content: message.content + event.delta }));
          } else if (event.type === "tool_call") {
            updateLive((message) => ({
              ...message,
              tools: [...message.tools, { id: event.id, name: event.name, arguments: event.arguments }],
            }));
          } else if (event.type === "tool_result") {
            updateLive((message) => ({
              ...message,
              tools: message.tools.map((tool) =>
                tool.id === event.id ? { ...tool, result: { ok: event.ok, summary: event.summary, data: event.data } } : tool,
              ),
            }));
          } else if (event.type === "run") {
            updateLive((message) => ({
              ...message,
              runs: message.runs.includes(event.id) ? message.runs : [...message.runs, event.id],
            }));
          } else if (event.type === "done") {
            updateLive((message) => ({
              ...message,
              content: message.content.length > 0 ? message.content : event.reply,
              usage: event.usage,
              streaming: false,
            }));
          } else if (event.type === "error") {
            setError(event.message);
            updateLive((message) => ({ ...message, streaming: false }));
          }
        },
        controller.signal,
      );
    } catch (cause) {
      if (!(cause instanceof DOMException && cause.name === "AbortError")) {
        setError(cause instanceof Error ? cause.message : "The message failed.");
      }
    } finally {
      setStreaming(false);
      abortRef.current = null;
      updateLive((message) => ({ ...message, streaming: false }));
      void refreshSessions();
    }
  };

  const newThread = () => {
    abortRef.current?.abort();
    setActiveId(null);
    setMessages([]);
    setSelected(null);
    setDraft("");
    setAttachments([]);
    setError(null);
  };

  const removeThread = async () => {
    if (activeId === null || !window.confirm("Delete this thread?")) return;
    try {
      await deleteSession(activeId);
      setActiveId(null);
      setMessages([]);
      setSelected(null);
      await refreshSessions();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not delete the thread.");
    }
  };

  const renameThread = async () => {
    if (activeId === null) return;
    const current = sessions.find((session) => session.id === activeId)?.title ?? "Thread";
    const title = window.prompt("Thread title", current);
    if (title === null) return;
    try {
      await renameSession(activeId, title.trim());
      await refreshSessions();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not rename the thread.");
    }
  };

  const addFiles = async (files: FileList | null) => {
    if (files === null) return;
    setFileError(null);
    const next = [...attachments];
    for (const file of Array.from(files)) {
      if (next.length >= 4) {
        setFileError("At most 4 attachments.");
        break;
      }
      if (file.size > 4 * 1024 * 1024) {
        setFileError(`${file.name} is larger than 4 MB.`);
        continue;
      }
      next.push({ name: file.name, mime: file.type || "application/octet-stream", data: await readBase64(file) });
    }
    setAttachments(next);
    if (fileRef.current) fileRef.current.value = "";
  };

  const lastAssistant = [...messages].reverse().find((message) => message.role === "assistant" && message.usage);
  const activeSession = sessions.find((session) => session.id === activeId) ?? null;

  return (
    <section className="page" style={{ gap: 0 }}>
      <div className="chat">
        <aside className="chat-sessions" aria-label="Threads">
          <div className="chat-sessions-head">
            <h2>Threads</h2>
            <button type="button" className="btn btn-ghost btn-small" onClick={newThread}>
              New
            </button>
          </div>
          {sessions.length === 0 && <p className="muted panel-body">No threads yet.</p>}
          {sessions.map((session) => (
            <button
              type="button"
              key={session.id}
              className={`session${session.id === activeId ? " active" : ""}`}
              onClick={() => void openSession(session.id)}
            >
              <strong>{session.title}</strong>
              <span>
                {time(session.updated_at)} · {count(session.messages)} messages
              </span>
            </button>
          ))}
        </aside>

        <div className="chat-thread">
          <div className="chat-bar">
            <span className="chat-title">{activeSession?.title ?? "New thread"}</span>
            <span className="mono">{model ? modelLabel(model) : "—"}</span>
            {activeId !== null && (
              <span style={{ display: "flex", gap: 8 }}>
                <button type="button" className="rail-theme" onClick={() => void renameThread()}>
                  Rename
                </button>
                <button type="button" className="rail-theme" onClick={() => void removeThread()}>
                  Delete
                </button>
              </span>
            )}
          </div>

          {error !== null && <div className="note note-bad" style={{ margin: 12 }}>{error}</div>}

          <div className="turns" ref={turnsRef} aria-live="polite">
            {loading && <p className="status-line">Reading the thread…</p>}
            {!loading && messages.length === 0 && (
              <div className="chat-empty">
                <p className="kicker">02 / chat</p>
                <h1 className="display display-small">Ask the harness.</h1>
                <p className="lede">
                  Inspect versions, verify the chain, search the web, ask the decision model, or start a measured run.
                </p>
                <ul className="suggestions">
                  {SUGGESTIONS.map((suggestion) => (
                    <li key={suggestion}>
                      <button type="button" className="suggestion" onClick={() => void send(suggestion)}>
                        {suggestion}
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            {messages.map((message, index) => (
              <article className={`turn${message.role === "user" ? " turn-user" : ""}`} key={message.id}>
                <div className="turn-meta">
                  <span>{String(index + 1).padStart(2, "0")}</span>
                  <span>{message.role === "user" ? "you" : "ris"}</span>
                  {message.streaming && <span>streaming</span>}
                </div>
                {message.role === "assistant" && message.reasoning.length > 0 && (
                  <details className="reasoning" open={message.streaming && message.content.length === 0}>
                    <summary>Trace</summary>
                    <div className="reasoning-body">{cleanText(message.reasoning)}</div>
                  </details>
                )}
                {message.tools.length > 0 && (
                  <div style={{ marginBottom: 10 }}>
                    {message.tools.map((tool) => (
                      <ToolRow
                        key={tool.id}
                        tool={tool}
                        active={selected?.id === tool.id}
                        onSelect={() => setSelected(tool)}
                      />
                    ))}
                  </div>
                )}
                {message.runs.map((id) => (
                  <RunPeek key={id} id={id} />
                ))}
                <div className="turn-body">
                  {message.role === "user" ? (
                    message.content
                  ) : (
                    <>
                      {message.content.length > 0 && <Markdown text={message.content} />}
                      {message.streaming && <span className="stream-mark">▍</span>}
                    </>
                  )}
                </div>
                {message.usage && (
                  <p className="usage">
                    {count(message.usage.prompt_tokens)} prompt · {count(message.usage.completion_tokens)} completion
                  </p>
                )}
              </article>
            ))}
            <div ref={bottomRef} />
          </div>

          <form
            className="composer-chat"
            onSubmit={(event) => {
              event.preventDefault();
              if (streaming) abortRef.current?.abort();
              else void send();
            }}
          >
            {attachments.length > 0 && (
              <div className="attachment-row">
                {attachments.map((attachment) => (
                  <span className="attachment" key={attachment.name}>
                    {attachment.name}
                    <button
                      type="button"
                      className="rail-theme"
                      aria-label={`Remove ${attachment.name}`}
                      onClick={() => setAttachments(attachments.filter((item) => item.name !== attachment.name))}
                    >
                      x
                    </button>
                  </span>
                ))}
              </div>
            )}
            {fileError !== null && <p className="note note-bad">{fileError}</p>}
            <label className="visually-hidden" htmlFor="chat-message">
              Message for ris
            </label>
            <textarea
              id="chat-message"
              value={draft}
              rows={2}
              placeholder="Ask ris to inspect, run, search, or decide."
              onChange={(event) => setDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.shiftKey) {
                  event.preventDefault();
                  if (!streaming) void send();
                }
              }}
            />
            <div className="composer-row">
              <input
                ref={fileRef}
                type="file"
                multiple
                className="visually-hidden"
                accept="image/*,application/pdf,text/*,application/json"
                onChange={(event) => void addFiles(event.target.files)}
              />
              <button type="button" className="btn btn-ghost btn-small" onClick={() => fileRef.current?.click()} disabled={streaming}>
                Attach
              </button>
              <span className="spacer" />
              <span>{model ? modelLabel(model) : "—"}</span>
              <button type="submit" className="btn btn-small" disabled={!streaming && draft.trim() === ""}>
                {streaming ? "Stop" : "Send"}
              </button>
            </div>
          </form>
        </div>

        <aside className="chat-inspector" aria-label="Inspector">
          <h3>Inspector</h3>
          {selected ? (
            <>
              <p className="mono" style={{ fontSize: "0.7rem", margin: "0 0 6px" }}>
                {selected.name}
              </p>
              {selected.result && <p className="muted" style={{ fontSize: "0.8rem" }}>{selected.result.summary}</p>}
              <pre className="inspector-json">{JSON.stringify({ arguments: selected.arguments, result: selected.result ?? null }, null, 2)}</pre>
              <button type="button" className="btn btn-ghost btn-small" onClick={() => setSelected(null)}>
                Clear
              </button>
            </>
          ) : (
            <>
              <p className="muted" style={{ fontSize: "0.8rem" }}>
                Select a tool to read its arguments and result.
              </p>
              <dl className="kv" style={{ gridTemplateColumns: "1fr", gap: 6 }}>
                <dt>Thread</dt>
                <dd className="mono">{activeId ?? "unsaved"}</dd>
                <dt>Model</dt>
                <dd className="mono">{model ? modelLabel(model) : "—"}</dd>
                <dt>Messages</dt>
                <dd className="mono">{count(messages.length)}</dd>
                {lastAssistant?.usage && (
                  <>
                    <dt>Last turn</dt>
                    <dd className="mono">
                      {count(lastAssistant.usage.prompt_tokens)} prompt · {count(lastAssistant.usage.completion_tokens)} completion
                    </dd>
                  </>
                )}
              </dl>
              <hr className="rule" />
              <p className="muted" style={{ fontSize: "0.78rem" }}>
                The harness keeps the model fixed. Runs, tools, and the chain are the evidence.
              </p>
              <Link className="btn btn-ghost btn-small" href="/runs">
                Runs
              </Link>
            </>
          )}
        </aside>
      </div>
    </section>
  );
}
