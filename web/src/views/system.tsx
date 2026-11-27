"use client";

import { useCallback, useEffect, useState } from "react";

import {
  getMemory,
  getSettings,
  getTools,
  getVersion,
  getVersions,
  saveMemory,
  undoVersion,
  type MemoryItem,
  type Settings,
  type ToolInfo,
  type Version,
} from "@/lib/rsi";
import { count, money, percent, time } from "@/lib/ui";

type Tab = "versions" | "memory" | "tools" | "settings";
type FullVersion = Version & { spec: unknown };

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "versions", label: "Versions" },
  { id: "memory", label: "Memory" },
  { id: "tools", label: "Tools" },
  { id: "settings", label: "Settings" },
];

export function SystemView() {
  const [tab, setTab] = useState<Tab>("versions");
  const [versions, setVersions] = useState<FullVersion[]>([]);
  const [memory, setMemory] = useState<MemoryItem[]>([]);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [versionsResponse, memoryResponse, toolsResponse, settingsResponse] = await Promise.all([
        getVersions(),
        getMemory(),
        getTools(),
        getSettings(),
      ]);
      const full = await Promise.all(
        versionsResponse.items.map(async (version) => {
          try {
            return (await getVersion(version.id)) as FullVersion;
          } catch {
            return { ...version, spec: null };
          }
        }),
      );
      setVersions(full);
      setMemory(memoryResponse.items);
      setTools(toolsResponse.items);
      setSettings(settingsResponse);
      setError(null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not read the system.");
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(timer);
  }, [load]);

  const undo = async () => {
    if (!window.confirm("Undo the last accepted version?")) return;
    try {
      await undoVersion();
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not undo the version.");
    }
  };

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">05 / system</p>
          <h1 className="display">The whole harness.</h1>
          <p className="lede">Versions, memory, tools, and the runtime configuration. Nothing here is decorative.</p>
        </div>
        <div className="head-actions">
          <button type="button" className="btn btn-ghost btn-small" onClick={() => void undo()}>
            Undo last
          </button>
          <span className="chip">{count(versions.length)} versions</span>
          <span className="chip">{tools.filter((tool) => tool.configured).length}/{tools.length} tools</span>
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <div className="tabs" role="tablist" aria-label="System sections">
        {TABS.map((item) => (
          <button
            key={item.id}
            type="button"
            role="tab"
            aria-selected={tab === item.id}
            className={`tab${tab === item.id ? " active" : ""}`}
            onClick={() => setTab(item.id)}
          >
            {item.label}
          </button>
        ))}
      </div>

      {tab === "versions" && <Versions versions={versions} />}
      {tab === "memory" && <Memory items={memory} onSaved={load} />}
      {tab === "tools" && <Tools tools={tools} />}
      {tab === "settings" && <SettingsPanel settings={settings} />}
    </section>
  );
}

function Versions({ versions }: { versions: FullVersion[] }) {
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Versions</h2>
        <span className="chip">{count(versions.length)}</span>
      </div>
      <div className="panel-body">
        {versions.length === 0 && <p className="muted">No versions yet.</p>}
        {versions.map((version) => (
          <details className="memory-item" key={version.id}>
            <summary style={{ cursor: "pointer" }}>
              <span className="mono">v{version.id}</span> · {version.name} ·{" "}
              <span className="num">{percent(version.macro_accuracy)}</span>{" "}
              <span className={`chip ${version.status === "active" ? "chip-accent" : ""}`}>{version.status}</span>
            </summary>
            <div style={{ marginTop: 10 }}>
              <dl className="kv">
                <dt>Exact rate</dt>
                <dd className="num">{percent(version.exact_rate)}</dd>
                <dt>Fields</dt>
                <dd className="num">
                  date {percent(version.fields.date)} · vendor {percent(version.fields.vendor)} · client{" "}
                  {percent(version.fields.client)} · total {percent(version.fields.total)}
                </dd>
                <dt>Method</dt>
                <dd className="num">
                  {version.steps} steps · {version.llm_calls} model calls · {money(version.cost_usd)}
                </dd>
                <dt>Validation</dt>
                <dd className="num">{version.validation_examples} receipts</dd>
                <dt>Sealed test</dt>
                <dd>
                  {version.test
                    ? `${percent(version.test.macro_accuracy)} on ${version.test.examples} receipts`
                    : "not measured"}
                </dd>
                <dt>Created</dt>
                <dd className="mono muted">{time(version.created_at)}</dd>
              </dl>
              <details style={{ marginTop: 10 }}>
                <summary style={{ cursor: "pointer", fontFamily: "var(--font-mono)", fontSize: "0.62rem" }}>Method spec</summary>
                <pre className="inspector-json">{JSON.stringify(version.spec, null, 2)}</pre>
              </details>
            </div>
          </details>
        ))}
      </div>
    </section>
  );
}

