const percentFormat = new Intl.NumberFormat("en-GB", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const integerFormat = new Intl.NumberFormat("en-GB");
const moneyFormat = new Intl.NumberFormat("en-GB", { minimumFractionDigits: 4, maximumFractionDigits: 4 });

export function percent(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? `${percentFormat.format(value * 100)}%` : "—";
}

export function percentLabel(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? `${percentFormat.format(value * 100)}%` : "not measured";
}

export function points(value: number | null | undefined): string {
  if (typeof value !== "number" || !Number.isFinite(value)) return "—";
  const scaled = value * 100;
  return `${scaled >= 0 ? "+" : ""}${percentFormat.format(scaled)} pp`;
}

export function money(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? `$${moneyFormat.format(value)}` : "—";
}

export function count(value: number | null | undefined): string {
  return typeof value === "number" && Number.isFinite(value) ? integerFormat.format(value) : "—";
}

export function time(value: string | null | undefined): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "—";
  return new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "short" }).format(date);
}

export function shortHash(value: string | null | undefined): string {
  return value ? value.slice(0, 12) : "—";
}

export function modelLabel(value: string): string {
  const parts = value.split("/");
  return parts[parts.length - 1] ?? value;
}

export function statusTone(status: string): "ok" | "bad" | "accent" | "muted" {
  if (status === "finished" || status === "accepted" || status === "valid") return "ok";
  if (status === "failed" || status === "rejected" || status === "broken") return "bad";
  if (status === "running" || status === "active") return "accent";
  return "muted";
}

export function joinClass(...values: Array<string | false | null | undefined>): string {
  return values.filter((value): value is string => typeof value === "string" && value.length > 0).join(" ");
}

export function cleanText(value: string): string {
  return value.replace(/\uFFFD+/g, "-");
}
