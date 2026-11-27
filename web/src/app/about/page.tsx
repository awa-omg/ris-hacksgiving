import type { Metadata } from "next";
import Link from "next/link";

export const metadata: Metadata = { title: "About" };

export default function Page() {
  return (
    <section className="page">
      <header className="page-head">
        <div>
          <p className="kicker">07 / about</p>
          <h1 className="display">A harness that proves its own changes.</h1>
          <p className="lede">
            Every agent demos well. Almost none can show that a change made it better. ris takes one task and a handful of
            labeled cases, builds a system for it, measures every candidate on cases it held back, and keeps only the
            measured gains. The model is fixed. The system is what moves.
          </p>
        </div>
        <div className="head-actions">
          <Link className="btn" href="/build">
            Build a system
          </Link>
          <a className="btn btn-ghost btn-small" href="/demo.mp4">
            Watch the demo
          </a>
        </div>
      </header>

      <div className="split">
        <section className="panel">
          <div className="panel-head">
            <h2>The problem</h2>
          </div>
          <div className="panel-body">
            <p style={{ marginTop: 0 }}>
              Agent builders ask a person to design the graph. Prompt optimizers tune one artifact against one score.
              Monitoring tools tell you something broke after it shipped. None of them answer the only question a buyer
              asks: <em>did the change make the system better on cases it has never seen?</em>
            </p>
            <p style={{ marginBottom: 0 }}>
              ris is built around that question. The unit is a task plus examples, not a chat. The output is a versioned
              system with a score, a held-out number, and a record of every rejection.
            </p>
          </div>
        </section>

        <section className="panel">
          <div className="panel-head">
            <h2>The loop</h2>
          </div>
          <div className="panel-body">
            <dl className="kv">
              <dt>1. Task</dt>
              <dd>Title, instruction, fields, and 12 to 500 labeled cases.</dd>
              <dt>2. Baseline</dt>
              <dd>A naive label reader becomes version 1, the number to beat.</dd>
              <dt>3. Propose</dt>
              <dd>The fixed model reads training errors; typed code writes label patterns, aliases and validators.</dd>
              <dt>4. Measure</dt>
              <dd>Deterministic code scores every candidate on validation. A gain under 0.01 is rejected.</dd>
              <dt>5. Seal</dt>
              <dd>A held-out split opens once. Every decision lands in a hash chain.</dd>
            </dl>
          </div>
        </section>
      </div>

      <section className="panel">
        <div className="panel-head">
          <h2>Proof, on two different tasks</h2>
          <span className="chip">live and benchmark</span>
        </div>
        <div className="panel-body">
          <div className="proof-grid">
            <div className="proof-card">
              <p className="kicker">Live task · support ticket triage</p>
              <p className="proof-big num">31.9% → 87.5%</p>
              <p className="fine">
                Validation, 40 held-out tickets. Sealed test 34.1% → 87.5% on 200 tickets, 95% interval 82.8% to 90.8%.
                55% of tickets are now fully correct across all four fields. Eight changes kept.
              </p>
              <p className="fine mono" style={{ marginBottom: 0 }}>
                intent · priority · order_id · refund
              </p>
            </div>
            <div className="proof-card">
              <p className="kicker">Benchmark · receipt extraction</p>
              <p className="proof-big num">28.8% → 100%</p>
              <p className="fine">
                Validation, 40 held-out receipts. Sealed test 28.5% → 100% on 200 receipts. Four changes kept. The fixture
                saturates because it has four vendors and four clients; that is the ceiling of the data, not a claim about
                the world.
              </p>
              <p className="fine mono" style={{ marginBottom: 0 }}>
                date · vendor · client · total
              </p>
            </div>
          </div>
          <p className="fine" style={{ marginBottom: 0 }}>
            Both numbers come from the same loop, the same verifier and the same sealed protocol. The only difference is the
            task file. That is the product.
          </p>
        </div>
      </section>

      <section className="panel">
        <div className="panel-head">
          <h2>Why it is different</h2>
        </div>
        <div className="panel-body">
          <div className="claim-grid">
            <div>
              <h3>The verifier is code</h3>
              <p>
                The model never grades itself. A fixed metric compares each candidate with the active version on cases the
                proposer never saw. The same input always produces the same score.
              </p>
            </div>
            <div>
              <h3>Rejections are the product</h3>
              <p>
                A run shows the candidates that lost, the delta they missed, and why they were rejected. The ledger is more
                informative than the winner.
              </p>
            </div>
            <div>
              <h3>The holdout is sealed</h3>
              <p>
                The sealed split is read once per dataset. It cannot be used to propose, tune, or retry. The final number is
                the one nobody optimized against.
              </p>
            </div>
            <div>
              <h3>Every change is reversible</h3>
              <p>
                Versions are immutable, the audit chain is hash-linked, and the last accepted change can be undone from the
                System screen.
              </p>
            </div>
          </div>
        </div>
      </section>

      <div className="split">
        <section className="panel">
          <div className="panel-head">
            <h2>For judges: five minutes</h2>
          </div>
          <div className="panel-body">
            <ol className="steps">
              <li>
                <Link href="/">Task</Link>: the active task, the baseline, the kept gain, the sealed number, the chain.
              </li>
              <li>
                <Link href="/runs/?id=run-0001">Run 0001</Link>: every candidate, its score, and why it was kept or rejected.
              </li>
              <li>
                <Link href="/build">Build</Link>: add a task. The form ships with a candidate-screening sample; submit it and
                watch a new system get built.
              </li>
              <li>
                <Link href="/audit">Audit</Link>: verify the chain.
              </li>
              <li>
                <Link href="/system">System</Link>: versions, method specs, memory, tools, undo, and the seed reset.
              </li>
            </ol>
          </div>
        </section>

        <section className="panel">
          <div className="panel-head">
            <h2>Limits, stated</h2>
          </div>
          <div className="panel-body">
            <ul className="steps">
              <li>The task shape is text in, labeled fields out. It is not arbitrary code generation.</li>
              <li>The demo tasks are synthetic and in English.</li>
              <li>One task is active per deployment. Adding a task archives the previous workspace.</li>
              <li>The sealed split opens once per dataset.</li>
              <li>The public demo has no login; intake is rate limited and reversible with the seed reset.</li>
              <li>The model key lives in a Sprites connector, not in the Sprite environment.</li>
            </ul>
          </div>
        </section>
      </div>

      <section className="panel">
        <div className="panel-head">
          <h2>Stack</h2>
        </div>
        <div className="panel-body">
          <dl className="kv">
            <dt>Runtime</dt>
            <dd>Rust server and harness, running on a Fly Sprite.</dd>
            <dt>Metrics</dt>
            <dd>C++17 native library linked through FFI for Wilson intervals and string similarity.</dd>
            <dt>Interface</dt>
            <dd>Next.js static export. Go and Bubble Tea terminal client in the repo.</dd>
            <dt>Model</dt>
            <dd>DeepSeek V4.1 Flash, served through a Sprites Custom API connector. No model key on the Sprite.</dd>
            <dt>Tools</dt>
            <dd>16, including files, memory, versions, runs, Exa search and Liquid decisions.</dd>
          </dl>
        </div>
      </section>
    </section>
  );
}
