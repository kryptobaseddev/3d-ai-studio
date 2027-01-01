// Writes harness/studio3d/maker/engines/blender.json: where Blender with no window comes from, for each kind of computer, and the hash
// each file must have. To update Blender, change the versions here and run `node scripts/blender_files.mjs`.
import { writeFile } from 'node:fs/promises'

const small = { certifi: '2026.11.20', 'charset-normalizer': '3.5.3', cython: '3.3.2', idna: '3.22', requests: '2.34.2', urllib3: '2.8.1', zstandard: '0.26.0' }
const now = { python: '3.13.14', tag: 'cp313', wheels: { bpy: '5.3.1', numpy: '2.6.0', attrs: '26.1.0', cattrs: '26.2.1', 'typing-extensions': '4.16.0', ...small } }
const old = { python: '3.11.15', tag: 'cp311', wheels: { bpy: '4.5.18', numpy: '1.26.4', ...small } } // the last line for Intel Macs and macOS 12
const pythons = { release: '20260718', at: 'https://github.com/astral-sh/python-build-standalone/releases/download' }
const computers = {
  linux: { ...now, triple: 'x86_64-unknown-linux-gnu', fits: /manylinux.*x86_64/ },
  mac: { ...now, triple: 'aarch64-apple-darwin', fits: /macosx_\d+_\d+_(arm64|universal2)/, mac: 13 },
  'mac-old-arm': { ...old, triple: 'aarch64-apple-darwin', fits: /macosx_\d+_\d+_(arm64|universal2)/, mac: 11 },
  'mac-intel': { ...old, triple: 'x86_64-apple-darwin', fits: /macosx_\d+_\d+_(x86_64|universal2)/, mac: 11 },
}

async function get(url, as = 'json') {
  const r = await fetch(url)
  if (!r.ok) throw new Error(`${url}: ${r.status}`)
  return r[as]()
}

const sums = await get(`${pythons.at}/${pythons.release}/SHA256SUMS`, 'text')
const out = {}
for (const [name, c] of Object.entries(computers)) {
  const file = `cpython-${c.python}+${pythons.release}-${c.triple}-install_only_stripped.tar.gz`
  const sha256 = sums.split('\n').find((l) => l.endsWith(`  ${file}`))?.split(' ')[0]
  if (!sha256) throw new Error(`no ${file}`)
  out[name] = { version: c.wheels.bpy, python: { url: `${pythons.at}/${pythons.release}/${encodeURIComponent(file)}`, sha256 }, wheels: [] }
  for (const [wheel, version] of Object.entries(c.wheels)) {
    const { urls } = await get(`https://pypi.org/pypi/${wheel}/${version}/json`)
    const macs = (f) => Number(f.match(/macosx_(\d+)_/)?.[1] ?? 0)
    const fits = urls.filter(({ filename: f }) => f.endsWith('.whl') && (f.endsWith('-none-any.whl')
      || (f.includes(`-${c.tag}-${c.tag}-`) && c.fits.test(f) && macs(f) <= (c.mac ?? 0))))
    fits.sort((a, b) => a.filename.endsWith('any.whl') - b.filename.endsWith('any.whl') || macs(a.filename) - macs(b.filename))
    if (!fits.length) throw new Error(`no ${wheel} ${version} for ${name}`)
    out[name].wheels.push({ url: fits[0].url, sha256: fits[0].digests.sha256 })
  }
}
await writeFile(new URL('../harness/studio3d/maker/engines/blender.json', import.meta.url), JSON.stringify(out, null, 1) + '\n')
