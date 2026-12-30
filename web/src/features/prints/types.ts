export interface Ask { ticket: string; printer: string; filament?: { label?: string; material?: string; color?: string } | null }
export interface Job {
  job: string; source: string; printer: string; material: string; goal: string; made: number; size_mm: number[];
  slice: { sliced: boolean; reason?: string; print_time?: string; filament_g?: number };
  files: { preview?: string }; settings: { process: string; filament: string };
  notes: string[]; issues: string[]; waiting?: Ask | null;
}
export interface Home {
  goals: Record<string, { label: string; why: string }>; materials: string[]; brands: string[]; models: string[];
  printers: { name: string; model: string; allow_start: boolean }[]; downloads: { name: string }[];
  can_open_studio: boolean; slicer: { ready: boolean; where: string };
}
