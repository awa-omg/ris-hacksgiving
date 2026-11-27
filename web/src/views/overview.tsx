"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";

import { RunLedger } from "@/components/run-ledger";
import {
  getAudit,
  getOverview,
  getRun,
  getSettings,
  getTools,
  getVersions,
  startRun,
  type Audit,
  type Overview,
  type Run,
  type Settings,
  type ToolInfo,
  type Version,
} from "@/lib/rsi";
import { count, percent, points, shortHash, time } from "@/lib/ui";

export function OverviewView() {
  const router = useRouter();
  const [overview, setOverview] = useState<Overview | null>(null);
  const [versions, setVersions] = useState<Version[]>([]);
  const [latest, setLatest] = useState<Run | null>(null);
  const [audit, setAudit] = useState<Audit | null>(null);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [rounds, setRounds] = useState(8);
  const [candidates, setCandidates] = useState(8);
  const [starting, setStarting] = useState(false);

  const load = useCallback(async () => {
    try {
      const [nextOverview, nextVersions, nextAudit, nextTools, nextSettings] = await Promise.all([
        getOverview(),
        getVersions(),
        getAudit(6),
        getTools(),
        getSettings(),
      ]);
      setOverview(nextOverview);
      setVersions(nextVersions.items);
      setAudit(nextAudit);
      setTools(nextTools.items);
      setSettings(nextSettings);
      setError(null);
      if (nextOverview.latest_run) {
        try {
          setLatest(await getRun(nextOverview.latest_run.id));
        } catch {
          setLatest(null);
        }
      } else {
        setLatest(null);
      }
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not read the harness.");
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(timer);
  }, [load]);

  const run = async () => {
    setStarting(true);
    setError(null);
    try {
      const created = await startRun(rounds, candidates);
      router.push(`/runs/?id=${encodeURIComponent(created.id)}`);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The run did not start.");
      setStarting(false);
    }
  };

  const active = overview?.active ?? null;
  const busy = overview?.latest_run !== null && overview?.latest_run !== undefined && ["queued", "running"].includes(overview.latest_run.status);
  const ready = tools.filter((tool) => tool.configured).length;
  const baseline = latest?.final?.validation.baseline ?? versions[0]?.macro_accuracy ?? null;
  const validation = latest?.final?.validation.active ?? active?.macro_accuracy ?? null;
  const sealed = latest?.final?.test?.active_macro_accuracy ?? null;
  const gain = baseline !== null && validation !== null ? validation - baseline : null;

  return (
    <section className="page">
      <header className="hero">
        <div className="hero-copy">
          <p className="kicker">01 / task</p>
          <h1 className="display hero-title">Give it a task. It builds the system.</h1>
          <p className="lede hero-lede">
            One task, the fields to fill, and worked examples. ris writes a baseline, proposes changes, measures every
            candidate on cases it held back, and keeps only the measured gains. The model stays fixed. The system is what
            moves.
          </p>
          <div className="hero-actions">
            <Link className="btn" href="/build">
              Build a system
            </Link>
            <Link className="btn btn-ghost" href={latest ? `/runs/?id=${encodeURIComponent(latest.id)}` : "/runs"}>
              {latest ? "Open the last run" : "See the runs"}
            </Link>
            <Link className="btn btn-ghost btn-small" href="/about">
              Five-minute tour
            </Link>
          </div>
        </div>
        <aside className="proof" aria-label="Measured results">
          <div className="proof-head">
            <span className="rail-key">This deployment</span>
            <span className={`chip ${gain !== null && gain > 0 ? "chip-ok" : ""}`}>{gain !== null ? points(gain) : "no run yet"}</span>
          </div>
          <div className="proof-row">
            <span className="proof-k">Baseline</span>
            <span className="proof-v num">{percent(baseline)}</span>
          </div>
          <div className="proof-row proof-row-accent">
            <span className="proof-k">Validation now</span>
            <span className="proof-v num">{percent(validation)}</span>
          </div>
          <div className="proof-row">
            <span className="proof-k">Sealed test</span>
            <span className="proof-v num">{percent(sealed)}</span>
          </div>
          <div className="proof-foot">
            <span>{overview ? `${overview.versions} versions` : "—"}</span>
            <span>{overview ? `${overview.audit.entries} audit entries` : "—"}</span>
            <span>{overview ? `${overview.audit.valid ? "chain valid" : "chain broken"}` : "—"}</span>
          </div>
        </aside>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <section className="panel" aria-label="Current task">
        <div className="panel-head">
          <h2>Current task</h2>
          <div className="head-actions">
            <span className="chip">{overview?.task.source ?? "—"}</span>
            <Link className="btn btn-ghost btn-small" href="/build">
              Replace task
            </Link>
          </div>
        </div>
        <div className="panel-body task-card">
          <div>
            <h3 className="task-title">{overview?.task.title ?? "Reading the task"}</h3>
            <p className="task-instruction">{overview?.task.instruction ?? "—"}</p>
          </div>
          <div className="task-fields">
            {(overview?.task.fields ?? []).map((field) => (
              <span className="field-chip" key={field.name}>
                <span className="mono">{field.name}</span>
                <span>{field.kind}</span>
              </span>
            ))}
          </div>
          <dl className="task-splits">
            <div>
              <dt>Train</dt>
              <dd className="num">{count(overview?.dataset.train)}</dd>
            </div>
            <div>
              <dt>Validation</dt>
              <dd className="num">{count(overview?.dataset.validation)}</dd>
            </div>
            <div>
              <dt>Sealed</dt>
              <dd className="num">{count(overview?.dataset.sealed_test)}</dd>
            </div>
            <div>
              <dt>Cases</dt>
              <dd className="num">
                {count((overview?.dataset.train ?? 0) + (overview?.dataset.validation ?? 0) + (overview?.dataset.sealed_test ?? 0))}
              </dd>
            </div>
          </dl>
        </div>
      </section>

      <div className="stats">
        <div className="stat">
          <div className="stat-k">Active version</div>
          <div className="stat-v">{active ? `v${active.id}` : "—"}</div>
          <div className="stat-n">{active ? active.name : "no baseline yet"}</div>
        </div>
        <div className="stat">
          <div className="stat-k">Validation</div>
          <div className="stat-v">{percent(validation)}</div>
          <div className="stat-n">
            from {percent(baseline)} · {count(overview?.dataset.validation)} held-out cases
          </div>
        </div>
        <div className="stat">
          <div className="stat-k">Sealed test</div>
          <div className="stat-v">{sealed !== null ? percent(sealed) : overview?.dataset.sealed_test_opened ? "opened" : "sealed"}</div>
          <div className="stat-n">{count(overview?.dataset.sealed_test)} cases, opened once</div>
        </div>
        <div className="stat">
          <div className="stat-k">Audit chain</div>
          <div className="stat-v">{overview?.audit.valid ? "valid" : "broken"}</div>
          <div className="stat-n">{count(overview?.audit.entries)} entries · {shortHash(overview?.audit.head)}</div>
        </div>
      </div>

      <section className="command" aria-label="Run the harness">
        <div>
          <p className="kicker">Run the harness again</p>
          <p className="lede" style={{ marginTop: 6 }}>
            {busy
              ? "A run is in progress. Open it to follow the round."
              : "The proposer reads the training errors, the verifier scores each candidate on validation, and the winner is kept only if it clears the gate."}
          </p>
          <div className="command-fields" style={{ marginTop: 12 }}>
            <div className="field">
              <label htmlFor="overview-rounds">Rounds</label>
              <input
                id="overview-rounds"
                className="input num"
                type="number"
                min={1}
                max={8}
                value={rounds}
                onChange={(event) => setRounds(Number(event.target.value))}
              />
            </div>
            <div className="field">
              <label htmlFor="overview-candidates">Candidates</label>
              <input
                id="overview-candidates"
                className="input num"
                type="number"
                min={1}
                max={12}
                value={candidates}
                onChange={(event) => setCandidates(Number(event.target.value))}
              />
            </div>
          </div>
        </div>
        <button type="button" className="btn" onClick={() => void run()} disabled={starting || busy}>
          {starting ? "Starting" : busy ? "Run active" : "Start run"}
        </button>
      </section>

      <div className="split">
        <section className="panel" aria-label="Latest run">
          <div className="panel-head">
            <h2>Latest run</h2>
            <Link className="btn btn-ghost btn-small" href="/runs">
              All runs
            </Link>
          </div>
          <div className="panel-body">
            {latest ? (
              <>
                <div className="mini-row">
                  <span className="mono">{latest.id}</span>
                  <span className={`chip ${latest.status === "finished" ? "chip-ok" : latest.status === "failed" ? "chip-bad" : "chip-accent"}`}>
                    {latest.status}
                  </span>
                </div>
                <RunLedger run={latest} compact />
                <Link className="btn btn-ghost btn-small" href={`/runs/?id=${encodeURIComponent(latest.id)}`} style={{ marginTop: 12 }}>
                  Open run
                </Link>
              </>
            ) : (
              <p className="muted">No runs yet. Start one above, or add your own task.</p>
            )}
          </div>
        </section>

        <section className="panel" aria-label="Versions">
          <div className="panel-head">
            <h2>Kept versions</h2>
            <Link className="btn btn-ghost btn-small" href="/system">
              Inspect
            </Link>
          </div>
          <div className="panel-body" style={{ padding: 0 }}>
            <table className="table">
              <thead>
                <tr>
                  <th>ID</th>
                  <th>Change</th>
                  <th>Macro</th>
                  <th>Status</th>
                </tr>
              </thead>
              <tbody>
                {versions.length === 0 && (
                  <tr>
                    <td colSpan={4} className="muted">
                      No versions yet.
                    </td>
                  </tr>
                )}
                {versions.map((version) => (
                  <tr key={version.id}>
                    <td className="mono">{version.id}</td>
                    <td>{version.name}</td>
                    <td className="num">{percent(version.macro_accuracy)}</td>
                    <td>
                      <span className={`chip ${version.status === "active" ? "chip-accent" : ""}`}>{version.status}</span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <div className="split">
        <section className="panel" aria-label="Harness">
          <div className="panel-head">
            <h2>Harness</h2>
            <span className="chip">{ready}/{tools.length} ready</span>
          </div>
          <div className="panel-body">
            <dl className="kv">
              <dt>Model</dt>
              <dd>{settings?.model.name ?? "—"}</dd>
              <dt>Mode</dt>
              <dd>{settings?.model.mode ?? "—"}</dd>
              <dt>Budget</dt>
              <dd className="num">${settings?.budget_usd.toFixed(2) ?? "—"} per run</dd>
              <dt>Splits</dt>
              <dd className="num">
                {count(overview?.dataset.train)} train · {count(overview?.dataset.validation)} validation ·{" "}
                {count(overview?.dataset.sealed_test)} sealed
              </dd>
              <dt>Verifier</dt>
              <dd>deterministic code, fixed metric</dd>
            </dl>
            <div className="tool-grid" style={{ marginTop: 12 }}>
              <div className="tool-pill">
                <span>web_search</span>
                <span className={settings?.tools.web_search ? "chip chip-ok" : "chip"}>{settings?.tools.web_search ? "ready" : "off"}</span>
              </div>
              <div className="tool-pill">
                <span>decide</span>
                <span className={settings?.tools.decide ? "chip chip-ok" : "chip"}>{settings?.tools.decide ? "ready" : "off"}</span>
              </div>
            </div>
          </div>
        </section>

        <section className="panel" aria-label="Audit head">
          <div className="panel-head">
            <h2>Chain</h2>
            <Link className="btn btn-ghost btn-small" href="/audit">
              Verify
            </Link>
          </div>
          <div className="panel-body">
            <p className="mono" style={{ fontSize: "0.68rem", wordBreak: "break-all", marginTop: 0 }}>
              {overview?.audit.head ?? "no head"}
            </p>
            <div className="mini-list">
              {(audit?.items ?? []).slice(-5).reverse().map((entry) => (
                <div className="mini-row" key={entry.seq}>
                  <span className="mono">#{entry.seq} {entry.kind}</span>
                  <span className="muted mono">{time(entry.at)}</span>
                </div>
              ))}
            </div>
          </div>
        </section>
      </div>

      <section className="panel" aria-label="How it works">
        <div className="panel-head">
          <h2>How it works</h2>
          <span className="chip">one loop, no hand-waving</span>
        </div>
        <div className="panel-body">
          <ol className="steps steps-four">
            <li>
              <strong>Task in.</strong> A title, an instruction, the fields, and 12 to 500 labeled cases.
            </li>
            <li>
              <strong>System out.</strong> A typed extraction spec: patterns, alias tables, normalizers and validators.
            </li>
            <li>
              <strong>Measured.</strong> Every candidate is scored by code on held-out validation; a gain under 0.01 is rejected.
            </li>
            <li>
              <strong>Proven.</strong> The sealed split opens once. Each kept version, rejection and undo is hash-chained.
            </li>
          </ol>
        </div>
      </section>
    </section>
  );
}
