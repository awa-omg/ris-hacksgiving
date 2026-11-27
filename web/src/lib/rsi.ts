const BASE = process.env.NEXT_PUBLIC_RSI_API ?? "";

export type TaskField = { name: string; kind: "text" | "lower" | "money" | "date" | "number" };
export type Task = {
  id: string;
  title: string;
  instruction: string;
  fields: TaskField[];
  source: string;
};
export type TaskStatus = {
  task: Task;
  dataset: {
    name: string;
    train: number;
    validation: number;
    sealed_test: number;
    sealed_test_opened: boolean;
  };
  active: { id: number; name: string; macro_accuracy: number | null; test: boolean } | null;
  can_reset: boolean;
};

export type Overview = {
  health: { status: string; model: { name: string; mode: string } };
  task: Task;
  dataset: {
    train: number;
    validation: number;
    sealed_test: number;
    sealed_test_opened: boolean;
    inbox: number;
  };
  active: {
    id: number;
    name: string;
    macro_accuracy: number | null;
    test: boolean;
    created_at: string;
  } | null;
  versions: number;
  latest_run: {
    id: string;
    status: string;
    started_at: string;
    finished_at: string | null;
    rounds: number;
  } | null;
  audit: { valid: boolean; entries: number; head: string | null; broken_at: number | null };
  tools: { total: number; configured: number };
};

export type Version = {
  id: number;
  parent: number | null;
  name: string;
  created_at: string;
  status: "active" | "superseded";
  macro_accuracy: number | null;
  exact_rate: number | null;
  fields: Record<string, number | null>;
  steps: number;
  llm_calls: number;
  cost_usd: number;
  validation_examples: number;
  test: {
    examples: number;
    macro_accuracy: number | null;
    exact_rate: number | null;
    interval_95: { lower: number; upper: number } | null;
  } | null;
};

export type Candidate = {
  label: string;
  macro_accuracy: number | null;
  delta: number | null;
  llm_calls: number;
  cost_usd: number;
  decision: "accepted" | "rejected";
  reason: string;
};

export type Round = { index: number; candidates: Candidate[]; accepted_version: number | null };

export type Run = {
  id: string;
  status: "queued" | "running" | "finished" | "failed";
  started_at: string;
  finished_at: string | null;
  error: { code: string; message: string } | null;
  baseline_version: number | null;
  rounds: Round[];
  final: {
    active_version: number;
    validation: { baseline: number | null; active: number | null };
    test: {
      baseline_macro_accuracy: number | null;
      active_macro_accuracy: number | null;
      active_exact_rate: number | null;
      interval_95: { lower: number; upper: number };
      examples: number;
    } | null;
  } | null;
};

export type RunSummary = {
  id: string;
  status: string;
  started_at: string;
  finished_at: string | null;
  accepted: number;
  rejected: number;
};

export type AuditEntry = {
  seq: number;
  at: string;
  kind: string;
  detail: unknown;
  hash: string;
  prev_hash: string | null;
};

export type Audit = {
  head: string | null;
  items: AuditEntry[];
};

export type MemoryItem = { id: number; title: string; body: string; created_at: string };
export type ToolInfo = { name: string; description: string; parameters: unknown; configured: boolean };
export type Settings = {
  model: { name: string; mode: string };
  budget_usd: number;
  prices: { input_per_million: number; output_per_million: number };
  tools: { web_search: boolean; decide: boolean };
};

export type IntakeExample = { text: string; truth: Record<string, string> };

async function readError(response: Response): Promise<string> {
  try {
    const body = (await response.json()) as { error?: { message?: string } };
    return body.error?.message ?? `HTTP ${response.status}`;
  } catch {
    return `HTTP ${response.status}`;
  }
}

async function get<T>(path: string): Promise<T> {
  const response = await fetch(`${BASE}${path}`, { headers: { accept: "application/json" }, cache: "no-store" });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as T;
}

export const getOverview = () => get<Overview>("/api/overview");
export const getTask = () => get<TaskStatus>("/api/task");
export const getVersions = () => get<{ active: number | null; items: Version[] }>("/api/versions");
export const getVersion = (id: number) => get<Version & { spec: unknown }>(`/api/versions/${id}`);
export const getRuns = () => get<{ items: RunSummary[] }>("/api/runs");
export const getRun = (id: string) => get<Run>(`/api/runs/${encodeURIComponent(id)}`);
export const getAudit = (limit = 50) => get<Audit>(`/api/audit?limit=${limit}`);
export const verifyAudit = () => get<{ valid: boolean; entries: number; head: string | null; broken_at: number | null }>("/api/audit/verify");
export const getMemory = () => get<{ items: MemoryItem[] }>("/api/memory");
export const getTools = () => get<{ items: ToolInfo[] }>("/api/tools");
export const getSettings = () => get<Settings>("/api/settings");

export async function saveMemory(title: string, text: string): Promise<MemoryItem> {
  const response = await fetch(`${BASE}/api/memory`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ title, text }),
  });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as MemoryItem;
}

export async function startRun(rounds: number, candidates: number): Promise<{ id: string; status: string }> {
  const response = await fetch(`${BASE}/api/runs`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ rounds, candidates_per_round: candidates }),
  });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as { id: string; status: string };
}

export async function undoVersion(): Promise<{ active: number }> {
  const response = await fetch(`${BASE}/api/versions/undo`, { method: "POST" });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as { active: number };
}

export async function submitTask(input: {
  title: string;
  instruction: string;
  fields: TaskField[];
  examples: IntakeExample[];
  rounds: number;
  candidates_per_round: number;
}): Promise<{ task: Task; run: { id: string }; archive: string }> {
  const response = await fetch(`${BASE}/api/task`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(input),
  });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as { task: Task; run: { id: string }; archive: string };
}

export async function resetTask(): Promise<{ ok: boolean; archive: string }> {
  const response = await fetch(`${BASE}/api/task/reset`, { method: "POST" });
  if (!response.ok) throw new Error(await readError(response));
  return (await response.json()) as { ok: boolean; archive: string };
}
