import type { DatabaseSync } from "node:sqlite";

/**
 * Whose rows a query may touch, enforced by the database connection and not by each query. SQLite has no row level security of its own, so this builds it
 * from what it does have: a filtered view stands in front of each table under the table's own name, and a trigger on the table stops a change to somebody
 * else's row. Both are temporary: they belong to this connection and are never in the file, so an older version opens it as before.
 *
 *   mine(db, who.id, () => db.prepare("select * from chats").all())          only theirs, whatever the query says
 *   mine(db, who.id, () => db.prepare("update main.chats ...").run(...))     changes name the table itself; somebody else's row stops the whole statement
 *   everyones(db, () => ...)                                                  for the app's own work, such as sending what is due
 *
 * A query outside both is refused. Reading main.<table> goes around the view, so don't: tests/test_rows.py looks for it.
 * The Library has the same in Python: harness/studio3d/shelf/store.py.
 */
const EVERYONE = Symbol("everyone");
const now = new WeakMap<DatabaseSync, string | typeof EVERYONE | undefined>();

/** `tables` names the column that holds the person's id in each. Call once, when the tables have all their columns. */
export function guard(db: DatabaseSync, tables: Record<string, string>) {
  db.function("me", () => {
    const who = now.get(db);
    if (!who) throw new Error("say whose rows: use mine() or everyones()");
    return who === EVERYONE ? null : who;
  });
  for (const [t, col] of Object.entries(tables)) {
    const other = (row: string) => `when (select me()) is not null and ${row}."${col}" is not (select me()) begin select raise(abort, 'that belongs to someone else'); end`;
    db.exec(`create temp view "${t}" as select * from main."${t}" where (select me()) is null or "${col}" = (select me());
      create temp trigger "${t}_add" before insert on main."${t}" ${other("new")};
      create temp trigger "${t}_from" before update on main."${t}" ${other("old")};
      create temp trigger "${t}_to" before update on main."${t}" ${other("new")};
      create temp trigger "${t}_drop" before delete on main."${t}" ${other("old")};`);
  }
}

function as<T>(db: DatabaseSync, who: string | typeof EVERYONE, work: () => T): T {
  const was = now.get(db);
  now.set(db, who);
  try {
    const r = work();
    // the rest of it would run as whoever comes next
    if (r instanceof Promise) throw new Error("database work can't wait for anything");
    return r;
  } finally { now.set(db, was); }
}
export function mine<T>(db: DatabaseSync, person: string, work: () => T): T {
  if (!person) throw new Error("say whose rows");
  return as(db, person, work);
}
export const everyones = <T>(db: DatabaseSync, work: () => T): T => as(db, EVERYONE, work);
