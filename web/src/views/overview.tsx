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
import { count, percent, shortHash, time } from "@/lib/ui";

export function OverviewView() {
  const router = useRouter();
  const [overview, setOverview] = useState<Overview | null>(null);
  const [versions, setVersions] = useState<Version[]>([]);
  const [latest, setLatest] = useState<Run | null>(null);
  const [audit, setAudit] = useState<Audit | null>(null);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [rounds, setRounds] = useState(2);
  const [candidates, setCandidates] = useState(4);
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

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">01 / overview</p>
          <h1 className="display">The harness, measured.</h1>
          <p className="lede">
            A fixed model proposes changes to its own method. Each candidate is measured on held-out receipts, and only the
            measured gains persist.
          </p>
        </div>
        <div className="head-actions">
          <Link className="btn btn-ghost btn-small" href="/system">
            System
          </Link>
          <Link className="btn btn-ghost btn-small" href="/audit">
            Chain
          </Link>
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <div className="stats">
        <div className="stat">
          <div className="stat-k">Active version</div>
          <div className="stat-v">{active ? `v${active.id}` : "—"}</div>
          <div className="stat-n">{active ? active.name : "no baseline yet"}</div>
        </div>
        <div className="stat">
          <div className="stat-k">Validation</div>
          <div className="stat-v">{percent(active?.macro_accuracy)}</div>
          <div className="stat-n">on {count(overview?.dataset.validation)} receipts</div>
        </div>
        <div className="stat">
          <div className="stat-k">Sealed test</div>
          <div className="stat-v">{overview?.dataset.sealed_test_opened ? "open" : "sealed"}</div>
          <div className="stat-n">{count(overview?.dataset.sealed_test)} receipts, opened once</div>
        </div>
        <div className="stat">
          <div className="stat-k">Audit chain</div>
          <div className="stat-v">{overview?.audit.valid ? "valid" : "broken"}</div>
          <div className="stat-n">{count(overview?.audit.entries)} entries · {shortHash(overview?.audit.head)}</div>
        </div>
      </div>

      <section className="command" aria-label="Start a run">
        <div>
          <p className="kicker">Run the harness</p>
          <p className="lede">
            {busy
              ? "A run is in progress. Open it to follow the round."
              : "The model proposes operators, the verifier measures them, and the winner is kept only if it beats validation."}
          </p>
          <div className="command-fields" style={{ marginTop: 12 }}>
            <div className="field">
              <label htmlFor="overview-rounds">Rounds</label>
              <input
                id="overview-rounds"
                className="input num"
                type="number"
                min={1}
                max={3}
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
              <p className="muted">No runs yet. Start one above.</p>
            )}
          </div>
        </section>

        <section className="panel" aria-label="Versions">
          <div className="panel-head">
            <h2>Versions</h2>
            <Link className="btn btn-ghost btn-small" href="/system">
              Inspect
            </Link>
          </div>
          <div className="panel-body" style={{ padding: 0 }}>
            <table className="table">
              <thead>
                <tr>
                  <th>ID</th>
                  <th>Method</th>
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
        <section className="panel" aria-label="Tools">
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
              <dt>Dataset</dt>
              <dd className="num">
                {count(overview?.dataset.train)} train · {count(overview?.dataset.validation)} validation ·{" "}
                {count(overview?.dataset.sealed_test)} sealed
              </dd>
              <dt>Inbox</dt>
              <dd className="num">{count(overview?.dataset.inbox)} files</dd>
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
    </section>
  );
}
