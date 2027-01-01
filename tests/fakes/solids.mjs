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
/** A ball of 8 times 4 to the power `n` faces. */
export function ball(r, n) {
  const on = (p) => { const l = Math.hypot(...p); return p.map((v) => (v * r) / l) }, mid = (a, b) => on(a.map((v, i) => v + b[i]))
  const [x, y, z, X, Y, Z] = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [-1, 0, 0], [0, -1, 0], [0, 0, -1]].map(on)
  let faces = [[x, y, z], [y, X, z], [X, Y, z], [Y, x, z], [y, x, Z], [X, y, Z], [Y, X, Z], [x, Y, Z]]
  for (let i = 0; i < n; i++) faces = faces.flatMap(([a, b, c]) => { const [d, e, f] = [mid(a, b), mid(b, c), mid(c, a)]; return [[a, d, f], [d, b, e], [f, e, c], [d, e, f]] })
  return stl(faces)
}
