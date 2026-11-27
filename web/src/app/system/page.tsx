import type { Metadata } from "next";

import { SystemView } from "@/views/system";

export const metadata: Metadata = { title: "System" };

export default function Page() {
  return <SystemView />;
}
