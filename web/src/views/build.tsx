"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState } from "react";

import { resetTask, submitTask, type IntakeExample, type TaskField } from "@/lib/rsi";

const KINDS: Array<{ value: TaskField["kind"]; label: string }> = [
  { value: "text", label: "text, exact" },
  { value: "lower", label: "label, lowercase" },
  { value: "money", label: "money, cents" },
  { value: "date", label: "date, ISO" },
  { value: "number", label: "number" },
];

const SAMPLE_FIELDS: TaskField[] = [
  { name: "role", kind: "lower" },
  { name: "seniority", kind: "lower" },
  { name: "years", kind: "number" },
  { name: "remote", kind: "lower" },
];

function sampleExamples(): IntakeExample[] {
  const roles: Array<[string, string]> = [
    ["Backend engineer", "backend"],
    ["Product designer", "design"],
    ["Data analyst", "data"],
    ["Support lead", "support"],
  ];
  const levels: Array<[string, string, string]> = [
    ["Junior", "junior", "2"],
    ["Mid-level", "mid", "4"],
    ["Senior", "senior", "8"],
    ["Staff", "staff", "12"],
  ];
  const places: Array<[string, string]> = [
    ["Remote (EU)", "yes"],
    ["Hybrid, two days", "hybrid"],
    ["On-site", "no"],
  ];
  const roleLabels: Array<[string]> = [["Role"], ["Position"], ["Team"]];
  const levelLabels: Array<[string]> = [["Level"], ["Seniority"], ["Grade"]];
  const yearsLabels: Array<[string]> = [["Experience"], ["Years"], ["Background"]];
  const placeLabels: Array<[string]> = [["Location"], ["Work mode"], ["Office"]];
  const examples: IntakeExample[] = [];
  for (let index = 0; index < 24; index += 1) {
    const role = roles[index % roles.length] ?? roles[0];
    const level = levels[(index * 3) % levels.length] ?? levels[0];
    const place = places[(index * 5) % places.length] ?? places[0];
    if (!role || !level || !place) continue;
    const roleLabel = roleLabels[index % roleLabels.length]?.[0] ?? "Role";
    const levelLabel = levelLabels[(index + 1) % levelLabels.length]?.[0] ?? "Level";
    const yearsLabel = yearsLabels[(index + 2) % yearsLabels.length]?.[0] ?? "Experience";
    const placeLabel = placeLabels[(index + 2) % placeLabels.length]?.[0] ?? "Location";
    const text = [
      `Candidate: Candidate ${index + 1}`,
      `${roleLabel}: ${index % 2 === 0 ? role[0] : role[1]}`,
      `${levelLabel}: ${level[0]}`,
      `${yearsLabel}: ${level[2]} years`,
      `${placeLabel}: ${place[0]}`,
    ].join("\n");
    examples.push({
      text,
      truth: { role: role[1], seniority: level[1], years: level[2], remote: place[1] },
    });
  }
  return examples;
}

const SAMPLE_TITLE = "Candidate screening";
const SAMPLE_INSTRUCTION =
  "Read each candidate note and fill role, seniority, years and remote. Use lowercase labels for role, seniority and remote, and the number of years as an integer.";

type Parsed = { examples: IntakeExample[]; error: string | null };

function parseExamples(raw: string): Parsed {
  const lines = raw
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  const examples: IntakeExample[] = [];
  for (const [index, line] of lines.entries()) {
    try {
      const value = JSON.parse(line) as { text?: unknown; truth?: unknown };
      if (typeof value.text !== "string" || value.text.trim() === "") {
        return { examples: [], error: `Line ${index + 1}: text is required.` };
      }
      if (typeof value.truth !== "object" || value.truth === null || Array.isArray(value.truth)) {
        return { examples: [], error: `Line ${index + 1}: truth must be an object.` };
      }
      const truth: Record<string, string> = {};
      for (const [key, cell] of Object.entries(value.truth)) {
        truth[key] = String(cell ?? "");
      }
      examples.push({ text: value.text, truth });
    } catch {
      return { examples: [], error: `Line ${index + 1} is not valid JSON.` };
    }
  }
  return { examples, error: null };
}

