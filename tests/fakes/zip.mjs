// A small ZIP file, for the 3MF files the tests need.
import { crc32, deflateRawSync, inflateRawSync } from 'node:zlib'

/** {name: text or bytes} */
export function zip(files) {
  const parts = [], list = []
  let at = 0
  for (const [name, v] of Object.entries(files)) {
    const n = Buffer.from(name), raw = Buffer.from(v), data = deflateRawSync(raw), h = Buffer.alloc(26)
    h.writeUInt16LE(20, 0)
    h.writeUInt16LE(0x800, 2) // names are UTF-8
    h.writeUInt16LE(8, 4)
    h.writeUInt16LE(0x21, 8) // 1980-01-01
    h.writeUInt32LE(crc32(raw), 10)
    h.writeUInt32LE(data.length, 14)
    h.writeUInt32LE(raw.length, 18)
    h.writeUInt16LE(n.length, 22)
    const local = Buffer.concat([Buffer.from('PK\x03\x04'), h, n, data]), more = Buffer.alloc(14)
    more.writeUInt32LE(at, 10)
    list.push(Buffer.concat([Buffer.from('PK\x01\x02'), Buffer.from([20, 0]), h, more, n]))
    parts.push(local)
    at += local.length
  }
  const all = Buffer.concat(list), end = Buffer.alloc(18)
  end.writeUInt16LE(list.length, 4)
  end.writeUInt16LE(list.length, 6)
  end.writeUInt32LE(all.length, 8)
  end.writeUInt32LE(at, 12)
  return Buffer.concat([...parts, all, Buffer.from('PK\x05\x06'), end])
}

/** What is in one, as {name: bytes}. */
export function unzip(b) {
  const end = b.lastIndexOf(Buffer.from('PK\x05\x06')), out = {}
  let at = b.readUInt32LE(end + 16)
  for (let n = b.readUInt16LE(end + 10); n > 0; n--) {
    const [how, size, name, more, note, local] = [b.readUInt16LE(at + 10), b.readUInt32LE(at + 20), b.readUInt16LE(at + 28), b.readUInt16LE(at + 30), b.readUInt16LE(at + 32), b.readUInt32LE(at + 42)]
    const from = local + 30 + b.readUInt16LE(local + 26) + b.readUInt16LE(local + 28), data = b.subarray(from, from + size)
    out[b.toString('utf8', at + 46, at + 46 + name)] = how ? inflateRawSync(data) : data
    at += 46 + name + more + note
  }
  return out
}
