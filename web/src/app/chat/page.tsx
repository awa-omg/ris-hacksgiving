import type { Metadata } from "next";

import { ChatView } from "@/views/chat";

export const metadata: Metadata = { title: "Chat" };

export default function Page() {
  return <ChatView />;
}
