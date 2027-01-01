export type V = [number, number, number];
export interface Painter {
  readonly id: number;
  readonly count: number;
  /** The part's scale on the plate. Points and sizes below are in mm at that scale, before it is turned or moved. */
  size(x: number, y: number, z: number): void;
  dab(face: number, at: V, r: number, color: number, through?: boolean): void;
  band(along: V, from: number, to: number, color: number): void;
  fill(face: number, at: V, degrees: number, color: number): void;
  facing(way: V, degrees: number, color: number): void;
  /** Spots smaller than this many mm2 take the color around them. Gives back how many there were. */
  gaps(most: number): number;
  triangle(face: number, color: number): void;
  all(color: number): void;
  swap(to: number[]): void;
  takeMore(from: Painter): void;
  /** One for each triangle; 255 where `pieces` has it in smaller ones. */
  colors(): Uint8Array;
  pieces(): { corners: Float32Array; colors: Uint8Array };
  areas(): number[];
  save(): string;
  load(s: string): boolean;
  close(): void;
}
export interface Item { points: Float32Array | number[]; fixed?: boolean }
export interface Core {
  painter(corners: Float32Array, triangles: Uint32Array, scale?: V): Painter;
  arrange(bed: [number, number], gap: number, turn: boolean, items: Item[]): ({ x: number; y: number; quarter: boolean } | null)[];
  clashes(bed: [number, number], items: Item[]): [number, number][];
}
export function seen(corners: Float32Array, triangles: Uint32Array, m: ArrayLike<number>): Float32Array;
export function start(wasm: BufferSource): Promise<Core>;
