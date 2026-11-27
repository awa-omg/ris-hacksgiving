"use client";

import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { useEffect, useState } from "react";

import { RunLedger } from "@/components/run-ledger";
import { getRun, getRuns, type Run, type RunSummary } from "@/lib/rsi";
import { count, percent, time } from "@/lib/ui";

function statusClass(status: string): string {
  if (status === "finished") return "chip chip-ok";
  if (status === "failed") return "chip chip-bad";
  if (status === "running") return "chip chip-accent";
  return "chip";
}

export function RunsView() {
  const params = useSearchParams();
  const id = params.get("id");
  return id ? <RunDetail id={id} /> : <RunList />;
}

function RunList() {
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    getRuns()
      .then((data) => setRuns(data.items))
      .catch((cause: unknown) => setError(cause instanceof Error ? cause.message : "Could not read runs."))
      .finally(() => setLoading(false));
  }, []);

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">04 / runs</p>
          <h1 className="display">Every candidate, on the record.</h1>
          <p className="lede">A run proposes changes, measures each one on held-out cases, and keeps only what clears the gate. The sealed test stays closed until the end.</p>
        </div>
        <div className="head-actions">
          <Link className="btn btn-ghost btn-small" href="/build">
            Build a task
          </Link>
          <Link className="btn btn-ghost btn-small" href="/">
            Start a run
          </Link>
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <section className="panel">
        <div className="panel-head">
          <h2>Runs</h2>
          <span className="chip">{count(runs.length)}</span>
        </div>
        <div className="panel-body" style={{ padding: 0 }}>
          <table className="table">
            <thead>
              <tr>
                <th>Run</th>
                <th>Status</th>
                <th>Accepted</th>
                <th>Rejected</th>
                <th>Started</th>
                <th>Finished</th>
              </tr>
            </thead>
            <tbody>
              {loading && (
                <tr>
                  <td colSpan={6} className="muted">
                    Reading runs…
                  </td>
                </tr>
              )}
              {!loading && runs.length === 0 && (
                <tr>
                  <td colSpan={6} className="muted">
                    No runs yet. Start one from the task page.
                  </td>
                </tr>
              )}
              {runs.map((run) => (
                <tr key={run.id}>
                  <td>
                    <Link className="mono" href={`/runs/?id=${encodeURIComponent(run.id)}`}>
                      {run.id}
                    </Link>
                  </td>
                  <td>
                    <span className={statusClass(run.status)}>{run.status}</span>
                  </td>
                  <td className="num">{run.accepted}</td>
                  <td className="num">{run.rejected}</td>
                  <td className="mono muted">{time(run.started_at)}</td>
                  <td className="mono muted">{time(run.finished_at)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </section>
  );
}

function RunDetail({ id }: { id: string }) {
  const [run, setRun] = useState<Run | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    let timer: number | undefined;
    const load = async () => {
      try {
        const data = await getRun(id);
        if (!alive) return;
        setRun(data);
        setError(null);
        if (data.status === "queued" || data.status === "running") {
          timer = window.setTimeout(load, 1500);
        }
      } catch (cause) {
        if (alive) setError(cause instanceof Error ? cause.message : "Could not read the run.");
      }
    };
    void load();
    return () => {
      alive = false;
      if (timer !== undefined) window.clearTimeout(timer);
    };
  }, [id]);

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">04 / runs / {id}</p>
          <h1 className="display">{run ? run.status : "Loading"}</h1>
          <p className="lede">{run ? `${run.rounds.length} rounds · baseline v${run.baseline_version ?? "—"}` : "Reading the run."}</p>
        </div>
        <div className="head-actions">
          <Link className="btn btn-ghost btn-small" href="/runs">
            All runs
          </Link>
          {run && <span className={statusClass(run.status)}>{run.status}</span>}
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      {run && (
        <>
          <div className="stats">
            <div className="stat">
              <div className="stat-k">Baseline</div>
              <div className="stat-v">v{run.baseline_version ?? "—"}</div>
              <div className="stat-n">at run start</div>
            </div>
            <div className="stat">
              <div className="stat-k">Validation</div>
              <div className="stat-v">{percent(run.final?.validation.active ?? null)}</div>
              <div className="stat-n">from {percent(run.final?.validation.baseline ?? null)}</div>
            </div>
            <div className="stat">
              <div className="stat-k">Sealed test</div>
              <div className="stat-v">{run.final?.test ? percent(run.final.test.active_macro_accuracy) : "—"}</div>
              <div className="stat-n">{run.final?.test ? `${run.final.test.examples} cases` : "not measured in this run"}</div>
            </div>
            <div className="stat">
              <div className="stat-k">Rounds</div>
              <div className="stat-v">{run.rounds.length}</div>
              <div className="stat-n">
                started {time(run.started_at)}
                {run.finished_at ? ` · finished ${time(run.finished_at)}` : ""}
              </div>
            </div>
          </div>

          <section className="panel">
            <div className="panel-head">
              <h2>Ledger</h2>
              <span className="chip">{run.status}</span>
            </div>
            <div className="panel-body">
              <RunLedger run={run} />
            </div>
          </section>
        </>
      )}
    </section>
  );
}