export function BuildView() {
  const router = useRouter();
  const [title, setTitle] = useState(SAMPLE_TITLE);
  const [instruction, setInstruction] = useState(SAMPLE_INSTRUCTION);
  const [fields, setFields] = useState<TaskField[]>(SAMPLE_FIELDS);
  const [raw, setRaw] = useState(() => sampleExamples().map((example) => JSON.stringify(example)).join("\n"));
  const [rounds, setRounds] = useState(6);
  const [candidates, setCandidates] = useState(8);
  const [submitting, setSubmitting] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<{ task: string; run: string; archive: string } | null>(null);

  const parsed = parseExamples(raw);
  const known = new Set(fields.map((field) => field.name));
  const unknown = parsed.examples.flatMap((example) =>
    Object.keys(example.truth).filter((key) => !known.has(key)).map((key) => key),
  );
  const unknownFields = Array.from(new Set(unknown));
  const emptyFields = fields.filter((field) => field.name.trim() === "");
  const ready =
    title.trim().length > 0 &&
    instruction.trim().length > 0 &&
    fields.length > 0 &&
    emptyFields.length === 0 &&
    unknownFields.length === 0 &&
    parsed.error === null &&
    parsed.examples.length >= 12;

  const updateField = (index: number, patch: Partial<TaskField>) => {
    setFields((current) => current.map((field, position) => (position === index ? { ...field, ...patch } : field)));
  };

  const submit = async () => {
    setSubmitting(true);
    setError(null);
    setResult(null);
    try {
      const response = await submitTask({
        title,
        instruction,
        fields,
        examples: parsed.examples,
        rounds,
        candidates_per_round: candidates,
      });
      setResult({ task: response.task.title, run: response.run.id, archive: response.archive });
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The task was not accepted.");
    } finally {
      setSubmitting(false);
    }
  };

  const reset = async () => {
    if (!window.confirm("Restore the seed task? The current task is archived first.")) return;
    setResetting(true);
    setError(null);
    try {
      await resetTask();
      router.push("/");
      router.refresh();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "The seed task could not be restored.");
      setResetting(false);
    }
  };

  if (result) {
    return (
      <section className="page">
        <header className="page-head">
          <div>
            <p className="kicker">02 / build / accepted</p>
            <h1 className="display">The harness took the task.</h1>
            <p className="lede">
              {result.task} is now the active task. A run is measuring candidates against the validation split. The previous
              workspace is archived at <span className="mono">{result.archive}</span>.
            </p>
          </div>
          <div className="head-actions">
            <Link className="btn" href={`/runs/?id=${encodeURIComponent(result.run)}`}>
              Follow the run
            </Link>
            <Link className="btn btn-ghost btn-small" href="/">
              Task home
            </Link>
          </div>
        </header>
        <section className="panel">
          <div className="panel-head">
            <h2>What just happened</h2>
          </div>
          <div className="panel-body">
            <ol className="steps">
              <li>The examples were split into train, validation and a sealed test.</li>
              <li>A naive label reader became version 1, the baseline.</li>
              <li>The proposer read the training errors and wrote typed operators.</li>
              <li>The verifier measured every candidate on validation. Only gains were kept.</li>
              <li>The sealed test opens once, when the run ends.</li>
            </ol>
          </div>
        </section>
      </section>
    );
  }

  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">02 / build</p>
          <h1 className="display">Describe the task. Leave with a system.</h1>
          <p className="lede">
            One task, the fields to fill, and a few worked examples. ris writes a baseline, proposes changes, measures them on
            cases it holds back, and keeps only the ones that beat the current version.
          </p>
        </div>
        <div className="head-actions">
          <button type="button" className="btn btn-ghost btn-small" onClick={() => void reset()} disabled={resetting}>
            {resetting ? "Restoring" : "Restore seed task"}
          </button>
          <Link className="btn btn-ghost btn-small" href="/">
            Current task
          </Link>
        </div>
      </header>

      {error !== null && <div className="note note-bad">{error}</div>}

      <div className="build-grid">
        <section className="panel">
          <div className="panel-head">
            <h2>1. The task</h2>
            <span className="chip">{fields.length} fields</span>
          </div>
          <div className="panel-body">
            <div className="field" style={{ marginBottom: 12 }}>
              <label htmlFor="task-title">Title</label>
              <input id="task-title" className="input" value={title} maxLength={90} onChange={(event) => setTitle(event.target.value)} />
            </div>
            <div className="field" style={{ marginBottom: 14 }}>
              <label htmlFor="task-instruction">Instruction</label>
              <textarea
                id="task-instruction"
                className="textarea"
                value={instruction}
                maxLength={1200}
                onChange={(event) => setInstruction(event.target.value)}
              />
            </div>

            <div className="fields-head">
              <span className="rail-key">Fields to fill</span>
              <button
                type="button"
                className="btn btn-ghost btn-small"
                onClick={() => setFields((current) => [...current, { name: "", kind: "text" }])}
              >
                Add field
              </button>
            </div>
            <div className="field-rows">
              {fields.map((field, index) => (
                <div className="field-row" key={index}>
                  <input
                    className="input mono"
                    aria-label={`Field ${index + 1} name`}
                    placeholder="field_name"
                    value={field.name}
                    onChange={(event) => updateField(index, { name: event.target.value.toLowerCase().replace(/[^a-z0-9_]/g, "_") })}
                  />
                  <select
                    className="input"
                    aria-label={`Field ${index + 1} kind`}
                    value={field.kind}
                    onChange={(event) => updateField(index, { kind: event.target.value as TaskField["kind"] })}
                  >
                    {KINDS.map((kind) => (
                      <option key={kind.value} value={kind.value}>
                        {kind.label}
                      </option>
                    ))}
                  </select>
                  <button
                    type="button"
                    className="btn btn-ghost btn-small"
                    aria-label={`Remove ${field.name || "field"}`}
                    onClick={() => setFields((current) => current.filter((_, position) => position !== index))}
                    disabled={fields.length === 1}
                  >
                    Remove
                  </button>
                </div>
              ))}
            </div>
            <p className="fine">
              Kinds set normalization: lowercase labels, ISO dates, money in cents, integers. The baseline reads
              <span className="mono"> Label: value </span>
              lines for each field.
            </p>
          </div>
        </section>

        <section className="panel">
          <div className="panel-head">
            <h2>2. Worked examples</h2>
            <span className={`chip ${parsed.examples.length >= 12 ? "chip-ok" : ""}`}>{parsed.examples.length} cases</span>
          </div>
          <div className="panel-body">
            <div className="examples-head">
              <span className="fine">One JSON object per line: text plus truth. 12 to 500 cases.</span>
              <div className="head-actions">
                <button
                  type="button"
                  className="btn btn-ghost btn-small"
                  onClick={() => {
                    setTitle(SAMPLE_TITLE);
                    setInstruction(SAMPLE_INSTRUCTION);
                    setFields(SAMPLE_FIELDS);
                    setRaw(sampleExamples().map((example) => JSON.stringify(example)).join("\n"));
                  }}
                >
                  Load sample
                </button>
                <button type="button" className="btn btn-ghost btn-small" onClick={() => setRaw("")}>
                  Clear
                </button>
              </div>
            </div>
            <textarea
              className="textarea mono code-area"
              aria-label="Worked examples, one JSON object per line"
              spellCheck={false}
              value={raw}
              onChange={(event) => setRaw(event.target.value)}
              placeholder='{"text":"Ticket: ...","truth":{"intent":"billing"}}'
            />
            {parsed.error !== null && <div className="note note-bad">{parsed.error}</div>}
            {unknownFields.length > 0 && (
              <div className="note note-bad">The examples use fields that are not declared: {unknownFields.join(", ")}.</div>
            )}
            {parsed.examples.length > 0 && parsed.error === null && (
              <details className="preview">
                <summary>Preview the first case</summary>
                <pre className="inspector-json">{parsed.examples[0]?.text}</pre>
                <pre className="inspector-json">{JSON.stringify(parsed.examples[0]?.truth, null, 2)}</pre>
              </details>
            )}

            <div className="command-fields" style={{ marginTop: 14 }}>
              <div className="field">
                <label htmlFor="build-rounds">Rounds</label>
                <input
                  id="build-rounds"
                  className="input num"
                  type="number"
                  min={1}
                  max={8}
                  value={rounds}
                  onChange={(event) => setRounds(Number(event.target.value))}
                />
              </div>
              <div className="field">
                <label htmlFor="build-candidates">Candidates</label>
                <input
                  id="build-candidates"
                  className="input num"
                  type="number"
                  min={1}
                  max={12}
                  value={candidates}
                  onChange={(event) => setCandidates(Number(event.target.value))}
                />
              </div>
            </div>

            <div className="build-submit">
              <p className="fine" style={{ margin: 0 }}>
                This replaces the active task for everyone on this deployment. The current workspace is archived first.
              </p>
              <button type="button" className="btn" onClick={() => void submit()} disabled={!ready || submitting}>
                {submitting ? "Building" : "Build the system"}
              </button>
            </div>
          </div>
        </section>
      </div>

      <section className="panel">
        <div className="panel-head">
          <h2>What happens next</h2>
          <span className="chip">measured, not promised</span>
        </div>
        <div className="panel-body">
          <ol className="steps">
            <li>
              <strong>Split.</strong> 60% train, 20% validation, 20% sealed. The sealed cases are never shown to the proposer.
            </li>
            <li>
              <strong>Baseline.</strong> A naive label reader runs first. It is version 1 and the number to beat.
            </li>
            <li>
              <strong>Propose.</strong> The fixed model reads training errors; typed code turns the diagnosis into label
              patterns, aliases and validators.
            </li>
            <li>
              <strong>Measure.</strong> Deterministic code scores every candidate on validation. A candidate is kept only if it
              gains at least 0.01.
            </li>
            <li>
              <strong>Seal.</strong> The sealed split opens once at the end. Every decision lands in the hash chain.
            </li>
          </ol>
        </div>
      </section>
    </section>
  );
}
