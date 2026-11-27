"use client";

import { useCallback, useEffect, useState } from "react";

import { getAudit, verifyAudit, type Audit } from "@/lib/rsi";
import { count, shortHash, time } from "@/lib/ui";

type Verification = { valid: boolean; entries: number; head: string | null; broken_at: number | null };

export function AuditView() {
  const [audit, setAudit] = useState<Audit | null>(null);
  const [verification, setVerification] = useState<Verification | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [verifying, setVerifying] = useState(false);

  const load = useCallback(async () => {
    try {
      const [chain, check] = await Promise.all([getAudit(100), verifyAudit()]);
      setAudit(chain);
      setVerification(check);
      setError(null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not read the audit log.");
    }
  }, []);

  useEffect(() => {
    const timer = window.setTimeout(() => void load(), 0);
    return () => window.clearTimeout(timer);
  }, [load]);

  const verify = async () => {
    setVerifying(true);
    try {
      setVerification(await verifyAudit());
      setError(null);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not verify the chain.");
    } finally {
      setVerifying(false);
    }
  };

  const entries = audit?.items ?? [];

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">04 / audit</p>
          <h1 className="display">The chain, checked.</h1>
          <p className="lede">Every change is a hash-chained entry. Verifying recomputes each hash and compares it with the stored one.</p>
        </div>
        <div className="head-actions">
          <button type="button" className="btn" onClick={() => void verify()} disabled={verifying}>
            {verifying ? "Verifying" : "Verify chain"}
          </button>
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <div className={`verify-banner ${verification?.valid === false ? "note-bad" : ""}`}>
        <div>
          <p className="kicker">Head hash</p>
          <p className="mono" style={{ margin: "4px 0 0", fontSize: "0.7rem", wordBreak: "break-all" }}>
            {audit?.head ?? "no head"}
          </p>
        </div>
        <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
          <span className={`chip ${verification ? (verification.valid ? "chip-ok" : "chip-bad") : ""}`}>
            {verification ? (verification.valid ? "valid" : "broken") : "not verified"}
          </span>
          <span className="chip">{count(audit?.items.length ?? 0)} shown</span>
          {verification?.broken_at !== null && verification?.broken_at !== undefined && (
            <span className="chip chip-bad">broken at #{verification.broken_at}</span>
          )}
        </div>
      </div>

      <section className="chain">
        {entries.length === 0 && <p className="muted panel-body">No entries yet.</p>}
        {[...entries].reverse().map((entry) => (
          <details className="chain-entry" key={entry.seq}>
            <summary>
              <span className="mono">#{entry.seq}</span>
              <span className="mono muted">{entry.kind}</span>
              <span className="hash">
                {shortHash(entry.hash)} · {time(entry.at)}
              </span>
            </summary>
            <pre className="inspector-json">
              {JSON.stringify({ hash: entry.hash, prev_hash: entry.prev_hash, detail: entry.detail }, null, 2)}
            </pre>
          </details>
        ))}
      </section>
    </section>
  );
}
