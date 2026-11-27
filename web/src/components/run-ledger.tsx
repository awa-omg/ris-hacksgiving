import type { Run } from "@/lib/rsi";
import { percent, points } from "@/lib/ui";

export function RunLedger({ run, compact = false }: { run: Run; compact?: boolean }) {
  return (
    <div>
      {run.error && (
        <p className="note note-bad" style={{ marginBottom: 10 }}>
          {run.error.code}: {run.error.message}
        </p>
      )}
      {run.rounds.length === 0 && <p className="muted">No rounds recorded.</p>}
      {run.rounds.map((round) => (
        <div className="round" key={round.index}>
          <div className="round-head">
            <span>Round {round.index}</span>
            <span>{round.accepted_version !== null ? `accepted v${round.accepted_version}` : "no acceptance"}</span>
          </div>
          {round.candidates.length === 0 && <p className="muted">No candidates were evaluated.</p>}
          {round.candidates.map((candidate) => (
            <div className="candidate" key={`${round.index}-${candidate.label}`}>
              <div>
                <div>{candidate.label}</div>
                <div className="candidate-meta">
                  validation {percent(candidate.macro_accuracy)} · delta {points(candidate.delta)} · {candidate.llm_calls} calls
                </div>
                {!compact && candidate.reason.length > 0 && <div className="candidate-reason">{candidate.reason}</div>}
              </div>
              <span className={`chip ${candidate.decision === "accepted" ? "chip-ok" : "chip-bad"}`}>{candidate.decision}</span>
            </div>
          ))}
        </div>
      ))}
      {run.final && (
        <div className="mini-row" style={{ marginTop: 10 }}>
          <span>Validation</span>
          <span className="num">
            {percent(run.final.validation.baseline)} → {percent(run.final.validation.active)}
          </span>
        </div>
      )}
      {run.final?.test && (
        <div className="mini-row">
          <span>Sealed test</span>
          <span className="num">
            {percent(run.final.test.active_macro_accuracy)} on {run.final.test.examples} receipts
          </span>
        </div>
      )}
      {run.final && !run.final.test && (
        <div className="mini-row">
          <span>Sealed test</span>
          <span className="muted">not measured in this run</span>
        </div>
      )}
    </div>
  );
}
