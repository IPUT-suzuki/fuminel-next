// 画面の写真（PNG）を、試験の側（Node）で比べる道具。
// ページの中で `createImageBitmap` と `OffscreenCanvas` を使うと、GPU の無い macOS の機械の Safari は、
// 絵の読み出し（`getImageData`）が InvalidStateError で落ちる（#248）。どの環境でも同じに動くよう、画素は Node で読む。
import { decode } from '../../../scripts/browser/env/png.mjs'

/** 2枚の写真の、色が違う画素の数。差が `limit` を超えた画素を数える（赤・緑・青のどれかで）。 */
export const gap = (a, b, limit = 40) => {
  const [x, y] = [decode(a).data, decode(b).data]
  let pixels = 0
  for (let i = 0; i < x.length; i += 4)
    if (Math.max(Math.abs(x[i] - y[i]), Math.abs(x[i + 1] - y[i + 1]), Math.abs(x[i + 2] - y[i + 2])) > limit) pixels++
  return pixels
}

/** 2枚の写真の、違う画素の数と、色の差（赤・緑・青・透明度）の最大。 */
export const difference = (a, b) => {
  const [x, y] = [decode(a).data, decode(b).data]
  let pixels = 0
  let most = 0
  for (let i = 0; i < x.length; i += 4) {
    const spread = Math.max(Math.abs(x[i] - y[i]), Math.abs(x[i + 1] - y[i + 1]), Math.abs(x[i + 2] - y[i + 2]), Math.abs(x[i + 3] - y[i + 3]))
    if (spread) pixels++
    most = Math.max(most, spread)
  }
  return { pixels, most }
}

/** 写真の中で、いちばん上の左の点と色が違う点の数。 */
export const inked = (picture) => {
  const { data } = decode(picture)
  let count = 0
  for (let i = 4; i < data.length; i += 4)
    if (Math.abs(data[i] - data[0]) + Math.abs(data[i + 1] - data[1]) + Math.abs(data[i + 2] - data[2]) > 90) count++
  return count
}
