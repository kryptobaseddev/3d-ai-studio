// Small models as STL.
const words = (faces) => Buffer.from(`solid x\n${faces.map((f) => `facet normal 0 0 0\nouter loop\n${f.map((p) => `vertex ${p.join(' ')}\n`).join('')}endloop\nendfacet\n`).join('')}endsolid x\n`)
export const corner = () => words([[[0, 0, 0], [0, 20, 0], [20, 0, 0]], [[0, 0, 0], [20, 0, 0], [0, 0, 20]], [[0, 0, 0], [0, 0, 20], [0, 20, 0]], [[20, 0, 0], [0, 20, 0], [0, 0, 20]]])

export function stl(faces) {
  const out = Buffer.alloc(84 + faces.length * 50)
  out.writeUInt32LE(faces.length, 80)
  faces.forEach((f, i) => f.flat().forEach((v, k) => out.writeFloatLE(v, 84 + i * 50 + 12 + k * 4)))
  return out
}
export function box(x, y, z, [a, b, c] = [0, 0, 0]) {
  const p = Array.from({ length: 8 }, (_, i) => [a + x * (i & 1), b + y * ((i >> 1) & 1), c + z * (i >> 2)])
  return [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]].map((f) => f.map((i) => p[i]))
}
export const ball = (r, n) => stl(round(r, n))
/** A ball of 8 times 4 to the power `n` faces. */
export function round(r, n) {
  const on = (p) => { const l = Math.hypot(...p); return p.map((v) => (v * r) / l) }, mid = (a, b) => on(a.map((v, i) => v + b[i]))
  const [x, y, z, X, Y, Z] = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [-1, 0, 0], [0, -1, 0], [0, 0, -1]].map(on)
  let faces = [[x, y, z], [y, X, z], [X, Y, z], [Y, x, z], [y, x, Z], [X, y, Z], [Y, X, Z], [x, Y, Z]]
  for (let i = 0; i < n; i++) faces = faces.flatMap(([a, b, c]) => { const [d, e, f] = [mid(a, b), mid(b, c), mid(c, a)]; return [[a, d, f], [d, b, e], [f, e, c], [d, e, f]] })
  return faces
}

/** An STL file as its sizes: volume, skin, pieces, and whether it is closed (every edge has a face on both sides). */
export function measure(b) {
  const n = b.readUInt32LE(80), ids = new Map(), at = [], edges = new Map(), low = [1e9, 1e9, 1e9], high = [-1e9, -1e9, -1e9], up = []
  const top = (i) => { while (up[i] !== i) i = up[i] = up[up[i]]; return i }
  let volume = 0, area = 0
  for (let f = 0; f < n; f++) {
    const t = [0, 1, 2].map((c) => {
      const o = 84 + f * 50 + 12 + c * 12, p = [b.readFloatLE(o), b.readFloatLE(o + 4), b.readFloatLE(o + 8)], k = p.join()
      if (!ids.has(k)) { ids.set(k, at.length); up.push(at.length); at.push(p); p.forEach((v, i) => { low[i] = Math.min(low[i], v); high[i] = Math.max(high[i], v) }) }
      return ids.get(k)
    })
    const [p, q, r] = t.map((i) => at[i]), d = q.map((v, i) => v - p[i]), e = r.map((v, i) => v - p[i]), c = [d[1] * e[2] - d[2] * e[1], d[2] * e[0] - d[0] * e[2], d[0] * e[1] - d[1] * e[0]]
    volume += (c[0] * p[0] + c[1] * p[1] + c[2] * p[2]) / 6
    area += Math.hypot(...c) / 2
    t.forEach((a, i) => { const z = t[(i + 1) % 3]; if (a !== z) { const k = a < z ? `${a} ${z}` : `${z} ${a}`; edges.set(k, (edges.get(k) ?? 0) + (a < z ? 1 : -1)); up[top(a)] = top(z) } })
  }
  return { volume, area, low, high, pieces: up.filter((v, i) => v === i).length, closed: [...edges.values()].every((v) => v === 0) }
}

/** A GLB file, as the makers with AI send them. */
export function glb(faces) {
  const points = Buffer.alloc(faces.length * 36), all = faces.flat()
  all.flat().forEach((v, i) => points.writeFloatLE(v, i * 4))
  const ends = (f) => [0, 1, 2].map((i) => Math.fround(all.reduce((m, p) => f(m, p[i]), all[0][i])))
  const said = JSON.stringify({
    asset: { version: '2.0' }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }], meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }], buffers: [{ byteLength: points.length }],
    bufferViews: [{ buffer: 0, byteLength: points.length }], accessors: [{ bufferView: 0, componentType: 5126, count: all.length, type: 'VEC3', min: ends(Math.min), max: ends(Math.max) }],
  })
  const words = (...n) => { const b = Buffer.alloc(n.length * 4); n.forEach((v, i) => b.writeUInt32LE(v, i * 4)); return b }, json = Buffer.from(said.padEnd(Math.ceil(said.length / 4) * 4))
  return Buffer.concat([words(0x46546c67, 2, 28 + json.length + points.length, json.length, 0x4e4f534a), json, words(points.length, 0x004e4942), points])
}
