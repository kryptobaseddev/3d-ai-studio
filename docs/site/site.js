// Everything can be read without this file: then every part of the tour shows, and the list has no filter.
document.documentElement.classList.add("js");

for (const t of document.querySelectorAll("time"))
  t.textContent = new Date(t.dateTime).toLocaleString("en-US", { year: "numeric", month: "long", day: "numeric", hour: "numeric", minute: "2-digit" });

const tabs = [...document.querySelectorAll("[role=tab]")];
const pick = (tab) => {
  for (const t of tabs) {
    t.setAttribute("aria-selected", t === tab);
    t.tabIndex = t === tab ? 0 : -1;
    document.getElementById(t.getAttribute("aria-controls")).hidden = t !== tab;
  }
};
tabs.forEach((t, i) => {
  t.addEventListener("click", () => pick(t));
  t.addEventListener("keydown", (e) => {
    const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    const next = tabs.at(to % tabs.length);
    pick(next);
    next.focus();
  });
});
if (tabs.length) pick(tabs[0]);

const copy = document.querySelector("[data-copy]");
if (copy && navigator.clipboard) {
  copy.hidden = false;
  copy.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(document.querySelector("pre").textContent); copy.textContent = "Copied"; } catch { copy.textContent = "Couldn't copy. Select the text instead"; }
  });
}

const filter = document.querySelector(".filter");
if (filter) {
  filter.hidden = false;
  const was = new Map([...document.querySelectorAll(".release")].map((r) => [r, r.open]));
  filter.addEventListener("change", (e) => {
    const kind = e.target.value;
    for (const [r, open] of was) {
      let any = false;
      for (const li of r.querySelectorAll("li")) any = !(li.hidden = !!kind && li.dataset.kind !== kind) || any;
      for (const s of r.querySelectorAll("section")) s.hidden = !s.querySelector("li:not([hidden])");
      r.hidden = !any;
      r.open = kind ? true : open;
    }
  });
}
