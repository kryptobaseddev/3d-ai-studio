/** What the model check found (rust/ready/src/solid.rs), in plain words. It speaks to agents: "D1: 392 non-manifold edges detected". The rest passes as it is. */
const SAY: [RegExp, (m: RegExpMatchArray) => string][] = [
  [/^D1: (?:mesh is not watertight|inconsistent face winding|\d+ non-manifold)/, () => "The shape has small gaps in it. The slicer closes them, but look the print over."],
  [/^D1: model is in (\d+) disconnected pieces/, (m) => `It is in ${m[1]} separate pieces. Some may come off the plate loose.`],
  [/^D3: thinnest walls ~([\d.]+)mm/, (m) => `Its thinnest walls are about ${Number(Number(m[1]).toFixed(1))} mm and may not print.`],
  [/^D3: model .* exceeds the build volume/, () => "It is too big for the printer. Make it smaller or cut it."],
];

export const plain = (found: string[]): string[] => [...new Set(found.map((f) => { for (const [is, say] of SAY) { const m = f.match(is); if (m) return say(m); } return f; }))];
