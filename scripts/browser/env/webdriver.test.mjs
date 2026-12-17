// WebDriver の層（env/）の道具の確かめ。使い方：node --test scripts/browser/env/webdriver.test.mjs
// ブラウザを使わずに、値の印付け、PNG の切り取り、WebDriver のエラーの扱い、環境ごとの `needs` の表を見る。
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { test } from 'node:test'
import { deflateSync } from 'node:zlib'
import { Driver } from './driver.mjs'
import { can, OUT } from './index.mjs'
import { gap, inked } from '../../../crates/web/check/picture.mjs'
import { crop, decode } from './png.mjs'
import { tag, untag } from './webdriver.mjs'

test('印を付けて JSON を通しても、undefined・NaN・-0・BigInt・入れ子の undefined が戻る', () => {
  const values = [undefined, NaN, Infinity, -Infinity, -0, 1n, [1, undefined, null], { a: undefined, b: [null, { c: NaN }] }, 'あ', null, true, 0]
  for (const value of values) {
    const back = untag(JSON.parse(JSON.stringify(tag(value))))
    assert.deepEqual(back, value)
  }
  assert.ok(Object.is(untag(JSON.parse(JSON.stringify(tag(-0)))), -0))
  // 入れ子の undefined は、キーごと消えず、undefined のまま残る（Playwright と同じ）
  assert.ok('problem' in untag(JSON.parse(JSON.stringify(tag({ problem: undefined })))))
})

/** `width`×`height` の RGBA の PNG。画素 (x, y) は [x, y, 7, 255]。 */
const png = (width, height) => {
  const raw = Buffer.alloc((width * 4 + 1) * height)
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) raw.set([x, y, 7, 255], y * (width * 4 + 1) + 1 + x * 4)
  const head = Buffer.alloc(13)
  head.writeUInt32BE(width, 0)
  head.writeUInt32BE(height, 4)
  head[8] = 8
  head[9] = 6
  const { crc32 } = awaitedZlib
  const chunk = (type, data) => {
    const out = Buffer.alloc(12 + data.length)
    out.writeUInt32BE(data.length, 0)
    out.write(type, 4, 'latin1')
    data.copy(out, 8)
    out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length)
    return out
  }
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', head), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))])
}
const awaitedZlib = await import('node:zlib')

/** PNG を読み、[幅, 高さ, 画素の並び] を返す（切り取りの確かめ用。フィルターは 0 だけ）。 */
const read = (bytes) => {
  let at = 8
  let size
  const data = []
  while (at < bytes.length) {
    const length = bytes.readUInt32BE(at)
    const type = bytes.toString('latin1', at + 4, at + 8)
    if (type === 'IHDR') size = [bytes.readUInt32BE(at + 8), bytes.readUInt32BE(at + 12)]
    if (type === 'IDAT') data.push(bytes.subarray(at + 8, at + 8 + length))
    at += 12 + length
  }
  const raw = awaitedZlib.inflateSync(Buffer.concat(data))
  const pixels = []
  for (let y = 0; y < size[1]; y++) for (let x = 0; x < size[0]; x++) pixels.push([...raw.subarray(y * (size[0] * 4 + 1) + 1 + x * 4, y * (size[0] * 4 + 1) + 5 + x * 4)])
  return [...size, pixels]
}

test('PNG を、ページの座標で切り取る', () => {
  const [width, height, pixels] = read(crop(png(8, 6), { x: 2, y: 1, width: 3, height: 2 }, [8, 6]))
  assert.deepEqual([width, height], [3, 2])
  assert.deepEqual(pixels, [[2, 1, 7, 255], [3, 1, 7, 255], [4, 1, 7, 255], [2, 2, 7, 255], [3, 2, 7, 255], [4, 2, 7, 255]])
})

test('写真が画面の2倍の大きさなら、切り取る範囲も2倍にする', () => {
  const [width, height, pixels] = read(crop(png(8, 6), { x: 1, y: 1, width: 2, height: 1 }, [4, 3]))
  assert.deepEqual([width, height], [4, 2])
  assert.deepEqual(pixels[0], [2, 2, 7, 255])
})

test('範囲が写真の外にはみ出しても、中の分だけ取る', () => {
  const [width, height] = read(crop(png(4, 4), { x: 2, y: 2, width: 10, height: 10 }, [4, 4]))
  assert.deepEqual([width, height], [2, 2])
})

test('PNG の画素を RGBA で読み、2枚の違いと、地の色と違う点を数える', () => {
  const { width, height, data } = decode(png(3, 2))
  assert.deepEqual([width, height], [3, 2])
  assert.deepEqual([...data.subarray(4 * 4, 4 * 5)], [1, 1, 7, 255])
  assert.equal(gap(png(3, 2), png(3, 2)), 0)
  // 40 より大きく違う画素だけを数える：画素 (0, 0) と (7, 5) の差は 7 までなので、数えない
  assert.equal(gap(crop(png(8, 6), { x: 0, y: 0, width: 1, height: 1 }, [8, 6]), crop(png(8, 6), { x: 7, y: 5, width: 1, height: 1 }, [8, 6])), 0)
  // 左上の点と、赤・緑・青の差の合計が 90 を超える点だけを数える。3x2 では、どの点も 90 以内
  assert.equal(inked(png(3, 2)), 0)
})

test('WebDriver のエラーは、名前を code に付けて投げる', async () => {
  const server = createServer((request, response) => {
    response.writeHead(404, { 'content-type': 'application/json' })
    response.end(JSON.stringify({ value: { error: 'no such window', message: 'gone' } }))
  }).listen(0, '127.0.0.1')
  await new Promise((done) => server.on('listening', done))
  const driver = new Driver(`http://127.0.0.1:${server.address().port}`)
  driver.id = 'x'
  await assert.rejects(driver.session('GET', '/window'), (error) => error.code === 'no such window' && /gone/.test(error.message))
  server.close()
})

test('Safari にあって Chromium に無い機能は、理由が1か所に書いてある', () => {
  for (const need of ['cdp', 'touch', 'phone', 'clearCache', 'trace', 'crash', 'quota', 'scale', 'speed', 'outside']) {
    assert.equal(can(need, 'safari'), false, need)
    assert.match(OUT[need].safari, /^対象外：/)
    assert.equal(can(need, 'chromium'), true, need)
  }
})
