"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useEffect, useState, type ReactNode } from "react";

import { getOverview, type Overview } from "@/lib/rsi";
import { modelLabel, shortHash } from "@/lib/ui";

const NAV = [
  { href: "/", index: "01", label: "Overview" },
  { href: "/chat", index: "02", label: "Chat" },
  { href: "/runs", index: "03", label: "Runs" },
  { href: "/audit", index: "04", label: "Audit" },
  { href: "/system", index: "05", label: "System" },
  { href: "/about", index: "06", label: "About" },
];

export function Shell({ children }: { children: ReactNode }) {
  const pathname = usePathname();
  const [overview, setOverview] = useState<Overview | null>(null);

  useEffect(() => {
    getOverview()
      .then(setOverview)
      .catch(() => setOverview(null));
  }, []);

  const toggleTheme = () => {
    const dark = document.documentElement.dataset.theme === "dark";
    const next = dark ? "light" : "dark";
    if (next === "dark") document.documentElement.dataset.theme = "dark";
    else delete document.documentElement.dataset.theme;
    window.localStorage.setItem("ris-theme", next);
  };

  const isActive = (href: string) => (href === "/" ? pathname === "/" : pathname.startsWith(href));

  return (
    <div className="app">
      <aside className="rail">
        <Link href="/" className="brand">
          ris
          <span>self-improving harness</span>
        </Link>
        <nav className="nav" aria-label="Main">
          {NAV.map((item) => (
            <Link key={item.href} href={item.href} aria-current={isActive(item.href) ? "page" : undefined}>
              <span className="idx">{item.index}</span>
              <span>{item.label}</span>
            </Link>
          ))}
        </nav>
        <div className="rail-foot">
          <div>
            <span className="rail-key">model</span>
            <span>{overview ? modelLabel(overview.health.model.name) : "—"}</span>
          </div>
          <div>
            <span className="rail-key">mode</span>
            <span>{overview?.health.model.mode ?? "—"}</span>
          </div>
          <div>
            <span className="rail-key">chain</span>
            <span className={overview?.audit.valid === false ? "rail-bad" : undefined}>
              {overview ? `${overview.audit.valid ? "valid" : "broken"} · ${shortHash(overview.audit.head)}` : "—"}
            </span>
          </div>
          <button type="button" className="rail-theme" onClick={toggleTheme}>
            Toggle theme
          </button>
        </div>
      </aside>
      <main className="main">{children}</main>
    </div>
  );
}