function Memory({ items, onSaved }: { items: MemoryItem[]; onSaved: () => Promise<void> }) {
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const submit = async () => {
    setSaving(true);
    setError(null);
    try {
      await saveMemory(title, text);
      setTitle("");
      setText("");
      await onSaved();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The note was not saved.");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="split">
      <section className="panel">
        <div className="panel-head">
          <h2>Memory</h2>
          <span className="chip">{count(items.length)} notes</span>
        </div>
        <div className="panel-body">
          {items.length === 0 && <p className="muted">No notes yet.</p>}
          {items.map((item) => (
            <div className="memory-item" key={item.id}>
              <h3>{item.title}</h3>
              <p>{item.body}</p>
              <p className="mono muted" style={{ fontSize: "0.6rem", marginTop: 4 }}>
                {time(item.created_at)}
              </p>
            </div>
          ))}
        </div>
      </section>
      <section className="panel">
        <div className="panel-head">
          <h2>New note</h2>
        </div>
        <div className="panel-body">
          {error !== null && <div className="note note-bad">{error}</div>}
          <div className="field" style={{ marginBottom: 10 }}>
            <label htmlFor="memory-title">Title</label>
            <input id="memory-title" className="input" value={title} onChange={(event) => setTitle(event.target.value)} />
          </div>
          <div className="field" style={{ marginBottom: 10 }}>
            <label htmlFor="memory-text">Text</label>
            <textarea id="memory-text" className="textarea" value={text} onChange={(event) => setText(event.target.value)} />
          </div>
          <button type="button" className="btn" onClick={() => void submit()} disabled={saving || title.trim() === "" || text.trim() === ""}>
            {saving ? "Saving" : "Save note"}
          </button>
        </div>
      </section>
    </div>
  );
}

function Tools({ tools }: { tools: ToolInfo[] }) {
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Tools</h2>
        <span className="chip">{tools.filter((tool) => tool.configured).length}/{tools.length} ready</span>
      </div>
      <div className="panel-body">
        {tools.map((tool) => (
          <details className="memory-item" key={tool.name}>
            <summary style={{ cursor: "pointer" }}>
              <span className="mono">{tool.name}</span>{" "}
              <span className={`chip ${tool.configured ? "chip-ok" : "chip-bad"}`}>{tool.configured ? "ready" : "off"}</span>
            </summary>
            <p className="muted" style={{ fontSize: "0.85rem", margin: "6px 0 0" }}>
              {tool.description}
            </p>
            <pre className="inspector-json">{JSON.stringify(tool.parameters, null, 2)}</pre>
          </details>
        ))}
      </div>
    </section>
  );
}

function SettingsPanel({ settings }: { settings: Settings | null }) {
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Runtime</h2>
      </div>
      <div className="panel-body">
        {settings === null ? (
          <p className="muted">Reading settings…</p>
        ) : (
          <dl className="kv">
            <dt>Model</dt>
            <dd>{settings.model.name}</dd>
            <dt>Mode</dt>
            <dd>{settings.model.mode}</dd>
            <dt>Budget</dt>
            <dd className="num">${settings.budget_usd.toFixed(2)} per run</dd>
            <dt>Input price</dt>
            <dd className="num">${settings.prices.input_per_million.toFixed(2)} / M tokens</dd>
            <dt>Output price</dt>
            <dd className="num">${settings.prices.output_per_million.toFixed(2)} / M tokens</dd>
            <dt>Web search</dt>
            <dd>{settings.tools.web_search ? "configured" : "not configured"}</dd>
            <dt>Decision model</dt>
            <dd>{settings.tools.decide ? "configured" : "not configured"}</dd>
          </dl>
        )}
        <p className="muted" style={{ fontSize: "0.8rem", marginBottom: 0 }}>
          Keys stay on the server and are never sent to the browser. The harness keeps the model fixed; only prompts, tools,
          rules, and the method change.
        </p>
      </div>
    </section>
  );
}
