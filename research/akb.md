# akb-core as a home for print-setting knowledge

**Update, December 31, 2026: the project's owner decided to use AKB.** That replaces the recommendation below. The findings stay as the list of what has to be solved. Retested the same day with 0.16.0: a shipped set and a person's own entries in separate spaces open without a clash, also when both describe the same thing under different names. But `ask` then returned both, the shipped one first, so whatever reads them must let the person's own entry win.

**Recommendation: (c), do not use it now.** Keep the rules as text files in Git, check them with our own build script, and ship plain JSON. Runner-up: (a), authoring only.

We tested `@cleocode/akb-core` 0.16.0 from npm on Node 22.23.2 and an Apple silicon Mac. The rest comes from its docs and source.

## 1. What it is

- A TypeScript library that stores dated, sourced entries for agents, with search, history, review and MCP tools. MIT.
- Very new: 19 numbered releases, December 24 to 29, 2026.
- Four direct dependencies (MCP server, ajv, yaml, zod), no native binary. Installed: about 30 MB. A standalone SQLite engine is one 1.3 MB file.
- **It needs Node 22.18. Our stated minimum, 22.13, is too low.** `src/driver.ts` opens shipped files by URL (in Node since 22.15) and uses `isTransaction` (since 22.16) to roll back failed writes. We did not run 22.13. Our Docker image takes the current Node 22, so only installs without Docker are affected.

## 2. Storage

- Eighteen `akb_` tables (`src/ddl.ts`). Text is JSON in `akb_revision.data`, what is in force is in `akb_publication`, sources are in `akb_changeset.evidence`.
- Tested: Python `sqlite3` read 5,000 current entries with sources in 10 ms, joining four tables. Rust should work too. We did not test it.
- This is possible, not supported. The docs say agents must never open the database directly, and we found no promise that the tables stay the same.
- A store with another format number is refused. It must be dumped with the old release and restored with the new one.
- Direct readers lose search ranking, access rules and stale warnings. History and trust are in the tables, but the reader must interpret them.

## 3. Shipping and updates

A filled database can ship and works offline. Tested: it opened from a read-only folder, and writes were refused.

User additions need a writable store, which installs shipped knowledge as a "set" at startup. Tested update:

| Entry | Result |
| --- | --- |
| Changed only in the set | Updated |
| Changed by the user, or by both | User's value kept |
| Removed from the set | Stays, unless pruned |
| User's own entry | Kept |

- One bad case: a new shipped entry had the same conditions as a user's entry with another name. Opening failed with `DUPLICATE`, so an app update could block the store.
- Better, also tested: lock the shipped set and put user versions in their own space, which is read first.

## 4. Numbers, conditions and conflicts

A custom kind can hold ranges, units and conditions. Written and read back in our test, shortened (sample source, not a verified setting):

```json
{"citation": "sunlu.petg.nozzle-040@1", "title": "SUNLU PETG, 0.4 mm nozzle",
 "data": {"brand": "SUNLU", "material": "PETG", "nozzle_mm": 0.4, "printer": "any",
  "nozzle_temp": {"min": 240, "max": 250, "unit": "C"},
  "speed": {"min": 60, "max": 60, "unit": "mm/s"},
  "confidence": "medium", "source_name": "maker"},
 "trust": "machine", "stale": false}
```

Asking why added: `from web:https://example.com/sunlu-petg "example source"`.

- A wrong unit was refused. A minimum above the maximum was accepted.
- A second source saying 225 to 235 C was accepted, and the worklist did not flag the conflict. Agents see both.
- Nothing picks the best rule for a printer, nozzle and brand. Search ranks words. We would still write that part.
- Confidence is our own field. Built-in trust only says human or machine.
- **A JSON export leaves out the sources**, so they must also be entry fields.

## 5. Speed with 5,000 entries

Tested with made-up entries. Middle value of three fresh processes, except writing:

| Job | Result |
| --- | --- |
| Write all (one run) | 775 ms |
| Database size | 11.0 MB (as JSON: 1.4 MB) |
| Import library, then open | 109 ms, then 41 ms |
| First read, later reads | 101 ms, 0.01 ms |
| Search | 4.5 ms |
| Peak memory | 140 MB (empty Node: 38 MB) |

Plain JSON in Node, one run: 6 ms to load, 0.35 ms to filter, 47 MB peak. We did not test on a NAS or in Docker.

## 6. Risks and recommendation

As a runtime store:

- It is JavaScript, but Python and Rust compute our settings. They would read unsupported tables or call the web server.
- It is days old.
- It adds about 100 MB of memory.
- The hard part, choosing between numeric rules, stays ours.

Bambuly already ships filament data as JSON (`data/filament_lines.json`) and has offline word search (`kb.py`). So:

1. Keep text files in Git. Pull requests give review and history.
2. A build script checks units, ranges, duplicates and disagreeing sources, then writes JSON.
3. The engine picks rules. An MCP tool answers agents from the same data, with sources.
4. User rules live in the data folder and win. Updates replace only the shipped file.

**Runner-up, (a):** a curator's tool outside the image, with our own export that keeps sources. Its review screen and overdue checks would help.

**What would change our mind:** several agents gathering settings at once (choose a). Or a stable release with a documented table format, sources in exports, and set updates that skip a clash (reconsider b).