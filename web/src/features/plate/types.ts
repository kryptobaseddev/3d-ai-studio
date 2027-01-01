import { z } from "zod";
import { load } from "../../lib/api";

const N3 = z.tuple([z.number(), z.number(), z.number()]);
export const PlateColor = z.object({ color: z.string(), material: z.string(), filament: z.string().nullable(), slot: z.tuple([z.number(), z.number()]).nullable(), label: z.string().nullish() });
export type PlateColor = z.infer<typeof PlateColor>;
/** `color` is a number in the plate's colors, from 1. `paint` names a file of paint, or a stroke this browser has yet to send. */
export const Part = z.object({ name: z.string(), shape: z.string(), color: z.number(), paint: z.string().nullable(), supports: z.string().nullish(), seam: z.string().nullish() });
export type Part = z.infer<typeof Part>;
export const Thing = z.object({ id: z.string(), name: z.string(), at: z.tuple([z.number(), z.number()]), turn: z.tuple([z.number(), z.number(), z.number(), z.number()]), size: N3, parts: z.array(Part), upload: z.string().optional(), locked: z.boolean().optional(), settings: z.record(z.string(), z.string()).optional() });
export type Thing = z.infer<typeof Thing>;
export const Plate = z.object({ id: z.string(), rev: z.number(), name: z.string(), printer: z.object({ model: z.string(), name: z.string().nullable(), bed: N3 }), colors: z.array(PlateColor), objects: z.array(Thing), job: z.string().nullable() });
export type Plate = z.infer<typeof Plate>;
export const plates = load("/api/plates", z.object({ plates: z.array(z.object({ id: z.string(), name: z.string(), printer: z.string(), objects: z.number(), changed: z.number(), job: z.string().nullish() })) }));

export type Tool = "move" | "turn" | "size" | "lay" | "cut" | "paint";
export type Brush = "brush" | "fill" | "layers" | "part";
/** What a brush puts on: colors, or where supports and the seam go (1) and where they never do (2). */
export type Layer = "paint" | "supports" | "seam";
export interface PaintSet { brush: Brush; color: number; radius: number; degrees: number; through: boolean; layer: Layer; mark: number }
export interface Cut { axis: "x" | "y" | "z"; at: number }
