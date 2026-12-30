import { z } from "zod";
import { load } from "../../lib/api";

const text = z.string().nullable();
const count = z.number().nullish();
export const Licence = z.object({ name: z.string(), sell: z.boolean().nullable(), change: z.boolean().nullable(), credit: z.boolean().nullable(), plain: z.string() });
export type Licence = z.infer<typeof Licence>;
const Site = z.object({ site: z.string(), name: z.string(), about: z.string(), tip: z.string(), inside: z.boolean(), searches: z.boolean(), url: z.string() });
export type Site = z.infer<typeof Site>;
const Result = z.object({ site: z.string(), id: z.string(), title: z.string(), creator: text.optional(), creator_page: text, page: z.string(), picture: text, likes: count, makes: count, licence: Licence.nullable() });
export type Result = z.infer<typeof Result>;
export const Model = Result.extend({ files: z.array(z.object({ id: z.string(), name: z.string(), size: count, picture: text })), other_files: z.number() });
export type Model = z.infer<typeof Model>;
const Link = z.object({ site: z.string(), name: z.string(), id: text, page: z.string(), tip: z.string(), model: Model.nullable() });
export type Link = z.infer<typeof Link>;
const Hits = z.object({ link: z.undefined().optional(), sites: z.array(Site), results: z.array(Result), more: z.boolean(), page: z.number(), connected: z.boolean(), problem: text });
export const Search = z.union([z.object({ link: Link }), Hits]);
export const Licences = z.object({ licences: z.record(z.string(), Licence.nullable()) });
export const Download = z.object({ file: z.string(), where: z.enum(["downloads", "added"]), modified: z.number(), title: z.string(), site: text, page: text, creator: text, licence: Licence.nullable(), picture: z.boolean(), inside: z.array(z.string()) });
export type Download = z.infer<typeof Download>;

/** Pages found on the sites that only let people download. */
export const Pages = z.object({ connected: z.boolean(), results: z.array(z.object({ site: z.string(), title: z.string(), creator: text, page: z.string() })) });
export type Found = z.infer<typeof Pages>["results"][number];
export const Fetched = z.union([z.object({ upload: z.string() }), z.object({ choose: Download })]);

export const status = load("/api/find", z.object({ thingiverse: z.object({ connected: z.boolean(), get_a_token: z.string() }), sites: z.array(Site) }));
export const downloads = load("/api/find/downloads", z.object({ watching: z.boolean(), why: z.string().optional(), files: z.array(Download) }));

export const FindSearch = z.object({ q: z.string().optional(), sort: z.enum(["relevant", "popular", "makes", "newest"]).optional().catch(undefined) });
export type Sort = NonNullable<z.infer<typeof FindSearch>["sort"]>;
export const SITE: Record<string, string> = { makerworld: "MakerWorld", printables: "Printables", thingiverse: "Thingiverse", cults3d: "Cults", myminifactory: "MyMiniFactory", stlbuddy: "STLBuddy" };
export const picture = (u: string) => `/api/find/picture?u=${encodeURIComponent(u)}`;
