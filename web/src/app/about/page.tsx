import type { Metadata } from "next";
import Link from "next/link";

export const metadata: Metadata = { title: "About" };

export default function Page() {
  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">06 / about</p>
          <h1 className="display">A harness that proves its own changes.</h1>
          <p className="lede">
            ris is a personal agent for receipts with a measurable self-improvement loop underneath. The model stays fixed.
            What changes is the method: rules, lookups, extractors, and validators. Every change must survive held-out
            receipts before it is kept.
          </p>
        </div>
        <div className="head-actions">
          <Link className="btn" href="/chat">
            Open the demo
          </Link>
          <Link className="btn btn-ghost btn-small" href="/runs">
            See the run
          </Link>
          <a className="btn btn-ghost btn-small" href="/demo.mp4">
            Watch the 54s demo
          </a>
        </div>
      </header>

      <div className="split">
        <section className="panel">
          <div className="panel-head">
            <h2>The loop</h2>
          </div>
          <div className="panel-body">
            <dl className="kv">
              <dt>1. Curriculum</dt>
              <dd>The model reads the failures on the training receipts and proposes a method change.</dd>
              <dt>2. Actor</dt>
              <dd>The change is executed as a typed spec: extract, lookup, validate.</dd>
              <dt>3. Verifier</dt>
              <dd>Deterministic code compares it with the active version on validation receipts.</dd>
              <dt>4. Gate</dt>
              <dd>A change is kept only if it improves validation. Otherwise it is rejected and the active version stays.</dd>
              <dt>5. Seal</dt>
              <dd>200 receipts the model never saw are opened once, for the final comparison.</dd>
            </dl>
          </div>
        </section>

        <section className="panel">
          <div className="panel-head">
            <h2>This build</h2>
          </div>
          <div className="panel-body">
            <div className="stats" style={{ gridTemplateColumns: "repeat(2, minmax(0, 1fr))" }}>
              <div className="stat">
                <div className="stat-k">Validation</div>
                <div className="stat-v">61.3%</div>
                <div className="stat-n">from 28.8%, 40 receipts</div>
              </div>
              <div className="stat" style={{ borderRight: 0 }}>
                <div className="stat-k">Sealed test</div>
                <div className="stat-v">60.0%</div>
                <div className="stat-n">from 26.9%, 200 receipts</div>
              </div>
            </div>
            <dl className="kv" style={{ marginTop: 14 }}>
              <dt>Versions</dt>
              <dd>3, with 2 accepted changes and 4 rejected candidates</dd>
              <dt>Audit</dt>
              <dd>Hash-chained, verifiable from the Audit screen</dd>
              <dt>Tools</dt>
              <dd>16, including files, memory, Exa search, and Liquid decisions</dd>
              <dt>Model</dt>
              <dd>DeepSeek V4.1 Flash, fixed, served through a Sprites connector</dd>
            </dl>
          </div>
        </section>
      </div>

      <section className="panel">
        <div className="panel-head">
          <h2>Why it is different</h2>
        </div>
        <div className="panel-body">
          <p style={{ marginTop: 0, maxWidth: "78ch" }}>
            Most self-improving demos show an agent that changes. This one shows the change that survived a sealed test.
            The verifier is code with a fixed metric, not the model judging itself. Every accepted version is stored with
            its score, its method, and an audit entry. The last change can be undone.
          </p>
          <p style={{ maxWidth: "78ch" }}>
            No model key lives in the Sprite. Inference goes through a Sprites Custom API connector, so the gateway holds
            the credential and the computer only holds a connection ID.
          </p>
        </div>
      </section>

      <div className="split">
        <section className="panel">
          <div className="panel-head">
            <h2>For judges: five minutes</h2>
          </div>
          <div className="panel-body">
            <ol style={{ margin: 0, paddingLeft: 18, lineHeight: 1.8 }}>
              <li>
                <Link href="/">Overview</Link>: active version, validation, sealed test, chain.
              </li>
              <li>
                <Link href="/runs/?id=run-0001">Run 0001</Link>: 6 candidates, 2 accepted, 4 rejected, final numbers.
              </li>
              <li>
                <Link href="/chat">Chat</Link>: ask for the chain, the files, a web search, or a decision. Tool calls are
                visible in the inspector.
              </li>
              <li>
                <Link href="/audit">Audit</Link>: verify the chain.
              </li>
              <li>
                <Link href="/system">System</Link>: versions, method specs, memory, tools, and undo.
              </li>
            </ol>
          </div>
        </section>

        <section className="panel">
          <div className="panel-head">
            <h2>Limits, stated</h2>
          </div>
          <div className="panel-body">
            <ul style={{ margin: 0, paddingLeft: 18, lineHeight: 1.8 }}>
              <li>The receipts are synthetic and in English.</li>
              <li>The task is one domain: receipt extraction and filing rules.</li>
              <li>The public demo is rate limited and has no login.</li>
              <li>The sealed test opens once per dataset.</li>
              <li>The harness evolves a typed method spec, not arbitrary code.</li>
            </ul>
          </div>
        </section>
      </div>
    </section>
  );
}
