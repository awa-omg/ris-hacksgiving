"use client";

import { useCallback, useEffect, useState } from "react";

import {
  getMemory,
  getSettings,
  getTask,
  getTools,
  getVersion,
  getVersions,
  resetTask,
  saveMemory,
  undoVersion,
  type MemoryItem,
  type Settings,
  type TaskStatus,
  type ToolInfo,
  type Version,
} from "@/lib/rsi";
import { count, money, percent, time } from "@/lib/ui";

type Tab = "task" | "versions" | "memory" | "tools" | "settings";
type FullVersion = Version & { spec: unknown };

const TABS: Array<{ id: Tab; label: string }> = [
  { id: "task", label: "Task" },
  { id: "versions", label: "Versions" },
  { id: "memory", label: "Memory" },
  { id: "tools", label: "Tools" },
  { id: "settings", label: "Settings" },
];

export function SystemView() {
  const [tab, setTab] = useState<Tab>("task");
  const [versions, setVersions] = useState<FullVersion[]>([]);
  const [memory, setMemory] = useState<MemoryItem[]>([]);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [task, setTask] = useState<TaskStatus | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [versionsResponse, memoryResponse, toolsResponse, settingsResponse, taskResponse] = await Promise.all([
        getVersions(),
        getMemory(),
        getTools(),
        getSettings(),
        getTask(),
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
      setTask(taskResponse);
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
          <p className="kicker">06 / system</p>
          <h1 className="display">The whole harness.</h1>
          <p className="lede">The task, the kept versions, the memory, the tools, and the runtime. Nothing here is decorative.</p>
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

      {tab === "task" && <TaskPanel task={task} onReset={load} />}
      {tab === "versions" && <Versions versions={versions} />}
      {tab === "memory" && <Memory items={memory} onSaved={load} />}
      {tab === "tools" && <Tools tools={tools} />}
      {tab === "settings" && <SettingsPanel settings={settings} />}
    </section>
  );
}

function TaskPanel({ task, onReset }: { task: TaskStatus | null; onReset: () => Promise<void> }) {
  const [error, setError] = useState<string | null>(null);
  const reset = async () => {
    if (!window.confirm("Restore the seed task? The current task is archived first.")) return;
    try {
      await resetTask();
      await onReset();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The seed task could not be restored.");
    }
  };
  if (task === null) return <p className="muted">Reading the task…</p>;
  return (
    <section className="panel">
      <div className="panel-head">
        <h2>Active task</h2>
        <div className="head-actions">
          <span className="chip">{task.task.source}</span>
          <button type="button" className="btn btn-ghost btn-small" onClick={() => void reset()} disabled={!task.can_reset}>
            Restore seed task
          </button>
        </div>
      </div>
      <div className="panel-body">
        {error !== null && <div className="note note-bad">{error}</div>}
        <h3 className="task-title">{task.task.title}</h3>
        <p className="task-instruction">{task.task.instruction}</p>
        <div className="task-fields" style={{ marginTop: 12 }}>
          {task.task.fields.map((field) => (
            <span className="field-chip" key={field.name}>
              <span className="mono">{field.name}</span>
              <span>{field.kind}</span>
            </span>
          ))}
        </div>
        <dl className="kv" style={{ marginTop: 14 }}>
          <dt>Splits</dt>
          <dd className="num">
            {count(task.dataset.train)} train · {count(task.dataset.validation)} validation · {count(task.dataset.sealed_test)} sealed
          </dd>
          <dt>Sealed test</dt>
          <dd>{task.dataset.sealed_test_opened ? "opened once" : "not opened"}</dd>
          <dt>Active version</dt>
          <dd>{task.active ? `v${task.active.id} · ${task.active.name} · ${percent(task.active.macro_accuracy)}` : "no baseline"}</dd>
          <dt>Slug</dt>
          <dd className="mono">{task.task.id}</dd>
        </dl>
      </div>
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
                  {Object.entries(version.fields).map(([name, value]) => `${name} ${percent(value)}`).join(" · ")}
                </dd>
                <dt>Method</dt>
                <dd className="num">
                  {version.steps} steps · {version.llm_calls} model calls · {money(version.cost_usd)}
                </dd>
                <dt>Validation</dt>
                <dd className="num">{version.validation_examples} cases</dd>
                <dt>Sealed test</dt>
                <dd>
                  {version.test
                    ? `${percent(version.test.macro_accuracy)} on ${version.test.examples} cases`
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
          Keys stay on the server and are never sent to the browser. The model is fixed; the extraction spec, alias tables and
          validators are what change.
        </p>
      </div>
    </section>
  );
}
