// CHANGELOG.md as data, for the website. The app reads the same file with rust/app/src/changelog.rs: change both.

/** Newest first, as written. Lines written any other way are left out. */
export function releases(text) {
  const found = []
  for (const line of text.split(/\r?\n/)) {
    const head = /^## (\d{4}-\d\d-\d\d) (\d\d:\d\d) (.+)$/.exec(line), item = /^- (New|Better|Fixed): (?:\*\*(.+?)\*\* ?)?(.*)$/.exec(line)
    if (head) found.push({ at: `${head[1]}T${head[2]}:00Z`, title: head[3].trim(), items: [] })
    else if (item && found.length) found.at(-1).items.push({ kind: item[1].toLowerCase(), name: item[2] ?? null, text: item[3].trim() })
  }
  return found.filter((r) => r.items.length && !Number.isNaN(Date.parse(r.at)))
}

/** Each with the version that brought it and when that came out, as far as known, newest version first. The time in the file only tells entries apart:
 * two that were written side by side can come out in the other order. */
export function numbered(found, notes) {
  const all = found.map((r) => ({ ...r, version: notes[r.at]?.version ?? null, out: notes[r.at]?.at ?? r.at }))
  const key = (r) => `${r.out} ${r.at}`
  return all.sort((a, b) => (key(a) < key(b) ? 1 : key(a) > key(b) ? -1 : 0))
}

/** The entries of one version as one group. One without a number stands alone. */
export function together(found) {
  const groups = []
  for (const r of found) {
    if (r.version && groups.at(-1)?.[0].version === r.version) groups.at(-1).push(r)
    else groups.push([r])
  }
  return groups
}
