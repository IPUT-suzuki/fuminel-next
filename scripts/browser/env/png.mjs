// PNG を切り取る。WebDriver の画面写真は見えている範囲の全部なので、`clip` の分だけ取り出す（#248）。
import { crc32, deflateSync, inflateSync } from 'node:zlib'

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])

const chunk = (type, data) => {
  const out = Buffer.alloc(12 + data.length)
  out.writeUInt32BE(data.length, 0)
  out.write(type, 4, 'latin1')
  data.copy(out, 8)
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length)
  return out
}

const paeth = (a, b, c) => {
  const p = a + b - c
  const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)]
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c
}

/** PNG（8bit の RGB か RGBA で、交互に並べていないもの）を読んで、行ごとの画素を返す。 */
const read = (bytes) => {
  let at = 8
  let header
  const data = []
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at)
    const type = bytes.toString('latin1', at + 4, at + 8)
    const body = bytes.subarray(at + 8, at + 8 + length)
    if (type === 'IHDR') header = body
    else if (type === 'IDAT') data.push(body)
    at += 12 + length
  }
  const width = header.readUInt32BE(0)
  const height = header.readUInt32BE(4)
  const [depth, color, , , interlace] = [header[8], header[9], header[10], header[11], header[12]]
  if (depth !== 8 || ![2, 6].includes(color) || interlace) throw new Error(`読めない PNG：深さ${depth} 色${color} 交互${interlace}`)
  const pixel = color === 6 ? 4 : 3
  const raw = inflateSync(Buffer.concat(data))
  const stride = width * pixel
  const rows = Buffer.alloc(stride * height)
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)]
    const from = y * (stride + 1) + 1
    for (let x = 0; x < stride; x++) {
      const left = x >= pixel ? rows[y * stride + x - pixel] : 0
      const up = y ? rows[(y - 1) * stride + x] : 0
      const corner = y && x >= pixel ? rows[(y - 1) * stride + x - pixel] : 0
      const add = [0, left, up, (left + up) >> 1, paeth(left, up, corner)][filter]
      rows[y * stride + x] = (raw[from + x] + add) & 0xff
    }
  }
  return { width, height, color, pixel, stride, rows }
}

/** PNG の画素を、RGBA の並びで返す（ブラウザの `getImageData` と同じ並び）。 */
export const decode = (bytes) => {
  const { width, height, pixel, rows } = read(bytes)
  const data = new Uint8Array(width * height * 4)
  for (let i = 0; i < width * height; i++) {
    data[i * 4] = rows[i * pixel]
    data[i * 4 + 1] = rows[i * pixel + 1]
    data[i * 4 + 2] = rows[i * pixel + 2]
    data[i * 4 + 3] = pixel === 4 ? rows[i * pixel + 3] : 255
  }
  return { width, height, data }
}

/** `bytes`（PNG）から、`clip`（ページの座標）の範囲を取り出す。`inner` はページの大きさで、写真が何倍かを知るのに使う。 */
export const crop = (bytes, clip, inner) => {
  const { width, height, color, pixel, stride, rows } = read(bytes)
  const scale = width / inner[0]
  const x0 = Math.max(0, Math.round(clip.x * scale))
  const y0 = Math.max(0, Math.round(clip.y * scale))
  const x1 = Math.min(width, Math.round((clip.x + clip.width) * scale))
  const y1 = Math.min(height, Math.round((clip.y + clip.height) * scale))
  const [w, h] = [x1 - x0, y1 - y0]
  if (w <= 0 || h <= 0) throw new Error(`切り取る範囲が空：写真 ${width}x${height}、clip ${JSON.stringify(clip)}、ページ ${inner}`)
  const out = Buffer.alloc((w * pixel + 1) * h)
  for (let y = 0; y < h; y++) rows.copy(out, y * (w * pixel + 1) + 1, (y0 + y) * stride + x0 * pixel, (y0 + y) * stride + x1 * pixel)
  const head = Buffer.alloc(13)
  head.writeUInt32BE(w, 0)
  head.writeUInt32BE(h, 4)
  head[8] = 8
  head[9] = color
  return Buffer.concat([SIGNATURE, chunk('IHDR', head), chunk('IDAT', deflateSync(out)), chunk('IEND', Buffer.alloc(0))])
}
