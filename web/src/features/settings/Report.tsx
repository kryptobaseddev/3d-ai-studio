import { ChatCircleText } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";

/** The way to /report, for the Help section. */
export function Report() {
  return (
    <section className="card">
      <h2>Problems and ideas</h2>
      <div><Link to="/report" className="btn"><ChatCircleText size={20} aria-hidden /><span>Report a problem or idea</span></Link></div>
    </section>
  );
}
