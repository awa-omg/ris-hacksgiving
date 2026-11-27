import type { Metadata } from "next";

import { BuildView } from "@/views/build";

export const metadata: Metadata = { title: "Build" };

export default function Page() {
  return <BuildView />;
}
