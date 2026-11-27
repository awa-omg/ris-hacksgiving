import Link from "next/link";

export default function NotFound() {
  return (
    <section className="page">
      <div className="page-head">
        <div>
          <p className="kicker">404</p>
          <h1 className="display">No such screen.</h1>
          <p className="lede">The route does not exist. Return to the overview to inspect the harness.</p>
        </div>
      </div>
      <Link className="btn" href="/">
        Go to overview
      </Link>
    </section>
  );
}
