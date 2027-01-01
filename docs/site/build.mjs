// Makes the website: node docs/site/build.mjs OUT. Needs nothing but Node. .github/workflows/site.yml puts it online.
import { copyFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { versions } from '../../bin/version.mjs'
import { numbered, releases, together } from './changes.mjs'

const HERE = dirname(fileURLToPath(import.meta.url)), ROOT = dirname(dirname(HERE))
const URL_ = 'https://kryptobaseddev.github.io/bambuly/'
const WORD = { new: 'New', better: 'Better', fixed: 'Fixed' }
const FILES = {
  'docs/pictures': ['chat.webp', 'templates.webp', 'template.webp', 'library.webp', 'plate.webp', 'printer.webp', 'filament.webp', 'guide.webp', 'agents.webp', 'phone.webp'],
  'brand/identity': ['lockup-on-light.svg', 'lockup-on-dark.svg'],
  'brand/fonts': ['outfit-latin-wght-normal.woff2', 'Outfit-OFL.txt'],
  'web/public': ['icon.svg', 'icon-180.png', 'share.jpg'],
  'docs/site': ['site.css', 'site.js'],
}
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December']
const escape = (s) => s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#x27;' })[c])
const read = (path) => readFile(join(ROOT, path), 'utf8')

function when(at) {
  const t = new Date(at)
  return `<time datetime="${at}">${MONTHS[t.getUTCMonth()]} ${t.getUTCDate()}, ${t.getUTCFullYear()}, ${t.toISOString().slice(11, 16)} UTC</time>`
}
const stamp = (r) => `<small>${r.version ? `<b>${r.version}</b> ` : ''}${when(r.out)}</small>`
const items = (r) => `<ul>${r.items.map((i) => `<li data-kind="${i.kind}"><span class="change ${i.kind}">${WORD[i.kind]}</span><p>${i.name ? `<b>${escape(i.name)}</b> ` : ''}${escape(i.text)}</p></li>`).join('')}</ul>`

/** One version. Its entries have a heading each when there are several. */
function one(group, open) {
  const [r] = group, more = group.length - 1
  const body = more ? group.map((x) => `<section><h2>${escape(x.title)}</h2>${items(x)}</section>`).join('') : items(r)
  return `<details class="release"${open ? ' open' : ''}><summary><span>${stamp(r)}<strong>${escape(r.title)}${more ? `, and ${more} more` : ''}</strong></span></summary>${body}</details>`
}

export async function build(out) {
  await mkdir(out, { recursive: true })
  await Promise.all(Object.entries(FILES).flatMap(([folder, names]) => names.map((n) => copyFile(join(ROOT, folder, n), join(out, n)))))
  const brand = JSON.parse(await read('harness/studio3d/app/brand.json'))
  let notes = {}
  try { notes = versions().notes } catch (e) { if (e.status === undefined && e.code !== 'ENOENT') throw e } // a folder without git: no numbers
  const found = together(numbered(releases(await read('CHANGELOG.md')), notes))
  const fill = {
    NAME: escape(brand.name), TAGLINE: escape(brand.tagline).replaceAll(' it', '&nbsp;it'), URL: URL_,
    LATEST: found.slice(0, 3).map((g) => `<li><a href="changes.html">${escape(g[0].title)}${g.length > 1 ? `, and ${g.length - 1} more` : ''}</a>${stamp(g[0])}</li>`).join(''),
    CHANGES: found.map((g, n) => one(g, n === 0)).join(''),
  }
  for (const page of ['index.html', 'changes.html']) {
    let text = await readFile(join(HERE, page), 'utf8')
    for (const part of ['head', 'top', 'foot']) text = text.replaceAll(`[[${part}]]`, await readFile(join(HERE, `${part}.part.html`), 'utf8'))
    for (const [k, v] of Object.entries(fill)) text = text.replaceAll(`[[${k}]]`, () => v)
    await writeFile(join(out, page), text)
  }
}

if (fileURLToPath(import.meta.url) === process.argv[1]) await build(process.argv[2] ?? '_site')
