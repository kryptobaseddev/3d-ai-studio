// Tries to reach another person's rows through a guarded connection. Prints what happened as JSON.
import { DatabaseSync } from "node:sqlite";
import { everyones, guard, mine } from "../../web/src/server/rows.server.ts";

const [, , file] = process.argv, db = new DatabaseSync(file), out = {};
db.exec("create table if not exists notes(id text primary key, person text not null, text text not null)");
guard(db, { notes: "person" });
const all = () => db.prepare("select id from notes order by id").all().map((r) => r.id);
const put = (id, person, text = "x") => db.prepare("insert into main.notes values(?,?,?) on conflict(id) do update set text=excluded.text").run(id, person, text).changes;
const tried = (f) => { try { return f(); } catch (e) { return `refused: ${e.message}`; } };
mine(db, "ann", () => put("a1", "ann"));
mine(db, "ben", () => put("b1", "ben"));
out.ann = mine(db, "ann", all);
out.ben = mine(db, "ben", all);
out.asked_for_all = mine(db, "ann", () => db.prepare("select id from notes where person='ben' or 1=1").all().map((r) => r.id));
out.everyone = everyones(db, all);
out.nobody = tried(all);
out.empty = tried(() => mine(db, "", all));
out.add_for_ben = tried(() => mine(db, "ann", () => put("b2", "ben")));
out.over_bens = tried(() => mine(db, "ann", () => put("b1", "ann", "mine now")));
out.change = tried(() => mine(db, "ann", () => db.prepare("update main.notes set text='y'").run()));
out.give = tried(() => mine(db, "ann", () => db.prepare("update main.notes set person='ben' where id='a1'").run()));
out.drop = tried(() => mine(db, "ann", () => db.prepare("delete from main.notes where id='b1'").run()));
out.waits = tried(() => mine(db, "ann", async () => all()));
out.after = tried(all);
out.inside = everyones(db, () => [mine(db, "ann", all), all()]);
out.left = everyones(db, () => db.prepare("select id, person, text from notes order by id").all().map((r) => Object.values(r).join(" ")));
out.own = mine(db, "ann", () => db.prepare("delete from main.notes where id='a1'").run().changes);
console.log(JSON.stringify(out));
