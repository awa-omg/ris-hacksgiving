import type { Metadata } from "next";
import { Suspense } from "react";

import { RunsView } from "@/views/runs";

export const metadata: Metadata = { title: "Runs" };

export default function Page() {
  return (
    <Suspense fallback={<p className="status-line">Reading runs…</p>}>
      <RunsView />
    </Suspense>
  );
}
