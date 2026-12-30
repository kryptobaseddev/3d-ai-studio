export interface Licence { name: string; sell: boolean | null; change: boolean | null; credit: boolean | null; plain: string }
export interface Site { site: string; name: string; about: string; tip: string; inside: boolean; searches: boolean; url: string }
export interface Result { site: string; id: string; title: string; creator: string | null; creator_page: string | null; page: string; picture: string | null; likes: number | null; makes: number | null; licence: Licence | null }
export interface ModelFile { id: string; name: string; size: number | null; picture: string | null }
export interface Model extends Result { files: ModelFile[]; other_files: number }
export interface Link { site: string; name: string; id: string | null; page: string; tip: string; model: Model | null }
export interface Search { link?: Link; query: string; sites: Site[]; results: Result[]; more: boolean; total: number | null; page: number; connected: boolean; problem: string | null }
export interface Download { file: string; where: "downloads" | "added"; modified: number; title: string; site: string | null; page: string | null; creator: string | null; licence: Licence | null; picture: boolean; inside: string[] }
export interface Downloads { watching: boolean; why?: string; files: Download[] }
export interface Status { thingiverse: { connected: boolean; get_a_token: string }; sites: Site[] }
export const SITE: Record<string, string> = { makerworld: "MakerWorld", printables: "Printables", thingiverse: "Thingiverse", stlbuddy: "STLBuddy" };
export const picture = (u: string) => `/api/find/picture?u=${encodeURIComponent(u)}`;
