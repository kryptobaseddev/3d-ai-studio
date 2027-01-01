// The JavaScript side of harness/plate-core (Rust). The browser and Node both use this file; types are in core.d.mts.

/** A mesh from above: x y of each corner of each triangle. `m` is 3 rows of 4, plate from part. */
export function seen(corners, triangles, m) {
  const out = new Float32Array(triangles.length * 2);
  for (let i = 0; i < triangles.length; i++) {
    const k = triangles[i] * 3, x = corners[k], y = corners[k + 1], z = corners[k + 2];
    out[i * 2] = m[0] * x + m[1] * y + m[2] * z + m[3];
    out[i * 2 + 1] = m[4] * x + m[5] * y + m[6] * z + m[7];
  }
  return out;
}

export async function start(wasm) {
  const { instance: { exports: c } } = await WebAssembly.instantiate(wasm, {});
  const give = (...arrays) => {
    let at = c.room(arrays.reduce((n, a) => n + a.byteLength, 0));
    for (const a of arrays) { new Uint8Array(c.memory.buffer, at, a.byteLength).set(new Uint8Array(a.buffer, a.byteOffset, a.byteLength)); at += a.byteLength; }
  };
  const answer = () => new Uint8Array(c.memory.buffer, c.answer(), c.answer_size()).slice();
  const text = new TextEncoder(), words = new TextDecoder();
  const items = (list) => {
    const again = list.map((i, k) => k > 0 && i.points === list[k - 1].points);
    const all = new Float32Array(list.reduce((n, i, k) => n + 2 + (again[k] ? 0 : i.points.length), 0));
    let at = 0;
    list.forEach((i, k) => {
      all[at] = i.fixed ? 1 : 0; all[at + 1] = again[k] ? -1 : i.points.length / 2;
      if (!again[k]) { all.set(i.points, at + 2); at += i.points.length; }
      at += 2;
    });
    give(all);
  };

  return {
    painter(corners, triangles, scale = [1, 1, 1]) {
      give(corners, triangles);
      const id = c.open(corners.length / 3);
      if (id < 0) throw new Error("that mesh can't be read");
      c.size(id, ...scale);
      const count = triangles.length / 3;
      return {
        id, count,
        size: (x, y, z) => c.size(id, x, y, z),
        dab: (face, [x, y, z], r, color, through = false) => c.dab(id, face, x, y, z, r, color, through ? 1 : 0),
        band: ([x, y, z], from, to, color) => c.band(id, x, y, z, from, to, color),
        fill: (face, [x, y, z], degrees, color) => c.fill(id, face, x, y, z, degrees, color),
        gaps: (most) => c.gaps(id, most),
        facing: ([x, y, z], degrees, color) => c.facing(id, x, y, z, degrees, color),
        triangle: (face, color) => c.triangle(id, face, color),
        all: (color) => c.all(id, color),
        swap: (to) => { give(Uint8Array.from(to)); c.swap(id); },
        /** Take over the paint of another version of this part, where its surface is still there. */
        takeMore: (from) => c.take(id, from.id),
        colors: () => { c.colors(id); return answer(); },
        pieces: () => { c.pieces(id); const b = answer(), n = b.length / 37; return { corners: new Float32Array(b.buffer, 0, n * 9), colors: b.subarray(n * 36) }; },
        areas: () => { c.areas(id); return [...new Float32Array(answer().buffer)]; },
        save: () => { c.save(id); return words.decode(answer()); },
        load: (s) => { give(text.encode(s)); return c.load(id) === 1; },
        close: () => c.close(id),
      };
    },
    /** items: [{points: seen from above, x y for each corner of each triangle, fixed}] -> [{x, y, quarter} or null] */
    arrange([w, d], gap, turn, list) {
      items(list);
      c.arrange(w, d, gap, turn ? 1 : 0);
      const r = new Float32Array(answer().buffer);
      return list.map((_, i) => (Number.isNaN(r[i * 3]) ? null : { x: r[i * 3], y: r[i * 3 + 1], quarter: r[i * 3 + 2] === 1 }));
    },
    /** Pairs of items in each other's way; the same number twice for one that hangs over the edge. */
    clashes([w, d], list) {
      items(list);
      c.clashes(w, d);
      const r = new Uint32Array(answer().buffer);
      return Array.from({ length: r.length / 2 }, (_, i) => [r[i * 2], r[i * 2 + 1]]);
    },
  };
}
